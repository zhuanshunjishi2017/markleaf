mod process;

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Deserialize;

pub use process::ProcessError;

pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    pub languages: &'static [&'static str],
    pub homepage: &'static str,
    arguments: &'static [&'static str],
}

pub const TOOLS: &[Tool] = &[
    Tool {
        id: "black",
        name: "Black",
        languages: &["python", "py"],
        homepage: "https://black.readthedocs.io/en/stable/getting_started.html",
        arguments: &["--stdin-filename", "input.py", "-"],
    },
    Tool {
        id: "google-java-format",
        name: "google-java-format",
        languages: &["java"],
        homepage: "https://github.com/google/google-java-format/releases/latest",
        arguments: &["-"],
    },
    Tool {
        id: "clang-format",
        name: "clang-format",
        languages: &[
            "c",
            "cpp",
            "c++",
            "cc",
            "cxx",
            "hpp",
            "objective-c",
            "objc",
            "m",
            "mm",
        ],
        homepage: "https://clang.llvm.org/docs/ClangFormat.html",
        arguments: &[],
    },
    Tool {
        id: "verible-verilog-format",
        name: "Verible Verilog Format",
        languages: &["verilog", "sv", "systemverilog"],
        homepage: "https://github.com/chipsalliance/verible/releases/latest",
        arguments: &["-"],
    },
    Tool {
        id: "latexindent",
        name: "latexindent",
        languages: &["latex", "tex"],
        homepage: "https://github.com/cmhughes/latexindent.pl/releases/latest",
        arguments: &["-"],
    },
    Tool {
        id: "rustfmt",
        name: "rustfmt",
        languages: &["rust", "rs"],
        homepage: "https://github.com/rust-lang/rustfmt",
        arguments: &["--emit", "stdout"],
    },
    Tool {
        id: "gofmt",
        name: "gofmt",
        languages: &["go"],
        homepage: "https://go.dev/dl/",
        arguments: &[],
    },
    Tool {
        id: "sqlfluff",
        name: "sqlfluff",
        languages: &["sql"],
        homepage: "https://docs.sqlfluff.com/en/stable/gettingstarted.html",
        arguments: &["-"],
    },
    Tool {
        id: "shfmt",
        name: "shfmt",
        languages: &["shell", "sh", "bash"],
        homepage: "https://github.com/mvdan/sh",
        arguments: &[],
    },
    Tool {
        id: "taplo",
        name: "taplo",
        languages: &["toml"],
        homepage: "https://taplo.tamasfe.dev/",
        arguments: &["format", "-"],
    },
    Tool {
        id: "xmllint",
        name: "xmllint",
        languages: &["xml"],
        homepage: "https://gitlab.gnome.org/GNOME/libxml2/-/wikis/home",
        arguments: &["--nonet", "--format", "-"],
    },
];

pub const DIALECTS: &[(&str, &str)] = &[
    ("ansi", "ANSI"),
    ("postgres", "PostgreSQL"),
    ("mysql", "MySQL"),
    ("sqlite", "SQLite"),
    ("bigquery", "BigQuery"),
    ("tsql", "T-SQL"),
];

pub fn normalize_dialect(dialect: &str) -> &'static str {
    let lower = dialect.trim().to_ascii_lowercase();
    match lower.as_str() {
        "postgresql" | "postgre" | "pg" => "postgres",
        "ts-sql" | "mssql" => "tsql",
        _ => DIALECTS
            .iter()
            .find(|(id, _)| *id == lower)
            .map_or("ansi", |(id, _)| id),
    }
}

pub fn tool_for(language: &str) -> Option<&'static Tool> {
    let language = language.trim().to_ascii_lowercase();
    TOOLS
        .iter()
        .find(|tool| tool.languages.contains(&language.as_str()))
}

#[derive(Debug)]
pub struct Launch {
    executable: PathBuf,
    prefix: Vec<OsString>,
    configured: PathBuf,
}

impl Launch {
    pub fn path(&self) -> &Path {
        &self.configured
    }
}

#[derive(Debug)]
pub enum ResolveError {
    NotInstalled,
    InvalidCustomPath,
    MissingJava,
}

fn file_exists(path: &Path) -> bool {
    fs::metadata(path).is_ok_and(|metadata| metadata.is_file())
}

fn executable(path: &Path) -> bool {
    path.is_absolute()
        && file_exists(path)
        && rustix::fs::access(path, rustix::fs::Access::EXEC_OK).is_ok()
}

fn executable_path(name: &str) -> Option<PathBuf> {
    let home = gtk::glib::home_dir();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let fallback = [
        home.join(".local/bin"),
        home.join(".cargo/bin"),
        PathBuf::from("/usr/local/go/bin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/usr/bin"),
    ];
    std::env::split_paths(&path)
        .chain(fallback)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(name))
        .find(|path| executable(path))
}

