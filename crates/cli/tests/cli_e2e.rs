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

#[test]
fn end_to_end_v03_align_log_and_rename_cli() {
    let dir = tempdir().unwrap();

    // 1. Delimited align + column split
    let raw_csv = dir.path().join("raw.csv");
    let aligned_csv = dir.path().join("aligned.csv");
    let split_dir = dir.path().join("by_org");
    std::fs::write(&raw_csv, "org,id,note\nBJ,1\nSH,2,ok,extra\n").unwrap();

    let out = Command::new(ottok_bin())
        .args([
            "align",
            raw_csv.to_str().unwrap(),
            "-o",
            aligned_csv.to_str().unwrap(),
            "--columns",
            "3",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "align failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let align_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(align_json["paddedLines"], 1);
    assert_eq!(align_json["overflowFixedLines"], 1);

    let out = Command::new(ottok_bin())
        .args([
            "split-column",
            aligned_csv.to_str().unwrap(),
            "-o",
            split_dir.to_str().unwrap(),
            "--column",
            "1",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    let split_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(split_json["groupCount"], 2);

    // 2. Log analyze + time slice + trace extract
    let log_file = dir.path().join("app.log");
    let slice_out = dir.path().join("slice.log");
    let trace_out = dir.path().join("trace.log");
    std::fs::write(
        &log_file,
        "2026-12-26 02:10:01 INFO [main] traceId=T1 start\n\
         2026-12-26 02:11:02 ERROR [w1] traceId=T2 failed\n\
         java.lang.RuntimeException: boom\n    at App.main(App.java:10)\n",
    )
    .unwrap();

    let out = Command::new(ottok_bin())
        .args(["log-analyze", log_file.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let log_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(log_json["errorEvents"], 1);

    let out = Command::new(ottok_bin())
        .args([
            "log-slice",
            log_file.to_str().unwrap(),
            "-o",
            slice_out.to_str().unwrap(),
            "--start",
            "2026-12-26 02:11:00",
            "--end",
            "2026-12-26 02:11:59",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    let out = Command::new(ottok_bin())
        .args([
            "log-trace",
            log_file.to_str().unwrap(),
            "-o",
            trace_out.to_str().unwrap(),
            "--keywords",
            "T2",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(
        std::fs::read_to_string(&trace_out)
            .unwrap()
            .contains("App.java:10")
    );

    // 3. Batch rename dry-run + apply
    let rename_dir = dir.path().join("ren");
    std::fs::create_dir_all(&rename_dir).unwrap();
    std::fs::write(rename_dir.join("a.txt"), "1").unwrap();
    let out = Command::new(ottok_bin())
        .args([
            "rename",
            rename_dir.to_str().unwrap(),
            "--prefix",
            "PAY_",
            "--apply",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert!(rename_dir.join("PAY_a.txt").exists());

    // 4. JSONL <-> CSV + no-newline .bin <-> CSV + hex-preview
    let jsonl = dir.path().join("items.jsonl");
    let csv_from_json = dir.path().join("items.csv");
    let jsonl_back = dir.path().join("items_back.jsonl");
    let bin_file = dir.path().join("items.bin");
    std::fs::write(&jsonl, "{\"id\":1,\"meta\":{\"k\":\"v\"}}\n").unwrap();

    let out = Command::new(ottok_bin())
        .args([
            "json-to-csv",
            jsonl.to_str().unwrap(),
            "-o",
            csv_from_json.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    let out = Command::new(ottok_bin())
        .args([
            "csv-to-json",
            csv_from_json.to_str().unwrap(),
            "-o",
            jsonl_back.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success());

    let fields_json = r#"[{"name":"id","width":4,"align":"RIGHT","padChar":"0"},{"name":"k","width":4,"align":"LEFT","padChar":" "}]"#;
    let out = Command::new(ottok_bin())
        .args([
            "bin-convert",
            csv_from_json.to_str().unwrap(),
            "-o",
            bin_file.to_str().unwrap(),
            "--direction",
            "DELIMITED_TO_BIN",
            "--fields-json",
            fields_json,
            "--has-header",
        ])
        .output()
        .unwrap();
    assert!(out.status.success());
    assert_eq!(std::fs::metadata(&bin_file).unwrap().len(), 8);

    let out = Command::new(ottok_bin())
        .args(["hex-preview", bin_file.to_str().unwrap(), "--bytes", "16"])
        .output()
        .unwrap();
    assert!(out.status.success());
}
