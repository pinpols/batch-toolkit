use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Instant;

use serde::{Deserialize, Serialize};

use crate::encoding::{transcode_file_with_progress, SourceEncoding, TranscodeOptions};
use crate::gzip::compress_gzip_with_progress;
use crate::inspect::{FileInspectOptions, InspectError};
use crate::mask::{mask_file_with_progress, ColumnMaskRule, MaskOptions};
use crate::progress::{is_cancelled, TaskProgress};
use crate::sidecar::{generate_chk_file_with_progress, ChkGenerateOptions};
use crate::transform::{
    clean_file_with_progress, normalize_file_with_progress, split_file_with_progress,
    NormalizeOptions, SplitOptions, TargetLineEnding,
};

pub const OTTOK_RECIPE_VERSION: &str = "ottok-recipe-v1";

/// 离线流水线单步操作定义（`.ottok-recipe.json`）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecipeStep {
    Transcode {
        source_encoding: SourceEncoding,
        target_line_ending: Option<TargetLineEnding>,
        #[serde(default = "default_true")]
        strip_utf8_bom: bool,
    },
    Normalize {
        target_line_ending: TargetLineEnding,
        #[serde(default = "default_true")]
        strip_utf8_bom: bool,
    },
    Clean {
        delimiter: Option<char>,
        #[serde(default = "default_true")]
        csv_quoted: bool,
    },
    Mask {
        #[serde(default = "default_comma")]
        delimiter: char,
        #[serde(default = "default_true")]
        has_header: bool,
        rules: Vec<ColumnMaskRule>,
    },
    Split {
        max_lines: u64,
        #[serde(default = "default_true")]
        preserve_header: bool,
        #[serde(default = "default_true")]
        generate_chk: bool,
    },
    CompressGzip {
        #[serde(default = "default_true")]
        generate_chk: bool,
    },
    GenerateChk {
        schema_version: Option<String>,
        biz_date: Option<String>,
        batch_no: Option<String>,
        file_group_code: Option<String>,
        tenant_id: Option<String>,
    },
}

fn default_true() -> bool {
    true
}

