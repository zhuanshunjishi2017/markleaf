// 捏合缩放的百分比换算:起点 × 累计倍率,取整并夹在本端的缩放范围内。
use markleaf::ui::window::pinch_zoom_percent;

#[test]
fn scale_multiplies_the_starting_percent() {
    assert_eq!(pinch_zoom_percent(100, 1.25), 125);
    assert_eq!(pinch_zoom_percent(150, 0.5), 75);
    // 取整到整数百分比(137.5 进位到 138)。
    assert_eq!(pinch_zoom_percent(110, 1.25), 138);
}

#[test]
fn result_stays_inside_the_zoom_range() {
    assert_eq!(pinch_zoom_percent(100, 10.0), 300);
    assert_eq!(pinch_zoom_percent(100, 0.01), 50);
}

#[test]
fn unusable_scale_keeps_the_current_percent() {
    assert_eq!(pinch_zoom_percent(120, f64::NAN), 120);
    assert_eq!(pinch_zoom_percent(120, f64::INFINITY), 120);
    assert_eq!(pinch_zoom_percent(120, 0.0), 120);
    assert_eq!(pinch_zoom_percent(120, -1.5), 120);
}
