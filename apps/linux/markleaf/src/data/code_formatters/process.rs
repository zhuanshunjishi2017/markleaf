use std::ffi::OsString;
use std::fs::{self, DirBuilder};
use std::io::{self, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use rustix::fs::{fcntl_getfl, fcntl_setfl, OFlags};
use rustix::process::{kill_process_group, Pid, Signal};

use super::Launch;

const STDERR_LIMIT: usize = 8 * 1024;
const STDOUT_LIMIT: usize = crate::bridge::protocol::MAX_MESSAGE_BYTES;

#[derive(Debug)]
pub enum ProcessError {
    Io(io::Error),
    Timeout,
    Exit(String),
    InvalidOutput,
    OutputLimit,
}

impl From<io::Error> for ProcessError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub struct Output {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub status: ExitStatus,
    pub input_complete: bool,
}

impl Output {
    pub fn diagnostic(&self) -> String {
        let stderr = String::from_utf8_lossy(&self.stderr);
        let stderr = stderr.trim();
        if stderr.is_empty() {
            return self.status.to_string();
        }
        stderr
            .chars()
            .filter(|ch| *ch == '\n' || *ch == '\t' || !ch.is_control())
            .take(600)
            .collect()
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> io::Result<Self> {
        let path = std::env::temp_dir().join(format!(
            "markleaf-format-{}",
            gtk::glib::uuid_string_random()
        ));
        DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn run(
    launch: &Launch,
    arguments: &[OsString],
    input: &[u8],
    timeout: Duration,
) -> Result<Output, ProcessError> {
    let scratch = Scratch::new()?;
    let deadline = Instant::now() + timeout;
    let mut child = Command::new(&launch.executable)
        .args(&launch.prefix)
        .args(arguments)
        .current_dir(&scratch.0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let result = pump(&mut child, input, deadline);
    if result.is_err() {
        // The leader has not been reaped yet, so its process-group ID cannot
        // have been recycled even if a descendant was holding a pipe open.
        if let Some(group) = Pid::from_raw(child.id() as i32) {
            let _ = kill_process_group(group, Signal::KILL);
        }
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn nonblocking(fd: impl std::os::fd::AsFd) -> io::Result<()> {
    let flags = fcntl_getfl(&fd)?;
    fcntl_setfl(fd, flags | OFlags::NONBLOCK)?;
    Ok(())
}

fn pump(child: &mut Child, mut input: &[u8], deadline: Instant) -> Result<Output, ProcessError> {
    let mut stdin = child.stdin.take();
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    if let Some(pipe) = stdin.as_ref() {
        nonblocking(pipe)?;
    }
    if let Some(pipe) = stdout.as_ref() {
        nonblocking(pipe)?;
    }
    if let Some(pipe) = stderr.as_ref() {
        nonblocking(pipe)?;
    }
    let mut out = Vec::new();
    let mut err = Vec::new();
    loop {
        if Instant::now() >= deadline {
            return Err(ProcessError::Timeout);
        }
        let mut progress = feed(&mut stdin, &mut input)?;
        progress |= drain(&mut stdout, &mut out, STDOUT_LIMIT, false)?;
        progress |= drain(&mut stderr, &mut err, STDERR_LIMIT, true)?;
        if stdin.is_none() && stdout.is_none() && stderr.is_none() {
            if let Some(status) = child.try_wait()? {
                return Ok(Output {
                    stdout: out,
                    stderr: err,
                    status,
                    input_complete: input.is_empty(),
                });
            }
        }
        if !progress {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn feed(pipe: &mut Option<impl Write>, input: &mut &[u8]) -> io::Result<bool> {
    let Some(stdin) = pipe.as_mut() else {
        return Ok(false);
    };
    if input.is_empty() {
        pipe.take();
        return Ok(true);
    }
    match stdin.write(input) {
        Ok(0) => Err(io::Error::from(io::ErrorKind::WriteZero)),
        Ok(size) => {
            *input = &input[size..];
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
            pipe.take();
            Ok(true)
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error),
    }
}

fn drain(
    pipe: &mut Option<impl Read>,
    bytes: &mut Vec<u8>,
    limit: usize,
    truncate: bool,
) -> Result<bool, ProcessError> {
    let Some(reader) = pipe.as_mut() else {
        return Ok(false);
    };
    let mut buffer = [0; 16 * 1024];
    match reader.read(&mut buffer) {
        Ok(0) => {
            pipe.take();
            Ok(true)
        }
        Ok(size) => {
            let available = limit - bytes.len();
            if size > available && !truncate {
                return Err(ProcessError::OutputLimit);
            }
            bytes.extend_from_slice(&buffer[..size.min(available)]);
            Ok(true)
        }
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
            ) =>
        {
            Ok(false)
        }
        Err(error) => Err(error.into()),
    }
}
