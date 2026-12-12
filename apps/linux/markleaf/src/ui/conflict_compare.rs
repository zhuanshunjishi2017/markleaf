use adw::prelude::*;
use gtk::{gio, glib};
use std::path::{Path, PathBuf};

use crate::documents::{encoding::detect, store::read_document};
use crate::l10n::t;

// Compare the pending save, not a fresh snapshot from whichever tab is active.
fn changes(path: &Path, local: &str) -> std::io::Result<String> {
    let disk = detect(&read_document(path)?.bytes).decoded;
    let dir = tempfile::tempdir()?;
    let normalize = |s: &str| s.replace("\r\n", "\n").replace('\r', "\n");
    std::fs::write(dir.path().join("disk"), normalize(&disk))?;
    std::fs::write(dir.path().join("local"), normalize(local))?;
    let output = std::process::Command::new("diff")
        .current_dir(dir.path())
        .args(["-au", "--label", "-", "--label", "+", "disk", "local"])
        .output()?;
    match output.status.code() {
        Some(0) => Ok(String::new()),
        Some(1) => Ok(String::from_utf8_lossy(&output.stdout)
            .splitn(3, '\n')
            .nth(2)
            .unwrap_or_default()
            .to_owned()),
        _ => Err(std::io::Error::other("diff failed")),
    }
}

pub fn attach(parent: &adw::MessageDialog, path: PathBuf, local: String) {
    let button = gtk::Button::with_label(&t("比较版本"));
    parent.set_extra_child(Some(&button));
    let weak = parent.downgrade();
    button.connect_clicked(move |_| {
        let Some(parent) = weak.upgrade() else { return };
        let view = gtk::TextView::builder()
            .editable(false)
            .monospace(true)
            .left_margin(12)
            .right_margin(12)
            .top_margin(12)
            .bottom_margin(12)
            .build();
        let scroll = gtk::ScrolledWindow::builder().child(&view).build();
        let window = gtk::Window::builder()
            .title(t("− 磁盘版本    + 当前编辑"))
            .transient_for(&parent)
            .destroy_with_parent(true)
            .modal(true)
            .default_width(760)
            .default_height(480)
            .child(&scroll)
            .build();
        let escape = gtk::EventControllerKey::new();
        let target = window.downgrade();
        escape.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(window) = target.upgrade() {
                    window.close();
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        window.add_controller(escape);
        window.present();
        let path = path.clone();
        let local = local.clone();
        let weak = view.downgrade();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || changes(&path, &local)).await;
            let Some(view) = weak.upgrade() else { return };
            let buffer = view.buffer();
            let diff = match result {
                Ok(Ok(text)) if !text.is_empty() => text,
                Ok(Ok(_)) => return buffer.set_text(&t("两个版本的正文相同")),
                _ => return buffer.set_text(&t("无法比较版本，请检查磁盘文件和 diff 工具")),
            };
            let mut markup = String::new();
            for line in diff.split_inclusive('\n') {
                let color = match line.as_bytes().first() {
                    Some(b'+') => "#38b56b40",
                    Some(b'-') => "#ed535340",
                    Some(b'@') => "#3584e440",
                    _ => "",
                };
                let escaped = glib::markup_escape_text(line);
                if color.is_empty() {
                    markup.push_str(&escaped);
                } else {
                    markup.push_str(&format!("<span background=\"{color}\">{escaped}</span>"));
                }
            }
            buffer.insert_markup(&mut buffer.start_iter(), &markup);
        });
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn compare_normalizes_line_endings_and_keeps_both_versions() {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), "第一行\r\n外部\r\n").unwrap();
        assert_eq!(super::changes(file.path(), "第一行\n外部\n").unwrap(), "");
        let diff = super::changes(file.path(), "第一行\n**编辑**\n").unwrap();
        assert!(diff.contains("-外部\n+**编辑**"));
        assert_eq!(
            std::fs::read_to_string(file.path()).unwrap(),
            "第一行\r\n外部\r\n"
        );
    }
}
