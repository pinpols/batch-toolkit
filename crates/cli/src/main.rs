use std::path::PathBuf;
use std::process::ExitCode;

use batch_toolkit_core::{
    align_delimited_file_with_progress, analyze_log_with_progress,
    check_or_align_fixed_width_with_progress, clean_file_with_progress,
    compress_gzip_with_progress, convert_bin_fixed_with_progress,
    convert_fixed_delimited_with_progress, csv_to_json_with_progress,
    decompress_gzip_with_progress, detect_encoding, execute_batch_rename,
    extract_log_trace_with_progress, generate_chk_file_with_progress,
    generate_mock_file_with_progress, inspect_directory_with_progress, inspect_file,
    inspect_gzip_with_progress, inspect_jsonl_with_progress, json_to_csv_with_progress,
    mask_file_with_progress, merge_files_with_progress, normalize_file_with_progress,
    preview_batch_rename, preview_hex_dump, preview_lines, preview_tail,
    profile_file_with_progress, reconcile_files_with_progress, run_recipe_with_progress,
    search_file_with_progress, slice_log_by_time_with_progress, sniff_file,
    split_by_column_with_progress, split_file_with_progress, transcode_file_with_progress,
    validate_rules_with_progress, validate_with_schema_with_progress, verify_chk_file,
    verify_directory_chk, BatchRenameOptions, BinFixedConvertOptions, BinFixedDirection,
    ByteWidthEncoding, ChkGenerateOptions, ColumnMaskRule, ColumnSchemaRule, ColumnSplitOptions,
    CsvToJsonOptions, DelimitedAlignOptions, FileInspectOptions, FileSearchOptions,
    FixedConvertDirection, FixedConvertOptions, FixedFieldSpec, FixedWidthOptions,
    GzipInspectOptions, JsonToCsvOptions, LogAnalyzeOptions, LogTimeSliceOptions,
    LogTraceExtractOptions, MaskOptions, MaskStrategy, MergeOptions, MockFormat,
    MockGenerateOptions, NormalizeOptions, OttokRecipe, OttokSchemaContract, OverflowPolicy,
    ProfileOptions, ReconcileOptions, RenameCaseMode, RulesValidateOptions, SourceEncoding,
    SplitOptions, TargetLineEnding, TranscodeOptions,
};
use clap::{Parser, Subcommand};
use serde::Serialize;

