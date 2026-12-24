use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::inspect::{inspect_file, FileInspectOptions, InspectError};

#[derive(Debug, Error)]
pub enum SidecarError {
    #[error(transparent)]
    Inspect(#[from] InspectError),
    #[error("读写 .chk 文件失败 {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error(".chk 内容格式非法: {0}")]
    InvalidFormat(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ChkManifest {
    pub file_name: String,
    pub byte_size: u64,
    pub line_count: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChkVerifyResult {
    pub valid: bool,
    pub chk_path: String,
    pub expected: ChkManifest,
    pub actual: ChkManifest,
    pub mismatches: Vec<String>,
}

pub fn default_chk_path(data_file: &Path) -> PathBuf {
    let mut name = data_file.as_os_str().to_os_string();
    name.push(".chk");
    PathBuf::from(name)
}

/// 为数据文件生成 `<file>.chk` 伴随校验文件（JSON 格式，含文件名、字节数、行数与 SHA-256）。
pub fn generate_chk_file(
    data_file: &Path,
    output_path: Option<&Path>,
) -> Result<(PathBuf, ChkManifest), SidecarError> {
    let report = inspect_file(data_file, &FileInspectOptions::default())?;
    let manifest = ChkManifest {
        file_name: report.file_name,
        byte_size: report.byte_size,
        line_count: report.line_count,
        sha256: report.sha256,
    };
    let target = output_path
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_chk_path(data_file));
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| SidecarError::InvalidFormat(e.to_string()))?;
    fs::write(&target, format!("{json}\n")).map_err(|source| SidecarError::Io {
        path: target.display().to_string(),
        source,
    })?;
    Ok((target, manifest))
}

/// 核验数据文件与其 `.chk` 伴随文件的 SHA-256、字节数及行数是否完全一致。
pub fn verify_chk_file(
    data_file: &Path,
    chk_file: Option<&Path>,
) -> Result<ChkVerifyResult, SidecarError> {
    let chk_path = chk_file
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_chk_path(data_file));
    let raw = fs::read_to_string(&chk_path).map_err(|source| SidecarError::Io {
        path: chk_path.display().to_string(),
        source,
    })?;
    let expected: ChkManifest =
        serde_json::from_str(&raw).map_err(|e| SidecarError::InvalidFormat(e.to_string()))?;

    let report = inspect_file(data_file, &FileInspectOptions::default())?;
    let actual = ChkManifest {
        file_name: report.file_name,
        byte_size: report.byte_size,
        line_count: report.line_count,
        sha256: report.sha256,
    };

    let mut mismatches = Vec::new();
    if expected.sha256 != actual.sha256 {
        mismatches.push(format!(
            "sha256 不一致: expected={}, actual={}",
            expected.sha256, actual.sha256
        ));
    }
    if expected.byte_size != actual.byte_size {
        mismatches.push(format!(
            "byteSize 不一致: expected={}, actual={}",
            expected.byte_size, actual.byte_size
        ));
    }
    if expected.line_count != actual.line_count {
        mismatches.push(format!(
            "lineCount 不一致: expected={}, actual={}",
            expected.line_count, actual.line_count
        ));
    }

    Ok(ChkVerifyResult {
        valid: mismatches.is_empty(),
        chk_path: chk_path.display().to_string(),
        expected,
        actual,
        mismatches,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use tempfile::tempdir;

    #[test]
    fn generates_and_verifies_chk_sidecar() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("orders.csv");
        fs::write(&data, "id,amt\n1,100\n2,200\n").unwrap();

        let (chk_path, manifest) = generate_chk_file(&data, None).unwrap();
        assert_eq!(manifest.line_count, 3);
        assert!(chk_path.exists());

        let verified = verify_chk_file(&data, None).unwrap();
        assert!(verified.valid);
        assert!(verified.mismatches.is_empty());

        let mut f = fs::OpenOptions::new().append(true).open(&data).unwrap();
        f.write_all(b"3,300\n").unwrap();

        let tampered = verify_chk_file(&data, None).unwrap();
        assert!(!tampered.valid);
        assert_eq!(tampered.mismatches.len(), 3);
    }
}
