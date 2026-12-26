//! 分隔符列数对齐、定长字节宽对齐/互转与按列拆分流式引擎（O(单行) 恒定内存）。

use encoding_rs::GB18030;
use serde::{Deserialize, Serialize};

use crate::inspect::LineIssue;

mod delimited;
mod fixed_width;
mod split_col;

pub use delimited::align_delimited_file_with_progress;
pub use fixed_width::{
    check_or_align_fixed_width_with_progress, convert_fixed_delimited_with_progress,
};
pub use split_col::split_by_column_with_progress;

const IO_BUF_CAPACITY: usize = 256 * 1024;
const DEFAULT_MAX_OPEN_WRITERS: usize = 64;

/// 多列处理策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum OverflowPolicy {
    /// 截断超出目标列数的尾部列。
    Truncate,
    /// 将多余列用分隔符拼回最后一列，保留完整数据。
    MergeLast,
}

/// 分隔符列数对齐配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelimitedAlignOptions {
    pub delimiter: char,
    pub expected_columns: usize,
    #[serde(default)]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub keep_header: bool,
    /// 缺列时的填充值，默认为空字符串（即仅补分隔符）。
    #[serde(default)]
    pub pad_value: String,
    #[serde(default = "default_overflow_policy")]
    pub overflow_policy: OverflowPolicy,
}

fn default_true() -> bool {
    true
}

fn default_overflow_policy() -> OverflowPolicy {
    OverflowPolicy::MergeLast
}

/// 分隔符列数对齐报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DelimitedAlignReport {
    pub source_path: String,
    pub output_path: String,
    pub total_lines: u64,
    pub unchanged_lines: u64,
    pub padded_lines: u64,
    pub overflow_fixed_lines: u64,
    pub invalid_utf8_lines: u64,
    pub elapsed_ms: u64,
}

/// 定长字段字节宽计算编码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ByteWidthEncoding {
    /// UTF-8 字节宽（中文 3 字节，ASCII 1 字节）。
    #[default]
    Utf8,
    /// GBK / GB18030 字节宽（中文 2 字节，ASCII 1 字节，银行/核心批处理主流）。
    Gbk,
}

/// 定长字段对齐方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FixedAlignSide {
    /// 左对齐（右侧补齐填充字符，常用于文本/账号）。
    #[default]
    Left,
    /// 右对齐（左侧补齐填充字符，常用于金额/序号补零）。
    Right,
}

/// 单个定长字段规格。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedFieldSpec {
    pub name: String,
    /// 字段目标字节宽度（必须 > 0）。
    pub width: usize,
    #[serde(default)]
    pub align: FixedAlignSide,
    /// 填充单字节 ASCII 字符（默认空格 `' '`；金额字段常用 `'0'`）。
    #[serde(default = "default_pad_char")]
    pub pad_char: char,
}

fn default_pad_char() -> char {
    ' '
}

/// 定长文件检测与对齐配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedWidthOptions {
    pub fields: Vec<FixedFieldSpec>,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default)]
    pub truncate_overflow: bool,
    #[serde(default = "default_max_issues")]
    pub max_issues: usize,
}

fn default_max_issues() -> usize {
    50
}

/// 定长文件检测/对齐报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedWidthReport {
    pub source_path: String,
    pub output_path: Option<String>,
    pub expected_line_bytes: usize,
    pub total_lines: u64,
    pub valid_lines: u64,
    pub short_lines: u64,
    pub long_lines: u64,
    pub fixed_lines: u64,
    pub issues: Vec<LineIssue>,
    pub elapsed_ms: u64,
}

/// 定长 ↔ 分隔符互转方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FixedConvertDirection {
    /// 定长 → 分隔符（逐列按字节宽切分并去除填充）。
    FixedToDelimited,
    /// 分隔符 → 定长（逐列按字段定义补齐/截断）。
    DelimitedToFixed,
}

/// 定长与分隔符互转配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedConvertOptions {
    pub direction: FixedConvertDirection,
    pub fields: Vec<FixedFieldSpec>,
    pub delimiter: char,
    #[serde(default)]
    pub encoding: ByteWidthEncoding,
    #[serde(default)]
    pub csv_quoted: bool,
    /// FixedToDelimited 时是否首行输出字段名表头；DelimitedToFixed 时是否跳过源表头。
    #[serde(default)]
    pub has_header: bool,
    #[serde(default = "default_true")]
    pub trim_padding: bool,
}

/// 定长与分隔符互转报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedConvertReport {
    pub source_path: String,
    pub output_path: String,
    pub processed_lines: u64,
    pub truncated_fields: u64,
    pub elapsed_ms: u64,
}

/// 按列值分组拆分配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitOptions {
    pub delimiter: char,
    /// 1-based 分组列序号。
    pub column_index: usize,
    #[serde(default)]
    pub csv_quoted: bool,
    #[serde(default = "default_true")]
    pub has_header: bool,
    /// 输出文件名前缀（如 `split_`）。
    #[serde(default = "default_split_prefix")]
    pub file_prefix: String,
    /// 最大同时打开的文件句柄数（默认 64）。
    #[serde(default = "default_max_writers")]
    pub max_open_files: usize,
}

