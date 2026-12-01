// 未命名文档的序号与命名:对齐 macOS「未命名 N」。
use markleaf::documents::untitled::{display_name, next_sequence};

#[test]
fn sequence_starts_at_one_and_increments() {
    // 窗口计数从 0 起:首个未命名文档为「未命名 1」。
    let mut counter = 0;
    let mut allocated = Vec::new();
    for _ in 0..3 {
        counter = next_sequence(counter, None);
        allocated.push(counter);
    }
    assert_eq!(allocated, vec![1, 2, 3]);
}

#[test]
fn closed_numbers_are_not_reused() {
    // macOS 语义:计数单调递增。关闭全部未命名标签后新建,续接下一个号而非回到 1。
    let counter = next_sequence(next_sequence(0, None), None);
    assert_eq!(counter, 2);
    assert_eq!(next_sequence(counter, None), 3);
}

#[test]
fn follows_the_highest_open_sequence_when_counter_lags() {
    // 标签移入其他窗口:目标窗口的计数落后于已打开标签的序号时按最大序号续号。
    assert_eq!(next_sequence(0, Some(4)), 5);
    assert_eq!(next_sequence(4, Some(4)), 5);
    // 计数领先时不受已打开序号影响。
    assert_eq!(next_sequence(7, Some(4)), 8);
}

#[test]
fn display_name_appends_the_sequence() {
    assert_eq!(display_name("未命名", Some(1)), "未命名 1");
    assert_eq!(display_name("Untitled", Some(12)), "Untitled 12");
    // 无序号(不应出现于新建路径)时退回基础名,不产生悬空空格。
    assert_eq!(display_name("未命名", None), "未命名");
}
