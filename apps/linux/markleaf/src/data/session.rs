// 窗口会话清单:$XDG_STATE_HOME/markleaf/session/manifest.json。
// 每个窗口记下几何、最大化、工作区、每个标签的状态(路径、脏不脏、阅读位置、选区、
// 源码模式、只读)与已关闭的标签;键名对齐 macOS 的 SessionWindowRecord。退出时保存,
// 启动时恢复。旧版(v1,只记标签路径)的清单照样读得回来(parse_manifest);越界与
// 畸形的数据在读取时收拢。这里只有纯逻辑:谁在什么时候读写,在 app 与 ui::window。
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// 清单格式版本。读到的版本比它新就当没有清单——不拿看不懂的数据恢复。
pub const SCHEMA_VERSION: i32 = 2;

/// 已关闭的标签最多留这么多条(对齐 macOS ClosedTabHistoryPolicy.maximumCount)。
pub const CLOSED_TAB_LIMIT: usize = 20;

/// 窗口尺寸(含最大化时记下的尺寸)收拢到的下限。
const MIN_WINDOW_SIZE: i32 = 200;

/// 阅读锚点:视口顶端落在第几个顶层块、块内偏移了多少(内核 captureReadingAnchor 的形状)。
/// 文档比上次长出或删掉了几段时,按 scrollTop 恢复会偏,按它恢复落回原来那一段。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReadingAnchor {
    pub kind: String,
    pub ordinal: i64,
    pub total: i64,
    pub token: String,
    pub fraction: f64,
}

/// 一个编辑模式下的选区(可视化是 ProseMirror 的位置,源码是 CodeMirror 的位置)。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SelectionRange {
    pub from: i64,
    pub to: i64,
}

/// 一个标签的会话记录(对齐 macOS SessionTabRecord;文件指纹在 macOS 只存不用,不移植)。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SessionTab {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_format: Option<super::recovery::SaveFormat>,
    /// 文件路径;未命名文档为空。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// 标签标题:文件名,或「未命名 N」。
    #[serde(default)]
    pub title: String,
    /// 未命名文档的序号(对齐 macOS untitledSequence)。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub untitled_sequence: Option<u32>,
    /// 未命名和已脱离路径的文档也要保留纯文本类型。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detached_file_extension: Option<String>,
    #[serde(default)]
    pub dirty: bool,
    /// 脏文档的正文在恢复快照里,按这个 id 找(`<id>.recovery.json`);干净的文档不需要。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub document_id: Option<String>,
    #[serde(default)]
    pub source_mode: bool,
    #[serde(default)]
    pub read_only: bool,
    /// 文件在磁盘上不可写时的只读锁定(见 bridge::read_only)。
    #[serde(default)]
    pub read_only_locked: bool,
    #[serde(default)]
    pub scroll_top: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_anchor: Option<ReadingAnchor>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visual_selection: Option<SelectionRange>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_selection: Option<SelectionRange>,
}

impl SessionTab {
    /// 只带路径的记录(v1 清单里的标签,或只关心「打开了哪些文件」的场合)。
    pub fn from_path(path: &str) -> Self {
        Self {
            path: Some(path.to_string()),
            title: Path::new(path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string()),
            untitled_sequence: None,
            save_format: None,
            detached_file_extension: None,
            dirty: false,
            document_id: None,
            source_mode: false,
            read_only: false,
            read_only_locked: false,
            scroll_top: 0.0,
            reading_anchor: None,
            visual_selection: None,
            source_selection: None,
        }
    }
}

/// 已关闭标签的一条记录:重新打开时按它回到关闭前的样子。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ClosedTab {
    // 未命名草稿只在当前窗口存活，不随清单落盘。
    #[serde(skip)]
    pub untitled_sequence: Option<u32>,
    #[serde(skip)]
    pub draft: Option<std::rc::Rc<str>>,
    #[serde(skip)]
    pub save_format: Option<super::recovery::SaveFormat>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub scroll_top: f64,
    pub source_mode: bool,
    pub reading_anchor: Option<ReadingAnchor>,
    pub visual_selection: Option<SelectionRange>,
    pub source_selection: Option<SelectionRange>,
}

/// 一个窗口的会话记录。
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionWindow {
    pub width: i32,
    pub height: i32,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_connector: Option<String>,
    /// 相对显示器左上角的逻辑坐标。Wayland 不提供全局坐标。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor_offset: Option<(i32, i32)>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace_path: Option<String>,
    #[serde(default = "default_true")]
    pub sidebar_visible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sidebar_tab: Option<String>,
    #[serde(default)]
    pub outline_detached: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outline_width: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status_bar_visible: Option<bool>,
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
    #[serde(default)]
    pub closed_tabs: Vec<ClosedTab>,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct WindowManifest {
    pub schema_version: i32,
    #[serde(default)]
    pub windows: Vec<SessionWindow>,
}

/// 解析清单文本。两种格式都认:
/// • v2:`tabs` 是对象数组,每个对象是一个标签的完整记录;
/// • v1(旧版):`tabs` 是字符串数组,只有路径,几何只有宽高(且通常是 0)。
/// 文本不是 JSON、或版本比当前新:空清单。单个窗口或标签坏了不丢整份清单——
/// 那一项跳过,其余照常恢复。收拢:尺寸不小于下限,活动标签落在有效范围,
/// 没有标签的窗口丢掉,已关闭标签不超过上限。
pub fn parse_manifest(text: &str) -> WindowManifest {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return WindowManifest { schema_version: SCHEMA_VERSION, windows: Vec::new() };
    };
    let version = value.get("schemaVersion").and_then(|v| v.as_i64()).unwrap_or(1);
    if version > i64::from(SCHEMA_VERSION) {
        log::warn!("[session] manifest schemaVersion {version} is newer than {SCHEMA_VERSION}; ignoring it");
        return WindowManifest { schema_version: SCHEMA_VERSION, windows: Vec::new() };
    }
    let raw_windows = value.get("windows").and_then(|w| w.as_array()).cloned().unwrap_or_default();
    let windows = raw_windows.iter().filter_map(normalize_window).collect();
    WindowManifest { schema_version: SCHEMA_VERSION, windows }
}

