use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::inspect::InspectError;
use crate::sidecar::default_chk_path;

/// 嗅探最大读取字节数（64 KiB），确保百 GB 文件也能在 1ms 内完成嗅探。
const SNIFF_MAX_BYTES: usize = 64 * 1024;
const CANDIDATE_DELIMITERS: [char; 4] = [',', '|', '\t', ';'];

/// 文件换行符风格。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum LineEndingStyle {
    Lf,
    Crlf,
    Mixed,
    None,
}

/// 智能文件嗅探结果（借鉴 DevToys Smart Detection 与 qsv sniff）。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FileSniffResult {
    pub file_name: String,
    pub byte_size: u64,
    pub is_chk_file: bool,
    pub paired_chk_path: Option<String>,
    pub paired_data_path: Option<String>,
    pub has_utf8_bom: bool,
    pub line_ending: LineEndingStyle,
    pub suggested_delimiter: Option<char>,
    pub suggested_fixed_byte_width: Option<usize>,
    pub estimated_columns: Option<usize>,
    pub sample_lines: usize,
}

/// 毫秒级嗅探文件头部（最多 64 KiB），自动推断分隔符、定长宽度、BOM、换行符及配对 `.chk` 文件。
pub fn sniff_file(path: &Path) -> Result<FileSniffResult, InspectError> {
    if path.is_dir() {
        return Err(InspectError::InvalidOption(format!(
            "所选路径是文件夹而非单个文件：{}",
            path.display()
        )));
    }
    let mut file = File::open(path).map_err(|source| InspectError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let byte_size = file
        .metadata()
        .map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?
        .len();

    let mut head = vec![0u8; SNIFF_MAX_BYTES.min(byte_size as usize)];
    let mut read_total = 0usize;
    while read_total < head.len() {
        let n = file
            .read(&mut head[read_total..])
            .map_err(|source| InspectError::Io {
                path: path.display().to_string(),
                source,
            })?;
        if n == 0 {
            break;
        }
        read_total += n;
    }
    head.truncate(read_total);

    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let is_chk_file = file_name.to_ascii_lowercase().ends_with(".chk");

    let (paired_chk_path, paired_data_path) = if is_chk_file {
        let data_candidate = strip_chk_suffix(path);
        let paired_data = data_candidate
            .filter(|p| p.exists())
            .map(|p| p.display().to_string());
        (Some(path.display().to_string()), paired_data)
    } else {
        let chk_candidate = default_chk_path(path);
        let paired_chk = chk_candidate
            .exists()
            .then(|| chk_candidate.display().to_string());
        (paired_chk, None)
    };

    let has_utf8_bom = head.starts_with(&[0xEF, 0xBB, 0xBF]);
    let slice = if has_utf8_bom { &head[3..] } else { &head[..] };

    // 按换行切分前若干完整行（若截断在 64 KiB 处，丢弃可能不完整的最后一行）
    let mut raw_lines: Vec<&[u8]> = Vec::new();
    let mut lf_count = 0usize;
    let mut crlf_count = 0usize;
    let mut start = 0usize;
    for (idx, &b) in slice.iter().enumerate() {
        if b == b'\n' {
            if idx > start && slice[idx - 1] == b'\r' {
                crlf_count += 1;
                raw_lines.push(&slice[start..idx - 1]);
            } else {
                lf_count += 1;
                raw_lines.push(&slice[start..idx]);
            }
            start = idx + 1;
        }
    }
    if start < slice.len() && (read_total as u64) == byte_size {
        raw_lines.push(&slice[start..]);
    }

    let line_ending = match (lf_count > 0, crlf_count > 0) {
        (true, true) => LineEndingStyle::Mixed,
        (true, false) => LineEndingStyle::Lf,
        (false, true) => LineEndingStyle::Crlf,
        (false, false) => LineEndingStyle::None,
    };

    let non_empty: Vec<&[u8]> = raw_lines
        .into_iter()
        .filter(|line| !line.is_empty())
        .take(50)
        .collect();
    let sample_lines = non_empty.len();

    let (suggested_delimiter, estimated_columns) = if is_chk_file {
        (None, None)
    } else {
        detect_delimiter(&non_empty)
    };

    // 若未检测到明显分隔符且所有采样非空行字节宽一致，则推断为定长文件
    let suggested_fixed_byte_width =
        if !is_chk_file && suggested_delimiter.is_none() && sample_lines >= 2 {
            let first_len = non_empty[0].len();
            if first_len > 0 && non_empty.iter().all(|line| line.len() == first_len) {
                Some(first_len)
            } else {
                None
            }
        } else {
            None
        };

    Ok(FileSniffResult {
        file_name,
        byte_size,
        is_chk_file,
        paired_chk_path,
        paired_data_path,
        has_utf8_bom,
        line_ending,
        suggested_delimiter,
        suggested_fixed_byte_width,
        estimated_columns,
        sample_lines,
    })
}

fn strip_chk_suffix(path: &Path) -> Option<PathBuf> {
    let raw = path.to_string_lossy();
    if raw.len() > 4 && raw[raw.len() - 4..].eq_ignore_ascii_case(".chk") {
        Some(PathBuf::from(&raw[..raw.len() - 4]))
    } else {
        None
    }
}

fn detect_delimiter(lines: &[&[u8]]) -> (Option<char>, Option<usize>) {
    let text_lines: Vec<std::borrow::Cow<'_, str>> = lines
        .iter()
        .map(|b| match std::str::from_utf8(b) {
            Ok(s) => std::borrow::Cow::Borrowed(s),
            Err(_) => encoding_rs::GB18030.decode_without_bom_handling(b).0,
        })
        .collect();
    if text_lines.is_empty() {
        return (None, None);
    }

    let mut best: Option<(char, usize, usize)> = None;
    for delim in CANDIDATE_DELIMITERS {
        let counts: Vec<usize> = text_lines
            .iter()
            .map(|line| crate::inspect::count_delimited_fields(line.as_ref(), delim, true))
            .collect();
        let first = counts[0];
        if first < 2 {
            continue;
        }
        let consistent = counts.iter().filter(|&&c| c == first).count();
        // 至少 80% 采样行列数一致才采信该分隔符
        if consistent * 5 >= counts.len() * 4 {
            let score = consistent * 100 + first;
            if best.is_none_or(|(_, _, prev_score)| score > prev_score) {
                best = Some((delim, first, score));
            }
        }
    }

    match best {
        Some((delim, cols, _)) => (Some(delim), Some(cols)),
        None => (None, None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn sniffs_csv_with_bom_crlf_and_paired_chk() {
        let dir = tempdir().unwrap();
        let data = dir.path().join("settle.csv");
        let chk = dir.path().join("settle.csv.chk");
        let mut content = Vec::from([0xEF, 0xBB, 0xBF]);
        content.extend_from_slice(b"id|name|amt\r\n1|alice|100\r\n2|bob|200\r\n");
        fs::write(&data, content).unwrap();
        fs::write(&chk, "{}").unwrap();

        let res = sniff_file(&data).unwrap();
        assert!(!res.is_chk_file);
        assert!(res.has_utf8_bom);
        assert_eq!(res.line_ending, LineEndingStyle::Crlf);
        assert_eq!(res.suggested_delimiter, Some('|'));
        assert_eq!(res.estimated_columns, Some(3));
        assert_eq!(
            res.paired_chk_path.as_deref(),
            Some(chk.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn sniffs_fixed_width_and_chk_file() {
        let dir = tempdir().unwrap();
        let fixed = dir.path().join("fixed.dat");
        fs::write(&fixed, "0001ALICE00100\n0002BOB  00200\n0003CINDY00300\n").unwrap();

        let res = sniff_file(&fixed).unwrap();
        assert_eq!(res.suggested_delimiter, None);
        assert_eq!(res.suggested_fixed_byte_width, Some(14));
        assert_eq!(res.line_ending, LineEndingStyle::Lf);

        let chk = dir.path().join("fixed.dat.chk");
        fs::write(&chk, "{}").unwrap();
        let chk_res = sniff_file(&chk).unwrap();
        assert!(chk_res.is_chk_file);
        assert_eq!(
            chk_res.paired_data_path.as_deref(),
            Some(fixed.to_string_lossy().as_ref())
        );
    }

    #[test]
    fn sniffs_gb18030_crlf_chinese_csv_delimiter_and_columns() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("gbk.csv");
        let (encoded, _, _) = encoding_rs::GB18030.encode(
            "交易号,姓名,手机号,金额,备注\r\nTX001,张三丰,13812345678,100.50,正常入账\r\nTX002,李四,13912345678,200.00,退款\r\n",
        );
        fs::write(&file, encoded).unwrap();

        let res = sniff_file(&file).unwrap();
        assert!(!res.has_utf8_bom);
        assert_eq!(res.line_ending, LineEndingStyle::Crlf);
        assert_eq!(res.suggested_delimiter, Some(','));
        assert_eq!(res.estimated_columns, Some(5));
    }
}
