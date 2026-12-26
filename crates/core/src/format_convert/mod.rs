//! 格式流式互转与二进制十六进制预览引擎（O(单行/单记录) 恒定内存）。

use serde::{Deserialize, Serialize};

use crate::align::{ByteWidthEncoding, FixedFieldSpec};

mod bin_hex;
mod json_csv;

pub use bin_hex::{convert_bin_fixed_with_progress, preview_hex_dump};
pub use json_csv::{csv_to_json_with_progress, json_to_csv_with_progress};

const IO_BUF_CAPACITY: usize = 256 * 1024;

/// JSON / JSONL → CSV 转换配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonToCsvOptions {
    #[serde(default = "default_comma")]
    pub delimiter: char,
    /// 可选：指定输出列顺序；留空时自动扫描前 `infer_rows` 条记录汇总列头。
    #[serde(default)]
    pub columns: Vec<String>,
    /// 自动推断列头时的采样记录数（默认 2000）。
    #[serde(default = "default_infer_rows")]
    pub infer_rows: usize,
    #[serde(default = "default_true")]
    pub flatten_nested: bool,
    #[serde(default = "default_true")]
    pub write_header: bool,
}

fn default_comma() -> char {
    ','
}
fn default_infer_rows() -> usize {
    2000
}
fn default_true() -> bool {
    true
}

/// JSON / JSONL → CSV 转换报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonToCsvReport {
    pub source_path: String,
    pub output_path: String,
    pub detected_format: String,
    pub columns: Vec<String>,
    pub written_rows: u64,
    pub skipped_lines: u64,
    pub elapsed_ms: u64,
}

/// CSV / 分隔符 → JSONL / JSON 数组转换配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvToJsonOptions {
    #[serde(default = "default_comma")]
    pub delimiter: char,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// true 输出 JSON 数组 `[...]`，false 输出每行一个对象的 JSONL（大文件推荐）。
    #[serde(default)]
    pub output_array: bool,
    /// 是否将数字/布尔/空值自动转为对应 JSON 原生类型。
    #[serde(default = "default_true")]
    pub infer_types: bool,
}

/// CSV → JSON 转换报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvToJsonReport {
    pub source_path: String,
    pub output_path: String,
    pub output_format: String,
    pub written_records: u64,
    pub elapsed_ms: u64,
}

/// 无换行纯定长 `.bin` / `.dat` 互转方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum BinFixedDirection {
    /// 无换行定长 `.bin` → 分隔符文本
    BinToDelimited,
    /// 分隔符文本 → 无换行定长 `.bin`
    DelimitedToBin,
}

/// 无换行纯定长 `.bin` 互转配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinFixedConvertOptions {
    pub direction: BinFixedDirection,
    pub fields: Vec<FixedFieldSpec>,
    #[serde(default = "default_comma")]
    pub delimiter: char,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default = "default_true")]
    pub csv_quoted: bool,
    #[serde(default)]
    pub has_header: bool,
    #[serde(default = "default_true")]
    pub trim_padding: bool,
}

/// 无换行纯定长 `.bin` 互转报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BinFixedConvertReport {
    pub source_path: String,
    pub output_path: String,
    pub record_byte_width: usize,
    pub processed_records: u64,
    pub trailing_partial_bytes: usize,
    pub truncated_fields: u64,
    pub elapsed_ms: u64,
}

/// 十六进制预览单行（每行 16 字节）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexDumpRow {
    pub offset: u64,
    pub offset_hex: String,
    pub hex_bytes: String,
    pub ascii_preview: String,
}

/// 十六进制 Hex 预览报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HexDumpReport {
    pub path: String,
    pub file_size_bytes: u64,
    pub start_offset: u64,
    pub bytes_read: usize,
    pub magic_hint: String,
    pub rows: Vec<HexDumpRow>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::align::FixedAlignSide;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn converts_jsonl_and_csv_roundtrip_with_nested_flatten() {
        let dir = tempdir().unwrap();
        let jsonl = dir.path().join("in.jsonl");
        let csv = dir.path().join("mid.csv");
        let back = dir.path().join("out.jsonl");
        fs::write(
            &jsonl,
            "{\"id\":1,\"user\":{\"name\":\"张三\"},\"ok\":true}\n\
             {\"id\":2,\"user\":{\"name\":\"李四\"},\"ok\":false}\n",
        )
        .unwrap();

        let r1 = json_to_csv_with_progress(
            &jsonl,
            &csv,
            &JsonToCsvOptions {
                delimiter: ',',
                columns: vec![],
                infer_rows: 100,
                flatten_nested: true,
                write_header: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.written_rows, 2);
        assert_eq!(r1.columns, vec!["id", "ok", "user.name"]);
        assert!(fs::read_to_string(&csv).unwrap().contains("1,true,张三"));

        let r2 = csv_to_json_with_progress(
            &csv,
            &back,
            &CsvToJsonOptions {
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                output_array: false,
                infer_types: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r2.written_records, 2);
        let back_txt = fs::read_to_string(&back).unwrap();
        assert!(back_txt.contains("\"id\":1"));
        assert!(back_txt.contains("\"ok\":true"));
    }

    #[test]
    fn converts_no_newline_bin_fixed_and_previews_hex() {
        let dir = tempdir().unwrap();
        let csv = dir.path().join("pay.csv");
        let bin = dir.path().join("pay.bin");
        let back = dir.path().join("pay_back.csv");
        fs::write(&csv, "name,amt\n张三,120\n王五,9\n").unwrap();

        let fields = vec![
            FixedFieldSpec {
                name: "name".to_string(),
                width: 6,
                align: FixedAlignSide::Left,
                pad_char: ' ',
            },
            FixedFieldSpec {
                name: "amt".to_string(),
                width: 6,
                align: FixedAlignSide::Right,
                pad_char: '0',
            },
        ];

        let r1 = convert_bin_fixed_with_progress(
            &csv,
            &bin,
            &BinFixedConvertOptions {
                direction: BinFixedDirection::DelimitedToBin,
                fields: fields.clone(),
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: true,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.processed_records, 2);
        assert_eq!(r1.record_byte_width, 12);
        // 严格无换行符：2 条 × 12 字节 = 24 字节
        assert_eq!(fs::metadata(&bin).unwrap().len(), 24);

        let hex = preview_hex_dump(&bin, 0, 64).unwrap();
        assert_eq!(hex.bytes_read, 24);
        assert_eq!(hex.rows.len(), 2);

        let r2 = convert_bin_fixed_with_progress(
            &bin,
            &back,
            &BinFixedConvertOptions {
                direction: BinFixedDirection::BinToDelimited,
                fields,
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: true,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r2.processed_records, 2);
        assert_eq!(r2.trailing_partial_bytes, 0);
        assert_eq!(
            fs::read_to_string(&back).unwrap(),
            "name,amt\n张三,120\n王五,9\n"
        );
    }
}
