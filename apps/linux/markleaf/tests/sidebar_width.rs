// 侧栏宽度的上下限与恢复规则(对齐 macOS SidebarLayout:上限 = 总宽 − 编辑器最小宽度)。
use markleaf::ui::window::{EDITOR_MIN_WIDTH, SIDEBAR_MIN_WIDTH, sidebar_width_for_window, sidebar_width_range};

#[test]
fn range_keeps_the_editor_at_least_min_width_wide() {
    // 1268 宽的窗口:上限 = 1268 − 420,侧栏最多占 848,不再有 520 的硬顶。
    assert_eq!(sidebar_width_range(220, 1268), (232, 1268 - EDITOR_MIN_WIDTH));
    // 内容最小宽度更大时下限跟着走。
    assert_eq!(sidebar_width_range(260, 1268), (260, 1268 - EDITOR_MIN_WIDTH));
    // 默认窗口宽度(1100)下的范围。
    assert_eq!(sidebar_width_range(220, 1100), (232, 680));
}

#[test]
fn range_never_inverts_on_narrow_windows() {
    // 窗口比「侧栏下限 + 编辑器最小宽度」还窄:上限至少等于下限,范围不会上下颠倒。
    for total_width in [0, 100, 400, 600, SIDEBAR_MIN_WIDTH + EDITOR_MIN_WIDTH - 1] {
        let (min_width, max_width) = sidebar_width_range(220, total_width);
        assert_eq!(min_width, SIDEBAR_MIN_WIDTH, "total {total_width}");
        assert_eq!(max_width, SIDEBAR_MIN_WIDTH, "total {total_width}");
    }
    // 恰好放得下「下限 + 编辑器最小宽度」:上下限相等,侧栏只能是最小宽度。
    let (min_width, max_width) = sidebar_width_range(220, SIDEBAR_MIN_WIDTH + EDITOR_MIN_WIDTH);
    assert_eq!(min_width, SIDEBAR_MIN_WIDTH);
    assert_eq!(max_width, min_width);
    // 再宽 1 px,编辑器才刚好有最小宽度,上限开始跟着总宽走。
    let (_, max_width) = sidebar_width_range(220, SIDEBAR_MIN_WIDTH + EDITOR_MIN_WIDTH + 1);
    assert_eq!(max_width, SIDEBAR_MIN_WIDTH + 1);
}

#[test]
fn restore_clamps_saved_width_to_the_range() {
    // 超过上限的保存值(比如窗口后来变窄了)收到当前上限。
    assert_eq!(sidebar_width_for_window(2000, 220, 1268), 1268 - EDITOR_MIN_WIDTH);
    // 范围内的保存值原样保留,包括原来的上限 520 和比它大的值。
    assert_eq!(sidebar_width_for_window(520, 220, 1268), 520);
    assert_eq!(sidebar_width_for_window(800, 220, 1268), 800);
    // 比下限小的值(老代码允许的 0、或损坏的文件)抬到下限。
    assert_eq!(sidebar_width_for_window(0, 220, 1268), SIDEBAR_MIN_WIDTH);
    assert_eq!(sidebar_width_for_window(-5, 220, 1268), SIDEBAR_MIN_WIDTH);
    // 新默认宽度与用户保存的旧宽度都原样保留。
    let width = markleaf::data::settings::AppSettings::default().sidebar_width;
    assert_eq!(width, 240);
    assert_eq!(sidebar_width_for_window(width, 232, 1100), width);
    assert_eq!(sidebar_width_for_window(280, 220, 1268), 280);
}

#[test]
fn restore_before_layout_uses_the_default_window_width() {
    // 窗口刚构建时总宽还是 0:按默认窗口宽度钳制,不会因为 0 宽把保存值压成下限。
    assert_eq!(sidebar_width_for_window(520, 220, 0), 520);
    assert_eq!(sidebar_width_for_window(280, 220, 0), 280);
    // 800 在 1268 的窗口里放得下,但默认窗口宽度(1100)下放不下:先收到 680,
    // 窗口布局完再按真实宽度恢复。
    assert_eq!(sidebar_width_for_window(800, 220, 0), 1100 - EDITOR_MIN_WIDTH);
}