fn default_split_prefix() -> String {
    "part_".to_string()
}

fn default_max_writers() -> usize {
    DEFAULT_MAX_OPEN_WRITERS
}

/// 单个按列分组产出文件信息。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitGroup {
    pub key: String,
    pub path: String,
    pub lines: u64,
}

/// 按列值分组拆分报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ColumnSplitReport {
    pub source_path: String,
    pub output_dir: String,
    pub total_data_lines: u64,
    pub group_count: usize,
    pub groups: Vec<ColumnSplitGroup>,
    pub elapsed_ms: u64,
}

fn trim_line_ending(raw: &[u8]) -> &[u8] {
    let mut end = raw.len();
    if end > 0 && raw[end - 1] == b'\n' {
        end -= 1;
    }
    if end > 0 && raw[end - 1] == b'\r' {
        end -= 1;
    }
    &raw[..end]
}

fn pad_byte_of(spec: &FixedFieldSpec) -> u8 {
    if spec.pad_char.is_ascii() {
        spec.pad_char as u8
    } else {
        b' '
    }
}

/// 按指定编码计算字符切片并安全截断到不超过 `max_bytes`，绝不切碎多字节字符。
fn encode_and_fit_field(
    value: &str,
    spec: &FixedFieldSpec,
    encoding: ByteWidthEncoding,
) -> (Vec<u8>, bool) {
    let pad_byte = pad_byte_of(spec);
    let mut encoded = Vec::with_capacity(spec.width);
    let mut truncated = false;

    for ch in value.chars() {
        let mut utf8_buf = [0u8; 4];
        let ch_str = ch.encode_utf8(&mut utf8_buf);
        let bytes: Vec<u8> = match encoding {
            ByteWidthEncoding::Utf8 => ch_str.as_bytes().to_vec(),
            ByteWidthEncoding::Gbk => {
                let (cow, _, _) = GB18030.encode(ch_str);
                cow.into_owned()
            }
        };
        if encoded.len() + bytes.len() > spec.width {
            truncated = true;
            break;
        }
        encoded.extend_from_slice(&bytes);
    }

    if encoded.len() < spec.width {
        let missing = spec.width - encoded.len();
        match spec.align {
            FixedAlignSide::Left => {
                encoded.resize(spec.width, pad_byte);
            }
            FixedAlignSide::Right => {
                let mut padded = Vec::with_capacity(spec.width);
                padded.resize(missing, pad_byte);
                padded.extend_from_slice(&encoded);
                encoded = padded;
            }
        }
    }

    (encoded, truncated)
}

