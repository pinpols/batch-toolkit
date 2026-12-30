mod args;
mod mcp;

use std::path::PathBuf;
use std::process::ExitCode;

use args::{Cli, Commands, McpAction, McpDataLevelArg, McpHostArg, McpScopeArg};

use batch_toolkit_core::{
    BatchRenameOptions, BinFixedConvertOptions, BinFixedDirection, ByteWidthEncoding,
    ChkGenerateOptions, ColumnMaskRule, ColumnSchemaRule, ColumnSplitOptions, CsvToJsonOptions,
    DataAccessLevel, DelimitedAlignOptions, FileInspectOptions, FileSearchOptions,
    FixedConvertDirection, FixedConvertOptions, FixedFieldSpec, FixedWidthOptions,
    GzipInspectOptions, JsonToCsvOptions, LogAnalyzeOptions, LogTimeSliceOptions,
    LogTraceExtractOptions, MaskOptions, MaskStrategy, McpConfigScope, McpHost, McpSetupRequest,
    MergeOptions, MockFormat, MockGenerateOptions, NormalizeOptions, OttokRecipe,
    OttokSchemaContract, OverflowPolicy, ProfileOptions, ReconcileOptions, RenameCaseMode,
    RulesValidateOptions, SourceEncoding, SplitOptions, TargetLineEnding, TranscodeOptions,
    align_delimited_file_with_progress, analyze_log_with_progress, apply_mcp_setup,
    check_or_align_fixed_width_with_progress, clean_file_with_progress,
    compress_gzip_with_progress, convert_bin_fixed_with_progress,
    convert_fixed_delimited_with_progress, csv_to_json_with_progress,
    decompress_gzip_with_progress, detect_encoding, execute_batch_rename,
    extract_log_trace_with_progress, generate_chk_file_with_progress,
    generate_mock_file_with_progress, inspect_directory_with_progress, inspect_file,
    inspect_gzip_with_progress, inspect_jsonl_with_progress, inspect_mcp_host_status,
    inspect_mcp_host_statuses, json_to_csv_with_progress, mask_file_with_progress,
    merge_files_with_progress, normalize_file_with_progress, preview_batch_rename,
    preview_hex_dump, preview_lines, preview_mcp_setup, preview_tail, profile_file_with_progress,
    reconcile_files_with_progress, resolve_user_home_dir, run_mcp_doctor, run_recipe_with_progress,
    search_file_with_progress, slice_log_by_time_with_progress, sniff_file,
    split_by_column_with_progress, split_file_with_progress, transcode_file_with_progress,
    uninstall_mcp_setup, validate_rules_with_progress, validate_with_schema_with_progress,
    verify_chk_file, verify_directory_chk,
};
use clap::Parser;
use serde::Serialize;

