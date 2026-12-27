use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use batch_toolkit_core::sidecar::{
    generate_chk_file_with_progress, validate_safe_file_name, verify_chk_file, ChkGenerateOptions,
    ChkManifest, CHECKSUM_SCOPE_RAW_OBJECT, CHECKSUM_TYPE_SHA256, SCHEMA_VERSION_INBOUND,
    SCHEMA_VERSION_OUTBOUND,
};
use serde_json::Value;

fn unique_temp_dir(label: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system clock after UNIX_EPOCH")
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "ottok-sidecar-contract-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn inbound_file_sidecar_manifest_v1_golden_wire_contract() {
    let dir = unique_temp_dir("inbound");
    let data_file = dir.join("orders_20261227.csv");
    fs::write(&data_file, b"id,amount\n1,100.00\n2,250.50\n").expect("write data file");

    let opts = ChkGenerateOptions {
        biz_date: Some("2026-12-27".to_string()),
        batch_no: Some("B20261227-001".to_string()),
        record_count: Some(3),
        tenant_id: Some("tenant-alpha".to_string()),
        file_group_code: Some("ORDERS_DAILY".to_string()),
        generated_at: Some("2026-12-27T02:00:00Z".to_string()),
        ..Default::default()
    };

    let (chk_path, manifest) = generate_chk_file_with_progress(&data_file, &opts, None, |_| {})
        .expect("generate inbound chk");
    assert_eq!(manifest.schema_version, SCHEMA_VERSION_INBOUND);
    assert_eq!(manifest.checksum_type, CHECKSUM_TYPE_SHA256);
    assert_eq!(manifest.checksum_scope, CHECKSUM_SCOPE_RAW_OBJECT);
    assert_eq!(manifest.file_name, "orders_20261227.csv");
    assert_eq!(manifest.size_bytes, 28);

    // Pin exact camelCase wire keys required by batch-platform file-sidecar-manifest-v1.
    let raw = fs::read_to_string(&chk_path).expect("read generated chk");
    let json: Value = serde_json::from_str(&raw).expect("valid JSON");
    assert_eq!(json["schemaVersion"], "file-sidecar-manifest-v1");
    assert_eq!(json["fileName"], "orders_20261227.csv");
    assert_eq!(json["sizeBytes"], 28);
    assert_eq!(json["checksumType"], "SHA-256");
    assert_eq!(json["checksumScope"], "RAW_OBJECT");
    assert_eq!(json["bizDate"], "2026-12-27");
    assert_eq!(json["batchNo"], "B20261227-001");
    assert_eq!(json["recordCount"], 3);
    assert_eq!(json["tenantId"], "tenant-alpha");
    assert_eq!(json["fileGroupCode"], "ORDERS_DAILY");
    assert_eq!(json["generatedAt"], "2026-12-27T02:00:00Z");
    assert_eq!(
        json["checksumValue"]
            .as_str()
            .expect("checksumValue string")
            .len(),
        64
    );

    // Round-trip verify passes on untouched file.
    let ok_res = verify_chk_file(&data_file, Some(&chk_path)).expect("verify chk");
    assert!(ok_res.valid, "expected untouched file to pass verification");

    // Tampered file MUST fail verification.
    fs::write(&data_file, b"id,amount\n1,999.99\n2,250.50\n").expect("tamper file");
    let bad_res = verify_chk_file(&data_file, Some(&chk_path)).expect("verify tampered chk");
    assert!(
        !bad_res.valid,
        "expected tampered file to fail verification"
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn outbound_dispatch_sidecar_manifest_v1_round_trip_and_path_guard() {
    let golden_outbound = r#"{
      "schemaVersion": "dispatch-sidecar-manifest-v1",
      "fileName": "settlement_out.dat",
      "sizeBytes": 12,
      "checksumType": "SHA-256",
      "checksumValue": "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    }"#;
    let parsed: ChkManifest =
        serde_json::from_str(golden_outbound).expect("parse outbound manifest");
    assert_eq!(parsed.schema_version, SCHEMA_VERSION_OUTBOUND);
    assert_eq!(parsed.checksum_scope, CHECKSUM_SCOPE_RAW_OBJECT);

    // Path traversal file names MUST be rejected by sidecar contract guard.
    assert!(validate_safe_file_name("../escape.csv").is_err());
    assert!(validate_safe_file_name("sub/escape.csv").is_err());
    assert!(validate_safe_file_name("normal_file.csv").is_ok());
}
