//! 批量文件重命名规则引擎（纯离线 Dry-Run 预览 + 两阶段防冲突执行 + 一键撤销）。

use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::inspect::InspectError;

/// 文件名大小写转换策略。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RenameCaseMode {
    #[default]
    Keep,
    Lower,
    Upper,
}

/// 批量重命名规则配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameOptions {
    /// 仅匹配指定扩展名（不含点号，如 `["csv", "txt"]`；为空则处理全部文件）。
    #[serde(default)]
    pub extensions: Vec<String>,
    #[serde(default)]
    pub recursive: bool,
    /// 查找模式（普通文本或正则）。
    #[serde(default)]
    pub find: String,
    #[serde(default)]
    pub replace: String,
    #[serde(default)]
    pub use_regex: bool,
    /// 可选：整名模板（如 `PAY_{date}_{seq:03}{ext}`；为空则在原主文件名上应用替换/前后缀）。
    #[serde(default)]
    pub template: String,
    #[serde(default)]
    pub prefix: String,
    #[serde(default)]
    pub suffix: String,
    #[serde(default)]
    pub case_mode: RenameCaseMode,
    #[serde(default = "default_seq_start")]
    pub seq_start: u64,
    /// 可选日期占位符值（默认取当天 YYYYMMDD 或用户传入）。
    #[serde(default)]
    pub date_label: String,
}

fn default_seq_start() -> u64 {
    1
}

/// 单条重命名预览/计划项。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenamePlanItem {
    pub old_path: String,
    pub new_path: String,
    pub old_name: String,
    pub new_name: String,
    pub changed: bool,
    pub conflict: Option<String>,
}

/// 批量重命名预览报告（0 磁盘写入）。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenamePreviewReport {
    pub directory: String,
    pub total_files: usize,
    pub changed_files: usize,
    pub conflict_count: usize,
    pub items: Vec<RenamePlanItem>,
}

/// 已执行的单条重命名回滚凭证。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameJournalEntry {
    pub from_path: String,
    pub to_path: String,
}

/// 批量重命名执行/撤销报告。
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRenameExecuteReport {
    pub renamed_count: usize,
    pub skipped_count: usize,
    pub journal: Vec<RenameJournalEntry>,
}

fn collect_files(
    dir: &Path,
    recursive: bool,
    exts: &HashSet<String>,
    out: &mut Vec<PathBuf>,
) -> Result<(), InspectError> {
    let entries = fs::read_dir(dir).map_err(|source| InspectError::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let mut children: Vec<PathBuf> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|source| InspectError::Io {
            path: dir.display().to_string(),
            source,
        })?;
        children.push(entry.path());
    }
    children.sort();

    for path in children {
        let meta = fs::symlink_metadata(&path).map_err(|source| InspectError::Io {
            path: path.display().to_string(),
            source,
        })?;
        if meta.file_type().is_symlink() {
            continue;
        }
        if meta.is_dir() {
            if recursive {
                collect_files(&path, recursive, exts, out)?;
            }
            continue;
        }
        if !meta.is_file() {
            continue;
        }
        // 跳过隐藏文件（如 .DS_Store）
        if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with('.'))
        {
            continue;
        }
        if !exts.is_empty() {
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_lowercase())
                .unwrap_or_default();
            if !exts.contains(&ext) {
                continue;
            }
        }
        out.push(path);
    }
    Ok(())
}

fn format_seq_placeholders(template: &str, seq: u64) -> String {
    let mut out = template.to_string();
    // 支持 {seq:02} .. {seq:06} 及 {seq}
    for width in 2..=6 {
        let token = format!("{{seq:0{}}}", width);
        if out.contains(&token) {
            out = out.replace(&token, &format!("{:0width$}", seq, width = width));
        }
    }
    out.replace("{seq}", &seq.to_string())
}

fn validate_safe_single_name(name: &str) -> Option<String> {
    if name.trim().is_empty() {
        return Some("目标文件名为空".to_string());
    }
    if name.contains('/') || name.contains('\\') || name == "." || name == ".." {
        return Some("目标文件名包含非法路径分隔符".to_string());
    }
    None
}

fn conflict_key(path: &Path) -> String {
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    {
        path.to_string_lossy().to_lowercase()
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        path.to_string_lossy().into_owned()
    }
}