fn normalize_window(raw: &serde_json::Value) -> Option<SessionWindow> {
    let as_i32 = |key: &str| raw.get(key).and_then(|v| v.as_i64()).map(|n| n.clamp(i32::MIN as i64, i32::MAX as i64) as i32);
    let width = as_i32("width").unwrap_or(0);
    let height = as_i32("height").unwrap_or(0);
    let mut tabs: Vec<SessionTab> = Vec::new();
    if let Some(items) = raw.get("tabs").and_then(|t| t.as_array()) {
        if items.iter().all(|item| item.is_string()) {
            // v1:只有路径。
            tabs.extend(items.iter().filter_map(|item| item.as_str()).filter(|path| !path.is_empty()).map(SessionTab::from_path));
        } else {
            // v2:逐个解析,坏掉的标签跳过(它后面的标签顺位补上)。老清单里的记录可能
            // 没有标题,按文件名补上。
            tabs.extend(items.iter().filter_map(|item| serde_json::from_value::<SessionTab>(item.clone()).ok()).map(|mut tab| {
                if tab.title.is_empty() {
                    tab.title = tab.path.as_deref().map(SessionTab::from_path).map(|named| named.title).unwrap_or_default();
                }
                tab
            }));
        }
    }
    // 没有标签的窗口不值得恢复:恢复出来是一个空窗口,与「新建窗口」无异,
    // 还会把它的几何强加给用户主动开的下一个窗口。
    if tabs.is_empty() {
        return None;
    }
    let closed_tabs: Vec<ClosedTab> = raw
        .get("closedTabs")
        .and_then(|v| v.as_array())
        .map(|items| items.iter().filter_map(|item| serde_json::from_value::<ClosedTab>(item.clone()).ok())
            .filter(|record| record.path.is_some()).collect())
        .unwrap_or_default();
    let mut window = SessionWindow {
        // 0 表示「没记」(v1 与更早的版本写的就是 0):保留 0,由恢复的一方按默认尺寸处理。
        width: width.max(0),
        height: height.max(0),
        monitor_connector: raw.get("monitorConnector").and_then(|v| v.as_str())
            .filter(|name| !name.is_empty()).map(str::to_owned),
        monitor_offset: raw.get("monitorOffset").and_then(|v| serde_json::from_value(v.clone()).ok()),
        maximized: raw.get("maximized").and_then(|v| v.as_bool()).unwrap_or(false),
        workspace_path: raw
            .get("workspacePath")
            .and_then(|v| v.as_str())
            .filter(|path| !path.is_empty())
            .map(str::to_string),
        sidebar_visible: raw.get("sidebarVisible").and_then(|v| v.as_bool()).unwrap_or(true),
        sidebar_width: raw.get("sidebarWidth").and_then(|v| v.as_i64())
            .and_then(|v| i32::try_from(v).ok()).filter(|&v| v > 0),
        outline_detached: raw.get("outlineDetached").and_then(|v| v.as_bool()).unwrap_or(false),
        outline_width: raw.get("outlineWidth").and_then(|v| v.as_i64())
            .and_then(|v| i32::try_from(v).ok()).filter(|&v| v > 0),
        sidebar_tab: raw.get("sidebarTab").and_then(|v| v.as_str())
            .filter(|v| matches!(*v, "workspace" | "outline")).map(str::to_owned),
        status_bar_visible: raw.get("statusBarVisible").and_then(|v| v.as_bool()),
        // v1 写的是 activeTab(与 v2 同名);再早的构建写过 active_tab,也认。
        active_tab: raw
            .get("activeTab")
            .or_else(|| raw.get("active_tab"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as usize,
        tabs,
        closed_tabs,
    };
    if window.active_tab >= window.tabs.len() {
        window.active_tab = 0;
    }
    // 已关闭标签的末尾是最新的一条:超长时丢最旧的,与 push_closed_tab 同一规则。
    if window.closed_tabs.len() > CLOSED_TAB_LIMIT {
        let excess = window.closed_tabs.len() - CLOSED_TAB_LIMIT;
        window.closed_tabs.drain(0..excess);
    }
    Some(window)
}

/// 读文件并解析;文件缺失或读不了返回空清单(照「没有清单」处理)。
pub fn read_manifest(path: &Path) -> WindowManifest {
    match fs::read_to_string(path) {
        Ok(text) => parse_manifest(&text),
        Err(err) => {
            log::debug!("[session] no manifest at {}: {err}", path.display());
            WindowManifest { schema_version: SCHEMA_VERSION, windows: Vec::new() }
        }
    }
}

/// 原子保存(temp + rename)。
pub fn write_manifest(path: &Path, manifest: &WindowManifest) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(manifest).expect("WindowManifest 序列化");
    let temp = path.with_extension("json.tmp");
    fs::write(&temp, json)?;
    fs::rename(&temp, path)
}

/// 把记下的窗口尺寸收拢到能用的大小:没记(0)或过小时用默认值,再不超过上限。
pub fn window_size(width: i32, height: i32, default: (i32, i32), max: (i32, i32)) -> (i32, i32) {
    let pick = |value: i32, default: i32, max: i32| {
        let requested = if value < MIN_WINDOW_SIZE { default } else { value };
        requested.min(max.max(MIN_WINDOW_SIZE))
    };
    (pick(width, default.0, max.0), pick(height, default.1, max.1))
}

/// 窗口尺寸变化时,要不要把它记下来当作「这个窗口的正常大小」。
///
/// 最大化、全屏期间的尺寸是整个屏幕,不是用户要的窗口大小——记下来、下次按它恢复的话,
/// 窗口会比屏幕还大。还没量出尺寸(0,刚构造还没显示)也不记。
pub fn size_to_remember(width: i32, height: i32, maximized: bool, fullscreen: bool) -> Option<(i32, i32)> {
    (!maximized && !fullscreen && width >= MIN_WINDOW_SIZE && height >= MIN_WINDOW_SIZE).then_some((width, height))
}

/// 本次运行的会话存档:退出时写进清单的那些窗口记录。
///
/// 记录在两个时机采集,合起来覆盖所有窗口、互不重复:
/// • 窗口收到关闭请求时——那时窗口和标签都还完好,采到的是最后一刻的状态;
///   采集后窗口从窗口表移除(对齐 macOS:关掉的窗口不再出现在清单里)。
/// • 退出时——仍在窗口表里的窗口(没收到关闭请求就被应用一并收掉的)现场采集。
///
/// 不在 shutdown 里读窗口:那时窗口是否已被库释放、标签是否已被拆掉,没有保证。
#[derive(Debug, Default)]
pub struct SessionArchive {
    records: std::cell::RefCell<Vec<SessionWindow>>,
}

impl SessionArchive {
    pub fn new() -> Self {
        Self::default()
    }

    /// 记下一个窗口最后的会话记录。
    pub fn record(&self, window: SessionWindow) {
        self.records.borrow_mut().push(window);
    }

    /// 存档里一个记录都没有(没有可恢复的会话)。
    pub fn is_empty(&self) -> bool {
        self.records.borrow().is_empty()
    }

    /// 写进清单的样子。
    pub fn manifest(&self) -> WindowManifest {
        WindowManifest { schema_version: SCHEMA_VERSION, windows: self.records.borrow().clone() }
    }
}

/// 清单里的脏文档引用了哪些恢复快照(按 documentId)。这些快照的内容随会话恢复
/// 回到标签里,不再出现在「恢复未保存的文件」里。
pub fn restored_snapshot_ids(manifest: &WindowManifest) -> std::collections::HashSet<String> {
    manifest
        .windows
        .iter()
        .flat_map(|window| &window.tabs)
        .filter(|tab| tab.dirty)
        .filter_map(|tab| tab.document_id.clone())
        .collect()
}

/// 待恢复的快照里,不属于本次要恢复的会话的那些:崩溃遗留的、上次会话没带上的。
/// 会话要恢复的脏文档有自己的快照,随标签回来;再放进对话框就是同一份未保存内容
/// 出现两次,用户会恢复出两个标签。
pub fn unrestored_recoveries(
    entries: Vec<crate::data::recovery::RecoveryEntry>,
    manifest: &WindowManifest,
) -> Vec<crate::data::recovery::RecoveryEntry> {
    let restored = restored_snapshot_ids(manifest);
    entries.into_iter().filter(|entry| !restored.contains(&entry.document_id)).collect()
}

/// 一个会话标签拿什么内容建出来(见 restore_plan)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreContent {
    /// 从磁盘读文件。
    FromDisk,
    /// 用恢复快照里的内容(未保存的修改)。
    FromSnapshot,
    /// 空白文档。
    Blank,
    /// 不建这个标签:它的内容已经没有了,建出来是一个空壳。
    Skip,
}