pub fn resolve(tool: &Tool, paths: &HashMap<String, String>) -> Result<Launch, ResolveError> {
    let custom = paths
        .get(tool.id)
        .map(|path| path.trim())
        .filter(|path| !path.is_empty());
    let Some(custom) = custom else {
        let path = executable_path(tool.id).ok_or(ResolveError::NotInstalled)?;
        return Ok(Launch {
            executable: path.clone(),
            prefix: Vec::new(),
            configured: path,
        });
    };
    let path = custom.strip_prefix("~/").map_or_else(
        || PathBuf::from(custom),
        |name| gtk::glib::home_dir().join(name),
    );
    let jar = tool.id == "google-java-format"
        && path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("jar"));
    if jar && path.is_absolute() && file_exists(&path) {
        let java = std::env::var_os("JAVA_HOME")
            .map(PathBuf::from)
            .map(|dir| dir.join("bin/java"))
            .filter(|path| executable(path))
            .or_else(|| executable_path("java"))
            .ok_or(ResolveError::MissingJava)?;
        return Ok(Launch {
            executable: java,
            prefix: vec!["-jar".into(), path.clone().into_os_string()],
            configured: path,
        });
    }
    let path = if path.is_absolute() && executable(&path) {
        Some(path)
    } else if !custom.contains('/') {
        executable_path(custom)
    } else {
        None
    }
    .ok_or(ResolveError::InvalidCustomPath)?;
    Ok(Launch {
        executable: path.clone(),
        prefix: Vec::new(),
        configured: path,
    })
}

pub fn available_languages(paths: &HashMap<String, String>) -> Vec<&'static str> {
    let mut languages: Vec<_> = TOOLS
        .iter()
        .filter(|tool| resolve(tool, paths).is_ok())
        .flat_map(|tool| tool.languages.iter().copied())
        .collect();
    languages.sort_unstable();
    languages
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub code: String,
    pub language: String,
    selection_start_line: Option<u32>,
    selection_end_line: Option<u32>,
}

impl Request {
    fn selection(&self) -> Option<(u32, u32)> {
        let start = self.selection_start_line?;
        let end = self.selection_end_line?;
        (start >= 1 && end >= start && end as usize <= self.code.split('\n').count())
            .then_some((start, end))
    }
}

fn format_arguments(tool: &Tool, request: &Request, dialect: &str) -> Vec<OsString> {
    let mut arguments = Vec::new();
    match tool.id {
        "google-java-format" => {
            if let Some((start, end)) = request.selection() {
                arguments.push(format!("--lines={start}:{end}").into());
            }
        }
        "clang-format" => {
            let name = match request.language.trim().to_ascii_lowercase().as_str() {
                "c" => "input.c",
                "objective-c" | "objc" | "m" => "input.m",
                "mm" => "input.mm",
                _ => "input.cpp",
            };
            arguments.push(format!("--assume-filename={name}").into());
        }
        "sqlfluff" => arguments.extend(
            [
                "format",
                "--ignore-local-config",
                "--templater",
                "raw",
                "--library-path",
                "none",
                "--dialect",
                normalize_dialect(dialect),
            ]
            .into_iter()
            .map(OsString::from),
        ),
        _ => {}
    }
    arguments.extend(tool.arguments.iter().map(OsString::from));
    arguments
}

#[derive(Debug)]
pub enum FormatError {
    Unsupported,
    Resolve(ResolveError),
    Process(ProcessError),
}

pub fn format(
    request: Request,
    paths: &HashMap<String, String>,
    dialect: &str,
    deadline: Instant,
) -> Result<Option<String>, FormatError> {
    let tool = tool_for(&request.language).ok_or(FormatError::Unsupported)?;
    let launch = resolve(tool, paths).map_err(FormatError::Resolve)?;
    let arguments = format_arguments(tool, &request, dialect);
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .ok_or(FormatError::Process(ProcessError::Timeout))?;
    let output = process::run(&launch, &arguments, request.code.as_bytes(), remaining)
        .map_err(FormatError::Process)?;
    if !output.status.success() {
        return Err(FormatError::Process(ProcessError::Exit(
            output.diagnostic(),
        )));
    }
    let code = String::from_utf8(output.stdout)
        .map_err(|_| FormatError::Process(ProcessError::InvalidOutput))?;
    if !output.input_complete || (code.trim().is_empty() && !request.code.trim().is_empty()) {
        return Err(FormatError::Process(ProcessError::InvalidOutput));
    }
    Ok((code != request.code).then_some(code))
}

pub fn probe(tool: &Tool, launch: &Launch) -> Result<String, ProcessError> {
    // gofmt has no version flag; -h prints usage and exits with status 2.
    let arg = if tool.id == "gofmt" {
        "-h"
    } else {
        "--version"
    };
    let output = process::run(launch, &[arg.into()], b"", Duration::from_secs(3))?;
    if tool.id == "gofmt" && output.diagnostic().contains("usage: gofmt") {
        return Ok(String::new());
    }
    if output.status.success() {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        Ok(stdout
            .lines()
            .chain(stderr.lines())
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("")
            .chars()
            .take(140)
            .collect())
    } else {
        Err(ProcessError::Exit(output.diagnostic()))
    }
}

#[cfg(test)]
mod tests;