fn print_json<T: Serialize>(value: &T) -> ExitCode {
    use std::io::Write;
    match serde_json::to_string_pretty(value) {
        Ok(text) => {
            if let Err(err) = writeln!(std::io::stdout(), "{text}")
                && err.kind() != std::io::ErrorKind::BrokenPipe
            {
                eprintln!("error: 写出标准输出失败: {err}");
                return ExitCode::from(2);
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
    // Windows 默认主线程栈仅 1 MiB，Debug 构建下 30+ 子命令的 clap/match 栈帧容易溢出；
    // 统一以 8 MiB 栈空间执行（与 macOS/Linux 主线程默认栈一致）。
    match std::thread::Builder::new()
        .name("ottok-cli".to_string())
        .stack_size(8 * 1024 * 1024)
        .spawn(run_cli)
    {
        Ok(handle) => match handle.join() {
            Ok(code) => code,
            Err(_) => fail_err("CLI 线程异常退出"),
        },
        Err(_) => run_cli(),
    }
}

fn run_cli() -> ExitCode {
    let cli = Cli::parse();
    match *cli.command {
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
        Commands::Mcp {
            action,
            allow_dir,
            unrestricted_paths,
            data_level,
            max_response_bytes,
            max_session_bytes,
            max_concurrent,
            max_input_bytes,
        } => {
            if let Some(sub) = action {
                // 防止用户把本应传给子命令（或仅适用于 stdio Server）的参数写在子命令之前被静默丢弃
                let mut misplaced_flags = Vec::new();
                if !allow_dir.is_empty() {
                    misplaced_flags.push("--allow-dir");
                }
                if unrestricted_paths {
                    misplaced_flags.push("--unrestricted-paths");
                }
                if data_level.is_some() {
                    misplaced_flags.push("--data-level");
                }
                if max_response_bytes.is_some() {
                    misplaced_flags.push("--max-response-bytes");
                }
                if max_session_bytes.is_some() {
                    misplaced_flags.push("--max-session-bytes");
                }
                if max_concurrent.is_some() {
                    misplaced_flags.push("--max-concurrent");
                }
                if max_input_bytes.is_some() {
                    misplaced_flags.push("--max-input-bytes");
                }
                if !misplaced_flags.is_empty() {
                    let sub_name = match &sub {
                        McpAction::Setup { .. } => "setup",
                        McpAction::Uninstall { .. } => "uninstall",
                        McpAction::Status { .. } => "status",
                        McpAction::Doctor { .. } => "doctor",
                    };
                    return fail_err(format!(
                        "检测到放在子命令之前的 MCP Server 参数（{}）；这些参数不能写在 `{sub_name}` 子命令之前，请改写为 `ottok mcp {sub_name} ...` 后再重试",
                        misplaced_flags.join(", ")
                    ));
                }
                return run_mcp_action(sub);
            }
            let config = mcp::McpServerConfig {
                allowed_dirs: allow_dir,
                unrestricted_paths,
                data_level: data_level.unwrap_or(McpDataLevelArg::Masked),
                max_response_bytes: max_response_bytes.unwrap_or(65_536),
                max_session_bytes: max_session_bytes.unwrap_or(4_194_304),
                max_concurrent: max_concurrent.unwrap_or(4),
                max_input_bytes: max_input_bytes.unwrap_or(1_048_576),
            };
            match mcp::run_mcp_server(config) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => fail_err(err),
            }
        }
    }
}

fn to_core_host(arg: McpHostArg) -> McpHost {
    match arg {
        McpHostArg::ClaudeCode => McpHost::ClaudeCode,
        McpHostArg::Codex => McpHost::Codex,
        McpHostArg::Antigravity => McpHost::Antigravity,
        McpHostArg::GenericJson => McpHost::GenericJson,
    }
}

fn to_core_scope(arg: McpScopeArg) -> McpConfigScope {
    match arg {
        McpScopeArg::User => McpConfigScope::User,
        McpScopeArg::Project => McpConfigScope::Project,
    }
}

fn to_core_data_level(arg: McpDataLevelArg) -> DataAccessLevel {
    match arg {
        McpDataLevelArg::Metadata => DataAccessLevel::Metadata,
        McpDataLevelArg::Masked => DataAccessLevel::Masked,
        McpDataLevelArg::Raw => DataAccessLevel::Raw,
    }
}

fn current_ottok_bin() -> PathBuf {
    std::env::current_exe().unwrap_or_else(|_| PathBuf::from("ottok"))
}

fn run_mcp_action(action: McpAction) -> ExitCode {
    let home_dir = match resolve_user_home_dir() {
        Ok(dir) => dir,
        Err(err) => return fail_err(err),
    };
    let ottok_bin = current_ottok_bin();

    match action {
        McpAction::Setup {
            host,
            allow_dir,
            scope,
            project_dir,
            data_level,
            server_name,
            apply,
            json,
        } => {
            let request = McpSetupRequest {
                host: to_core_host(host),
                scope: to_core_scope(scope),
                project_dir: project_dir.map(|p| p.display().to_string()),
                allow_dirs: allow_dir.iter().map(|p| p.display().to_string()).collect(),
                data_level: to_core_data_level(data_level),
                server_name,
            };
            if apply {
                match apply_mcp_setup(&request, &ottok_bin, &home_dir) {
                    Ok(res) => {
                        if json {
                            print_json(&res)
                        } else {
                            println!("{}", res.message);
                            println!("配置文件: {}", res.config_path);
                            if let Some(bak) = res.backup_path {
                                println!("备份文件: {bak}");
                            }
                            for w in &res.warnings {
                                println!("警告: {w}");
                            }
                            ExitCode::SUCCESS
                        }
                    }
                    Err(err) => fail_err(err),
                }
            } else {
                match preview_mcp_setup(&request, &ottok_bin, &home_dir) {
                    Ok(preview) => {
                        if json {
                            print_json(&preview)
                        } else {
                            println!(
                                "宿主: {} ({}) [dry-run 预览]",
                                preview.host.display_name(),
                                preview.scope.as_str()
                            );
                            if !preview.config_path.is_empty() {
                                println!("目标配置路径: {}", preview.config_path);
                            }
                            for w in &preview.warnings {
                                println!("警告: {w}");
                            }
                            println!("\n{}\n", preview.snippet);
                            if let Some(cmd) = &preview.cli_command {
                                println!("参考命令: {cmd}");
                            }
                            if preview.supports_auto_apply {
                                println!(
                                    "提示: 以上仅为预览，传入 --apply 将自动备份并合并写入配置。"
                                );
                            } else {
                                println!(
                                    "提示: 该宿主不自动写盘，请直接复制上方 JSON 片段粘贴到目标客户端。"
                                );
                            }
                            ExitCode::SUCCESS
                        }
                    }
                    Err(err) => fail_err(err),
                }
            }
        }
        McpAction::Uninstall {
            host,
            scope,
            project_dir,
            server_name,
            apply,
            json,
        } => {
            let core_host = to_core_host(host);
            let core_scope = to_core_scope(scope);
            if apply {
                match uninstall_mcp_setup(
                    core_host,
                    core_scope,
                    project_dir.as_deref(),
                    server_name.as_deref(),
                    &home_dir,
                ) {
                    Ok(res) => {
                        if json {
                            print_json(&res)
                        } else {
                            println!("{}", res.message);
                            if let Some(bak) = res.backup_path {
                                println!("备份文件: {bak}");
                            }
                            ExitCode::SUCCESS
                        }
                    }
                    Err(err) => fail_err(err),
                }
            } else {
                let status = inspect_mcp_host_status(
                    core_host,
                    core_scope,
                    &home_dir,
                    project_dir.as_deref(),
                    server_name.as_deref(),
                );
                if json {
                    print_json(&status)
                } else {
                    println!(
                        "宿主: {} ({}) [dry-run 预览]",
                        status.display_name,
                        core_scope.as_str()
                    );
                    if !status.config_path.is_empty() {
                        println!("配置文件: {}", status.config_path);
                    }
                    if let Some(err) = &status.parse_error {
                        if status.configured {
                            println!(
                                "当前状态: 存在异常/残留配置（--apply 将安全拒绝，请先手动核对后再操作）"
                            );
                        } else {
                            println!("当前状态: 配置解析异常（--apply 将安全拒绝）");
                        }
                        println!("解析异常: {err}");
                    } else if status.configured {
                        println!("当前状态: 已配置（传入 --apply 将先备份 .bak 后移除该条目）");
                    } else {
                        println!("当前状态: 未配置（无需移除）");
                    }
                    ExitCode::SUCCESS
                }
            }
        }
        McpAction::Status {
            project_dir,
            server_name,
            json,
        } => {
            let statuses = inspect_mcp_host_statuses(
                &home_dir,
                project_dir.as_deref(),
                server_name.as_deref(),
            );
            if json {
                print_json(&statuses)
            } else {
                for s in &statuses {
                    let state = if let Some(err) = &s.parse_error {
                        format!("解析错误: {err}")
                    } else if !s.supports_auto_apply {
                        "仅生成/复制 JSON".to_string()
                    } else if s.configured {
                        "已配置".to_string()
                    } else {
                        "未配置".to_string()
                    };
                    let path_note = if s.config_path.is_empty() {
                        "-".to_string()
                    } else {
                        s.config_path.clone()
                    };
                    println!(
                        "{:<18} [{:<11}] {:<12} {}",
                        s.display_name,
                        s.host.as_str(),
                        state,
                        path_note
                    );
                }
                ExitCode::SUCCESS
            }
        }
        McpAction::Doctor {
            allow_dir,
            data_level,
            project_dir,
            timeout_ms,
            json,
        } => {
            let allow_dirs: Vec<String> =
                allow_dir.iter().map(|p| p.display().to_string()).collect();
            let report = run_mcp_doctor(
                &ottok_bin,
                &allow_dirs,
                to_core_data_level(data_level),
                &home_dir,
                project_dir.as_deref(),
                timeout_ms,
            );
            if json {
                let code = print_json(&report);
                if code != ExitCode::SUCCESS {
                    code
                } else if report.ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            } else {
                println!(
                    "OttoK MCP Doctor: {}",
                    if report.ok {
                        "健康 (PASS)"
                    } else {
                        "存在异常 (FAIL)"
                    }
                );
                println!("二进制路径: {}", report.binary_path);
                if let Some(ver) = &report.protocol_version {
                    println!(
                        "协议版本: {ver} | 工具数量: {}/{}",
                        report.tool_count, report.expected_tool_count
                    );
                }
                for chk in &report.checks {
                    let tag = if chk.ok { "PASS" } else { "FAIL" };
                    println!("  [{tag}] {}: {}", chk.label, chk.detail);
                }
                if report.ok {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
        }
    }
}
