// 对话框:宿主命令需要的输入与确认(对齐 macOS 的 presentPrompt / presentConfirm 语义)。
// 用 AdwDialog / AdwAlertDialog(libadwaita 1.5,Ubuntu 24.04 基线内可用),
// 不再用 gtk::Dialog(4.10 起 deprecated)。
mod prompt;

pub use prompt::{prompt_text, Prompt};