/// 生成批量重命名 Dry-Run 预览，完整检测批内重名冲突与已存在目标文件冲突。
pub fn preview_batch_rename(
    dir: &Path,
    options: &BatchRenameOptions,
) -> Result<BatchRenamePreviewReport, InspectError> {
    if !dir.is_dir() {
        return Err(InspectError::InvalidOption(format!(
            "目录不存在或不是有效目录: {}",
            dir.display()
        )));
    }

    let regex = if options.use_regex && !options.find.is_empty() {
        Some(
            Regex::new(&options.find)
                .map_err(|e| InspectError::InvalidOption(format!("正则表达式无效: {}", e)))?,
        )
    } else {
        None
    };

    let exts: HashSet<String> = options
        .extensions
        .iter()
        .map(|e| e.trim().trim_start_matches('.').to_lowercase())
        .filter(|e| !e.is_empty())
        .collect();

    let mut files = Vec::new();
    collect_files(dir, options.recursive, &exts, &mut files)?;

    let date_val = if options.date_label.trim().is_empty() {
        // 纯标准库构造 UTC YYYYMMDD，避免引入外部时间库依赖
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format_utc_yyyymmdd(secs)
    } else {
        options.date_label.trim().to_string()
    };

    let source_set: HashSet<String> = files.iter().map(|p| conflict_key(p)).collect();
    let mut target_counts: HashMap<String, usize> = HashMap::new();
    let mut raw_plans: Vec<(PathBuf, PathBuf, String, String, Option<String>)> =
        Vec::with_capacity(files.len());

    for (idx, path) in files.iter().enumerate() {
        let old_name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or_default()
            .to_string();
        let stem = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        let ext_with_dot = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| format!(".{}", e))
            .unwrap_or_default();

        let seq = options.seq_start + idx as u64;
        let mut new_name = if !options.template.trim().is_empty() {
            let filled = format_seq_placeholders(options.template.trim(), seq)
                .replace("{name}", &stem)
                .replace("{ext}", &ext_with_dot)
                .replace("{date}", &date_val);
            if !options.template.contains("{ext}") && !ext_with_dot.is_empty() {
                format!("{}{}", filled, ext_with_dot)
            } else {
                filled
            }
        } else {
            let mut updated_stem = stem.clone();
            if let Some(ref re) = regex {
                updated_stem = re
                    .replace_all(&updated_stem, options.replace.as_str())
                    .into_owned();
            } else if !options.find.is_empty() {
                updated_stem = updated_stem.replace(&options.find, &options.replace);
            }
            format!(
                "{}{}{}{}",
                options.prefix, updated_stem, options.suffix, ext_with_dot
            )
        };

        new_name = match options.case_mode {
            RenameCaseMode::Keep => new_name,
            RenameCaseMode::Lower => new_name.to_lowercase(),
            RenameCaseMode::Upper => new_name.to_uppercase(),
        };

        let invalid_reason = validate_safe_single_name(&new_name);
        let new_path = path
            .parent()
            .map(|p| p.join(&new_name))
            .unwrap_or_else(|| PathBuf::from(&new_name));

        *target_counts.entry(conflict_key(&new_path)).or_insert(0) += 1;
        raw_plans.push((path.clone(), new_path, old_name, new_name, invalid_reason));
    }

    let mut items = Vec::with_capacity(raw_plans.len());
    let mut changed_files = 0usize;
    let mut conflict_count = 0usize;

    for (old_path, new_path, old_name, new_name, invalid_reason) in raw_plans {
        let changed = old_path != new_path;
        let new_key = conflict_key(&new_path);
        let conflict = if let Some(reason) = invalid_reason {
            Some(reason)
        } else if target_counts.get(&new_key).copied().unwrap_or(0) > 1 {
            Some("批内存在多个文件映射到相同目标文件名".to_string())
        } else if changed && new_path.exists() && !source_set.contains(&new_key) {
            Some("目标路径已存在其他文件".to_string())
        } else {
            None
        };

        if changed && conflict.is_none() {
            changed_files += 1;
        }
        if conflict.is_some() {
            conflict_count += 1;
        }

        items.push(RenamePlanItem {
            old_path: old_path.display().to_string(),
            new_path: new_path.display().to_string(),
            old_name,
            new_name,
            changed,
            conflict,
        });
    }

    Ok(BatchRenamePreviewReport {
        directory: dir.display().to_string(),
        total_files: items.len(),
        changed_files,
        conflict_count,
        items,
    })
}