/// 会话标签恢复成什么样:拿什么内容、脏不脏。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RestorePlan {
    pub content: RestoreContent,
    pub dirty: bool,
}

/// 决定一个会话标签怎么恢复。`snapshot` 是它的恢复快照还在不在,`file` 是它的文件
/// 现在读不读得到(磁盘上还在、且是支持的文本)。
///
/// • 干净的文档:读盘;读不到就不建(对齐 macOS:打开失败的标签不出现在窗口里)。
/// • 脏的文档:有快照就用快照,照旧是脏的,保存时写回原路径。
///   快照没了、文件还在:退回磁盘上的内容,当作干净的——未保存的修改已经丢了,
///   但文件本身还能打开。
/// • 未命名文档:有快照就用快照;没有的话,干净的建一个空白的(用户开着的草稿纸),
///   脏的不建(一个空的「未命名 3」没有意义)。
pub fn restore_plan(tab: &SessionTab, snapshot: bool, file: bool) -> RestorePlan {
    let named = tab.path.is_some();
    match (tab.dirty, snapshot, file) {
        (false, _, true) if named => RestorePlan { content: RestoreContent::FromDisk, dirty: false },
        (false, _, _) if named => RestorePlan { content: RestoreContent::Skip, dirty: false },
        (true, true, _) => RestorePlan { content: RestoreContent::FromSnapshot, dirty: true },
        (true, false, true) if named => RestorePlan { content: RestoreContent::FromDisk, dirty: false },
        (true, false, _) => RestorePlan { content: RestoreContent::Skip, dirty: false },
        (false, _, _) => RestorePlan { content: RestoreContent::Blank, dirty: false },
    }
}

/// 已关闭标签历史的推进(对齐 macOS ClosedTabHistoryPolicy.push):
/// 仅在工作区操作成功后调用。临时读不到文件时仍保留原记录供重试。
pub fn sync_closed_paths(history: &mut Vec<ClosedTab>, old: &Path, new: Option<&Path>) {
    history.retain_mut(|entry| {
        let Some(path) = entry.path.as_deref() else { return true };
        let Ok(suffix) = Path::new(path).strip_prefix(old) else { return true };
        let Some(base) = new else { return false };
        let target = if suffix.as_os_str().is_empty() { base.to_owned() } else { base.join(suffix) };
        entry.path = Some(target.to_string_lossy().into_owned());
        true
    });
    // 目标路径可能还有旧记录，按原来的关闭顺序保留最新一条。
    let mut seen = std::collections::HashSet::new();
    history.reverse();
    history.retain(|entry| entry.path.as_ref().is_none_or(|path| seen.insert(path.clone())));
    history.reverse();
}

/// 同一路径只留最新的一次,新的放在末尾,超过上限丢最旧的。
/// 未命名文档以窗口内单调递增的序号区分。
pub fn push_closed_tab(history: Vec<ClosedTab>, record: &ClosedTab) -> Vec<ClosedTab> {
    let mut next: Vec<ClosedTab> = history.into_iter().filter(|existing| {
        existing.path != record.path || (record.path.is_none() && existing.untitled_sequence != record.untitled_sequence)
    }).collect();
    next.push(record.clone());
    if next.len() > CLOSED_TAB_LIMIT {
        let excess = next.len() - CLOSED_TAB_LIMIT;
        next.drain(0..excess);
    }
    next
}

/// 启动选项(对齐 macOS AppSettings.StartupAction;键名与取值同两端)。
/// 旧值 `openLastWorkspaceAndFiles` 与未知值都按「恢复完整会话」处理(macOS 同样迁移)。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum StartupAction {
    NewDocument,
    OpenLastWorkspace,
    #[default]
    RestoreSession,
}

impl StartupAction {
    /// 未知值与 macOS 的旧值 `openLastWorkspaceAndFiles` 都按「恢复完整会话」处理
    /// (macOS 的 StartupActionMigration 同样迁移)。
    pub fn parse(raw: &str) -> Self {
        match raw {
            "newDocument" => Self::NewDocument,
            "openLastWorkspace" => Self::OpenLastWorkspace,
            _ => Self::RestoreSession,
        }
    }
}

/// 设置文件里的值走 serde,所以迁移也要走 serde:直接派生 Deserialize 的话,
/// 旧值 openLastWorkspaceAndFiles 会让整份设置解析失败、退回默认。
impl<'de> Deserialize<'de> for StartupAction {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Ok(Self::parse(&String::deserialize(deserializer)?))
    }
}

/// 上次打开过什么(对齐 macOS 设置里的 lastFolder / lastFile)。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LastOpened {
    pub folder: Option<String>,
    pub file: Option<String>,
}

/// 启动时在一个新窗口里打开什么(对齐 macOS StartupActionResolver 的 Operation)。
#[derive(Debug, Clone, PartialEq)]
pub enum StartupOperation {
    NewDocument,
    /// 打开工作区,并新建一个文档。
    OpenWorkspace(PathBuf),
    /// 只开上次的工作区里的那个文件。
    OpenFile(PathBuf),
    /// 打开工作区与上次的文件。
    OpenWorkspaceAndFile { workspace: PathBuf, file: PathBuf },
}

/// 启动时要提示的缺口:上次的东西已经不在了(对齐 macOS StartupActionResolver 的 Notice)。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupNotice {
    MissingWorkspace,
    MissingFile,
    MissingWorkspaceAndFile,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartupPlan {
    pub operation: StartupOperation,
    pub notice: Option<StartupNotice>,
}

