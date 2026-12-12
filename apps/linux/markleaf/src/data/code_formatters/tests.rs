use super::*;
use std::io;
use std::time::Instant;

fn request(code: &str, language: &str, selection: Option<(u32, u32)>) -> Request {
    Request {
        code: code.into(),
        language: language.into(),
        selection_start_line: selection.map(|(start, _)| start),
        selection_end_line: selection.map(|(_, end)| end),
    }
}

#[test]
fn aliases_sql_and_java_ranges_follow_the_desktop_commands() {
    assert_eq!(TOOLS.len(), 11);
    assert_eq!(tool_for(" C++ ").unwrap().id, "clang-format");
    assert_eq!(tool_for(" SV ").unwrap().id, "verible-verilog-format");
    assert!(tool_for("js").is_none());
    let java = request("class Demo {\n}\n", "java", Some((1, 2)));
    assert_eq!(
        format_arguments(tool_for("java").unwrap(), &java, "ansi"),
        ["--lines=1:2", "-"]
    );
    let cpp = request("int x=2;", "cpp", None);
    assert_eq!(
        format_arguments(tool_for("cpp").unwrap(), &cpp, "ansi"),
        ["--assume-filename=input.cpp"]
    );
    let sql = request("select 1", "sql", None);
    assert_eq!(
        format_arguments(tool_for("sql").unwrap(), &sql, "PostgreSQL"),
        [
            "format",
            "--ignore-local-config",
            "--templater",
            "raw",
            "--library-path",
            "none",
            "--dialect",
            "postgres",
            "-"
        ]
    );
    assert_eq!(normalize_dialect("bogus"), "ansi");
}

#[test]
fn configured_non_executable_file_does_not_fall_back_to_path() {
    let paths = HashMap::from([("rustfmt".into(), "/dev/null".into())]);
    assert!(matches!(
        resolve(tool_for("rust").unwrap(), &paths),
        Err(ResolveError::InvalidCustomPath)
    ));
    assert!(!available_languages(&paths).contains(&"rust"));
}

fn shell(script: &str, input: &[u8], timeout: Duration) -> Result<process::Output, ProcessError> {
    let launch = Launch {
        executable: "/bin/sh".into(),
        prefix: Vec::new(),
        configured: "/bin/sh".into(),
    };
    process::run(&launch, &["-c".into(), script.into()], input, timeout)
}

#[test]
fn process_pumps_both_output_pipes_while_sending_input() -> Result<(), ProcessError> {
    let input = vec![b'x'; 256 * 1024];
    let out = shell(
        "head -c 131072 /dev/zero >&2; cat",
        &input,
        Duration::from_secs(3),
    )?;
    assert!(out.status.success());
    assert!(out.input_complete);
    assert_eq!(out.stdout, input);
    assert_eq!(out.stderr.len(), 8192);
    Ok(())
}

#[test]
fn process_timeout_handles_a_closed_leader_with_a_live_background_child() {
    let start = Instant::now();
    let result = shell("sleep 5 & exit 0", b"", Duration::from_millis(120));
    assert!(matches!(result, Err(ProcessError::Timeout)));
    assert!(start.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_disappearing_executable_is_reported_as_an_io_error() {
    let launch = Launch {
        executable: "/nonexistent/markleaf-formatter-fixture".into(),
        prefix: Vec::new(),
        configured: "/nonexistent/markleaf-formatter-fixture".into(),
    };
    let result = process::run(&launch, &[], b"", Duration::from_secs(1));
    assert!(
        matches!(result, Err(ProcessError::Io(error)) if error.kind() == io::ErrorKind::NotFound)
    );
}