#[derive(Parser)]
#[command(
    name = "ottok",
    version,
    about = "OttoK — 纯离线批处理大文件预检、.chk 验签、检索、清洗分合、对账与造数工具"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// 毫秒级智能嗅探文件头部（分隔符、定长、BOM、换行符与配对 .chk）
    Sniff { file: PathBuf },
    /// 流式巡检大文件（字节数、行数、SHA-256、BOM、换行符、非法 UTF-8 与列数/定长异常）
    Inspect {
        file: PathBuf,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long, default_value_t = false)]
        no_csv_quoted: bool,
        #[arg(long)]
        fixed_width: Option<usize>,
        #[arg(long, default_value_t = 0)]
        skip_header: u64,
        #[arg(long, default_value_t = 0)]
        skip_footer: usize,
        #[arg(long, default_value_t = 50)]
        max_issues: usize,
    },
    /// 轻量列 Schema 规则与精确十进制金额/笔数汇总核对
    ValidateRules {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        amount_col: Option<usize>,
        #[arg(long)]
        expected_count: Option<u64>,
        #[arg(long)]
        expected_sum: Option<String>,
        #[arg(long)]
        rules_json: Option<String>,
    },
    /// 生成对齐 batch-platform file-sidecar-manifest-v1 协议的 .chk 校验文件
    ChkGen {
        file: PathBuf,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long)]
        biz_date: Option<String>,
        #[arg(long)]
        batch_no: Option<String>,
        #[arg(long)]
        file_group: Option<String>,
        #[arg(long)]
        tenant_id: Option<String>,
        #[arg(long)]
        record_count: Option<u64>,
    },
    /// 核验单文件与其 .chk 伴随清单一致性
    ChkVerify {
        file: PathBuf,
        #[arg(long)]
        chk: Option<PathBuf>,
    },
    /// 目录级批量核验所有数据文件与伴随 .chk（模拟到达组 ALL_OF）
    ChkVerifyDir { dir: PathBuf },
    /// 流式预览大文件指定行范围或末尾 N 行（--tail）
    Preview {
        file: PathBuf,
        #[arg(long, default_value_t = 1)]
        start: u64,
        #[arg(long, default_value_t = 50)]
        limit: usize,
        #[arg(long, default_value_t = false)]
        tail: bool,
    },
    /// 流式关键词/指定列检索大文件并可选导出命中行
    Search {
        file: PathBuf,
        #[arg(short, long)]
        query: String,
        #[arg(long, default_value_t = false)]
        case_sensitive: bool,
        #[arg(long)]
        column: Option<usize>,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long, default_value_t = 100)]
        max_matches: usize,
        #[arg(long)]
        export: Option<String>,
    },
    /// 一键坏行剥离：将合法行与异常行分别流式写出
    Clean {
        file: PathBuf,
        #[arg(long)]
        clean_out: PathBuf,
        #[arg(long)]
        bad_out: PathBuf,
        #[arg(long)]
        delimiter: Option<char>,
        #[arg(long)]
        fixed_width: Option<usize>,
    },
    /// 流式去除 UTF-8 BOM 并统一换行符（lf / crlf）
    Normalize {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value = "lf")]
        eol: String,
        #[arg(long, default_value_t = false)]
        keep_bom: bool,
    },
    /// 流式分片大文件（按行数或字节上限，可选保留表头并自动生成 .chk）
    Split {
        file: PathBuf,
        #[arg(long)]
        output_dir: String,
        #[arg(long)]
        max_lines: Option<u64>,
        #[arg(long)]
        max_bytes: Option<u64>,
        #[arg(long, default_value_t = false)]
        preserve_header: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 按序流式合并多个文件
    Merge {
        #[arg(required = true)]
        files: Vec<String>,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value_t = false)]
        skip_subsequent_headers: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 双文件流式离线对账（按主键列或整行哈希）
    Reconcile {
        left: PathBuf,
        right: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        key_col: Option<usize>,
        #[arg(long, default_value_t = false)]
        no_skip_header: bool,
        #[arg(long)]
        export: Option<String>,
    },
    /// 按列规则对大文件执行离线脱敏（rules 格式如 "0:NAME,1:PHONE,2:BANK_CARD"）
    Mask {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long)]
        rules: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        no_header: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 流式生成仿真大文件（CSV / 定长），支持坏行注入与自动生成 .chk
    Mock {
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value_t = 1000)]
        rows: u64,
        #[arg(long, default_value = "csv")]
        format: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = 0)]
        bad_every: u64,
        #[arg(long, default_value_t = false)]
        no_chk: bool,
    },
    /// 流式字符集转码（GB18030 / GBK / UTF-16 / Windows-1252 → UTF-8）
    Transcode {
        file: PathBuf,
        #[arg(short, long)]
        output: String,
        #[arg(long, default_value = "auto")]
        from: String,
        #[arg(long)]
        eol: Option<String>,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 探测文件字符集
    DetectEncoding { file: PathBuf },
    /// 零临时文件流式直检 .gz 压缩文件
    GzipInspect {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
    },
    /// 流式压缩或解压 .gz 文件
    Gzip {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = false)]
        decompress: bool,
        #[arg(long, default_value_t = false)]
        generate_chk: bool,
    },
    /// 流式校验 JSONL / NDJSON 文件结构与顶层字段覆盖率
    JsonlInspect {
        file: PathBuf,
        #[arg(long, default_value_t = 50)]
        max_issues: usize,
    },
    /// 单趟流式列级数据画像（空值率、字节长、数值分布、Top-K）
    Profile {
        file: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = 5)]
        top_k: usize,
    },
    /// 目录级批量流式预检
    InspectDir { dir: PathBuf },
    /// 按 .ottok-schema.json 契约校验数据文件（含自动尾标提取）
    ValidateSchema {
        file: PathBuf,
        #[arg(long)]
        schema: PathBuf,
    },
    /// 按 .ottok-recipe.json 编排执行多步离线批处理流水线
    RunRecipe {
        file: PathBuf,
        #[arg(long)]
        recipe: PathBuf,
        #[arg(long)]
        output_dir: PathBuf,
    },
    /// 流式分隔符列数对齐修复（缺列补齐 / 多列截断或合并末列）
    Align {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        columns: usize,
        #[arg(long, default_value = "")]
        pad_value: String,
        #[arg(long, default_value = "MERGE_LAST")]
        overflow: String,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// 定长文件字节宽检测/对齐（支持 UTF-8 与 GBK 精确字节宽）
    FixedCheck {
        file: PathBuf,
        /// 字段定义 JSON 数组，例如 [{"name":"acct","width":12,"align":"LEFT","padChar":" "}]
        #[arg(long)]
        fields_json: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        #[arg(long, default_value = "UTF8")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        truncate_overflow: bool,
    },
    /// 定长 ↔ 分隔符流式互转
    FixedConvert {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// FIXED_TO_DELIMITED 或 DELIMITED_TO_FIXED
        #[arg(long)]
        direction: String,
        #[arg(long)]
        fields_json: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value = "UTF8")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        has_header: bool,
    },
    /// 按指定列值流式分组拆分
    SplitColumn {
        file: PathBuf,
        #[arg(short, long)]
        output_dir: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long)]
        column: usize,
        #[arg(long, default_value = "part_")]
        prefix: String,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// 运维大日志单遍流式诊断（分钟级 ERROR 尖峰 + 多行异常栈 TOP-N 聚合）
    LogAnalyze {
        file: PathBuf,
        #[arg(long, default_value_t = 20)]
        top_n: usize,
    },
    /// 运维大日志时间窗二分切片（毫秒定位起止偏移并流式导出）
    LogSlice {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long)]
        start: String,
        #[arg(long)]
        end: String,
        #[arg(long, default_value_t = false)]
        linear: bool,
    },
    /// 运维大日志按 traceId/关键词多行事件抽丝
    LogTrace {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// 关键词列表（逗号分隔）
        #[arg(long)]
        keywords: String,
        #[arg(long, default_value_t = false)]
        ignore_case: bool,
        #[arg(long, default_value_t = 0)]
        max_events: u64,
    },
    /// 目录批量文件重命名（默认 Dry-Run 预览，传入 --apply 执行）
    Rename {
        dir: PathBuf,
        #[arg(long, default_value = "")]
        find: String,
        #[arg(long, default_value = "")]
        replace: String,
        #[arg(long, default_value_t = false)]
        regex: bool,
        #[arg(long, default_value = "")]
        template: String,
        #[arg(long, default_value = "")]
        prefix: String,
        #[arg(long, default_value = "")]
        suffix: String,
        #[arg(long, default_value_t = false)]
        apply: bool,
    },
    /// JSONL / JSON 数组 → CSV 流式转换（支持嵌套字段点号扁平化）
    JsonToCsv {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        no_flatten: bool,
        #[arg(long, default_value_t = false)]
        no_header: bool,
    },
    /// CSV / 分隔符 → JSONL 或 JSON 数组流式转换
    CsvToJson {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value_t = false)]
        array: bool,
        #[arg(long, default_value_t = false)]
        no_header: bool,
        #[arg(long, default_value_t = false)]
        strings_only: bool,
    },
    /// 无换行纯定长 .bin/.dat ↔ 分隔符流式互转（支持 GBK / UTF-8 字节宽）
    BinConvert {
        file: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// BIN_TO_DELIMITED 或 DELIMITED_TO_BIN
        #[arg(long)]
        direction: String,
        #[arg(long)]
        fields_json: String,
        #[arg(long, default_value_t = ',')]
        delimiter: char,
        #[arg(long, default_value = "GBK")]
        encoding: String,
        #[arg(long, default_value_t = false)]
        has_header: bool,
    },
    /// 十六进制 Hex 预览与文件魔数识别
    HexPreview {
        file: PathBuf,
        #[arg(long, default_value_t = 0)]
        offset: u64,
        #[arg(long, default_value_t = 256)]
        bytes: usize,
    },
}

