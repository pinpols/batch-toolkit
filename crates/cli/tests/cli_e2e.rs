use std::process::Command;

use tempfile::tempdir;

fn ottok_bin() -> &'static str {
    env!("CARGO_BIN_EXE_ottok")
}

#[test]
fn end_to_end_cli_pipeline_across_six_modules() {
    let dir = tempdir().unwrap();
    let mock_csv = dir.path().join("orders.csv");
    let clean_csv = dir.path().join("orders.clean.csv");
    let bad_csv = dir.path().join("orders.bad.csv");
    let masked_csv = dir.path().join("orders.masked.csv");

    // 1. Mock generate 40 rows with bad row every 20 rows + auto .chk
    let out = Command::new(ottok_bin())
        .args([
            "mock",
            "--output",
            mock_csv.to_str().unwrap(),
            "--rows",
            "40",
            "--bad-every",
            "20",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "mock failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );

    // 2. Verify .chk passes (exit 0)
    let out = Command::new(ottok_bin())
        .args(["chk-verify", mock_csv.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    // 3. Sniff detects delimiter ',' and paired .chk
    let out = Command::new(ottok_bin())
        .args(["sniff", mock_csv.to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let sniff_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(sniff_json["suggestedDelimiter"], ",");
    assert!(sniff_json["pairedChkPath"].is_string());

    // 4. Inspect detects injected bad rows -> exit code 1
    let out = Command::new(ottok_bin())
        .args(["inspect", mock_csv.to_str().unwrap(), "--delimiter", ","])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));

    // 5. Clean separates clean and bad rows
    let out = Command::new(ottok_bin())
        .args([
            "clean",
            mock_csv.to_str().unwrap(),
            "--clean-out",
            clean_csv.to_str().unwrap(),
            "--bad-out",
            bad_csv.to_str().unwrap(),
            "--delimiter",
            ",",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    // 6. Re-inspect cleaned file -> healthy (exit 0)
    let out = Command::new(ottok_bin())
        .args(["inspect", clean_csv.to_str().unwrap(), "--delimiter", ","])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    // 7. Mask account_no column (index 2)
    let out = Command::new(ottok_bin())
        .args([
            "mask",
            clean_csv.to_str().unwrap(),
            "--output",
            masked_csv.to_str().unwrap(),
            "--rules",
            "2:BANK_CARD",
            "--generate-chk",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));

    // 8. Reconcile clean vs masked -> detects differences (exit 1)
    let out = Command::new(ottok_bin())
        .args([
            "reconcile",
            clean_csv.to_str().unwrap(),
            masked_csv.to_str().unwrap(),
            "--key-col",
            "0",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(1));

    // 9. Tail preview
    let out = Command::new(ottok_bin())
        .args([
            "preview",
            clean_csv.to_str().unwrap(),
            "--limit",
            "5",
            "--tail",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0));
    let preview_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(preview_json["lines"].as_array().unwrap().len(), 5);
}
