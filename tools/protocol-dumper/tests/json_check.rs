//! Fixture write/check behavior.

use std::path::PathBuf;

use protocol_dumper::{write_or_check_json, DumperError};

fn temp_path(name: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("clock after epoch")
        .as_nanos();
    std::env::temp_dir().join(format!(
        "protocol-dumper-check-{}-{nonce}-{name}",
        std::process::id()
    ))
}

#[test]
fn check_accepts_identical_output_and_rejects_stale_output() {
    let path = temp_path("fixture.json");
    let value = serde_json::json!({"a": 1});

    write_or_check_json(&path, &value, false).expect("write fixture");
    write_or_check_json(&path, &value, true).expect("matching fixture passes check");

    let changed = serde_json::json!({"a": 2});
    let error = write_or_check_json(&path, &changed, true).expect_err("stale fixture must fail");
    assert!(matches!(error, DumperError::Mismatch { .. }), "{error}");
    assert_eq!(
        std::fs::read_to_string(&path).expect("fixture remains readable"),
        "{\n  \"a\": 1\n}\n"
    );

    write_or_check_json(&path, &changed, false).expect("update fixture");
    write_or_check_json(&path, &changed, true).expect("updated fixture passes check");
    std::fs::remove_file(path).ok();
}