fn default_comma() -> char {
    ','
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OttokRecipe {
    #[serde(default = "default_recipe_version")]
    pub recipe_version: String,
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub steps: Vec<RecipeStep>,
}

fn default_recipe_version() -> String {
    OTTOK_RECIPE_VERSION.to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeStepResult {
    pub step_index: usize,
    pub step_name: String,
    pub output_path: String,
    pub summary: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecipeRunReport {
    pub recipe_name: String,
    pub input_path: String,
    pub final_output_path: String,
    pub step_results: Vec<RecipeStepResult>,
    pub elapsed_ms: u64,
}

fn step_output_path(output_dir: &Path, stem: &str, ext: &str, suffix: &str) -> PathBuf {
    if ext.is_empty() {
        output_dir.join(format!("{stem}.{suffix}"))
    } else {
        output_dir.join(format!("{stem}.{suffix}.{ext}"))
    }
}

/// 按顺序流式执行 `.ottok-recipe.json` 多步离线流水线，每一步产出自动串联至下一步。
pub fn run_recipe_with_progress<F>(
    input_path: &Path,
    output_dir: &Path,
    recipe: &OttokRecipe,
    cancel: Option<&AtomicBool>,
    mut on_progress: F,
) -> Result<RecipeRunReport, InspectError>
where
    F: FnMut(TaskProgress),
{
    let started = Instant::now();
    std::fs::create_dir_all(output_dir).map_err(|source| InspectError::Io {
        path: output_dir.display().to_string(),
        source,
    })?;

    let stem = input_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output")
        .to_string();
    let ext = input_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_string();

    let mut current_path = input_path.to_path_buf();
    let mut step_results = Vec::with_capacity(recipe.steps.len());

    for (idx, step) in recipe.steps.iter().enumerate() {
        if is_cancelled(cancel) {
            return Err(InspectError::Cancelled);
        }
        let step_start = Instant::now();
        match step {
            RecipeStep::Transcode {
                source_encoding,
                target_line_ending,
                strip_utf8_bom,
            } => {
                let out = step_output_path(output_dir, &stem, &ext, &format!("s{}_utf8", idx + 1));
                let report = transcode_file_with_progress(
                    &current_path,
                    &TranscodeOptions {
                        output_path: out.to_string_lossy().to_string(),
                        source_encoding: *source_encoding,
                        target_line_ending: *target_line_ending,
                        strip_utf8_bom: *strip_utf8_bom,
                        generate_chk: false,
                    },
                    cancel,
                    &mut on_progress,
                )?;
                current_path = out;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "字符集转码".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!(
                        "{} → UTF-8（{} B）",
                        report.detected_encoding, report.bytes_written
                    ),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::Normalize {
                target_line_ending,
                strip_utf8_bom,
            } => {
                let out = step_output_path(output_dir, &stem, &ext, &format!("s{}_norm", idx + 1));
                let report = normalize_file_with_progress(
                    &current_path,
                    &NormalizeOptions {
                        output_path: out.to_string_lossy().to_string(),
                        target_line_ending: *target_line_ending,
                        strip_utf8_bom: *strip_utf8_bom,
                    },
                    cancel,
                    &mut on_progress,
                )?;
                current_path = out;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "去 BOM 与换行规范化".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!("{} 行（{} B）", report.total_lines, report.bytes_written),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::Clean {
                delimiter,
                csv_quoted,
            } => {
                let clean_out =
                    step_output_path(output_dir, &stem, &ext, &format!("s{}_clean", idx + 1));
                let bad_out =
                    step_output_path(output_dir, &stem, &ext, &format!("s{}_bad", idx + 1));
                let report = clean_file_with_progress(
                    &current_path,
                    &clean_out,
                    &bad_out,
                    &FileInspectOptions {
                        delimiter: *delimiter,
                        csv_quoted: *csv_quoted,
                        fixed_byte_width: None,
                        max_issues: Some(50),
                        skip_header_lines: 0,
                        skip_footer_lines: 0,
                    },
                    cancel,
                    &mut on_progress,
                )?;
                current_path = clean_out;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "坏行剥离".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!(
                        "合法 {} 行 / 坏行 {} 行",
                        report.clean_lines, report.bad_lines
                    ),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::Mask {
                delimiter,
                has_header,
                rules,
            } => {
                let out =
                    step_output_path(output_dir, &stem, &ext, &format!("s{}_masked", idx + 1));
                let report = mask_file_with_progress(
                    &current_path,
                    &MaskOptions {
                        output_path: out.to_string_lossy().to_string(),
                        delimiter: *delimiter,
                        csv_quoted: true,
                        has_header: *has_header,
                        rules: rules.clone(),
                        generate_chk: false,
                    },
                    cancel,
                    &mut on_progress,
                )
                .map_err(|e| InspectError::Io {
                    path: current_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
                current_path = out;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "敏感字段脱敏".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!("已脱敏 {} 个单元格", report.masked_cells),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::Split {
                max_lines,
                preserve_header,
                generate_chk,
            } => {
                let shard_dir = output_dir.join(format!("s{}_shards", idx + 1));
                let report = split_file_with_progress(
                    &current_path,
                    &SplitOptions {
                        output_dir: shard_dir.to_string_lossy().to_string(),
                        max_lines: Some(*max_lines),
                        max_bytes: None,
                        preserve_header: *preserve_header,
                        generate_chk: *generate_chk,
                    },
                    cancel,
                    &mut on_progress,
                )
                .map_err(|e| InspectError::Io {
                    path: current_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
                current_path = shard_dir;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "流式分片".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!(
                        "生成 {} 个分片（共 {} 行）",
                        report.shard_count, report.total_lines
                    ),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::CompressGzip { generate_chk } => {
                let file_name = current_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("output.csv");
                let out = output_dir.join(format!("{file_name}.gz"));
                let report = compress_gzip_with_progress(
                    &current_path,
                    &out,
                    *generate_chk,
                    cancel,
                    &mut on_progress,
                )?;
                current_path = out;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "Gzip 压缩".to_string(),
                    output_path: current_path.to_string_lossy().to_string(),
                    summary: format!("{} B → {} B", report.input_bytes, report.output_bytes),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
            RecipeStep::GenerateChk {
                schema_version,
                biz_date,
                batch_no,
                file_group_code,
                tenant_id,
            } => {
                let (chk_path, _) = generate_chk_file_with_progress(
                    &current_path,
                    &ChkGenerateOptions {
                        output_path: None,
                        schema_version: schema_version.clone(),
                        biz_date: biz_date.clone(),
                        batch_no: batch_no.clone(),
                        record_count: None,
                        tenant_id: tenant_id.clone(),
                        file_group_code: file_group_code.clone(),
                        generated_at: None,
                    },
                    cancel,
                    &mut on_progress,
                )
                .map_err(|e| InspectError::Io {
                    path: current_path.display().to_string(),
                    source: std::io::Error::other(e.to_string()),
                })?;
                step_results.push(RecipeStepResult {
                    step_index: idx + 1,
                    step_name: "生成 .chk 清单".to_string(),
                    output_path: chk_path.to_string_lossy().to_string(),
                    summary: "SHA-256 伴随清单已生成".to_string(),
                    elapsed_ms: step_start.elapsed().as_millis() as u64,
                });
            }
        }
    }

    Ok(RecipeRunReport {
        recipe_name: recipe.name.clone(),
        input_path: input_path.to_string_lossy().to_string(),
        final_output_path: current_path.to_string_lossy().to_string(),
        step_results,
        elapsed_ms: started.elapsed().as_millis() as u64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mask::MaskStrategy;
    use tempfile::tempdir;

    #[test]
    fn runs_multi_step_recipe_pipeline() {
        let dir = tempdir().unwrap();
        let src = dir.path().join("raw.csv");
        let out_dir = dir.path().join("out");
        std::fs::write(
            &src,
            "\u{feff}id,name,phone\r\n1,张三,13812345678\r\n2,bad\r\n",
        )
        .unwrap();

        let recipe = OttokRecipe {
            recipe_version: OTTOK_RECIPE_VERSION.to_string(),
            name: "清洗脱敏并出包".to_string(),
            description: None,
            steps: vec![
                RecipeStep::Normalize {
                    target_line_ending: TargetLineEnding::Lf,
                    strip_utf8_bom: true,
                },
                RecipeStep::Clean {
                    delimiter: Some(','),
                    csv_quoted: true,
                },
                RecipeStep::Mask {
                    delimiter: ',',
                    has_header: true,
                    rules: vec![ColumnMaskRule {
                        column_index: 2,
                        strategy: MaskStrategy::Phone,
                    }],
                },
                RecipeStep::GenerateChk {
                    schema_version: None,
                    biz_date: Some("2026-12-25".to_string()),
                    batch_no: None,
                    file_group_code: None,
                    tenant_id: None,
                },
            ],
        };

        let report = run_recipe_with_progress(&src, &out_dir, &recipe, None, |_| {}).unwrap();
        assert_eq!(report.step_results.len(), 4);
        let final_content = std::fs::read_to_string(&report.final_output_path).unwrap();
        assert!(final_content.contains("138****5678"));
        assert!(!final_content.contains("2,bad"));
    }
}
