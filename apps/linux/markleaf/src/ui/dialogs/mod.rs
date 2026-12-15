// 对话框:宿主命令需要的输入与确认(对齐 macOS 的 presentPrompt / presentConfirm 语义)。
// 用 AdwDialog / AdwAlertDialog(libadwaita 1.5,Ubuntu 24.04 基线内可用),
// 不再用 gtk::Dialog(4.10 起 deprecated)。
mod alert;
mod code_language;
mod footnote;
mod prompt;
mod table_size;

pub use alert::{alert, guard_popover, ConfirmDialog, SelectionGuard};
pub use code_language::{pick_code_language, COMMON_LANGUAGES};
pub use footnote::{prompt_footnote, Footnote};
pub use prompt::{prompt_name, prompt_text, Prompt};
pub use table_size::prompt_table_size;