fn decode_bytes_for_encoding(bytes: &[u8], encoding: ByteWidthEncoding) -> String {
    match encoding {
        ByteWidthEncoding::Utf8 => String::from_utf8_lossy(bytes).into_owned(),
        ByteWidthEncoding::Gbk => {
            let (cow, _, _) = GB18030.decode(bytes);
            cow.into_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn aligns_delimited_short_and_overflow_rows() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let out = dir.path().join("aligned.csv");
        fs::write(&src, "a,b,c\n1,2\n1,2,3\n1,2,3,4,5\n").unwrap();

        let report = align_delimited_file_with_progress(
            &src,
            &out,
            &DelimitedAlignOptions {
                delimiter: ',',
                expected_columns: 3,
                csv_quoted: true,
                keep_header: true,
                pad_value: String::new(),
                overflow_policy: OverflowPolicy::MergeLast,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.total_lines, 4);
        assert_eq!(report.padded_lines, 1);
        assert_eq!(report.overflow_fixed_lines, 1);
        let result = fs::read_to_string(&out).unwrap();
        assert_eq!(result, "a,b,c\n1,2,\n1,2,3\n1,2,\"3,4,5\"\n");
    }

    #[test]
    fn converts_fixed_width_with_gbk_byte_widths() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("delim.txt");
        let fixed = dir.path().join("fixed.dat");
        let back = dir.path().join("back.csv");
        fs::write(&src, "张三|120\n李四王五|9\n").unwrap();

        let fields = vec![
            FixedFieldSpec {
                name: "name".to_string(),
                width: 6, // GBK 最多 3 个汉字（6 字节）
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

        let r1 = convert_fixed_delimited_with_progress(
            &src,
            &fixed,
            &FixedConvertOptions {
                direction: FixedConvertDirection::DelimitedToFixed,
                fields: fields.clone(),
                delimiter: '|',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: false,
                has_header: false,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(r1.processed_lines, 2);
        assert_eq!(r1.truncated_fields, 1); // 李四王五(8B) -> 李四王(6B)

        // 检测定长字节宽度（每行严格 12 字节）
        let check = check_or_align_fixed_width_with_progress(
            &fixed,
            None,
            &FixedWidthOptions {
                fields: fields.clone(),
                encoding: ByteWidthEncoding::Gbk,
                truncate_overflow: false,
                max_issues: 10,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(check.expected_line_bytes, 12);
        assert_eq!(check.valid_lines, 2);
        assert_eq!(check.short_lines, 0);

        // 转回分隔符
        convert_fixed_delimited_with_progress(
            &fixed,
            &back,
            &FixedConvertOptions {
                direction: FixedConvertDirection::FixedToDelimited,
                fields,
                delimiter: ',',
                encoding: ByteWidthEncoding::Gbk,
                csv_quoted: false,
                has_header: true,
                trim_padding: true,
            },
            None,
            |_| {},
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(&back).unwrap(),
            "name,amt\n张三,120\n李四王,9\n"
        );
    }

    #[test]
    fn splits_file_by_column_preserving_header() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("orders.csv");
        let out_dir = dir.path().join("groups");
        fs::write(&src, "org,id\nBJ,1\nSH,2\nBJ,3\n").unwrap();

        let report = split_by_column_with_progress(
            &src,
            &out_dir,
            &ColumnSplitOptions {
                delimiter: ',',
                column_index: 1,
                csv_quoted: false,
                has_header: true,
                file_prefix: "org_".to_string(),
                max_open_files: 4,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.group_count, 2);
        assert_eq!(report.total_data_lines, 3);
        assert_eq!(
            fs::read_to_string(out_dir.join("org_BJ.csv")).unwrap(),
            "org,id\nBJ,1\nBJ,3\n"
        );
    }

    #[test]
    fn splits_chinese_column_values_without_collision() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("cities.csv");
        let out_dir = dir.path().join("by_city");
        fs::write(&src, "id,city\n1,北京\n2,上海\n3,北京\n").unwrap();

        let report = split_by_column_with_progress(
            &src,
            &out_dir,
            &ColumnSplitOptions {
                delimiter: ',',
                column_index: 2,
                csv_quoted: false,
                has_header: true,
                file_prefix: "part_".to_string(),
                max_open_files: 8,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.group_count, 2);
        let bj = report.groups.iter().find(|g| g.key == "北京").unwrap();
        let sh = report.groups.iter().find(|g| g.key == "上海").unwrap();
        assert_ne!(bj.path, sh.path);
        assert_eq!(bj.lines, 2);
        assert_eq!(sh.lines, 1);
        assert_eq!(
            fs::read_to_string(&bj.path).unwrap(),
            "id,city\n1,北京\n3,北京\n"
        );
        assert_eq!(fs::read_to_string(&sh.path).unwrap(), "id,city\n2,上海\n");
    }

    #[test]
    fn splits_adversarial_keys_empty_and_case_collisions_into_unique_files() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("adv.csv");
        // 北京 的 8 位摘要恰为 g_68c77e15；同时混合真实空值、字面量 _EMPTY_、大小写冲突 Abc/abc
        fs::write(
            &src,
            "id,tag\n1,北京\n2,g_68c77e15\n3,\n4,_EMPTY_\n5,Abc\n6,abc\n",
        )
        .unwrap();
        let out_dir = dir.path().join("groups");

        let report = split_by_column_with_progress(
            &src,
            &out_dir,
            &ColumnSplitOptions {
                column_index: 2,
                delimiter: ',',
                csv_quoted: true,
                has_header: true,
                file_prefix: "part_".to_string(),
                max_open_files: 16,
            },
            None,
            |_| {},
        )
        .unwrap();

        assert_eq!(report.group_count, 6);
        assert_eq!(report.total_data_lines, 6);
        let lower_paths: std::collections::HashSet<String> = report
            .groups
            .iter()
            .map(|g| g.path.to_lowercase())
            .collect();
        assert_eq!(lower_paths.len(), 6);
        for g in &report.groups {
            assert_eq!(g.lines, 1);
            let text = fs::read_to_string(&g.path).unwrap();
            assert_eq!(text.lines().count(), 2); // 1 header + 1 data row
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_hardlinked_preexisting_group_outputs_without_corruption() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("ab.csv");
        fs::write(&src, "id,grp\n1,A\n2,B\n").unwrap();

        let out_dir = dir.path().join("out");
        fs::create_dir_all(&out_dir).unwrap();
        let pa = out_dir.join("part_A.csv");
        let pb = out_dir.join("part_B.csv");
        fs::write(&pa, "PREEXISTING_A\n").unwrap();
        if fs::hard_link(&pa, &pb).is_ok() {
            let err = split_by_column_with_progress(
                &src,
                &out_dir,
                &ColumnSplitOptions {
                    column_index: 2,
                    delimiter: ',',
                    csv_quoted: true,
                    has_header: true,
                    file_prefix: "part_".to_string(),
                    max_open_files: 8,
                },
                None,
                |_| {},
            )
            .unwrap_err();
            assert!(err.to_string().contains("冲突"));
            assert_eq!(fs::read_to_string(&pa).unwrap(), "PREEXISTING_A\n");
        }
    }
}
