//! End-to-end tests: run the real ctxpack binary like a user would.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn demo_project(name: &str) -> PathBuf {
    // Unique folder per test: tests run in parallel in one process.
    let dir = std::env::temp_dir().join(format!("ctxpack-cli-test-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("README.md"), "# Demo Project\n\nA tiny demo.\n").unwrap();
    fs::write(
        dir.join("src/main.rs"),
        "fn main() {\n    println!(\"hi\");\n}\n",
    )
    .unwrap();
    dir
}

fn run_ctxpack(args: &[&str]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_ctxpack"))
        .args(args)
        .output()
        .expect("failed to run ctxpack binary");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).to_string(),
        String::from_utf8_lossy(&output.stderr).to_string(),
    )
}

#[test]
fn help_and_version_work() {
    let (ok, stdout, _) = run_ctxpack(&["--help"]);
    assert!(ok);
    assert!(stdout.contains("USAGE"));

    let (ok, stdout, _) = run_ctxpack(&["--version"]);
    assert!(ok);
    assert!(stdout.contains("ctxpack"));
}

#[test]
fn markdown_report_lists_key_files() {
    let dir = demo_project("markdown");
    let (ok, stdout, _) = run_ctxpack(&[dir.to_str().unwrap(), "--budget", "5000"]);
    assert!(ok);
    assert!(stdout.contains("Context pack"));
    assert!(stdout.contains("README.md"));
    assert!(stdout.contains("src/main.rs"));
    assert!(stdout.contains("Token budget: 5000"));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn json_report_is_structured() {
    let dir = demo_project("json");
    let (ok, stdout, _) = run_ctxpack(&[dir.to_str().unwrap(), "--format", "json"]);
    assert!(ok);
    assert!(stdout.contains("\"files_included\": 2"));
    assert!(stdout.contains("\"language\": \"Rust\""));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn missing_folder_is_a_clean_error() {
    let (ok, _, stderr) = run_ctxpack(&["/definitely/does/not/exist"]);
    assert!(!ok);
    assert!(stderr.contains("error"));
}
