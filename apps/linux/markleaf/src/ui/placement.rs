use gtk::{gdk, prelude::*};

use crate::data::session::{window_size, SessionWindow};

type Point = (i32, i32);

pub(super) fn capture(window: &impl IsA<gtk::Window>) -> (Option<String>, Option<Point>) {
    let Some(surface) = window.as_ref().surface() else { return (None, None) };
    let Some(monitor) = surface.display().monitor_at_surface(&surface) else { return (None, None) };
    let rect = monitor.geometry();
    let offset = if window.is_maximized() || window.is_fullscreen() {
        None
    } else {
        super::topmost::origin(&surface, None).map(|(x, y)| (x - rect.x(), y - rect.y()))
    };
    (monitor.connector().map(|name| name.to_string()), offset)
}

pub(super) fn restore(display: &gdk::Display, session: &SessionWindow, default: Point) -> (Point, Option<Point>) {
    let monitors = display.monitors().iter::<gdk::Monitor>().flatten()
        .map(|m| (m.connector().map(|name| name.to_string()), m.geometry()))
        .collect::<Vec<_>>();
    layout(&monitors, session, default)
}

fn layout(monitors: &[(Option<String>, gdk::Rectangle)], session: &SessionWindow, default: Point) -> (Point, Option<Point>) {
    let matched = monitors.iter().find(|(id, _)| id.is_some() && *id == session.monitor_connector);
    let target = matched.or_else(|| monitors.first());
    let max = target.map_or((i32::MAX, i32::MAX), |(_, r)| (r.width(), r.height()));
    let size = window_size(session.width, session.height, default, max);
    // 旧清单或外接屏已拔掉时，只限制尺寸，让窗口管理器重新选位置。
    let origin = matched.map(|(_, rect)| {
        let dx = (rect.width() - size.0).max(0);
        let dy = (rect.height() - size.1).max(0);
        let (x, y) = session.monitor_offset.unwrap_or((dx / 2, dy / 2));
        (rect.x() + x.clamp(0, dx), rect.y() + y.clamp(0, dy))
    });
    (size, origin)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secondary_monitor_keeps_relative_position_when_rearranged() {
        let screens = [
            (Some("eDP".into()), gdk::Rectangle::new(0, 0, 1024, 768)),
            (Some("DP".into()), gdk::Rectangle::new(-1920, 50, 1920, 1080)),
        ];
        let mut session = SessionWindow {
            width: 1400, height: 900, monitor_connector: Some("DP".into()),
            monitor_offset: Some((120, 40)), ..Default::default()
        };
        assert_eq!(layout(&screens, &session, (900, 700)), ((1400, 900), Some((-1800, 90))));
        session.monitor_offset = Some((i32::MAX, i32::MIN));
        assert_eq!(layout(&screens, &session, (900, 700)).1, Some((-1400, 50)));
        session.monitor_offset = None;
        assert_eq!(layout(&screens, &session, (900, 700)).1, Some((-1660, 140)));
    }

    #[test]
    fn disconnected_screen_and_old_sessions_use_manager_placement() {
        let screens = [(Some("eDP".into()), gdk::Rectangle::new(0, 0, 1024, 768))];
        let session = SessionWindow {
            width: 1600, height: 900, monitor_connector: Some("DP".into()),
            monitor_offset: Some((300, 80)), ..Default::default()
        };
        assert_eq!(layout(&screens, &session, (900, 700)), ((1024, 768), None));
        assert_eq!(layout(&screens, &SessionWindow::default(), (900, 700)), ((900, 700), None));
        assert_eq!(layout(&[], &session, (900, 700)), ((1600, 900), None));
    }
}