/// 按启动选项、上次的文件夹与文件,决定在一个新窗口里打开什么。`is_directory` /
/// `is_file` 由调用方查文件系统(这里不碰磁盘,便于测试)。
///
/// 这一步只在「要开一个新窗口」时用:启动选项是恢复完整会话、而清单里有窗口的话,
/// 窗口直接从清单恢复,不经过这里(见 app 层)。
pub fn resolve_startup(
    action: StartupAction,
    last: &LastOpened,
    is_directory: impl Fn(&str) -> bool,
    is_file: impl Fn(&str) -> bool,
) -> StartupPlan {
    // 记过、但现在不在了:才是缺口。从没记过的不提示。
    let had_folder = last.folder.as_deref().is_some_and(|path| !path.is_empty());
    let had_file = last.file.as_deref().is_some_and(|path| !path.is_empty());
    let folder = last.folder.as_deref().filter(|path| !path.is_empty() && is_directory(path)).map(PathBuf::from);
    let file = last.file.as_deref().filter(|path| !path.is_empty() && is_file(path)).map(PathBuf::from);
    let missing_folder = had_folder && folder.is_none();
    let missing_file = had_file && file.is_none();

    let (operation, notice) = match action {
        StartupAction::NewDocument => (StartupOperation::NewDocument, None),
        StartupAction::OpenLastWorkspace => match folder {
            Some(workspace) => (StartupOperation::OpenWorkspace(workspace), None),
            // 工作区没了:新建文档,并提示。
            None => (StartupOperation::NewDocument, missing_folder.then_some(StartupNotice::MissingWorkspace)),
        },
        // 恢复完整会话(清单里没有窗口时):工作区与上次的文件,哪个还在开哪个。
        StartupAction::RestoreSession => match (folder, file) {
            (Some(workspace), Some(file)) => (StartupOperation::OpenWorkspaceAndFile { workspace, file }, None),
            (Some(workspace), None) => (StartupOperation::OpenWorkspace(workspace), missing_file.then_some(StartupNotice::MissingFile)),
            (None, Some(file)) => (StartupOperation::OpenFile(file), missing_folder.then_some(StartupNotice::MissingWorkspace)),
            (None, None) => (
                StartupOperation::NewDocument,
                Some(match (missing_folder, missing_file) {
                    (true, true) => StartupNotice::MissingWorkspaceAndFile,
                    (true, false) => StartupNotice::MissingWorkspace,
                    (false, true) => StartupNotice::MissingFile,
                    (false, false) => return StartupPlan { operation: StartupOperation::NewDocument, notice: None },
                }),
            ),
        },
    };
    StartupPlan { operation, notice }
}

/// 退出时推出「上次打开的是什么」。`windows` 是每个窗口的 (工作区根, 活动标签的路径),
/// 按清单里的顺序(见 windows_of)。
///
/// 工作区与文件是一对:取最后一个开着工作区的窗口,工作区和它的活动标签都来自它
/// (启动时「打开工作区与上次的文件」要的是同一个窗口里的两样东西)。没有窗口开着
/// 工作区,就只记最后一个窗口的活动标签。
///
/// macOS 是在每次打开工作区/文件时随手记下「最后打开的那个」;这里在退出时从这次的
/// 清单里推。单窗口下两者相同;多窗口下 macOS 记的是最后操作的那一个,这里记的是清单
/// 里最后的那一个——对「下次启动回到上次工作的地方」用途一致。
pub fn last_opened(windows: &[(Option<String>, Option<String>)]) -> LastOpened {
    if let Some((workspace, active_file)) = windows.iter().rev().find(|(workspace, _)| workspace.is_some()) {
        return LastOpened { folder: workspace.clone(), file: active_file.clone() };
    }
    LastOpened { folder: None, file: windows.last().and_then(|(_, active_file)| active_file.clone()) }
}

/// 清单里每个窗口的 (工作区根, 活动标签的路径)。活动标签指不到(越界)就当没有活动标签。
pub fn windows_of(manifest: &WindowManifest) -> Vec<(Option<String>, Option<String>)> {
    manifest
        .windows
        .iter()
        .map(|window| {
            let active_file = window.tabs.get(window.active_tab).and_then(|tab| tab.path.clone());
            (window.workspace_path.clone(), active_file)
        })
        .collect()
}

/// 启动时开什么(对齐 macOS:先试恢复完整会话,不成再按启动选项开一个新窗口)。
#[derive(Debug, Clone, PartialEq)]
pub enum InitialWindows {
    /// 启动选项是恢复完整会话,清单里有窗口:照清单恢复。
    Restore(WindowManifest),
    /// 开一个新窗口,按启动选项决定里面放什么。
    Fresh(StartupPlan),
}

impl InitialWindows {
    /// 新窗口里要开什么;恢复清单时是 None。
    pub fn operation(&self) -> Option<&StartupOperation> {
        match self {
            InitialWindows::Restore(_) => None,
            InitialWindows::Fresh(plan) => Some(&plan.operation),
        }
    }
}

/// 启动时的第一个决定。清单在、启动选项也是恢复完整会话:恢复清单——不再看
/// lastFolder / lastFile(上次工作的地方就在清单里)。其余情况:开一个新窗口,
/// 内容由 resolve_startup 决定。清单里一个窗口都没有(或版本太新读不了)等同于没有清单。
pub fn initial_windows(
    manifest: &WindowManifest,
    action: StartupAction,
    last: &LastOpened,
    is_directory: impl Fn(&str) -> bool,
    is_file: impl Fn(&str) -> bool,
) -> InitialWindows {
    if action == StartupAction::RestoreSession && !manifest.windows.is_empty() {
        return InitialWindows::Restore(manifest.clone());
    }
    InitialWindows::Fresh(resolve_startup(action, last, is_directory, is_file))
}

/// 应用被激活时要开什么。
///
/// 激活信号不止启动时来一次:应用在运行中再次被启动(或点 dock 上的图标)时,单例的
/// 应用还会收到它。那时窗口已经开着,再恢复一遍会话就等于把上次的窗口整套再开一份
/// ——点一次图标多一套窗口。所以只有「此刻一个窗口都没有」才按启动时的规矩开窗口;
/// 已有窗口就什么都不开(调用方把最后那个窗口提到前面)。
///
/// `open_window_count` 是窗口表里此刻的窗口数(关掉的窗口已经从表里移除:全都关掉之后
/// 再激活,照样开新窗口)。
pub fn on_activate(
    open_window_count: usize,
    manifest: &WindowManifest,
    action: StartupAction,
    last: &LastOpened,
    is_directory: impl Fn(&str) -> bool,
    is_file: impl Fn(&str) -> bool,
) -> Option<InitialWindows> {
    (open_window_count == 0).then(|| initial_windows(manifest, action, last, is_directory, is_file))
}