/// 两阶段安全执行批量重命名（拒绝存在冲突的计划），返回可一键撤销的操作日志。
pub fn execute_batch_rename(
    dir: &Path,
    options: &BatchRenameOptions,
) -> Result<BatchRenameExecuteReport, InspectError> {
    let preview = preview_batch_rename(dir, options)?;
    if preview.conflict_count > 0 {
        return Err(InspectError::InvalidOption(format!(
            "存在 {} 项重命名冲突，请先调整规则后再执行",
            preview.conflict_count
        )));
    }

    let pairs: Vec<(PathBuf, PathBuf)> = preview
        .items
        .iter()
        .filter(|i| i.changed)
        .map(|i| (PathBuf::from(&i.old_path), PathBuf::from(&i.new_path)))
        .collect();
    let skipped_count = preview.items.len() - pairs.len();

    let journal = run_two_phase_rename(&pairs)?;
    Ok(BatchRenameExecuteReport {
        renamed_count: journal.len(),
        skipped_count,
        journal,
    })
}

/// 一键撤销上一次批量重命名（按逆向映射执行两阶段安全回滚，默认拒绝覆盖已被新文件占用的原路径）。
pub fn undo_batch_rename(
    journal: &[RenameJournalEntry],
) -> Result<BatchRenameExecuteReport, InspectError> {
    if journal.is_empty() {
        return Ok(BatchRenameExecuteReport {
            renamed_count: 0,
            skipped_count: 0,
            journal: Vec::new(),
        });
    }
    let pairs: Vec<(PathBuf, PathBuf)> = journal
        .iter()
        .rev()
        .map(|e| (PathBuf::from(&e.to_path), PathBuf::from(&e.from_path)))
        .collect();

    // 撤销前预检：核实源文件存在、目标路径未被新文件占用且批内无重复目标
    let source_set: HashSet<String> = pairs.iter().map(|(from, _)| conflict_key(from)).collect();
    let mut target_set: HashSet<String> = HashSet::with_capacity(pairs.len());
    for (from, to) in &pairs {
        if !from.exists() {
            return Err(InspectError::InvalidOption(format!(
                "撤销中止：当前文件不存在（{}），可能已被移动或删除",
                from.display()
            )));
        }
        let to_key = conflict_key(to);
        if !target_set.insert(to_key.clone()) {
            return Err(InspectError::InvalidOption(format!(
                "撤销中止：撤销日志中存在重复目标路径（{}）",
                to.display()
            )));
        }
        if from != to && to.exists() && !source_set.contains(&to_key) {
            return Err(InspectError::InvalidOption(format!(
                "撤销中止：原路径 {} 已被新文件占用，拒绝覆盖",
                to.display()
            )));
        }
    }

    let undone = run_two_phase_rename(&pairs)?;
    Ok(BatchRenameExecuteReport {
        renamed_count: undone.len(),
        skipped_count: 0,
        journal: undone,
    })
}

fn run_two_phase_rename(
    pairs: &[(PathBuf, PathBuf)],
) -> Result<Vec<RenameJournalEntry>, InspectError> {
    if pairs.is_empty() {
        return Ok(Vec::new());
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);

    // 阶段 1：全部先重命名为唯一临时名，避免 a->b, b->a 或大小写变更冲突
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(pairs.len());
    for (idx, (from, to)) in pairs.iter().enumerate() {
        let tmp_name = format!(".ottok_rename_{}_{}_{}", std::process::id(), nonce, idx);
        let tmp_path = from
            .parent()
            .map(|p| p.join(&tmp_name))
            .unwrap_or_else(|| PathBuf::from(&tmp_name));
        if let Err(source) = fs::rename(from, &tmp_path) {
            // 阶段 1 中途失败时，将已暂存的临时文件全部安全回滚至原路径
            for (orig, staged_tmp, _) in staged.into_iter().rev() {
                let _ = fs::rename(&staged_tmp, &orig);
            }
            return Err(InspectError::Io {
                path: from.display().to_string(),
                source,
            });
        }
        staged.push((from.clone(), tmp_path, to.clone()));
    }

    // 阶段 2：从临时名落位到最终目标路径（中途失败时回滚已落位与未落位文件，恢复原状）
    let mut journal = Vec::with_capacity(staged.len());
    let mut committed: Vec<(PathBuf, PathBuf, PathBuf)> = Vec::with_capacity(staged.len());
    let mut remaining = staged.into_iter();
    while let Some((from, tmp, to)) = remaining.next() {
        if let Err(source) = fs::rename(&tmp, &to) {
            // 先把已落位到 to 的文件撤回临时名，再把所有临时名恢复到 from
            let mut to_restore: Vec<(PathBuf, PathBuf)> = Vec::new();
            for (orig_from, orig_tmp, orig_to) in committed.into_iter().rev() {
                let _ = fs::rename(&orig_to, &orig_tmp);
                to_restore.push((orig_tmp, orig_from));
            }
            to_restore.push((tmp, from));
            for (rem_from, rem_tmp, _) in remaining {
                to_restore.push((rem_tmp, rem_from));
            }
            for (src_tmp, orig_from) in to_restore {
                let _ = fs::rename(&src_tmp, &orig_from);
            }
            return Err(InspectError::Io {
                path: to.display().to_string(),
                source,
            });
        }
        journal.push(RenameJournalEntry {
            from_path: from.display().to_string(),
            to_path: to.display().to_string(),
        });
        committed.push((from, tmp, to));
    }
    Ok(journal)
}

