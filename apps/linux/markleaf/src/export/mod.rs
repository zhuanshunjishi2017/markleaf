pub(crate) mod cli;
// 导出管线:HTML(内核 exportContent)、PDF/打印(WebKit 打印管线)、长图(全文档快照)。
// 纯逻辑(选项、设置、样式目录、HTML 处理)不依赖 GTK;GTK 交互在窗口层。
pub mod html;
pub mod image;
pub mod options;
pub mod pdf;
pub mod render;
pub mod settings;
pub mod styles;