/// 启动提示的文案键(对齐 macOS 的三句)。
pub fn notice_text_key(notice: StartupNotice) -> &'static str {
    match notice {
        StartupNotice::MissingWorkspace => "上次工作区不可用，已打开可用内容",
        StartupNotice::MissingFile => "上次文件不可用，已打开可用内容",
        StartupNotice::MissingWorkspaceAndFile => "上次工作区和文件均不可用，已新建文档",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tab(path: &str) -> SessionTab {
        SessionTab::from_path(path)
    }

    #[test]
    fn v1_manifest_with_path_arrays_still_loads() {
        let text = r#"{"windows":[{"tabs":["/tmp/a.md","/tmp/b.md"],"active_tab":1,"width":0,"height":0}]}"#;
        let manifest = parse_manifest(text);
        assert_eq!(manifest.schema_version, SCHEMA_VERSION);
        assert_eq!(manifest.windows.len(), 1);
        let window = &manifest.windows[0];
        assert_eq!(window.tabs, vec![tab("/tmp/a.md"), tab("/tmp/b.md")]);
        assert_eq!(window.active_tab, 1);
        assert_eq!((window.width, window.height), (0, 0));
        assert!(!window.maximized);
        assert!(window.sidebar_visible);
        assert_eq!(window.sidebar_width, None);
        assert_eq!(window.sidebar_tab, None);
        assert_eq!(window.status_bar_visible, None);
        assert!(window.workspace_path.is_none());
    }

    #[test]
    fn v2_manifest_round_trips() {
        let manifest = WindowManifest {
            schema_version: SCHEMA_VERSION,
            windows: vec![SessionWindow {
                width: 1280,
                height: 800,
                maximized: true,
                monitor_connector: Some("DP-1".into()),
                monitor_offset: Some((120, 80)),
                workspace_path: Some("/tmp/ws".into()),
                sidebar_visible: false,
                sidebar_width: Some(325),
                outline_detached: true,
                outline_width: Some(280),
                sidebar_tab: Some("outline".into()),
                status_bar_visible: Some(false),
                tabs: vec![SessionTab {
                    path: Some("/tmp/ws/a.md".into()),
                    title: "a.md".into(),
                    untitled_sequence: None,
                    save_format: None,
                    detached_file_extension: None,
                    dirty: true,
                    document_id: Some("doc-1".into()),
                    source_mode: true,
                    read_only: true,
                    read_only_locked: false,
                    scroll_top: 420.5,
                    reading_anchor: Some(ReadingAnchor {
                        kind: "visual".into(),
                        ordinal: 7,
                        total: 40,
                        token: "标题".into(),
                        fraction: 0.25,
                    }),
                    visual_selection: Some(SelectionRange { from: 3, to: 9 }),
                    source_selection: None,
                }],
                active_tab: 0,
                closed_tabs: vec![ClosedTab { path: Some("/tmp/old.md".into()), scroll_top: 12.0, ..Default::default() }],
            }],
        };
        let text = serde_json::to_string_pretty(&manifest).expect("serialize");
        assert_eq!(parse_manifest(&text), manifest);
        // 键名对齐 macOS。
        for key in ["schemaVersion", "maximized", "workspacePath", "sidebarVisible", "activeTab", "closedTabs", "scrollTop", "readingAnchor", "visualSelection", "readOnlyLocked", "documentId"] {
            assert!(text.contains(&format!("\"{key}\"")), "manifest should use the desktop key {key}: {text}");
        }
    }

    #[test]
    fn newer_schema_is_ignored() {
        let text = r#"{"schemaVersion":99,"windows":[{"tabs":["/tmp/a.md"]}]}"#;
        assert!(parse_manifest(text).windows.is_empty());
    }

    #[test]
    fn broken_text_and_broken_items_do_not_lose_the_rest() {
        assert!(parse_manifest("not json").windows.is_empty());
        let text = r#"{"windows":[
            {"tabs":["/tmp/a.md"]},
            {"tabs":"nope"},
            {"tabs":[{"path":"/tmp/b.md"},{"path":42},42,{"path":"/tmp/c.md"}]},
            {"tabs":[]}
        ]}"#;
        let manifest = parse_manifest(text);
        assert_eq!(manifest.windows.len(), 2);
        assert_eq!(manifest.windows[1].tabs, vec![tab("/tmp/b.md"), tab("/tmp/c.md")]);
    }

    #[test]
    fn out_of_range_values_are_pulled_back() {
        let text = r#"{"windows":[{"tabs":[{"path":"/tmp/a.md"}],"activeTab":9,"closedTabs":[
            {"path":"/tmp/0"},{"path":"/tmp/1"},{"path":"/tmp/2"},{"path":"/tmp/3"},{"path":"/tmp/4"},
            {"path":"/tmp/5"},{"path":"/tmp/6"},{"path":"/tmp/7"},{"path":"/tmp/8"},{"path":"/tmp/9"},
            {"path":"/tmp/10"},{"path":"/tmp/11"},{"path":"/tmp/12"},{"path":"/tmp/13"},{"path":"/tmp/14"},
            {"path":"/tmp/15"},{"path":"/tmp/16"},{"path":"/tmp/17"},{"path":"/tmp/18"},{"path":"/tmp/19"},
            {"path":"/tmp/20"},{"path":"/tmp/21"}]}]}"#;
        let manifest = parse_manifest(text);
        let window = &manifest.windows[0];
        assert_eq!(window.active_tab, 0);
        assert_eq!(window.closed_tabs.len(), CLOSED_TAB_LIMIT);
        assert_eq!(window.closed_tabs.first().and_then(|closed| closed.path.clone()), Some("/tmp/2".to_string()));
        assert_eq!(window.closed_tabs.last().and_then(|closed| closed.path.clone()), Some("/tmp/21".to_string()));
        // 空路径的工作区当作没有。
        let text = r#"{"windows":[{"tabs":["/tmp/a.md"],"workspacePath":""}]}"#;
        assert!(parse_manifest(text).windows[0].workspace_path.is_none());
    }

    #[test]
    fn window_size_falls_back_when_unrecorded_or_too_small() {
        assert_eq!(window_size(0, 0, (1100, 760), (800, 600)), (800, 600));
        assert_eq!(window_size(0, 0, (1100, 760), (1920, 1080)), (1100, 760));
        assert_eq!(window_size(120, -5, (1100, 760), (1920, 1080)), (1100, 760));
        assert_eq!(window_size(1280, 800, (1100, 760), (1920, 1080)), (1280, 800));
        assert_eq!(window_size(4000, 3000, (1100, 760), (1920, 1080)), (1920, 1080));
    }

    #[test]
    fn closed_drafts_are_distinct_and_their_contents_are_memory_only() {
        let draft = |number, text: &str| ClosedTab {
            untitled_sequence: Some(number),
            draft: Some(text.into()),
            ..Default::default()
        };
        let history = push_closed_tab(vec![draft(1, "original"), draft(2, "second")], &draft(1, "revision"));
        assert_eq!(history, vec![draft(2, "second"), draft(1, "revision")]);
        let encoded = serde_json::to_string(&history).unwrap();
        assert!(!encoded.contains("second") && !encoded.contains("revision"));
    }

    #[test]
    fn closed_paths_follow_workspace_changes_and_preserve_the_latest_state() {
        let record = |path: &str| ClosedTab { path: Some(path.into()), ..Default::default() };
        let mut history = vec![record("/new/a.md"), record("/older/a.md"), record("/old/a.md")];
        history[2].read_only = true;
        sync_closed_paths(&mut history, Path::new("/old"), Some(Path::new("/new")));
        assert_eq!(history.len(), 2);
        assert_eq!(history[0], record("/older/a.md"));
        assert_eq!(history[1].path.as_deref(), Some("/new/a.md"));
        assert!(history[1].read_only);
        sync_closed_paths(&mut history, Path::new("/new/a.md"), Some(Path::new("/new/b.md")));
        assert_eq!(history[1].path.as_deref(), Some("/new/b.md"));
        sync_closed_paths(&mut history, Path::new("/new"), None);
        assert_eq!(history, vec![record("/older/a.md")]);
    }

    #[test]
    fn closed_tab_history_keeps_the_latest_per_path_and_caps_at_twenty() {
        let record = |path: &str, scroll_top: f64| ClosedTab { path: Some(path.into()), scroll_top, ..Default::default() };
        let mut history = Vec::new();
        for index in 0..CLOSED_TAB_LIMIT {
            history = push_closed_tab(history, &record(&format!("/tmp/{index}"), index as f64));
        }
        assert_eq!(history.len(), CLOSED_TAB_LIMIT);
        // 再关一个:最旧的被挤掉。
        history = push_closed_tab(history, &record("/tmp/new", 1.0));
        assert_eq!(history.len(), CLOSED_TAB_LIMIT);
        assert_eq!(history.first().and_then(|closed| closed.path.clone()), Some("/tmp/1".to_string()));
        assert_eq!(history.last().and_then(|closed| closed.path.clone()), Some("/tmp/new".to_string()));
        // 同一个文件再关一次:只留最新的一条,放在末尾。
        history = push_closed_tab(history, &record("/tmp/5", 99.0));
        assert_eq!(history.len(), CLOSED_TAB_LIMIT);
        assert_eq!(history.iter().filter(|closed| closed.path.as_deref() == Some("/tmp/5")).count(), 1);
        assert_eq!(history.last().map(|closed| closed.scroll_top), Some(99.0));
    }

    #[test]
    fn only_the_normal_window_size_is_remembered() {
        // 正常状态下的尺寸:记。
        assert_eq!(size_to_remember(1280, 800, false, false), Some((1280, 800)));
        // 最大化、全屏时量到的是整个屏幕:不记,上一次记下的正常大小保持不变。
        assert_eq!(size_to_remember(1920, 1080, true, false), None);
        assert_eq!(size_to_remember(1920, 1080, false, true), None);
        // 还没量出尺寸、或小得不像一个窗口:不记。
        assert_eq!(size_to_remember(0, 0, false, false), None);
        assert_eq!(size_to_remember(1200, 40, false, false), None);
    }

    #[test]
    fn the_archive_collects_window_records_in_order() {
        let archive = SessionArchive::new();
        assert!(archive.is_empty());
        assert_eq!(archive.manifest().windows, Vec::new());
        let first = SessionWindow { tabs: vec![tab("/tmp/a.md")], ..SessionWindow::default() };
        let second = SessionWindow { tabs: vec![tab("/tmp/b.md")], maximized: true, ..SessionWindow::default() };
        archive.record(first.clone());
        archive.record(second.clone());
        assert!(!archive.is_empty());
        let manifest = archive.manifest();
        assert_eq!(manifest.schema_version, SCHEMA_VERSION);
        assert_eq!(manifest.windows, vec![first, second]);
        // 再取一次还是同样的内容:清单每次都从存档里重读。
        assert_eq!(archive.manifest().windows.len(), 2);
    }

    #[test]
    fn snapshots_of_restored_dirty_tabs_are_not_offered_twice() {
        let manifest = parse_manifest(
            r#"{"windows":[{"tabs":[
                {"path":"/tmp/a.md","dirty":true,"documentId":"doc-a"},
                {"path":"/tmp/b.md","dirty":false,"documentId":"doc-b-not-dirty"},
                {"dirty":true,"documentId":"doc-untitled"}
            ]}]}"#,
        );
        // 集合不分先后:按内容比。
        let ids: std::collections::HashSet<String> = restored_snapshot_ids(&manifest).into_iter().collect();
        let expected: std::collections::HashSet<String> = ["doc-a", "doc-untitled"].into_iter().map(str::to_string).collect();
        assert_eq!(ids, expected);
        let entry = |id: &str| crate::data::recovery::RecoveryEntry {
            document_id: id.to_string(),
            path: None,
            markdown: String::new(),
            revision: "0".into(),
            saved_at: 0,
            save_format: None,
            display_name: None,
        };
        let offered = unrestored_recoveries(vec![entry("doc-a"), entry("doc-crash"), entry("doc-untitled"), entry("doc-b-not-dirty")], &manifest);
        // 会话里的脏文档(doc-a、doc-untitled)随标签回来;崩溃遗留的(doc-crash)照常提示。
        // 干净文档不会引用快照,但真引用了也不拦——它不会随会话恢复。
        assert_eq!(offered.iter().map(|e| e.document_id.as_str()).collect::<Vec<_>>(), vec!["doc-crash", "doc-b-not-dirty"]);
        // 没有清单:全部照常提示。
        assert_eq!(unrestored_recoveries(vec![entry("doc-a")], &WindowManifest::default()).len(), 1);
    }

    #[test]
    fn a_clean_named_tab_comes_back_from_disk_or_not_at_all() {
        let named = tab("/tmp/a.md");
        assert_eq!(restore_plan(&named, false, true), RestorePlan { content: RestoreContent::FromDisk, dirty: false });
        // 文件没了(被删、被移走、U 盘拔了):不建。
        assert_eq!(restore_plan(&named, false, false).content, RestoreContent::Skip);
        // 干净的文档不该有快照;真有也不用。
        assert_eq!(restore_plan(&named, true, true), RestorePlan { content: RestoreContent::FromDisk, dirty: false });
    }

    #[test]
    fn a_dirty_named_tab_comes_back_from_its_snapshot_and_stays_dirty() {
        let mut dirty = tab("/tmp/a.md");
        dirty.dirty = true;
        // 快照在:未保存的修改回来,照旧是脏的。
        assert_eq!(restore_plan(&dirty, true, true), RestorePlan { content: RestoreContent::FromSnapshot, dirty: true });
        // 文件没了但快照在:修改还在,照样恢复(保存时会提示另存为)。
        assert_eq!(restore_plan(&dirty, true, false), RestorePlan { content: RestoreContent::FromSnapshot, dirty: true });
        // 快照没了、文件还在:退回磁盘上的内容,当作干净的。
        assert_eq!(restore_plan(&dirty, false, true), RestorePlan { content: RestoreContent::FromDisk, dirty: false });
        // 都没了:不建。
        assert_eq!(restore_plan(&dirty, false, false).content, RestoreContent::Skip);
    }

    #[test]
    fn an_untitled_tab_needs_its_snapshot_unless_it_is_empty() {
        let mut untitled = SessionTab::from_path("");
        untitled.path = None;
        untitled.untitled_sequence = Some(3);
        // 干净的未命名文档:一张空白草稿纸,照常建出来。
        assert_eq!(restore_plan(&untitled, false, false), RestorePlan { content: RestoreContent::Blank, dirty: false });
        untitled.dirty = true;
        // 脏的:有快照才有内容。
        assert_eq!(restore_plan(&untitled, true, false), RestorePlan { content: RestoreContent::FromSnapshot, dirty: true });
        // 快照没了:内容已经不在了,不建一个空的。
        assert_eq!(restore_plan(&untitled, false, false).content, RestoreContent::Skip);
    }

    #[test]
    fn startup_action_migrates_like_the_desktop() {
        assert_eq!(StartupAction::parse("newDocument"), StartupAction::NewDocument);
        assert_eq!(StartupAction::parse("openLastWorkspace"), StartupAction::OpenLastWorkspace);
        assert_eq!(StartupAction::parse("restoreSession"), StartupAction::RestoreSession);
        assert_eq!(StartupAction::parse("openLastWorkspaceAndFiles"), StartupAction::RestoreSession);
        assert_eq!(StartupAction::parse("nonsense"), StartupAction::RestoreSession);
        assert_eq!(StartupAction::default(), StartupAction::RestoreSession);
        // 设置文件里的样子(AppSettings 用 camelCase):缺键取默认值。
        let settings_text = r#"{"startupAction":"openLastWorkspace"}"#;
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Only {
            #[serde(default)]
            startup_action: StartupAction,
        }
        assert_eq!(serde_json::from_str::<Only>(settings_text).expect("parse").startup_action, StartupAction::OpenLastWorkspace);
        assert_eq!(serde_json::from_str::<Only>("{}").expect("parse").startup_action, StartupAction::RestoreSession);
    }

    #[test]
    fn startup_is_resolved_like_the_desktop() {
        // 只有 /ws 是目录,只有 /ws/a.md 是文件;别的不在。
        let is_directory = |path: &str| path == "/ws";
        let is_file = |path: &str| path == "/ws/a.md";
        let both = LastOpened { folder: Some("/ws".into()), file: Some("/ws/a.md".into()) };

        // 新建文档:不看历史,不提示。
        assert_eq!(resolve_startup(StartupAction::NewDocument, &both, is_directory, is_file), StartupPlan { operation: StartupOperation::NewDocument, notice: None });

        // 恢复最后工作区:开工作区;工作区没了 → 新建文档并提示;从没记过 → 新建文档,不提示。
        let no_file = LastOpened { folder: Some("/ws".into()), file: None };
        assert_eq!(resolve_startup(StartupAction::OpenLastWorkspace, &no_file, is_directory, is_file), StartupPlan { operation: StartupOperation::OpenWorkspace(PathBuf::from("/ws")), notice: None });
        let gone = LastOpened { folder: Some("/deleted".into()), file: None };
        assert_eq!(resolve_startup(StartupAction::OpenLastWorkspace, &gone, is_directory, is_file), StartupPlan { operation: StartupOperation::NewDocument, notice: Some(StartupNotice::MissingWorkspace) });
        assert_eq!(resolve_startup(StartupAction::OpenLastWorkspace, &LastOpened::default(), is_directory, is_file), StartupPlan { operation: StartupOperation::NewDocument, notice: None });

        // 恢复完整会话(清单里没有窗口时的兜底):工作区与文件都在 → 都开。
        assert_eq!(
            resolve_startup(StartupAction::RestoreSession, &both, is_directory, is_file),
            StartupPlan { operation: StartupOperation::OpenWorkspaceAndFile { workspace: PathBuf::from("/ws"), file: PathBuf::from("/ws/a.md") }, notice: None }
        );
        // 文件没了 → 只开工作区,提示文件不可用。
        let file_gone = LastOpened { folder: Some("/ws".into()), file: Some("/deleted.md".into()) };
        assert_eq!(
            resolve_startup(StartupAction::RestoreSession, &file_gone, is_directory, is_file),
            StartupPlan { operation: StartupOperation::OpenWorkspace(PathBuf::from("/ws")), notice: Some(StartupNotice::MissingFile) }
        );
        // 工作区没了 → 只开文件,提示工作区不可用。
        let folder_gone = LastOpened { folder: Some("/deleted".into()), file: Some("/ws/a.md".into()) };
        assert_eq!(
            resolve_startup(StartupAction::RestoreSession, &folder_gone, is_directory, is_file),
            StartupPlan { operation: StartupOperation::OpenFile(PathBuf::from("/ws/a.md")), notice: Some(StartupNotice::MissingWorkspace) }
        );
        // 都没了 → 新建文档,提示。
        let both_gone = LastOpened { folder: Some("/deleted".into()), file: Some("/deleted.md".into()) };
        assert_eq!(
            resolve_startup(StartupAction::RestoreSession, &both_gone, is_directory, is_file),
            StartupPlan { operation: StartupOperation::NewDocument, notice: Some(StartupNotice::MissingWorkspaceAndFile) }
        );
        // 从没记过:新建文档,不提示。
        assert_eq!(resolve_startup(StartupAction::RestoreSession, &LastOpened::default(), is_directory, is_file), StartupPlan { operation: StartupOperation::NewDocument, notice: None });
    }

    #[test]
    fn the_last_opened_pair_is_read_from_the_written_manifest() {
        // 关掉的窗口已经不在窗口表里了:只能从写下来的清单里推。
        let manifest = parse_manifest(&serde_json::to_string(&WindowManifest {
            schema_version: SCHEMA_VERSION,
            windows: vec![SessionWindow {
                workspace_path: Some("/ws".into()),
                tabs: vec![tab("/ws/a.md"), tab("/ws/b.md")],
                active_tab: 1,
                ..SessionWindow::default()
            }],
        }).expect("serialize"));
        let windows = windows_of(&manifest);
        assert_eq!(windows, vec![(Some("/ws".into()), Some("/ws/b.md".into()))]);
        assert_eq!(last_opened(&windows), LastOpened { folder: Some("/ws".into()), file: Some("/ws/b.md".into()) });
        // 活动标签指不到(清单被改坏了):当作没有活动标签,工作区照记。
        let mut broken = manifest.clone();
        broken.windows[0].active_tab = 9;
        assert_eq!(windows_of(&broken), vec![(Some("/ws".into()), None)]);
        // 未命名的活动标签没有路径:只记工作区。
        let untitled = parse_manifest(r#"{"windows":[{"workspacePath":"/ws","activeTab":0,"tabs":[{"title":"未命名 1"}]}]}"#);
        assert_eq!(windows_of(&untitled), vec![(Some("/ws".into()), None)]);
        assert_eq!(windows_of(&WindowManifest::default()), Vec::<(Option<String>, Option<String>)>::new());
    }

    #[test]
    fn the_workspace_and_the_file_come_from_the_same_window() {
        let s = |value: &str| Some(value.to_string());
        // 最后一个开着工作区的窗口:工作区与它的活动标签成对,哪怕它后面还有别的窗口。
        assert_eq!(
            last_opened(&[(None, s("/tmp/a.md")), (s("/ws"), s("/ws/b.md")), (None, s("/tmp/c.md"))]),
            LastOpened { folder: Some("/ws".into()), file: Some("/ws/b.md".into()) }
        );
        // 开着工作区的窗口没有活动标签(只有工作区、没开文件):只记工作区。
        assert_eq!(
            last_opened(&[(s("/ws"), None), (None, s("/tmp/c.md"))]),
            LastOpened { folder: Some("/ws".into()), file: None }
        );
        // 没有工作区:只记最后一个窗口的活动标签。
        assert_eq!(last_opened(&[(None, s("/tmp/a.md")), (None, s("/tmp/b.md"))]), LastOpened { folder: None, file: Some("/tmp/b.md".into()) });
        // 最后一个窗口是空的:没有可记的活动标签。
        assert_eq!(last_opened(&[(None, s("/tmp/a.md")), (None, None)]), LastOpened { folder: None, file: None });
        assert_eq!(last_opened(&[]), LastOpened::default());
    }

    #[test]
    fn the_session_is_restored_only_when_asked_for_and_only_if_there_is_one() {
        let is_directory = |path: &str| path == "/ws";
        let is_file = |path: &str| path == "/ws/a.md";
        let last = LastOpened { folder: Some("/ws".into()), file: Some("/ws/a.md".into()) };
        let with_windows = parse_manifest(r#"{"windows":[{"tabs":["/tmp/a.md"]}]}"#);
        let empty = parse_manifest(r#"{"windows":[]}"#);

        // 恢复完整会话 + 清单里有窗口:恢复清单。
        assert_eq!(
            initial_windows(&with_windows, StartupAction::RestoreSession, &last, is_directory, is_file),
            InitialWindows::Restore(with_windows.clone())
        );
        // 启动选项不是恢复会话:清单再满也不看,按选项开新窗口。
        assert_eq!(
            initial_windows(&with_windows, StartupAction::NewDocument, &last, is_directory, is_file),
            InitialWindows::Fresh(StartupPlan { operation: StartupOperation::NewDocument, notice: None })
        );
        let fresh = initial_windows(&with_windows, StartupAction::OpenLastWorkspace, &last, is_directory, is_file);
        assert_eq!(fresh.operation(), Some(&StartupOperation::OpenWorkspace(PathBuf::from("/ws"))));
        // 要恢复会话但没有清单(第一次运行、上次没开窗口、版本太新读不了):落到启动选项的兜底。
        assert_eq!(
            initial_windows(&empty, StartupAction::RestoreSession, &last, is_directory, is_file),
            InitialWindows::Fresh(StartupPlan {
                operation: StartupOperation::OpenWorkspaceAndFile { workspace: PathBuf::from("/ws"), file: PathBuf::from("/ws/a.md") },
                notice: None,
            })
        );
        assert_eq!(
            initial_windows(&WindowManifest::default(), StartupAction::RestoreSession, &LastOpened::default(), is_directory, is_file),
            InitialWindows::Fresh(StartupPlan { operation: StartupOperation::NewDocument, notice: None })
        );
    }

    #[test]
    fn activating_an_app_that_already_has_windows_opens_nothing() {
        let is_directory = |path: &str| path == "/ws";
        let is_file = |path: &str| path == "/ws/a.md";
        let last = LastOpened { folder: Some("/ws".into()), file: Some("/ws/a.md".into()) };
        let with_windows = parse_manifest(r#"{"windows":[{"tabs":["/tmp/a.md"]}]}"#);

        // 一个窗口都没有(刚启动,或上次的窗口全都关掉了):按启动时的规矩开窗口。
        assert_eq!(
            on_activate(0, &with_windows, StartupAction::RestoreSession, &last, is_directory, is_file),
            Some(InitialWindows::Restore(with_windows.clone()))
        );
        assert_eq!(
            on_activate(0, &with_windows, StartupAction::NewDocument, &last, is_directory, is_file),
            Some(InitialWindows::Fresh(StartupPlan { operation: StartupOperation::NewDocument, notice: None }))
        );
        // 已有窗口(运行中再次启动、点 dock 图标):什么都不开——否则点一次图标就把
        // 上次的窗口整套再开一份。清单再满、启动选项是什么都不看。
        for action in [StartupAction::RestoreSession, StartupAction::NewDocument, StartupAction::OpenLastWorkspace] {
            assert_eq!(on_activate(1, &with_windows, action, &last, is_directory, is_file), None, "{action:?}");
            assert_eq!(on_activate(3, &with_windows, action, &last, is_directory, is_file), None, "{action:?}");
        }
    }

    #[test]
    fn every_startup_notice_has_a_text_in_every_language() {
        // 三句提示都出自桌面的词条表(简体原文为键),不用进补充表。
        // 用 has_entry 而不是 lookup:lookup 缺键时会回退原文,对已知语言恒有值。
        for key in [StartupNotice::MissingWorkspace, StartupNotice::MissingFile, StartupNotice::MissingWorkspaceAndFile].map(notice_text_key) {
            for language in ["zh-Hant", "en-US", "ja-JP"] {
                assert!(crate::l10n::has_entry(language, key), "missing {language} text for {key}");
                assert_ne!(crate::l10n::lookup(language, key), Some(key), "{language} text for {key} is the untranslated source");
            }
        }
    }
}
