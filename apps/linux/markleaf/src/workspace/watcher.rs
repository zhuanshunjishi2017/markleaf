// 工作区监视:notify(inotify)→ 200ms 防抖 → 单次变更回调。
// 回调在 notify 线程触发,GTK 侧需自行派发主线程后做增量扫描与刷新。
use std::path::Path;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

use notify::event::{AccessKind, AccessMode};
use notify::{Event, EventKind, RecursiveMode, Watcher};

pub struct WorkspaceWatcher {
    wake: mpsc::SyncSender<()>,
    stopped: Arc<AtomicBool>,
}

impl Drop for WorkspaceWatcher {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        // 队列已有文件事件时工作线程也会醒来，不阻塞 GTK。
        let _ = self.wake.try_send(());
    }
}

impl WorkspaceWatcher {
    /// 注册完成后先通知一次，补齐初次扫描与监听生效之间的变动；后续事件按窗口合并。
    pub fn new(
        root: &Path,
        debounce_ms: u64,
        on_change: impl Fn() + Send + 'static,
    ) -> notify::Result<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let wake = tx.clone();
        let stopped = Arc::new(AtomicBool::new(false));
        let stop = stopped.clone();
        let mut watcher = notify::recommended_watcher(move |result: notify::Result<Event>| {
            if let Ok(event) = result {
                if let EventKind::Access(access) = event.kind {
                    // Scans read directories and document previews. Their
                    // access notifications must not schedule another scan.
                    if access != AccessKind::Close(AccessMode::Write) {
                        return;
                    }
                }
                let _ = tx.try_send(());
            }
        })?;
        // 递归注册和解除 inotify 监听都可能遍历大量目录，留在防抖线程执行。
        let root = root.to_path_buf();
        std::thread::Builder::new()
            .name("workspace-watch".into())
            .spawn(move || {
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                if let Err(err) = watcher.watch(&root, RecursiveMode::Recursive) {
                    log::warn!("[workspace] 监视启动失败:{err}");
                    return;
                }
                if stop.load(Ordering::Relaxed) {
                    return;
                }
                on_change();
                let debounce = Duration::from_millis(debounce_ms);
                loop {
                    if rx.recv().is_err() || stop.load(Ordering::Relaxed) {
                        break;
                    }
                    let deadline = Instant::now() + debounce;
                    loop {
                        let now = Instant::now();
                        if now >= deadline {
                            break;
                        }
                        match rx.recv_timeout(deadline - now) {
                            Ok(()) if stop.load(Ordering::Relaxed) => return,
                            Ok(()) => continue,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                            Err(mpsc::RecvTimeoutError::Disconnected) => return,
                        }
                    }
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    on_change();
                }
            })?;

        Ok(Self { wake, stopped })
    }
}
