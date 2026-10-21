//! `regen dev` through the CLI: event output, stdin control and Caddy lifecycle.

mod common;

use common::tempdir;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Command, Stdio};
use tempfile::TempDir;

fn site() -> TempDir {
    let temp = tempdir();
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/minimal");
    for entry in walkdir::WalkDir::new(&source)
        .into_iter()
        .map(Result::unwrap)
    {
        let relative = entry.path().strip_prefix(&source).unwrap();
        if matches!(relative.components().next(), Some(part) if part.as_os_str() == "dist") {
            continue;
        }
        let destination = temp.path().join(relative);
        if entry.file_type().is_dir() {
            fs::create_dir_all(&destination).unwrap();
        } else {
            fs::copy(entry.path(), &destination).unwrap();
        }
    }
    temp
}

/// Newest harness-free fake Caddy test target beside this test executable.
fn fake_caddy() -> PathBuf {
    let exe = std::env::current_exe().unwrap();
    fs::read_dir(exe.parent().unwrap())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("fake_caddy-")
                && path.extension().unwrap_or_default() == std::env::consts::EXE_EXTENSION
        })
        .max_by_key(|path| fs::metadata(path).unwrap().modified().unwrap())
        .expect("build the fake_caddy test target with --all-targets")
}

fn spawn(site: &Path, arguments: &[&str]) -> (Child, BufReader<ChildStdout>) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
        .arg("dev")
        .arg("--site")
        .arg(site)
        .args(arguments)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = BufReader::new(child.stdout.take().unwrap());
    (child, stdout)
}

fn line(stdout: &mut BufReader<ChildStdout>) -> String {
    let mut line = String::new();
    assert_ne!(
        stdout.read_line(&mut line).unwrap(),
        0,
        "regen dev closed stdout"
    );
    line
}

#[test]
fn json_events_report_rebuilds_failures_and_quit() {
    let temp = site();
    let page = temp.path().join("content/de/pages/index.yaml");
    let original = fs::read_to_string(&page).unwrap();
    let (mut child, mut stdout) = spawn(
        temp.path(),
        &["--no-serve", "--control-stdin", "--json", "--port", "8124"],
    );
    let event: serde_json::Value = serde_json::from_str(&line(&mut stdout)).unwrap();
    assert_eq!(
        event,
        serde_json::json!({"event": "built", "generation": 1, "pages": 2})
    );
    let german = temp.path().join(".regen-dev/output/de/index.html");
    assert!(
        fs::read_to_string(&german)
            .unwrap()
            .contains("\"site\":\"content/de/site.yaml\"")
    );

    fs::write(&page, format!("{original}# edited\n")).unwrap();
    let event: serde_json::Value = serde_json::from_str(&line(&mut stdout)).unwrap();
    assert_eq!(event["generation"], 2);

    fs::write(&page, "title: [\n").unwrap();
    let event: serde_json::Value = serde_json::from_str(&line(&mut stdout)).unwrap();
    assert_eq!(
        (event["event"].as_str(), event["generation"].as_u64()),
        (Some("failed"), Some(3))
    );
    assert!(event["error"].as_str().unwrap().contains("index.yaml"));

    let stdin = child.stdin.as_mut().unwrap();
    stdin.write_all(b"status\nquit\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert!(!temp.path().join("dist").exists());
}

#[test]
fn human_output_serves_with_caddy_until_stdin_closes() {
    let temp = site();
    let port = TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
        .to_string();
    let caddy = fake_caddy();
    let (mut child, mut stdout) = spawn(
        temp.path(),
        &[
            "--control-stdin",
            "--port",
            &port,
            "--caddy",
            caddy.to_str().unwrap(),
        ],
    );
    let built = line(&mut stdout);
    assert!(
        built.starts_with("Build 1: 2 pages in 2 languages into "),
        "{built}"
    );
    assert_eq!(
        line(&mut stdout),
        format!("Serving http://127.0.0.1:{port}/\n")
    );
    TcpStream::connect(format!("127.0.0.1:{port}")).unwrap();

    fs::write(
        temp.path().join("content/en/pages/index.yaml"),
        "title: [\n",
    )
    .unwrap();
    let failed = line(&mut stdout);
    assert!(
        failed.starts_with("Build 2 failed; keeping the last good output: "),
        "{failed}"
    );

    drop(child.stdin.take());
    assert!(child.wait().unwrap().success());
    TcpListener::bind(format!("127.0.0.1:{port}")).unwrap();
}

#[test]
fn startup_errors_exit_with_status_one() {
    let temp = tempdir();
    let output = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(["dev", "--no-serve", "--site"])
        .arg(temp.path().join("missing"))
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        stderr.starts_with("error: site directory does not exist: "),
        "{stderr}"
    );
}