/// 将 Unix 秒时间戳转为 UTC `YYYYMMDD`（纯算法，零外部依赖）。
fn format_utc_yyyymmdd(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    // Howard Hinnant civil_from_days 算法
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if m <= 2 { y + 1 } else { y };
    format!("{:04}{:02}{:02}", year, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn previews_executes_and_undoes_template_rename() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("raw_1.txt"), "a").unwrap();
        fs::write(dir.path().join("raw_2.txt"), "b").unwrap();

        let opts = BatchRenameOptions {
            extensions: vec!["txt".to_string()],
            recursive: false,
            find: String::new(),
            replace: String::new(),
            use_regex: false,
            template: "PAY_{date}_{seq:03}".to_string(),
            prefix: String::new(),
            suffix: String::new(),
            case_mode: RenameCaseMode::Keep,
            seq_start: 1,
            date_label: "20261226".to_string(),
        };

        let preview = preview_batch_rename(dir.path(), &opts).unwrap();
        assert_eq!(preview.changed_files, 2);
        assert_eq!(preview.conflict_count, 0);
        assert_eq!(preview.items[0].new_name, "PAY_20261226_001.txt");

        let exec = execute_batch_rename(dir.path(), &opts).unwrap();
        assert_eq!(exec.renamed_count, 2);
        assert!(dir.path().join("PAY_20261226_001.txt").exists());
        assert!(dir.path().join("PAY_20261226_002.txt").exists());

        let undone = undo_batch_rename(&exec.journal).unwrap();
        assert_eq!(undone.renamed_count, 2);
        assert!(dir.path().join("raw_1.txt").exists());
        assert!(dir.path().join("raw_2.txt").exists());
    }

    #[test]
    fn detects_duplicate_target_conflict() {
        let dir = tempdir().unwrap();
        fs::write(dir.path().join("a1.csv"), "1").unwrap();
        fs::write(dir.path().join("a2.csv"), "2").unwrap();

        let opts = BatchRenameOptions {
            extensions: vec![],
            recursive: false,
            find: "[0-9]+".to_string(),
            replace: "X".to_string(),
            use_regex: true,
            template: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            case_mode: RenameCaseMode::Keep,
            seq_start: 1,
            date_label: String::new(),
        };

        let preview = preview_batch_rename(dir.path(), &opts).unwrap();
        assert_eq!(preview.conflict_count, 2);
        assert!(execute_batch_rename(dir.path(), &opts).is_err());
    }

    #[test]
    fn undo_refuses_to_overwrite_newly_created_file() {
        let dir = tempdir().unwrap();
        let orig = dir.path().join("a.txt");
        fs::write(&orig, "original-content").unwrap();

        let opts = BatchRenameOptions {
            extensions: vec!["txt".to_string()],
            recursive: false,
            find: "a".to_string(),
            replace: "b".to_string(),
            use_regex: false,
            template: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            case_mode: RenameCaseMode::Keep,
            seq_start: 1,
            date_label: String::new(),
        };

        let exec = execute_batch_rename(dir.path(), &opts).unwrap();
        assert_eq!(exec.renamed_count, 1);
        assert!(dir.path().join("b.txt").exists());

        // 用户在原路径新建了一个全新的 a.txt
        fs::write(&orig, "brand-new-file").unwrap();

        // 撤销必须拒绝覆盖新文件
        let err = undo_batch_rename(&exec.journal).unwrap_err();
        assert!(err.to_string().contains("占用"));
        assert_eq!(fs::read_to_string(&orig).unwrap(), "brand-new-file");
        assert_eq!(
            fs::read_to_string(dir.path().join("b.txt")).unwrap(),
            "original-content"
        );
    }
}
