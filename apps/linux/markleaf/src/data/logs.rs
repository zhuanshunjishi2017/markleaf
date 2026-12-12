// Console output keeps its existing filter. The private file log also records
// normal MarkLeaf startup and other INFO diagnostics by default.
use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

use env_logger::{Builder, Env, Target, WriteStyle};
use log::{Log, Metadata, Record};
use rustix::fs::{open, Mode, OFlags};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const BACKUPS: usize = 3;
const LOG_FILE: &str = "markleaf.log";
const LOCK_FILE: &str = ".markleaf-log.lock";

pub(crate) fn init() {
    let console = Builder::from_env(Env::default().default_filter_or("warn")).build();
    let file = Builder::from_env(Env::default().default_filter_or("warn,markleaf=info"))
        .write_style(WriteStyle::Never)
        .target(Target::Pipe(Box::new(FileSink {
            logs: store(),
            reported_failure: false,
        })))
        .build();
    let level = console.filter().max(file.filter());
    if log::set_boxed_logger(Box::new(AppLogger { console, file })).is_ok() {
        log::set_max_level(level);
    }
}

struct AppLogger {
    console: env_logger::Logger,
    file: env_logger::Logger,
}

impl Log for AppLogger {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        self.console.enabled(metadata) || self.file.enabled(metadata)
    }

    fn log(&self, record: &Record<'_>) {
        self.console.log(record);
        self.file.log(record);
    }

    fn flush(&self) {
        self.console.flush();
        self.file.flush();
    }
}

struct FileSink {
    logs: LogFiles,
    reported_failure: bool,
}

impl Write for FileSink {
    fn write(&mut self, record: &[u8]) -> io::Result<usize> {
        match self.logs.append(record) {
            Ok(()) => self.reported_failure = false,
            Err(error) if !self.reported_failure => {
                self.reported_failure = true;
                let _ = writeln!(
                    io::stderr().lock(),
                    "[markleaf] file logging unavailable: {error}"
                );
            }
            Err(_) => {}
        }
        Ok(record.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub(crate) fn prepare_directory() -> io::Result<PathBuf> {
    let logs = store();
    logs.ensure_directory()?;
    Ok(logs.directory)
}

pub(crate) fn clear() -> io::Result<()> {
    store().clear()
}

fn store() -> LogFiles {
    LogFiles {
        directory: crate::app::storage_dirs().1.join("logs"),
        limit: MAX_FILE_BYTES,
        backups: BACKUPS,
    }
}

struct LogFiles {
    directory: PathBuf,
    limit: u64,
    backups: usize,
}

impl LogFiles {
    fn path(&self, index: usize) -> PathBuf {
        if index == 0 {
            self.directory.join(LOG_FILE)
        } else {
            self.directory.join(format!("{LOG_FILE}.{index}"))
        }
    }

    fn ensure_directory(&self) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.directory)?;
        if !fs::symlink_metadata(&self.directory)?.is_dir() {
            return Err(io::Error::other("the log directory is not a directory"));
        }
        Ok(())
    }

    // A lock separate from the log survives rotation and clearing, and also
    // serializes writes from processes launched in different desktop sessions.
    fn lock(&self) -> io::Result<File> {
        self.ensure_directory()?;
        let file = open_private_file(&self.directory.join(LOCK_FILE), OFlags::RDWR)?;
        file.lock()?;
        Ok(file)
    }

    fn append(&self, record: &[u8]) -> io::Result<()> {
        let record = if record.len() as u64 <= self.limit {
            record
        } else {
            b"[markleaf] oversized log entry omitted\n"
        };
        let _lock = self.lock()?;
        let current = self.path(0);
        let flags = OFlags::WRONLY | OFlags::APPEND;
        let mut file = open_private_file(&current, flags)?;
        if file.metadata()?.len().saturating_add(record.len() as u64) > self.limit {
            drop(file);
            for index in (0..self.backups).rev() {
                ignore_missing(fs::rename(self.path(index), self.path(index + 1)))?;
            }
            file = open_private_file(&current, flags)?;
        }
        file.write_all(record)
    }

    fn clear(&self) -> io::Result<()> {
        let _lock = self.lock()?;
        for index in 0..=self.backups {
            ignore_missing(fs::remove_file(self.path(index)))?;
        }
        Ok(())
    }
}

fn open_private_file(path: &Path, flags: OFlags) -> io::Result<File> {
    // NOFOLLOW refuses symlinks. NONBLOCK also lets us reject a named pipe
    // without waiting for a reader before we can inspect its file type.
    let flags = flags | OFlags::CREATE | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
    let file = File::from(open(path, flags, Mode::RUSR | Mode::WUSR)?);
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(io::Error::other(
            "the log destination is not a private regular file",
        ));
    }
    if metadata.mode() & 0o077 != 0 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    Ok(file)
}

fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

#[cfg(test)]
mod tests;
