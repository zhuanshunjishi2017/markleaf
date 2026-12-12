use std::collections::HashMap;

use lopdf::content::Content;
use lopdf::{Bookmark, Document, Object, ObjectId};
use serde::Deserialize;

use super::PostprocessResult;

// Fragment geometry measured in the unpaginated DOM does not account for print
// breaks. These zero-width markers travel with the first line of each heading.
// Only the marker rectangle's paint operation is removed from the final PDF.
pub(super) const MARK_HEADINGS: &str = r#"(() => {
    const style = document.createElement('style');
    style.textContent = `
      .ml-print-anchor {
        display: inline-block !important; position: relative !important;
        width: 0 !important; height: 0 !important; padding: 0 !important;
        margin: 0 !important; border: 0 !important; vertical-align: baseline !important;
      }
      .ml-print-anchor::before {
        content: "" !important; position: absolute !important; left: 0; bottom: 0;
        width: 2px; height: 2px; background: var(--ml-anchor-color);
      }
    `;
    document.head.append(style);
    let color = 0x100000 + Math.floor(Math.random() * 0xe00000);
    const headings = [];
    for (const heading of document.querySelectorAll(
        '.markleaf-document :is(h1,h2,h3,h4,h5,h6)'
    )) {
        const title = heading.innerText.replace(/\s+/gu, ' ').trim();
        if (!title || !heading.getClientRects().length || headings.length === 65536) continue;
        const rgb = [color >> 16, (color >> 8) & 255, color & 255];
        color++;
        const marker = document.createElement('span');
        marker.className = 'ml-print-anchor';
        marker.setAttribute('aria-hidden', 'true');
        marker.style.setProperty('--ml-anchor-color', `rgb(${rgb.join(',')})`);
        heading.prepend(marker);
        headings.push({ level: Number(heading.localName.slice(1)), title, rgb });
    }
    return [headings, getComputedStyle(document.body).backgroundColor];
})()"#;

#[derive(Deserialize)]
pub(super) struct Heading {
    level: u8,
    title: String,
    rgb: [u8; 3],
}

pub(super) fn add_outline(
    document: &mut Document,
    pages: &[ObjectId],
    headings: Vec<Heading>,
) -> PostprocessResult<()> {
    if headings.is_empty() {
        return Ok(());
    }
    let colors: HashMap<_, _> = headings
        .iter()
        .enumerate()
        .map(|(i, h)| (h.rgb, i))
        .collect();
    let mut targets = vec![None; headings.len()];
    for &page in pages {
        let bytes = document.get_page_content_with_limit(page, 128 * 1024 * 1024)?;
        let mut content = Content::decode(&bytes)?;
        let mut changed = false;
        for index in 0..content.operations.len() {
            let op = &content.operations[index];
            if op.operator != "rg" {
                continue;
            }
            let Some(heading) = color(&op.operands).and_then(|key| colors.get(&key)) else {
                continue;
            };
            let mut next = content.operations.iter().enumerate().skip(index + 1);
            let Some((_, rectangle)) = next.find(|(_, op)| op.operator != "gs") else {
                continue;
            };
            if rectangle.operator != "re" || !is_marker_rectangle(&rectangle.operands) {
                continue;
            }
            if let Some((fill_index, fill)) = next.next().filter(|(_, op)| op.operator == "f") {
                debug_assert!(fill.operands.is_empty());
                // The marker has no text. Clear its path without painting, leaving
                // the graphics state and every other operation in place.
                content.operations[fill_index].operator = "n".into();
                targets[*heading].get_or_insert(page);
                changed = true;
            }
        }
        if changed {
            document.change_page_content(page, content.encode()?)?;
        }
    }
    let mut ancestors = Vec::new();
    for (heading, target) in headings.into_iter().zip(targets) {
        let Some(target) = target else {
            log::warn!("[export] PDF heading marker was not emitted by the print backend");
            continue;
        };
        while ancestors
            .last()
            .is_some_and(|(level, _)| *level >= heading.level)
        {
            ancestors.pop();
        }
        let parent = ancestors.last().map(|(_, id)| *id);
        let id = document.add_bookmark(Bookmark::new(heading.title, [0.0; 3], 0, target), parent);
        ancestors.push((heading.level, id));
    }
    if let Some(outline) = document.build_outline() {
        document.catalog_mut()?.set("Outlines", outline);
    }
    Ok(())
}

fn color(operands: &[Object]) -> Option<[u8; 3]> {
    let [red, green, blue] = operands else {
        return None;
    };
    let channel = |value: &Object| {
        let value = value.as_float().ok()? * 255.0;
        (0.0..=255.0).contains(&value).then(|| value.round() as u8)
    };
    Some([channel(red)?, channel(green)?, channel(blue)?])
}

fn is_marker_rectangle(operands: &[Object]) -> bool {
    let [_, _, width, height] = operands else {
        return false;
    };
    [width, height].into_iter().all(|value| {
        value
            .as_float()
            .is_ok_and(|side| (side - 2.0).abs() < 0.001)
    })
}
