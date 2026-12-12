use super::*;
use std::os::unix::fs::symlink;

struct TestDirectory(PathBuf);

impl TestDirectory {
    fn new() -> Self {
        Self(
            std::env::temp_dir().join(format!("markleaf-logs-{}", gtk::glib::uuid_string_random())),
        )
    }

    fn store(&self, limit: u64) -> LogFiles {
        LogFiles {
            directory: self.0.join("logs"),
            limit,
            backups: BACKUPS,
        }
    }
}

impl Drop for TestDirectory {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn rotation_retains_only_the_most_recent_three_backups() -> io::Result<()> {
    let temp = TestDirectory::new();
    let logs = temp.store(64);
    let record = |index| format!("entry {index:0>48}\n");
    for index in 0..8 {
        logs.append(record(index).as_bytes())?;
    }
    for index in 0..=BACKUPS {
        let path = logs.path(index);
        assert_eq!(fs::read_to_string(&path)?, record(7 - index));
        assert_eq!(fs::metadata(path)?.mode() & 0o777, 0o600);
    }
    assert!(!logs.path(BACKUPS + 1).exists());
    assert_eq!(fs::metadata(&logs.directory)?.mode() & 0o777, 0o700);
    Ok(())
}

#[test]
fn clearing_logs_leaves_other_files_and_allows_subsequent_logging() -> io::Result<()> {
    let temp = TestDirectory::new();
    let logs = temp.store(64);
    for index in 0..=BACKUPS {
        logs.append(format!("old entry {index:0>48}\n").as_bytes())?;
    }
    let sentinel = logs.directory.join("other.log");
    fs::write(&sentinel, "keep")?;

    logs.clear()?;
    logs.clear()?;
    for index in 0..=BACKUPS {
        assert!(!logs.path(index).exists());
    }
    assert_eq!(fs::read_to_string(&sentinel)?, "keep");
    logs.append(b"new entry\n")?;
    assert_eq!(fs::read_to_string(logs.path(0))?, "new entry\n");
    Ok(())
}

#[test]
fn a_log_path_cannot_redirect_writes_to_a_different_file() -> io::Result<()> {
    let temp = TestDirectory::new();
    let logs = temp.store(MAX_FILE_BYTES);
    logs.ensure_directory()?;
    let sentinel = temp.0.join("outside");
    fs::write(&sentinel, "keep")?;

    symlink(&sentinel, logs.path(0))?;
    assert!(logs.append(b"log\n").is_err());
    logs.clear()?;
    fs::hard_link(&sentinel, logs.path(0))?;
    assert!(logs.append(b"log\n").is_err());
    logs.clear()?;
    assert_eq!(fs::read_to_string(sentinel)?, "keep");
    Ok(())
}

#[test]
fn concurrent_writes_preserve_every_record() -> io::Result<()> {
    let temp = TestDirectory::new();
    let logs = temp.store(MAX_FILE_BYTES);
    std::thread::scope(|scope| {
        let writers: Vec<_> = (0..4)
            .map(|thread| {
                let logs = &logs;
                scope.spawn(move || -> io::Result<()> {
                    for index in 0..12 {
                        logs.append(format!("{thread}:{index}\n").as_bytes())?;
                    }
                    Ok(())
                })
            })
            .collect();
        for writer in writers {
            writer.join().unwrap()?;
        }
        Ok::<(), io::Error>(())
    })?;
    let records = fs::read_to_string(logs.path(0))?;
    let lines: std::collections::HashSet<_> = records.lines().collect();
    assert_eq!(records.lines().count(), 48);
    for thread in 0..4 {
        for index in 0..12 {
            assert!(lines.contains(format!("{thread}:{index}").as_str()));
        }
    }
    Ok(())
}
