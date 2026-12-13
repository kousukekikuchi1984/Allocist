//! Offline CLI tests (issue #8): drive the real binary over stdin.

use std::io::Write;
use std::process::{Command, Output, Stdio};

const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/contracts/v0.1/examples");
const COMPARE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/verification/oracle/compare.py"
);

fn run_cli(input: &[u8]) -> Output {
    run_cli_env(input, &[])
}

fn run_cli_env(input: &[u8], envs: &[(&str, &str)]) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_allocist"))
        .envs(envs.iter().copied())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn allocist binary");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(input)
        .expect("write stdin");
    child.wait_with_output().expect("wait")
}

fn example(name: &str) -> Vec<u8> {
    std::fs::read(format!("{EXAMPLES}/{name}")).unwrap()
}

fn stdout_text(out: &Output) -> String {
    String::from_utf8(out.stdout.clone()).unwrap()
}

fn compare_with_oracle(input_path: &str, rust_stdout: &[u8]) -> Output {
    let dir = std::env::temp_dir().join("allocist-cli-test");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cli.decision.json");
    std::fs::write(&path, rust_stdout).unwrap();
    Command::new("python3")
        .args([
            COMPARE,
            "--input",
            input_path,
            "--expected",
            path.to_str().unwrap(),
        ])
        .output()
        .expect("python3 available")
}

#[test]
fn valid_examples_emit_decisions() {
    for name in ["selected", "deferred", "rejected"] {
        let input = example(&format!("{name}.input.json"));
        let out = run_cli(&input);
        assert_eq!(out.status.code(), Some(0), "{name}: {out:?}");
        assert!(out.stderr.is_empty(), "{name} stderr must stay empty");
        let text = stdout_text(&out);
        assert!(text.ends_with('\n') && !text.ends_with("\n\n"), "{name}");
        assert!(
            text.starts_with("{\"algorithm_version\":\"1\""),
            "{name}: {text}"
        );

        // Independent oracle agreement via compare.py.
        let cmp = compare_with_oracle(&format!("{EXAMPLES}/{name}.input.json"), &out.stdout);
        assert_eq!(
            cmp.status.code(),
            Some(0),
            "{name} oracle: {}",
            String::from_utf8_lossy(&cmp.stdout)
        );
    }
}

#[test]
fn invalid_examples_emit_invalid_input_documents() {
    let cases = [
        (
            "wrong-type.input.json",
            "{\"errors\":[{\"code\":\"SHAPE\",\"path\":\"/evaluated_at\"}],\"schema_version\":\"0.1\"}\n",
        ),
        (
            "missing-account.input.json",
            "{\"errors\":[{\"code\":\"REFERENCE\",\"path\":\"/resources/A/account\"}],\"schema_version\":\"0.1\"}\n",
        ),
    ];
    for (file, want) in cases {
        let out = run_cli(&example(file));
        assert_eq!(out.status.code(), Some(2), "{file}");
        assert_eq!(stdout_text(&out), want, "{file}");
        assert!(out.stderr.is_empty());
    }
}

#[test]
fn size_boundary_exact_and_over() {
    let mut input = example("selected.input.json");
    let pad = 1_048_576 - input.len();
    input.extend(std::iter::repeat(b' ').take(pad));
    assert_eq!(input.len(), 1_048_576);
    let out = run_cli(&input);
    assert_eq!(out.status.code(), Some(0));

    input.push(b' ');
    let out = run_cli(&input);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        stdout_text(&out),
        "{\"errors\":[{\"code\":\"SIZE\",\"path\":\"\"}],\"schema_version\":\"0.1\"}\n"
    );
}

#[test]
fn nested_duplicate_and_invalid_utf8() {
    let mut text = String::from_utf8(example("selected.input.json")).unwrap();
    text = text.replacen("\"requires\": {}", "\"requires\": {}, \"requires\": {}", 1);
    let out = run_cli(text.as_bytes());
    assert_eq!(out.status.code(), Some(2));
    let s = stdout_text(&out);
    assert!(s.contains("\"DUPLICATE\""), "{s}");
    assert!(s.contains("/task/requires"), "{s}");

    let out = run_cli(&[0xff, 0xfe, 0x7b]);
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        stdout_text(&out),
        "{\"errors\":[{\"code\":\"SYNTAX\",\"path\":\"\"}],\"schema_version\":\"0.1\"}\n"
    );
}

#[test]
fn truncated_and_multiple_documents_are_syntax_errors() {
    let input = example("selected.input.json");
    let half = &input[..input.len() / 2];
    let out = run_cli(half);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout_text(&out).contains("SYNTAX"));

    let mut two = input.clone();
    two.extend_from_slice(&input);
    let out = run_cli(&two);
    assert_eq!(out.status.code(), Some(2));
    assert!(stdout_text(&out).contains("SYNTAX"));
}

#[test]
fn secrets_are_never_echoed() {
    let mut text = String::from_utf8(example("selected.input.json")).unwrap();
    text = text
        .replacen(
            "\"evaluated_at\": 100",
            "\"evaluated_at\": \"supersecretvalue\"",
            1,
        )
        .replacen(
            "{",
            "{\n  \"topsecretvalue\": 1,\n  \"topsecretvalue\": 2,",
            1,
        );
    let out = run_cli(text.as_bytes());
    assert_eq!(out.status.code(), Some(2));
    let s = stdout_text(&out);
    assert!(!s.contains("supersecretvalue"), "{s}");
    assert!(!s.contains("topsecretvalue"), "{s}");
}

#[test]
fn output_bytes_are_timezone_independent() {
    let input = example("selected.input.json");
    let a = run_cli_env(&input, &[("TZ", "Pacific/Kiritimati")]);
    let b = run_cli_env(&input, &[("TZ", "America/New_York")]);
    assert_eq!(a.status.code(), Some(0));
    assert_eq!(b.status.code(), Some(0));
    assert_eq!(a.stdout, b.stdout);
}

#[test]
fn unexpected_arguments_are_rejected_with_exit_2() {
    let out = Command::new(env!("CARGO_BIN_EXE_allocist"))
        .arg("unexpected")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .expect("run");
    assert_eq!(out.status.code(), Some(2));
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "{\"errors\":[{\"code\":\"SYNTAX\",\"path\":\"\"}],\"schema_version\":\"0.1\"}\n"
    );
}
