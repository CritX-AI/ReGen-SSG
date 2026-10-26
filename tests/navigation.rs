//! Source-map command boundary regressions.

use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

fn config(root: &Path) {
    fs::write(
        root.join("regen.toml"),
        r#"[site]
title = "Navigation"
base_url = "https://example.com"
default_language = "en"

[[languages]]
code = "en"
name = "English"

[[languages]]
code = "de"
name = "Deutsch"
"#,
    )
    .unwrap();
}

fn run_source_map(root: &Path, input: &[u8]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
        .args(["source-map", "--site"])
        .arg(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn source_map_cli_emits_only_versioned_json_on_success() {
    let root = tempfile::tempdir().unwrap();
    config(root.path());
    let output = run_source_map(root.path(), b"title: Hello\n");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["format"], 1);
    assert_eq!(json["languages"][0]["code"], "en");
    assert_eq!(json["languages"][1]["name"], "Deutsch");
    let title = json["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["path"] == serde_json::json!(["title"]))
        .unwrap();
    assert_eq!(title["kind"], "scalar");
    assert_eq!(title["value"], serde_json::json!({"line": 1, "column": 8}));
    assert!(root.path().join("regen.toml").is_file());
    assert!(!root.path().join(".regen-stage").exists());
    assert!(!root.path().join(".regen-previous").exists());
}

#[test]
fn source_map_cli_reports_invalid_yaml_without_stdout() {
    let root = tempfile::tempdir().unwrap();
    config(root.path());
    let output = run_source_map(root.path(), b"title: [unterminated\n");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(!output.stderr.is_empty());
}

#[test]
fn source_map_cli_reports_config_and_utf8_failures() {
    let missing = tempfile::tempdir().unwrap();
    let output = run_source_map(missing.path(), b"title: Hello\n");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("regen.toml"));

    let root = tempfile::tempdir().unwrap();
    config(root.path());
    let output = run_source_map(root.path(), b"title: \xFF\n");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("UTF-8"));
}

#[test]
fn source_map_cli_enforces_the_existing_text_bound() {
    let root = tempfile::tempdir().unwrap();
    config(root.path());
    let input = vec![b'a'; 8 * 1024 * 1024 + 1];
    let output = run_source_map(root.path(), &input);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("8 MiB"));
}

#[cfg(target_os = "linux")]
#[test]
fn source_map_cli_reports_buffered_and_streaming_stdout_failures() {
    let root = tempfile::tempdir().unwrap();
    config(root.path());
    let large = format!("items: [{}]\n", "value,".repeat(256));
    for input in ["title: Hello\n", large.as_str()] {
        // Both inputs are valid; only the destination changes between runs.
        assert!(
            run_source_map(root.path(), input.as_bytes())
                .status
                .success()
        );
        let full = fs::OpenOptions::new()
            .write(true)
            .open("/dev/full")
            .unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_regen"))
            .args(["source-map", "--site"])
            .arg(root.path())
            .stdin(Stdio::piped())
            .stdout(full)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        let output = child.wait_with_output().unwrap();
        assert_eq!(output.status.code(), Some(1));
    }
}
