// 大纲选中同步(outlineSelectionChanged 驱动):光标位置向上就近的标题行。
// 回归:e24e8140 起侧栏用 while let 重新取首行遍历,大纲两行及以上时主线程死循环,
// 打开含两个以上标题的文档即卡死。
use markleaf::ui::sidebar::nearest_outline_row;

#[test]
fn picks_the_nearest_heading_at_or_above_the_cursor() {
    let headings = [0, 40, 120, 300];
    assert_eq!(nearest_outline_row(&headings, 0), Some(0));
    assert_eq!(nearest_outline_row(&headings, 39), Some(0));
    assert_eq!(nearest_outline_row(&headings, 40), Some(1));
    assert_eq!(nearest_outline_row(&headings, 299), Some(2));
    assert_eq!(nearest_outline_row(&headings, 10_000), Some(3));
}

#[test]
fn cursor_before_the_first_heading_selects_nothing() {
    assert_eq!(nearest_outline_row(&[10, 20], 9), None);
    assert_eq!(nearest_outline_row(&[], 5), None);
}

#[test]
fn equal_positions_prefer_the_later_row() {
    assert_eq!(nearest_outline_row(&[5, 5, 9], 6), Some(1));
    assert_eq!(nearest_outline_row(&[5, 5, 9], 9), Some(2));
}