fn print_json<T: Serialize>(value: &T) -> ExitCode {
    use std::io::Write;
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            if let Err(err) = writeln!(std::io::stdout(), "{text}") {
                if err.kind() != std::io::ErrorKind::BrokenPipe {
                    eprintln!("error: 写出标准输出失败: {err}");
                    return ExitCode::from(2);
                }
            }
            ExitCode::SUCCESS
        }
        Err(err) => {
            eprintln!("error: 序列化输出失败: {err}");
            ExitCode::from(2)
        }
    }
}

fn fail_err(err: impl std::fmt::Display) -> ExitCode {
    eprintln!("error: {err}");
    ExitCode::from(2)
}

fn parse_mask_rules(raw: &str) -> Result<Vec<ColumnMaskRule>, String> {
    let mut rules = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let Some((col_str, strat_str)) = part.split_once(':') else {
            return Err(format!("脱敏规则格式非法（应为 列号:策略）：{part}"));
        };
        let column_index: usize = col_str
            .trim()
            .parse()
            .map_err(|_| format!("非法列索引：{col_str}"))?;
        let strategy = match strat_str.trim().to_ascii_uppercase().as_str() {
            "PHONE" => MaskStrategy::Phone,
            "ID_CARD" => MaskStrategy::IdCard,
            "BANK_CARD" => MaskStrategy::BankCard,
            "NAME" => MaskStrategy::Name,
            "EMAIL" => MaskStrategy::Email,
            "HASH_SHA256" => MaskStrategy::HashSha256,
            "REDACT" => MaskStrategy::Redact,
            other => return Err(format!("未知脱敏策略：{other}")),
        };
        rules.push(ColumnMaskRule {
            column_index,
            strategy,
        });
    }
    Ok(rules)
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match cli.command {
        Commands::Sniff { file } => match sniff_file(&file) {
            Ok(res) => print_json(&res),
            Err(err) => fail_err(err),
        },
        Commands::Inspect {
            file,
            delimiter,
            no_csv_quoted,
            fixed_width,
            skip_header,
            skip_footer,
            max_issues,
        } => {
            let opts = FileInspectOptions {
                delimiter,
                csv_quoted: !no_csv_quoted,
                fixed_byte_width: fixed_width,
                max_issues: Some(max_issues),
                skip_header_lines: skip_header,
                skip_footer_lines: skip_footer,
            };
            match inspect_file(&file, &opts) {
                Ok(report) => {
                    let code = print_json(&report);
                    if code != ExitCode::SUCCESS {
                        code
                    } else if report.healthy {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(err) => fail_err(err),
            }
        }
        Commands::ValidateRules {
            file,
            delimiter,
            amount_col,
            expected_count,
            expected_sum,
            rules_json,
        } => {
            let column_rules: Vec<ColumnSchemaRule> = match rules_json {
                Some(raw) => match serde_json::from_str(&raw) {
                    Ok(v) => v,
                    Err(e) => return fail_err(format!("rules-json 解析失败: {e}")),
                },
                None => Vec::new(),
            };
            let opts = RulesValidateOptions {
                delimiter,
                csv_quoted: true,
                has_header: true,
                amount_column: amount_col,
                expected_record_count: expected_count,
                expected_amount_sum: expected_sum,
                column_rules,
                max_issues: Some(50),
            };
            match validate_rules_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => {
                    let code = print_json(&report);
                    if code != ExitCode::SUCCESS {
                        code
                    } else if report.passed {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(err) => fail_err(err),
            }
        }
        Commands::ChkGen {
            file,
            output,
            biz_date,
            batch_no,
            file_group,
            tenant_id,
            record_count,
        } => {
            let opts = ChkGenerateOptions {
                output_path: output.map(|p| p.display().to_string()),
                schema_version: None,
                biz_date,
                batch_no,
                record_count,
                tenant_id,
                file_group_code: file_group,
                generated_at: None,
            };
            match generate_chk_file_with_progress(&file, &opts, None, |_| {}) {
                Ok((path, manifest)) => print_json(&serde_json::json!({
                    "chkPath": path.display().to_string(),
                    "manifest": manifest
                })),
                Err(err) => fail_err(err),
            }
        }
        Commands::ChkVerify { file, chk } => match verify_chk_file(&file, chk.as_deref()) {
            Ok(result) => {
                let code = print_json(&result);
                if code != ExitCode::SUCCESS {
                    code
                } else if result.valid {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(err) => fail_err(err),
        },
        Commands::ChkVerifyDir { dir } => match verify_directory_chk(&dir) {
            Ok(report) => {
                let code = print_json(&report);
                if code != ExitCode::SUCCESS {
                    code
                } else if report.all_verified {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(err) => fail_err(err),
        },
        Commands::Preview {
            file,
            start,
            limit,
            tail,
        } => {
            let res = if tail {
                preview_tail(&file, limit, None)
            } else {
                preview_lines(&file, start, limit)
            };
            match res {
                Ok(preview) => print_json(&preview),
                Err(err) => fail_err(err),
            }
        }
        Commands::Search {
            file,
            query,
            case_sensitive,
            column,
            delimiter,
            max_matches,
            export,
        } => {
            let opts = FileSearchOptions {
                query,
                case_sensitive,
                column_index: column,
                delimiter,
                csv_quoted: true,
                max_matches: Some(max_matches),
                export_path: export,
            };
            match search_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Clean {
            file,
            clean_out,
            bad_out,
            delimiter,
            fixed_width,
        } => {
            let opts = FileInspectOptions {
                delimiter,
                fixed_byte_width: fixed_width,
                ..Default::default()
            };
            match clean_file_with_progress(&file, &clean_out, &bad_out, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Normalize {
            file,
            output,
            eol,
            keep_bom,
        } => {
            let target_line_ending = match eol.to_ascii_lowercase().as_str() {
                "crlf" => TargetLineEnding::Crlf,
                _ => TargetLineEnding::Lf,
            };
            let opts = NormalizeOptions {
                output_path: output,
                target_line_ending,
                strip_utf8_bom: !keep_bom,
            };
            match normalize_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Split {
            file,
            output_dir,
            max_lines,
            max_bytes,
            preserve_header,
            generate_chk,
        } => {
            let opts = SplitOptions {
                output_dir,
                max_lines,
                max_bytes,
                preserve_header,
                generate_chk,
            };
            match split_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Merge {
            files,
            output,
            skip_subsequent_headers,
            generate_chk,
        } => {
            let opts = MergeOptions {
                input_paths: files,
                output_path: output,
                skip_subsequent_headers,
                generate_chk,
            };
            match merge_files_with_progress(&opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Reconcile {
            left,
            right,
            delimiter,
            key_col,
            no_skip_header,
            export,
        } => {
            let opts = ReconcileOptions {
                delimiter: Some(delimiter),
                csv_quoted: true,
                key_column: key_col,
                key_columns: Vec::new(),
                ignore_columns: Vec::new(),
                amount_column: None,
                amount_tolerance: None,
                skip_header: !no_skip_header,
                max_diffs: Some(100),
                max_keys: None,
                export_diff_path: export,
            };
            match reconcile_files_with_progress(&left, &right, &opts, None, |_| {}) {
                Ok(report) => {
                    let code = print_json(&report);
                    if code != ExitCode::SUCCESS {
                        code
                    } else if report.identical {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(1)
                    }
                }
                Err(err) => fail_err(err),
            }
        }
        Commands::Mask {
            file,
            output,
            rules,
            delimiter,
            no_header,
            generate_chk,
        } => {
            let parsed_rules = match parse_mask_rules(&rules) {
                Ok(r) => r,
                Err(e) => return fail_err(e),
            };
            let opts = MaskOptions {
                output_path: output,
                delimiter,
                csv_quoted: true,
                has_header: !no_header,
                rules: parsed_rules,
                generate_chk,
            };
            match mask_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Mock {
            output,
            rows,
            format,
            delimiter,
            bad_every,
            no_chk,
        } => {
            let mock_format = match format.to_ascii_lowercase().as_str() {
                "fixed" | "fixed-width" => MockFormat::FixedWidth,
                _ => MockFormat::Csv,
            };
            let opts = MockGenerateOptions {
                output_path: output,
                format: mock_format,
                row_count: rows,
                delimiter,
                bad_row_every: bad_every,
                generate_chk: !no_chk,
            };
            match generate_mock_file_with_progress(&opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::DetectEncoding { file } => match detect_encoding(&file) {
            Ok(res) => print_json(&res),
            Err(err) => fail_err(err),
        },
        Commands::Transcode {
            file,
            output,
            from,
            eol,
            generate_chk,
        } => {
            let source_encoding = match from.to_ascii_lowercase().as_str() {
                "utf8" | "utf-8" => SourceEncoding::Utf8,
                "gb18030" => SourceEncoding::Gb18030,
                "gbk" => SourceEncoding::Gbk,
                "utf16le" | "utf-16le" => SourceEncoding::Utf16Le,
                "utf16be" | "utf-16be" => SourceEncoding::Utf16Be,
                "windows-1252" | "latin1" => SourceEncoding::Windows1252,
                _ => SourceEncoding::Auto,
            };
            let target_line_ending = eol.as_deref().map(|v| {
                if v.eq_ignore_ascii_case("crlf") {
                    TargetLineEnding::Crlf
                } else {
                    TargetLineEnding::Lf
                }
            });
            let opts = TranscodeOptions {
                output_path: output,
                source_encoding,
                target_line_ending,
                strip_utf8_bom: true,
                generate_chk,
            };
            match transcode_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::GzipInspect { file, delimiter } => {
            let opts = GzipInspectOptions {
                delimiter: Some(delimiter),
                csv_quoted: true,
                max_issues: 50,
            };
            match inspect_gzip_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Gzip {
            file,
            output,
            decompress,
            generate_chk,
        } => {
            let res = if decompress {
                decompress_gzip_with_progress(&file, &output, generate_chk, None, |_| {})
            } else {
                compress_gzip_with_progress(&file, &output, generate_chk, None, |_| {})
            };
            match res {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::JsonlInspect { file, max_issues } => {
            match inspect_jsonl_with_progress(&file, max_issues, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Profile {
            file,
            delimiter,
            top_k,
        } => {
            let opts = ProfileOptions {
                delimiter,
                csv_quoted: true,
                has_header: true,
                top_k,
            };
            match profile_file_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::InspectDir { dir } => match inspect_directory_with_progress(&dir, None, |_| {}) {
            Ok(report) => print_json(&report),
            Err(err) => fail_err(err),
        },
        Commands::ValidateSchema { file, schema } => {
            let raw = match std::fs::read_to_string(&schema) {
                Ok(s) => s,
                Err(err) => return fail_err(format!("读取 Schema 失败: {err}")),
            };
            let contract: OttokSchemaContract = match serde_json::from_str(&raw) {
                Ok(c) => c,
                Err(err) => return fail_err(format!("解析 Schema JSON 失败: {err}")),
            };
            match validate_with_schema_with_progress(&file, &contract, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::RunRecipe {
            file,
            recipe,
            output_dir,
        } => {
            let raw = match std::fs::read_to_string(&recipe) {
                Ok(s) => s,
                Err(err) => return fail_err(format!("读取 Recipe 失败: {err}")),
            };
            let parsed: OttokRecipe = match serde_json::from_str(&raw) {
                Ok(r) => r,
                Err(err) => return fail_err(format!("解析 Recipe JSON 失败: {err}")),
            };
            match run_recipe_with_progress(&file, &output_dir, &parsed, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Align {
            file,
            output,
            delimiter,
            columns,
            pad_value,
            overflow,
            no_header,
        } => {
            let overflow_policy = if overflow.eq_ignore_ascii_case("TRUNCATE") {
                OverflowPolicy::Truncate
            } else {
                OverflowPolicy::MergeLast
            };
            let opts = DelimitedAlignOptions {
                delimiter,
                expected_columns: columns,
                csv_quoted: true,
                keep_header: !no_header,
                pad_value,
                overflow_policy,
            };
            match align_delimited_file_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::FixedCheck {
            file,
            fields_json,
            output,
            encoding,
            truncate_overflow,
        } => {
            let fields: Vec<FixedFieldSpec> = match serde_json::from_str(&fields_json) {
                Ok(v) => v,
                Err(err) => return fail_err(format!("fields-json 解析失败: {err}")),
            };
            let enc = if encoding.eq_ignore_ascii_case("GBK") {
                ByteWidthEncoding::Gbk
            } else {
                ByteWidthEncoding::Utf8
            };
            let opts = FixedWidthOptions {
                fields,
                encoding: enc,
                truncate_overflow,
                max_issues: 50,
            };
            match check_or_align_fixed_width_with_progress(
                &file,
                output.as_deref(),
                &opts,
                None,
                |_| {},
            ) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::FixedConvert {
            file,
            output,
            direction,
            fields_json,
            delimiter,
            encoding,
            has_header,
        } => {
            let fields: Vec<FixedFieldSpec> = match serde_json::from_str(&fields_json) {
                Ok(v) => v,
                Err(err) => return fail_err(format!("fields-json 解析失败: {err}")),
            };
            let dir = if direction.eq_ignore_ascii_case("DELIMITED_TO_FIXED") {
                FixedConvertDirection::DelimitedToFixed
            } else {
                FixedConvertDirection::FixedToDelimited
            };
            let enc = if encoding.eq_ignore_ascii_case("GBK") {
                ByteWidthEncoding::Gbk
            } else {
                ByteWidthEncoding::Utf8
            };
            let opts = FixedConvertOptions {
                direction: dir,
                fields,
                delimiter,
                encoding: enc,
                csv_quoted: true,
                has_header,
                trim_padding: true,
            };
            match convert_fixed_delimited_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::SplitColumn {
            file,
            output_dir,
            delimiter,
            column,
            prefix,
            no_header,
        } => {
            let opts = ColumnSplitOptions {
                delimiter,
                column_index: column,
                csv_quoted: true,
                has_header: !no_header,
                file_prefix: prefix,
                max_open_files: 64,
            };
            match split_by_column_with_progress(&file, &output_dir, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::LogAnalyze { file, top_n } => {
            let opts = LogAnalyzeOptions {
                top_n,
                max_buckets: 1440,
            };
            match analyze_log_with_progress(&file, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::LogSlice {
            file,
            output,
            start,
            end,
            linear,
        } => {
            let opts = LogTimeSliceOptions {
                start_time: start,
                end_time: end,
                force_linear: linear,
            };
            match slice_log_by_time_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::LogTrace {
            file,
            output,
            keywords,
            ignore_case,
            max_events,
        } => {
            let kws = keywords
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            let opts = LogTraceExtractOptions {
                keywords: kws,
                ignore_case,
                levels: Vec::new(),
                max_events,
            };
            match extract_log_trace_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::Rename {
            dir,
            find,
            replace,
            regex,
            template,
            prefix,
            suffix,
            apply,
        } => {
            let opts = BatchRenameOptions {
                extensions: Vec::new(),
                recursive: false,
                find,
                replace,
                use_regex: regex,
                template,
                prefix,
                suffix,
                case_mode: RenameCaseMode::Keep,
                seq_start: 1,
                date_label: String::new(),
            };
            if apply {
                match execute_batch_rename(&dir, &opts) {
                    Ok(report) => print_json(&report),
                    Err(err) => fail_err(err),
                }
            } else {
                match preview_batch_rename(&dir, &opts) {
                    Ok(report) => print_json(&report),
                    Err(err) => fail_err(err),
                }
            }
        }
        Commands::JsonToCsv {
            file,
            output,
            delimiter,
            no_flatten,
            no_header,
        } => {
            let opts = JsonToCsvOptions {
                delimiter,
                columns: Vec::new(),
                infer_rows: 2000,
                flatten_nested: !no_flatten,
                write_header: !no_header,
            };
            match json_to_csv_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::CsvToJson {
            file,
            output,
            delimiter,
            array,
            no_header,
            strings_only,
        } => {
            let opts = CsvToJsonOptions {
                delimiter,
                csv_quoted: true,
                has_header: !no_header,
                output_array: array,
                infer_types: !strings_only,
            };
            match csv_to_json_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::BinConvert {
            file,
            output,
            direction,
            fields_json,
            delimiter,
            encoding,
            has_header,
        } => {
            let fields: Vec<FixedFieldSpec> = match serde_json::from_str(&fields_json) {
                Ok(v) => v,
                Err(err) => return fail_err(format!("fields-json 解析失败: {err}")),
            };
            let dir = if direction.eq_ignore_ascii_case("DELIMITED_TO_BIN") {
                BinFixedDirection::DelimitedToBin
            } else {
                BinFixedDirection::BinToDelimited
            };
            let enc = if encoding.eq_ignore_ascii_case("UTF8") {
                ByteWidthEncoding::Utf8
            } else {
                ByteWidthEncoding::Gbk
            };
            let opts = BinFixedConvertOptions {
                direction: dir,
                fields,
                delimiter,
                encoding: enc,
                csv_quoted: true,
                has_header,
                trim_padding: true,
            };
            match convert_bin_fixed_with_progress(&file, &output, &opts, None, |_| {}) {
                Ok(report) => print_json(&report),
                Err(err) => fail_err(err),
            }
        }
        Commands::HexPreview {
            file,
            offset,
            bytes,
        } => match preview_hex_dump(&file, offset, bytes) {
            Ok(report) => print_json(&report),
            Err(err) => fail_err(err),
        },
    }
}
