//! AI 与 MCP 共享上下文脱敏、敏感统计防护、路径剥离与载荷预算裁剪引擎。
//!
//! 核心安全不变式：
//! 1. 凭据与密钥（Bearer / Basic / Cookie / URL 凭据 / PEM 私钥 / JWT / `sk-*`/`sk_*` / KV 密钥）
//!    在**所有** `DataAccessLevel`（包含 `Raw`）下均强制擦除；
//! 2. `Masked` 模式下叠加 PII 脱敏（含国际/分隔符手机号、18 位身份证、分组/连续银行卡、邮箱、IPv4）
//!    与表头感知列脱敏（含 RFC 4180 多行引号续行感知）；
//! 3. `Metadata` 模式下彻底剥离所有样本行、异常详情、Top-K 值、对账差异值、日志堆栈片段及数据行伪表头；
//! 4. 所有本地绝对目录路径（含空格路径）均剥离为文件名标签，防止宿主环境路径泄露。

use std::path::Path;
use std::sync::OnceLock;

use regex::Regex;
use sha2::{Digest, Sha256};

use crate::batch_inspect::DirectoryInspectReport;
use crate::inspect::{
    FileInspectReport, for_each_delimited_field, join_delimited_fields, split_delimited_fields,
    write_delimited_field,
};
use crate::log_ops::LogAnalyzeReport;
use crate::mask::{MaskStrategy, apply_mask};
use crate::profile::{ColumnProfile, FileProfileReport, ValueFrequency};
use crate::reconcile::ReconcileReport;
use crate::sample::BudgetedPreview;
use crate::search::FileSearchReport;
use crate::sidecar::{ChkManifest, ChkVerifyResult, DirectoryChkVerifyReport};
use crate::sniff::FileSniffResult;
use crate::tool_registry::{BudgetMeta, DataAccessLevel};

/// 数值统计防单条还原的最小聚合样本数阈值。
const MIN_NUMERIC_AGGREGATE_SAMPLES: u64 = 5;
/// 单文件表头敏感规则表上限：超出后自边界列起自动进入 fail-closed 强制脱敏，避免无限增长。
const MAX_HEADER_RULES: usize = 4096;

/// 表头感知脱敏上下文：携带可选分隔符、表头行文本及表头是否被预算截断（截断时自未知边界列起 fail-closed 强制脱敏）。
#[derive(Debug, Clone, Copy, Default)]
pub struct HeaderHint<'a> {
    pub delimiter: Option<char>,
    pub header_line: Option<&'a str>,
    pub header_truncated: bool,
}

#[derive(Debug, Clone)]
struct HeaderPolicy {
    delimiter: char,
    expected_cols: usize,
    rules: Vec<(usize, MaskStrategy)>,
    /// Fail-closed 边界：所有列索引 `>= col` 的字段均按未知高敏列强制擦除（`Raw` -> `[REDACTED_SECRET]`，`Masked` -> `***`）。
    fail_closed_from_col: Option<usize>,
}

impl HeaderPolicy {
    fn has_active_enforcement(&self) -> bool {
        !self.rules.is_empty() || self.fail_closed_from_col.is_some()
    }
}

static RE_PEM_BLOCK: OnceLock<Option<Regex>> = OnceLock::new();
static RE_PEM_HEADER: OnceLock<Option<Regex>> = OnceLock::new();
static RE_BEARER: OnceLock<Option<Regex>> = OnceLock::new();
static RE_BASIC_AUTH_HDR: OnceLock<Option<Regex>> = OnceLock::new();
static RE_BASIC_B64: OnceLock<Option<Regex>> = OnceLock::new();
static RE_COOKIE_HDR: OnceLock<Option<Regex>> = OnceLock::new();
static RE_URL_USERINFO: OnceLock<Option<Regex>> = OnceLock::new();
static RE_JWT: OnceLock<Option<Regex>> = OnceLock::new();
static RE_API_TOKEN: OnceLock<Option<Regex>> = OnceLock::new();
static RE_KV_CANDIDATE: OnceLock<Option<Regex>> = OnceLock::new();
static RE_EMAIL: OnceLock<Option<Regex>> = OnceLock::new();
static RE_IPV4: OnceLock<Option<Regex>> = OnceLock::new();
static RE_FORMATTED_PHONE: OnceLock<Option<Regex>> = OnceLock::new();
static RE_FORMATTED_CARD: OnceLock<Option<Regex>> = OnceLock::new();
static RE_WIN_ABS_PATH_SPACED: OnceLock<Option<Regex>> = OnceLock::new();
static RE_WIN_ABS_PATH: OnceLock<Option<Regex>> = OnceLock::new();
static RE_POSIX_ABS_PATH_SPACED: OnceLock<Option<Regex>> = OnceLock::new();
static RE_POSIX_ABS_PATH: OnceLock<Option<Regex>> = OnceLock::new();

fn pem_block_regex() -> Option<&'static Regex> {
    RE_PEM_BLOCK
        .get_or_init(|| {
            Regex::new(
                r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----.*?-----END [A-Z0-9 ]*PRIVATE KEY-----",
            )
            .ok()
        })
        .as_ref()
}

fn pem_header_regex() -> Option<&'static Regex> {
    RE_PEM_HEADER
        .get_or_init(|| Regex::new(r"-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----[^\r\n]*").ok())
        .as_ref()
}

fn bearer_regex() -> Option<&'static Regex> {
    RE_BEARER
        .get_or_init(|| Regex::new(r"(?i)\bBearer\s+[A-Za-z0-9._~+/=-]{6,}").ok())
        .as_ref()
}

fn basic_auth_hdr_regex() -> Option<&'static Regex> {
    RE_BASIC_AUTH_HDR
        .get_or_init(|| {
            Regex::new(r"(?i)(Authorization\s*:\s*Basic\s+)([A-Za-z0-9._~+/=-]{6,})").ok()
        })
        .as_ref()
}

fn basic_b64_regex() -> Option<&'static Regex> {
    RE_BASIC_B64
        .get_or_init(|| Regex::new(r"\b(Basic\s+)([A-Za-z0-9+/]{8,}={1,2})").ok())
        .as_ref()
}

fn cookie_hdr_regex() -> Option<&'static Regex> {
    RE_COOKIE_HDR
        .get_or_init(|| Regex::new(r"(?im)\b(Set-Cookie|Cookie)(\s*:\s*)([^\r\n]+)").ok())
        .as_ref()
}

fn url_userinfo_regex() -> Option<&'static Regex> {
    RE_URL_USERINFO
        .get_or_init(|| {
            Regex::new(r"(?i)\b([a-z][a-z0-9+.-]{1,15}://)([^\s/@:]+):([^\s/@]+)@").ok()
        })
        .as_ref()
}

fn jwt_regex() -> Option<&'static Regex> {
    RE_JWT
        .get_or_init(|| {
            Regex::new(r"\beyJ[A-Za-z0-9_-]{8,}\.eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\b").ok()
        })
        .as_ref()
}

fn api_token_regex() -> Option<&'static Regex> {
    RE_API_TOKEN
        .get_or_init(|| {
            Regex::new(
                r"\b(?:sk-[A-Za-z0-9_-]{8,}|sk_[A-Za-z0-9_]{10,}|rk_[A-Za-z0-9_]{10,}|pk_live_[A-Za-z0-9_]{10,}|ak-[A-Za-z0-9_-]{8,}|AKIA[0-9A-Z]{16}|ghp_[A-Za-z0-9]{16,}|gho_[A-Za-z0-9]{16,}|github_pat_[A-Za-z0-9_]{16,}|xox[baprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{20,}|ya29\.[0-9A-Za-z_-]{20,})\b",
            )
            .ok()
        })
        .as_ref()
}

fn kv_candidate_regex() -> Option<&'static Regex> {
    RE_KV_CANDIDATE
        .get_or_init(|| {
            Regex::new(
                r#"(?i)([A-Za-z0-9_.-]*(?:password|passwd|pwd|secret|api[_-]?key|apikey|access[_-]?key|private[_-]?key|token|sessionid|jsessionid|phpsessid|credential|passphrase|privatekey)[A-Za-z0-9_.-]*|\bsession\b|\bsid\b)(["']?\s*[:=]\s*)("(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'|[^\s,;'"&}\]]+)"#,
            )
            .ok()
        })
        .as_ref()
}

fn email_regex() -> Option<&'static Regex> {
    RE_EMAIL
        .get_or_init(|| Regex::new(r"\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b").ok())
        .as_ref()
}

fn ipv4_regex() -> Option<&'static Regex> {
    RE_IPV4
        .get_or_init(|| {
            Regex::new(
                r"\b(?:(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\.){3}(?:25[0-5]|2[0-4]\d|1\d\d|[1-9]?\d)\b",
            )
            .ok()
        })
        .as_ref()
}

fn formatted_phone_regex() -> Option<&'static Regex> {
    RE_FORMATTED_PHONE
        .get_or_init(|| {
            Regex::new(r"(?:\+86[\s-]?1[3-9]\d[\s-]?\d{4}[\s-]?\d{4}|1[3-9]\d[\s-]\d{4}[\s-]\d{4})")
                .ok()
        })
        .as_ref()
}

fn formatted_card_regex() -> Option<&'static Regex> {
    RE_FORMATTED_CARD
        .get_or_init(|| Regex::new(r"\d{4}(?:[ -]\d{4}){3}(?:[ -]\d{1,3})?").ok())
        .as_ref()
}

fn win_abs_path_spaced_regex() -> Option<&'static Regex> {
    RE_WIN_ABS_PATH_SPACED
        .get_or_init(|| {
            Regex::new(
                r#"(?:\\\\\?\\)?[A-Za-z]:\\(?:[^\s:;,"'<>|)\]/\\：，。！？（）]+(?: [^\s:;,"'<>|)\]/\\：，。！？（）]+)*\\)+[^\s:;,"'<>|)\]/\\：，。！？（）]+(?: [^\s:;,"'<>|)\]/\\：，。！？（）]+\.[A-Za-z0-9_-]+)?"#,
            )
            .ok()
        })
        .as_ref()
}

fn win_abs_path_regex() -> Option<&'static Regex> {
    RE_WIN_ABS_PATH
        .get_or_init(|| Regex::new(r#"(?:\\\\\?\\)?[A-Za-z]:\\[^\s:;,"'<>|)\]]+"#).ok())
        .as_ref()
}

fn posix_abs_path_spaced_regex() -> Option<&'static Regex> {
    RE_POSIX_ABS_PATH_SPACED
        .get_or_init(|| {
            Regex::new(
                r#"(^|[^A-Za-z0-9_.:/-])(/(?:[^\s:;,"'<>|)\]/\\：，。！？（）]+(?: [^\s:;,"'<>|)\]/\\：，。！？（）]+)*/)+[^\s:;,"'<>|)\]/\\：，。！？（）]+(?: [^\s:;,"'<>|)\]/\\：，。！？（）]+\.[A-Za-z0-9_-]+)?)"#,
            )
            .ok()
        })
        .as_ref()
}

fn posix_abs_path_regex() -> Option<&'static Regex> {
    RE_POSIX_ABS_PATH
        .get_or_init(|| {
            Regex::new(r#"(^|[^A-Za-z0-9_.:/-])(/(?:[^\s:;,"'<>|)\]/]+/)+[^\s:;,"'<>|)\]/]+)"#).ok()
        })
        .as_ref()
}

fn is_secret_key_name(key: &str) -> bool {
    let lower = key.to_ascii_lowercase();
    let segs: Vec<&str> = lower
        .split(['_', '-', '.'])
        .filter(|s| !s.is_empty())
        .collect();
    // 排除常见无害计数/额度键（如 max_tokens / prompt_tokens / total_tokens / token_count）
    if segs.contains(&"tokens")
        || lower.ends_with("_count")
        || lower.ends_with("_limit")
        || lower.ends_with("_budget")
        || lower == "max_token"
    {
        return false;
    }

    for seg in &segs {
        if matches!(
            *seg,
            "password"
                | "passwd"
                | "pwd"
                | "secret"
                | "apikey"
                | "token"
                | "sessionid"
                | "jsessionid"
                | "phpsessid"
                | "credential"
                | "credentials"
                | "passphrase"
                | "privatekey"
        ) {
            return true;
        }
    }

    lower.contains("api_key")
        || lower.contains("api-key")
        || lower.contains("private_key")
        || lower.contains("private-key")
        || lower.contains("access_key")
        || lower.contains("access-key")
        || lower.contains("secret_key")
        || lower.contains("secret-key")
        || lower.contains("client_secret")
        || lower.contains("auth_token")
        || lower.contains("x-api-key")
        || lower.contains("x_api_key")
        || lower == "session"
        || lower == "sid"
}

fn apply_static_replacement(
    current: &mut String,
    count: &mut usize,
    re: Option<&Regex>,
    replacement: &str,
) {
    if let Some(re) = re {
        let mut hits = 0usize;
        let replaced = re.replace_all(current, |_caps: &regex::Captures| {
            hits += 1;
            replacement
        });
        if hits > 0 {
            *current = replaced.into_owned();
            *count += hits;
        }
    }
}

/// 强制擦除凭据与密钥（在 `Metadata` / `Masked` / `Raw` 全部模式下均生效）。
pub fn redact_secrets(text: &str) -> (String, usize) {
    let mut current = text.to_string();
    let mut count = 0usize;

    apply_static_replacement(
        &mut current,
        &mut count,
        pem_block_regex(),
        "[REDACTED_PRIVATE_KEY]",
    );
    apply_static_replacement(
        &mut current,
        &mut count,
        pem_header_regex(),
        "[REDACTED_PRIVATE_KEY]",
    );
    apply_static_replacement(
        &mut current,
        &mut count,
        bearer_regex(),
        "Bearer [REDACTED_SECRET]",
    );

    if let Some(re) = basic_auth_hdr_regex() {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let prefix = caps.get(1).map_or("Authorization: Basic ", |m| m.as_str());
            let val = caps.get(2).map_or("", |m| m.as_str());
            if val == "[REDACTED_SECRET]" {
                return format!("{prefix}{val}");
            }
            hits += 1;
            format!("{prefix}[REDACTED_SECRET]")
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    if let Some(re) = basic_b64_regex() {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let prefix = caps.get(1).map_or("Basic ", |m| m.as_str());
            hits += 1;
            format!("{prefix}[REDACTED_SECRET]")
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    if let Some(re) = cookie_hdr_regex() {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let hdr = caps.get(1).map_or("Cookie", |m| m.as_str());
            let sep = caps.get(2).map_or(": ", |m| m.as_str());
            let val = caps.get(3).map_or("", |m| m.as_str());
            if val.trim() == "[REDACTED_COOKIE]" {
                return format!("{hdr}{sep}{val}");
            }
            hits += 1;
            format!("{hdr}{sep}[REDACTED_COOKIE]")
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    if let Some(re) = url_userinfo_regex() {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let scheme = caps.get(1).map_or("", |m| m.as_str());
            let user = caps.get(2).map_or("", |m| m.as_str());
            let pass = caps.get(3).map_or("", |m| m.as_str());
            if pass == "[REDACTED_SECRET]" {
                return format!("{scheme}{user}:{pass}@");
            }
            hits += 1;
            format!("{scheme}{user}:[REDACTED_SECRET]@")
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    apply_static_replacement(&mut current, &mut count, jwt_regex(), "[REDACTED_JWT]");
    apply_static_replacement(
        &mut current,
        &mut count,
        api_token_regex(),
        "[REDACTED_TOKEN]",
    );

    if let Some(re) = kv_candidate_regex() {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let key = caps.get(1).map_or("", |m| m.as_str());
            let sep = caps.get(2).map_or("=", |m| m.as_str());
            let val = caps.get(3).map_or("", |m| m.as_str());
            if !is_secret_key_name(key) {
                return format!("{key}{sep}{val}");
            }
            if val == "[REDACTED_SECRET]"
                || val == "\"[REDACTED_SECRET]\""
                || val == "'[REDACTED_SECRET]'"
                || val == "[REDACTED_TOKEN]"
                || val == "\"[REDACTED_TOKEN]\""
                || val == "[REDACTED_JWT]"
                || val == "\"[REDACTED_JWT]\""
                || val == "\"\""
                || val == "''"
            {
                return format!("{key}{sep}{val}");
            }
            hits += 1;
            if val.len() >= 2 && val.starts_with('"') && val.ends_with('"') {
                format!("{key}{sep}\"[REDACTED_SECRET]\"")
            } else if val.len() >= 2 && val.starts_with('\'') && val.ends_with('\'') {
                format!("{key}{sep}'[REDACTED_SECRET]'")
            } else {
                format!("{key}{sep}[REDACTED_SECRET]")
            }
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    (current, count)
}

/// 将任意文本中已知路径前缀（支持含空格与任意 Unicode 目录名）替换为纯文件名标签，并兜底剥离其余绝对路径。
pub fn strip_known_paths_in_text(text: &str, known_paths: &[&Path]) -> (String, usize) {
    let mut current = text.to_string();
    let mut count = 0usize;

    // 收集原始与规范化后的路径候选，按字节长度降序替换以优先匹配最长完整路径
    let mut candidates: Vec<String> = Vec::with_capacity(known_paths.len() * 2);
    for &p in known_paths {
        let raw = p.to_string_lossy().into_owned();
        if !raw.is_empty() {
            candidates.push(raw);
        }
        if let Ok(canon) = std::fs::canonicalize(p) {
            let cs = canon.to_string_lossy().into_owned();
            if !cs.is_empty() {
                candidates.push(cs);
            }
        }
    }
    candidates.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    candidates.dedup();

    for cand in &candidates {
        if cand.len() < 2 || (!cand.contains('/') && !cand.contains('\\')) {
            continue;
        }
        if current.contains(cand.as_str()) {
            let trimmed_dir = cand.trim_end_matches(['/', '\\']);
            // 若该候选是目录前缀（后接 `/` 或 `\`），将 `<dir>/<rest>` 整体缩减为 `<rest>` 的文件名
            let with_slash = format!("{trimmed_dir}/");
            let with_bslash = format!("{trimmed_dir}\\");
            if current.contains(&with_slash) {
                current = current.replace(&with_slash, "");
                count += 1;
            }
            if current.contains(&with_bslash) {
                current = current.replace(&with_bslash, "");
                count += 1;
            }
            if current.contains(cand.as_str()) {
                let label = sanitize_file_label(cand);
                current = current.replace(cand.as_str(), &label);
                count += 1;
            }
        }
    }

    let (cleaned, regex_hits) = strip_absolute_paths_in_text(&current);
    (cleaned, count + regex_hits)
}

/// 将任意错误或诊断文本中内嵌的 POSIX / Windows 绝对路径（含空格目录）剥离为纯文件名标签。
pub fn strip_absolute_paths_in_text(text: &str) -> (String, usize) {
    let mut current = text.to_string();
    let mut count = 0usize;

    for re in [win_abs_path_spaced_regex(), win_abs_path_regex()]
        .into_iter()
        .flatten()
    {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let raw = caps.get(0).map_or("", |m| m.as_str());
            hits += 1;
            sanitize_file_label(raw)
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    for re in [posix_abs_path_spaced_regex(), posix_abs_path_regex()]
        .into_iter()
        .flatten()
    {
        let mut hits = 0usize;
        let replaced = re.replace_all(&current, |caps: &regex::Captures| {
            let prefix = caps.get(1).map_or("", |m| m.as_str());
            let raw = caps.get(2).map_or("", |m| m.as_str());
            hits += 1;
            format!("{prefix}{}", sanitize_file_label(raw))
        });
        if hits > 0 {
            current = replaced.into_owned();
            count += hits;
        }
    }

    (current, count)
}

/// 按数据访问等级执行统一文本脱敏，返回 `(脱敏后文本, 脱敏命中次数)`。
pub fn redact_text(text: &str, level: DataAccessLevel) -> (String, usize) {
    if text.is_empty() {
        return (String::new(), 0);
    }
    match level {
        DataAccessLevel::Metadata => ("[OMITTED]".to_string(), 1),
        DataAccessLevel::Raw => redact_secrets(text),
        DataAccessLevel::Masked => {
            let (mut current, mut count) = redact_secrets(text);

            // 1. 邮箱脱敏（复用 mask::apply_mask）
            if let Some(re) = email_regex() {
                let mut hits = 0usize;
                let replaced = re.replace_all(&current, |caps: &regex::Captures| {
                    hits += 1;
                    apply_mask(caps.get(0).map_or("", |m| m.as_str()), MaskStrategy::Email)
                });
                if hits > 0 {
                    current = replaced.into_owned();
                    count += hits;
                }
            }

            // 2. 分组/国际格式银行卡与手机号（如 `6222 0212 3456 7890`、`+8613812345678`、`138-1234-5678`）
            let (fmt_masked, fmt_hits) = redact_formatted_numeric_pii(&current);
            if fmt_hits > 0 {
                current = fmt_masked;
                count += fmt_hits;
            }

            // 3. 连续 18 位中国身份证 / 16~19 位银行卡 / 11 位中国大陆手机号（含 `ID110101...` 等前缀）
            let (num_masked, num_hits) = redact_numeric_pii(&current);
            if num_hits > 0 {
                current = num_masked;
                count += num_hits;
            }

            // 4. IPv4 脱敏（保留首尾段形态，隐藏中间段）
            if let Some(re) = ipv4_regex() {
                let mut hits = 0usize;
                let replaced = re.replace_all(&current, |caps: &regex::Captures| {
                    let ip = caps.get(0).map_or("", |m| m.as_str());
                    hits += 1;
                    mask_ipv4(ip)
                });
                if hits > 0 {
                    current = replaced.into_owned();
                    count += hits;
                }
            }

            (current, count)
        }
    }
}

/// 剥离本地绝对/相对目录路径，仅保留安全文件名标签（兼容 POSIX `/` 与 Windows `\`）。
pub fn sanitize_file_label(path: &str) -> String {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return "(unknown)".to_string();
    }
    let base = trimmed
        .rsplit(['/', '\\'])
        .find(|seg| !seg.is_empty())
        .unwrap_or("(unknown)");
    let (clean, _) = redact_secrets(base);
    clean
}

/// 将来自业务文件的非授信内容包裹在明确的数据边界中，防止指令注入越界。
pub fn wrap_untrusted_context(content: &str) -> String {
    let neutralized = content.replace("</untrusted_file_data>", "<\\/untrusted_file_data>");
    format!("<untrusted_file_data>\n{neutralized}\n</untrusted_file_data>")
}

/// 计算载荷的 SHA-256 小写十六进制摘要，用于外发确认与审计绑定。
pub fn compute_payload_digest(payload: &str) -> String {
    let digest = Sha256::digest(payload.as_bytes());
    format!("{digest:x}")
}

/// 在 UTF-8 字符边界安全截断字节长度（绝不 panic、绝不截断多字节字符）。
pub fn truncate_utf8_bytes(text: &str, max_bytes: usize) -> &str {
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

/// 判断表头列名是否为凭据/密钥类字段（此类列在 `Metadata`、`Masked` 与 `Raw` 全部模式下均强制擦除为 `[REDACTED_SECRET]`）。
/// 显式排除无害计数类字段（如 `max_tokens` / `prompt_tokens` / `total_tokens` / `token_count`）。
pub fn is_credential_header(header: &str) -> bool {
    let trimmed = header.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.contains("密码")
        || trimmed.contains("口令")
        || trimmed.contains("密钥")
        || trimmed.contains("秘钥")
        || trimmed.contains("令牌")
        || trimmed.contains("凭证")
    {
        return true;
    }
    let lower = trimmed.to_ascii_lowercase();
    let segs: Vec<&str> = lower
        .split(['_', '-', '.', ' '])
        .filter(|s| !s.is_empty())
        .collect();
    if segs.contains(&"tokens")
        || lower.ends_with("_count")
        || lower.ends_with("_limit")
        || lower.ends_with("_budget")
        || lower == "max_token"
    {
        return false;
    }
    if segs.iter().any(|&seg| {
        matches!(
            seg,
            "password"
                | "passwd"
                | "pwd"
                | "secret"
                | "apikey"
                | "token"
                | "auth"
                | "sessionid"
                | "jsessionid"
                | "phpsessid"
                | "credential"
                | "credentials"
                | "passphrase"
                | "privatekey"
        )
    }) {
        return true;
    }
    lower.contains("api_key")
        || lower.contains("api-key")
        || lower.contains("access_key")
        || lower.contains("access-key")
        || lower.contains("private_key")
        || lower.contains("private-key")
        || lower.contains("secret_key")
        || lower.contains("secret-key")
        || lower.contains("client_secret")
        || lower.contains("auth_token")
        || lower.contains("session_id")
        || lower.contains("session-id")
        || lower.contains("x-api-key")
        || lower.contains("x_api_key")
}

/// 批量识别分隔符表头中的凭据/密钥列索引。
pub fn detect_credential_header_columns(headers: &[String]) -> Vec<usize> {
    headers
        .iter()
        .enumerate()
        .filter_map(|(idx, h)| is_credential_header(h).then_some(idx))
        .collect()
}

/// 根据表头列名推导敏感字段脱敏策略（凭据类返回 `MaskStrategy::Redact`，普通 PII 返回对应掩码策略）。
pub fn detect_header_mask_strategy(header: &str) -> Option<MaskStrategy> {
    let lower = header.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return None;
    }
    if is_credential_header(header) {
        return Some(MaskStrategy::Redact);
    }
    if lower.contains("cert")
        || lower.contains("id_no")
        || lower.contains("idno")
        || lower.contains("id_card")
        || lower.contains("idcard")
        || header.contains("证件")
        || header.contains("身份证")
    {
        return Some(MaskStrategy::IdCard);
    }
    if lower.contains("mobile")
        || lower.contains("phone")
        || lower.contains("tel")
        || header.contains("手机")
        || header.contains("电话")
    {
        return Some(MaskStrategy::Phone);
    }
    if lower.contains("acct")
        || lower.contains("account")
        || lower.contains("card")
        || header.contains("账号")
        || header.contains("卡号")
        || header.contains("银行卡")
    {
        return Some(MaskStrategy::BankCard);
    }
    if lower.contains("email") || lower.contains("mail") || header.contains("邮箱") {
        return Some(MaskStrategy::Email);
    }
    if lower.contains("cust_name")
        || lower.contains("custname")
        || lower.contains("real_name")
        || lower.contains("realname")
        || lower.contains("user_name")
        || lower.contains("username")
        || lower == "name"
        || lower.ends_with("_name")
        || header.contains("姓名")
        || header.contains("户名")
    {
        return Some(MaskStrategy::Name);
    }
    None
}

/// 批量识别分隔符表头中的敏感列索引与脱敏策略。
pub fn detect_sensitive_header_columns(headers: &[String]) -> Vec<(usize, MaskStrategy)> {
    headers
        .iter()
        .enumerate()
        .filter_map(|(idx, h)| detect_header_mask_strategy(h).map(|s| (idx, s)))
        .collect()
}

/// 零大数组分配全量流式解析表头列（不以 `MAX_PROFILE_COLUMNS` 截断安全扫描）：
/// 1. 对非敏感列零堆分配，因此 70,001 列宽表全量扫描安全规则开销极低；
/// 2. 命中规则数达到 `MAX_HEADER_RULES` 或表头行本身被截断（`header_truncated == true`）时，
///    设置 `fail_closed_from_col`，确保边界之后全部列无条件强制擦除。
fn build_header_policy(
    hdr: &str,
    delimiter: Option<char>,
    level: DataAccessLevel,
    header_truncated: bool,
    require_header_heuristic: bool,
) -> Option<HeaderPolicy> {
    let d = delimiter.or_else(|| guess_line_delimiter(hdr))?;
    if require_header_heuristic && !looks_like_header_line_inner(hdr, d, header_truncated) {
        return None;
    }

    let mut total_cols = 0usize;
    let mut rules = Vec::new();
    let mut fail_closed_from_col: Option<usize> = None;

    for_each_delimited_field(hdr, d, true, |idx, field| {
        total_cols = idx + 1;
        if let Some(strategy) = detect_header_mask_strategy(field) {
            if level == DataAccessLevel::Raw && strategy != MaskStrategy::Redact {
                return;
            }
            if rules.len() < MAX_HEADER_RULES {
                rules.push((idx, strategy));
            } else if fail_closed_from_col.is_none() {
                fail_closed_from_col = Some(idx);
            }
        }
    });

    if header_truncated {
        // 截断表头的最后一个字段可能被拦腰切断（如 `user_pass` 缺了 `word`），因此自最后一个字段起 fail-closed
        let trunc_bound = total_cols.saturating_sub(1);
        fail_closed_from_col =
            Some(fail_closed_from_col.map_or(trunc_bound, |prev| prev.min(trunc_bound)));
    }

    Some(HeaderPolicy {
        delimiter: d,
        expected_cols: total_cols,
        rules,
        fail_closed_from_col,
    })
}

/// 启发式判断首行是否为合法分隔符表头（而非数据行），用于在 `hasHeader: false` 或搜索/对账时自动启用表头感知脱敏。
/// 全量零 `Vec<String>` 分配流式遍历；支持 >64 字节的超长合法表头名（如 257 字节 `_password`）。
pub fn looks_like_header_line(line: &str, delimiter: char) -> bool {
    looks_like_header_line_inner(line, delimiter, false)
}

fn looks_like_header_line_inner(line: &str, delimiter: char, header_truncated: bool) -> bool {
    let mut field_count = 0usize;
    let mut valid = true;
    let mut has_known_header = false;
    let mut all_ascii_ident = true;
    // 若表头被截断，忽略末尾可能不完整的残片字段再做启发式判断
    let check_slice = if header_truncated {
        line.rfind(delimiter).map_or(line, |pos| &line[..pos])
    } else {
        line
    };

    for_each_delimited_field(check_slice, delimiter, true, |_idx, raw| {
        if !valid {
            return;
        }
        field_count += 1;
        let f = raw.trim();
        if f.is_empty() || looks_like_raw_data_value(f) {
            valid = false;
            return;
        }
        let is_sensitive_or_cn =
            detect_header_mask_strategy(f).is_some() || is_known_chinese_schema_label(f);
        if is_sensitive_or_cn {
            has_known_header = true;
            if f.len() > 4096 {
                valid = false;
            }
            return;
        }
        if f.len() > 512 {
            valid = false;
            return;
        }
        if !is_ascii_identifier_label(f) {
            all_ascii_ident = false;
        }
    });

    valid && field_count >= 2 && (has_known_header || all_ascii_ident)
}

/// 对单行分隔符记录执行流式表头感知列脱敏与内容级 PII/密钥脱敏（零全列 `Vec<String>` 分配）。
/// 在 `Raw` 模式下仅强制擦除凭据列（`MaskStrategy::Redact`）与行内密钥，保留普通 PII 原文。
pub fn redact_delimited_row(
    row: &str,
    delimiter: char,
    csv_quoted: bool,
    header_rules: &[(usize, MaskStrategy)],
    level: DataAccessLevel,
) -> (String, usize) {
    redact_delimited_row_bounded(row, delimiter, csv_quoted, header_rules, None, level)
}

fn redact_delimited_row_bounded(
    row: &str,
    delimiter: char,
    csv_quoted: bool,
    header_rules: &[(usize, MaskStrategy)],
    fail_closed_from_col: Option<usize>,
    level: DataAccessLevel,
) -> (String, usize) {
    match level {
        DataAccessLevel::Metadata => ("[OMITTED]".to_string(), 1),
        DataAccessLevel::Raw | DataAccessLevel::Masked => {
            if level == DataAccessLevel::Raw
                && fail_closed_from_col.is_none()
                && !header_rules
                    .iter()
                    .any(|&(_, strategy)| strategy == MaskStrategy::Redact)
            {
                return redact_secrets(row);
            }

            let mut total_hits = 0usize;
            let mut out_bytes: Vec<u8> = Vec::with_capacity(row.len());
            let mut delim_buf = [0u8; 4];
            let delim_bytes = delimiter.encode_utf8(&mut delim_buf).as_bytes();

            for_each_delimited_field(row, delimiter, csv_quoted, |idx, field| {
                if idx > 0 {
                    out_bytes.extend_from_slice(delim_bytes);
                }
                if field.is_empty() {
                    return;
                }
                let (clean, hits) =
                    mask_single_cell(field, idx, header_rules, fail_closed_from_col, level);
                total_hits += hits;
                let _ = write_delimited_field(&mut out_bytes, &clean, delimiter);
            });

            let text = String::from_utf8(out_bytes)
                .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned());
            (text, total_hits)
        }
    }
}

/// 跨行 RFC 4180 引号状态机，确保多行引号续行不会因物理换行产生列漂移而漏脱敏。
#[derive(Debug, Clone, Copy, Default)]
struct CsvQuoteState {
    in_quotes: bool,
    active_col: usize,
}

fn redact_delimited_row_stateful(
    row: &str,
    policy: &HeaderPolicy,
    level: DataAccessLevel,
    state: &mut CsvQuoteState,
) -> (String, usize) {
    // 若不在已知引号续行内，但本行存在奇数个引号且首个引号出现在第一个分隔符之前（如从中间行开始预览续行），
    // 按右侧列数对齐续行尾部字段，防止列漂移漏脱敏。
    if !state.in_quotes
        && has_odd_unescaped_quotes(row)
        && let Some(res) = try_redact_orphan_continuation_line(row, policy, level)
    {
        return res;
    }

    let delimiter = policy.delimiter;
    let mut out = String::with_capacity(row.len());
    let mut cell = String::new();
    let mut col_idx = if state.in_quotes { state.active_col } else { 0 };
    let mut cell_was_quoted = state.in_quotes;
    let mut in_quotes = state.in_quotes;
    let mut total_hits = 0usize;

    let mut chars = row.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if in_quotes && chars.peek() == Some(&'"') {
                cell.push('"');
                chars.next();
            } else {
                in_quotes = !in_quotes;
                if in_quotes {
                    cell_was_quoted = true;
                }
            }
        } else if ch == delimiter && !in_quotes {
            let (masked, hits) = mask_single_cell(
                &cell,
                col_idx,
                &policy.rules,
                policy.fail_closed_from_col,
                level,
            );
            total_hits += hits;
            push_csv_cell_preserving_quote(&mut out, &masked, delimiter, cell_was_quoted);
            out.push(delimiter);
            cell.clear();
            col_idx += 1;
            cell_was_quoted = false;
        } else {
            cell.push(ch);
        }
    }

    let (masked, hits) = mask_single_cell(
        &cell,
        col_idx,
        &policy.rules,
        policy.fail_closed_from_col,
        level,
    );
    total_hits += hits;
    if in_quotes {
        // 本行在引号内结束：保持未闭合引号形态供下行继续
        if !state.in_quotes || col_idx != state.active_col {
            out.push('"');
        }
        out.push_str(&masked.replace('"', "\"\""));
        state.in_quotes = true;
        state.active_col = col_idx;
    } else {
        if state.in_quotes && col_idx == state.active_col {
            // 续行在此列闭合引号
            out.push_str(&masked.replace('"', "\"\""));
            out.push('"');
        } else {
            push_csv_cell_preserving_quote(&mut out, &masked, delimiter, cell_was_quoted);
        }
        state.in_quotes = false;
        state.active_col = 0;
    }

    (out, total_hits)
}

fn has_odd_unescaped_quotes(line: &str) -> bool {
    let mut quotes = 0usize;
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '"' {
            if chars.peek() == Some(&'"') {
                chars.next();
            } else {
                quotes += 1;
            }
        }
    }
    quotes % 2 == 1
}

fn try_redact_orphan_continuation_line(
    row: &str,
    policy: &HeaderPolicy,
    level: DataAccessLevel,
) -> Option<(String, usize)> {
    let delimiter = policy.delimiter;
    let close_quote_pos = row.find('"')?;
    let after = &row[close_quote_pos + 1..];
    if !after.is_empty() && !after.starts_with(delimiter) {
        return None;
    }
    let prefix = &row[..close_quote_pos];
    let rest = after.strip_prefix(delimiter).unwrap_or("");
    let suffix_fields = if rest.is_empty() {
        Vec::new()
    } else {
        split_delimited_fields(rest, delimiter, true)
    };
    let start_col = policy.expected_cols.saturating_sub(suffix_fields.len());
    let prefix_col = start_col.saturating_sub(1);

    let (clean_prefix, mut hits) = mask_single_cell(
        prefix,
        prefix_col,
        &policy.rules,
        policy.fail_closed_from_col,
        level,
    );
    let mut out = format!("{clean_prefix}\"");
    if !suffix_fields.is_empty() {
        let mut out_suffix = Vec::with_capacity(suffix_fields.len());
        for (i, field) in suffix_fields.into_iter().enumerate() {
            let (clean, h) = mask_single_cell(
                &field,
                start_col + i,
                &policy.rules,
                policy.fail_closed_from_col,
                level,
            );
            hits += h;
            out_suffix.push(clean);
        }
        out.push(delimiter);
        out.push_str(&join_delimited_fields(&out_suffix, delimiter));
    }
    Some((out, hits))
}

fn mask_single_cell(
    cell: &str,
    col_idx: usize,
    header_rules: &[(usize, MaskStrategy)],
    fail_closed_from_col: Option<usize>,
    level: DataAccessLevel,
) -> (String, usize) {
    if cell.is_empty() {
        return (String::new(), 0);
    }
    if fail_closed_from_col.is_some_and(|bound| col_idx >= bound) {
        let token = match level {
            DataAccessLevel::Raw => "[REDACTED_SECRET]",
            DataAccessLevel::Masked => "***",
            DataAccessLevel::Metadata => "[OMITTED]",
        };
        return (token.to_string(), 1);
    }
    if let Some(&(_, strategy)) = header_rules.iter().find(|&&(c, _)| c == col_idx) {
        if strategy == MaskStrategy::Redact {
            return ("[REDACTED_SECRET]".to_string(), 1);
        }
        if level == DataAccessLevel::Masked {
            let masked = apply_mask(cell, strategy);
            let (clean, extra) = redact_secrets(&masked);
            return (clean, 1 + extra);
        }
    }
    redact_text(cell, level)
}

fn push_csv_cell_preserving_quote(out: &mut String, field: &str, delimiter: char, quoted: bool) {
    let needs_quote = quoted
        || field.contains(delimiter)
        || field.contains('"')
        || field.contains('\n')
        || field.contains('\r');
    if !needs_quote {
        out.push_str(field);
        return;
    }
    out.push('"');
    for ch in field.chars() {
        if ch == '"' {
            out.push('"');
        }
        out.push(ch);
    }
    out.push('"');
}

// ================= 各核心报告/预览脱敏与预算裁剪入口 =================

/// 清洗 `FileSniffResult`（剥离配对文件的本地绝对目录路径）。
pub fn sanitize_sniff_result(
    report: &FileSniffResult,
    level: DataAccessLevel,
) -> (FileSniffResult, BudgetMeta, usize) {
    let mut out = report.clone();
    out.file_name = sanitize_file_label(&report.file_name);
    out.paired_chk_path = report.paired_chk_path.as_deref().map(sanitize_file_label);
    out.paired_data_path = report.paired_data_path.as_deref().map(sanitize_file_label);

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated: false,
        returned_bytes,
        returned_lines: 0,
        omitted_items: 0,
        data_level: level,
    };
    (out, meta, 0)
}

/// 按数据等级与字节预算清洗 `FileInspectReport`。
pub fn sanitize_inspect_report(
    report: &FileInspectReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (FileInspectReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.file_name = sanitize_file_label(&report.file_name);

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = false;

    if level == DataAccessLevel::Metadata {
        omitted = out.issues.len();
        truncated = omitted > 0;
        out.issues.clear();
    } else {
        let mut kept = Vec::new();
        let mut used_bytes = 0usize;
        let issue_budget = max_bytes.saturating_sub(512).max(256);

        for mut issue in out.issues.into_iter() {
            let (no_paths, path_hits) = strip_absolute_paths_in_text(&issue.detail);
            let (clean_detail, hits) = redact_text(&no_paths, level);
            redactions += path_hits + hits;
            issue.detail = truncate_utf8_bytes(&clean_detail, 512).to_string();
            let item_bytes = issue.kind.len() + issue.detail.len() + 32;
            if used_bytes + item_bytes > issue_budget {
                omitted += 1;
                truncated = true;
                continue;
            }
            used_bytes += item_bytes;
            kept.push(issue);
        }
        out.issues = kept;
    }

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.issues.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

/// 按数据等级与字节预算清洗 `DirectoryInspectReport`（剥离绝对目录路径）。
pub fn sanitize_directory_inspect_report(
    report: &DirectoryInspectReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (DirectoryInspectReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.directory = sanitize_file_label(&report.directory);

    let item_budget = max_bytes.saturating_sub(512).max(256);
    let mut used_bytes = 0usize;
    let mut kept = Vec::new();
    let mut omitted = 0usize;
    let mut truncated = false;

    for mut item in out.items.into_iter() {
        item.file_name = sanitize_file_label(&item.file_name);
        item.file_path = sanitize_file_label(&item.file_path);
        let item_bytes = item.file_name.len() + item.file_path.len() + item.sha256.len() + 128;
        if used_bytes + item_bytes > item_budget {
            omitted += 1;
            truncated = true;
            continue;
        }
        used_bytes += item_bytes;
        kept.push(item);
    }
    out.items = kept;

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.items.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, 0)
}

/// 按数据等级、敏感数值统计防护与字节预算清洗 `FileProfileReport`。
pub fn sanitize_profile_report(
    report: &FileProfileReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (FileProfileReport, BudgetMeta, usize) {
    sanitize_profile_report_with_header(report, level, None, None, max_bytes)
}

/// 带可选首行表头提示的 `FileProfileReport` 脱敏入口（向后兼容包装）。
pub fn sanitize_profile_report_with_header(
    report: &FileProfileReport,
    level: DataAccessLevel,
    delimiter: Option<char>,
    header_line: Option<&str>,
    max_bytes: usize,
) -> (FileProfileReport, BudgetMeta, usize) {
    sanitize_profile_report_with_header_hint(
        report,
        level,
        HeaderHint {
            delimiter,
            header_line,
            header_truncated: false,
        },
        max_bytes,
    )
}

/// 带表头截断感知的 `FileProfileReport` 脱敏入口（关闭 `hasHeader: false`、无表头 CSV、>256 B 超长表头及截断表头全部 PII/凭据泄露通道；
/// 增量按字节预算构造输出列，避免克隆全部宽表列）。
pub fn sanitize_profile_report_with_header_hint(
    report: &FileProfileReport,
    level: DataAccessLevel,
    hint: HeaderHint<'_>,
    max_bytes: usize,
) -> (FileProfileReport, BudgetMeta, usize) {
    let external_policy = hint.header_line.and_then(|hdr| {
        build_header_policy(hdr, hint.delimiter, level, hint.header_truncated, true)
    });

    let row1_is_data = level != DataAccessLevel::Raw && row1_looks_like_data(&report.columns);

    let mut redactions = 0usize;
    let mut omitted = report.omitted_columns;
    let mut truncated = report.omitted_columns > 0 || report.truncated_headers > 0;
    let col_budget = max_bytes.saturating_sub(512).max(512);
    let mut used_bytes = 0usize;
    let mut kept_cols = Vec::with_capacity(report.columns.len().min(64));

    for (idx, src_col) in report.columns.iter().enumerate() {
        if used_bytes >= col_budget {
            omitted += report.columns.len().saturating_sub(idx);
            truncated = true;
            break;
        }

        let orig_name = src_col.name.as_str();
        let external_fail_closed = external_policy
            .as_ref()
            .and_then(|p| p.fail_closed_from_col)
            .is_some_and(|bound| src_col.column_index >= bound);
        let external_strategy = external_policy.as_ref().and_then(|p| {
            p.rules
                .iter()
                .find(|&&(c, _)| c == src_col.column_index)
                .map(|&(_, s)| s)
        });

        let is_credential_col = external_fail_closed
            || src_col.is_credential_header
            || external_strategy == Some(MaskStrategy::Redact)
            || is_credential_header(orig_name);

        let mut header_strategy = if is_credential_col {
            Some(MaskStrategy::Redact)
        } else {
            external_strategy
                .or(src_col.header_mask_strategy)
                .or_else(|| detect_header_mask_strategy(orig_name))
        };

        // 当用户传入 `hasHeader: false` 且首行表头混入数据时，尝试从 count==1 的 top_values 反推敏感列策略
        if header_strategy.is_none() && is_synthetic_col_name(orig_name) {
            header_strategy = src_col
                .top_values
                .iter()
                .filter(|vf| vf.count == 1)
                .find_map(|vf| detect_header_mask_strategy(&vf.value));
        }

        let is_credential_col = is_credential_col || header_strategy == Some(MaskStrategy::Redact);

        // 清洗列名：防止无表头 CSV 将第一行 PII 暴露在 columns[].name
        let clean_col_name = match level {
            DataAccessLevel::Raw => {
                let (clean_name, hits) = redact_secrets(orig_name);
                redactions += hits;
                clean_name
            }
            DataAccessLevel::Metadata => {
                if row1_is_data || !is_safe_schema_column_name(orig_name) {
                    redactions += 1;
                    format!("col_{}", src_col.column_index)
                } else {
                    let (clean_name, hits) = redact_secrets(orig_name);
                    redactions += hits;
                    clean_name
                }
            }
            DataAccessLevel::Masked => {
                if row1_is_data && !is_synthetic_col_name(orig_name) {
                    redactions += 1;
                    format!("col_{}", src_col.column_index)
                } else if !is_safe_schema_column_name(orig_name) {
                    let (clean_name, hits) = redact_text(orig_name, DataAccessLevel::Masked);
                    if hits > 0 {
                        redactions += hits;
                        clean_name
                    } else {
                        redactions += 1;
                        format!("col_{}", src_col.column_index)
                    }
                } else {
                    let (clean_name, hits) = redact_text(orig_name, DataAccessLevel::Masked);
                    redactions += hits;
                    clean_name
                }
            }
        };

        let looks_like_id_number = is_likely_numeric_identifier(src_col);
        let suppress_numeric_stats = is_credential_col
            || (level != DataAccessLevel::Raw
                && (header_strategy.is_some()
                    || looks_like_id_number
                    || src_col.numeric_count < MIN_NUMERIC_AGGREGATE_SAMPLES));

        let (numeric_min, numeric_max, numeric_sum) = if suppress_numeric_stats {
            if src_col.numeric_min.is_some()
                || src_col.numeric_max.is_some()
                || src_col.numeric_sum.is_some()
            {
                redactions += 1;
            }
            (None, None, None)
        } else {
            (
                src_col.numeric_min.clone(),
                src_col.numeric_max.clone(),
                src_col.numeric_sum.clone(),
            )
        };

        if src_col.distinct_capped {
            truncated = true;
        }

        let top_values = match level {
            DataAccessLevel::Metadata => {
                omitted += src_col.top_values.len();
                if !src_col.top_values.is_empty() {
                    truncated = true;
                }
                Vec::new()
            }
            DataAccessLevel::Masked => {
                if src_col.top_values.len() > 10 {
                    omitted += src_col.top_values.len() - 10;
                    truncated = true;
                }
                let mut masked_vals = Vec::with_capacity(src_col.top_values.len().min(10));
                for vf in src_col.top_values.iter().take(10) {
                    let clean_val = if external_fail_closed {
                        redactions += 1;
                        "***".to_string()
                    } else if is_credential_col {
                        redactions += 1;
                        "[REDACTED_SECRET]".to_string()
                    } else if let Some(strategy) = header_strategy {
                        redactions += 1;
                        let m = apply_mask(&vf.value, strategy);
                        let (s, extra) = redact_secrets(&m);
                        redactions += extra;
                        s
                    } else {
                        let (s, hits) = redact_text(&vf.value, DataAccessLevel::Masked);
                        redactions += hits;
                        s
                    };
                    masked_vals.push(ValueFrequency {
                        value: truncate_utf8_bytes(&clean_val, 128).to_string(),
                        count: vf.count,
                    });
                }
                masked_vals
            }
            DataAccessLevel::Raw => {
                let mut clean_vals = Vec::with_capacity(src_col.top_values.len());
                for vf in &src_col.top_values {
                    let clean_val = if is_credential_col {
                        redactions += 1;
                        "[REDACTED_SECRET]".to_string()
                    } else {
                        let (s, hits) = redact_secrets(&vf.value);
                        redactions += hits;
                        s
                    };
                    clean_vals.push(ValueFrequency {
                        value: truncate_utf8_bytes(&clean_val, 256).to_string(),
                        count: vf.count,
                    });
                }
                clean_vals
            }
        };

        let col = ColumnProfile {
            column_index: src_col.column_index,
            name: clean_col_name,
            non_empty_count: src_col.non_empty_count,
            empty_count: src_col.empty_count,
            empty_rate: src_col.empty_rate,
            min_byte_len: src_col.min_byte_len,
            max_byte_len: src_col.max_byte_len,
            numeric_count: src_col.numeric_count,
            numeric_min,
            numeric_max,
            numeric_sum,
            distinct_capped: src_col.distinct_capped,
            top_values,
            has_sensitive_pattern: src_col.has_sensitive_pattern,
            is_credential_header: src_col.is_credential_header,
            header_mask_strategy: src_col.header_mask_strategy,
        };

        let col_bytes = serde_json::to_vec(&col).map(|v| v.len()).unwrap_or(128);
        if used_bytes + col_bytes > col_budget {
            omitted += report.columns.len().saturating_sub(idx);
            truncated = true;
            break;
        }
        used_bytes += col_bytes;
        kept_cols.push(col);
    }

    let out = FileProfileReport {
        file_path: sanitize_file_label(&report.file_path),
        total_rows: report.total_rows,
        column_count: report.column_count,
        columns: kept_cols,
        elapsed_ms: report.elapsed_ms,
        omitted_columns: report.omitted_columns,
        truncated_headers: report.truncated_headers,
    };
    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.columns.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

/// 按数据等级与字节预算清洗流式预览 `BudgetedPreview`（支持 `Masked` 模式表头感知列脱敏）。
pub fn sanitize_preview(
    preview: &BudgetedPreview,
    level: DataAccessLevel,
    delimiter: Option<char>,
    has_header: bool,
    max_bytes: usize,
) -> (BudgetedPreview, BudgetMeta, usize) {
    let first_line_is_header = has_header && preview.start_line == Some(1);
    sanitize_preview_with_header(
        preview,
        level,
        delimiter,
        None,
        first_line_is_header,
        max_bytes,
    )
}

/// 按数据等级、显式表头上下文与字节预算清洗流式预览 `BudgetedPreview`（向后兼容包装）。
pub fn sanitize_preview_with_header(
    preview: &BudgetedPreview,
    level: DataAccessLevel,
    delimiter: Option<char>,
    header_line: Option<&str>,
    first_line_is_header: bool,
    max_bytes: usize,
) -> (BudgetedPreview, BudgetMeta, usize) {
    sanitize_preview_with_header_hint(
        preview,
        level,
        HeaderHint {
            delimiter,
            header_line,
            header_truncated: false,
        },
        first_line_is_header,
        max_bytes,
    )
}

/// 按数据等级、显式表头与截断边界（`HeaderHint`）及字节预算清洗流式预览 `BudgetedPreview`。
/// 支持任意列数（>1,024 列），当表头被截断或敏感列超过 `MAX_HEADER_RULES` 时自动对后续列执行 fail-closed 强制擦除。
pub fn sanitize_preview_with_header_hint(
    preview: &BudgetedPreview,
    level: DataAccessLevel,
    hint: HeaderHint<'_>,
    first_line_is_header: bool,
    max_bytes: usize,
) -> (BudgetedPreview, BudgetMeta, usize) {
    let mut out = preview.clone();
    out.file_name = sanitize_file_label(&preview.file_name);

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = out.truncated;

    if level == DataAccessLevel::Metadata {
        omitted = out.lines.len();
        truncated = truncated || omitted > 0;
        out.lines.clear();
        out.returned_lines = 0;
        out.returned_bytes = 0;
        out.truncated = truncated;
        if omitted > 0 && out.truncation_reason.is_none() {
            out.truncation_reason = Some("METADATA_LEVEL_OMITS_LINES".to_string());
        }
    } else {
        // 若调用方未单独提供外部表头，而预览首行本身是表头且本预览发生单行截断，则按截断表头 fail-closed 处理
        let (effective_header, effective_truncated) = if let Some(hdr) = hint.header_line {
            (Some(hdr), hint.header_truncated)
        } else if let Some(first) = out.lines.first().map(String::as_str) {
            let line1_cut = out.truncated_lines > 0
                || out.truncation_reason.as_deref() == Some("MAX_LINE_BYTES_REACHED");
            if first_line_is_header {
                (Some(first), line1_cut)
            } else if let Some(d) = hint.delimiter.or_else(|| guess_line_delimiter(first)) {
                if looks_like_header_line_inner(first, d, line1_cut) {
                    (Some(first), line1_cut)
                } else {
                    (None, false)
                }
            } else {
                (None, false)
            }
        } else {
            (None, false)
        };

        let header_policy = effective_header.and_then(|hdr| {
            build_header_policy(hdr, hint.delimiter, level, effective_truncated, false)
        });

        let line_budget = max_bytes.saturating_sub(512).max(256);
        let mut used_bytes = 0usize;
        let mut clean_lines = Vec::with_capacity(out.lines.len());
        let mut quote_state = CsvQuoteState::default();
        let mut in_pem_private_key = false;

        for (idx, line) in out.lines.into_iter().enumerate() {
            let (clean, hits) = if in_pem_private_key {
                if line.contains("-----END") && line.contains("PRIVATE KEY-----") {
                    in_pem_private_key = false;
                }
                ("[REDACTED_PRIVATE_KEY]".to_string(), 1)
            } else if line.contains("-----BEGIN") && line.contains("PRIVATE KEY-----") {
                if !(line.contains("-----END") && line.contains("PRIVATE KEY-----")) {
                    in_pem_private_key = true;
                }
                redact_text(&line, level)
            } else if let Some(ref policy) = header_policy {
                let row0_is_header = idx == 0
                    && (first_line_is_header
                        || (hint.header_line.is_none()
                            && out.start_line == Some(1)
                            && looks_like_header_line_inner(
                                &line,
                                policy.delimiter,
                                effective_truncated,
                            )));
                if row0_is_header {
                    redact_text(&line, level)
                } else if policy.has_active_enforcement() {
                    redact_delimited_row_stateful(&line, policy, level, &mut quote_state)
                } else {
                    redact_text(&line, level)
                }
            } else {
                redact_text(&line, level)
            };
            redactions += hits;

            let line_len = clean.len();
            if used_bytes + line_len > line_budget {
                omitted += 1;
                truncated = true;
                continue;
            }
            used_bytes += line_len;
            clean_lines.push(clean);
        }

        out.returned_lines = clean_lines.len();
        out.returned_bytes = used_bytes;
        out.lines = clean_lines;
        out.truncated = truncated;
        if omitted > 0 && out.truncation_reason.is_none() {
            out.truncation_reason = Some("MAX_RESPONSE_BYTES_REACHED".to_string());
        }
    }

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.lines.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

/// 按数据等级与字节预算清洗 `FileSearchReport`。
pub fn sanitize_search_report(
    report: &FileSearchReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (FileSearchReport, BudgetMeta, usize) {
    sanitize_search_report_with_header(report, level, None, None, max_bytes)
}

/// 带可选首行表头提示的 `FileSearchReport` 脱敏入口（向后兼容包装）。
pub fn sanitize_search_report_with_header(
    report: &FileSearchReport,
    level: DataAccessLevel,
    delimiter: Option<char>,
    header_line: Option<&str>,
    max_bytes: usize,
) -> (FileSearchReport, BudgetMeta, usize) {
    sanitize_search_report_with_header_hint(
        report,
        level,
        HeaderHint {
            delimiter,
            header_line,
            header_truncated: false,
        },
        max_bytes,
    )
}

/// 带表头截断感知的 `FileSearchReport` 脱敏入口（支持 >1,024 列与截断表头 fail-closed 强制脱敏）。
pub fn sanitize_search_report_with_header_hint(
    report: &FileSearchReport,
    level: DataAccessLevel,
    hint: HeaderHint<'_>,
    max_bytes: usize,
) -> (FileSearchReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.file_name = sanitize_file_label(&report.file_name);
    out.exported_path = None;

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = false;

    if level == DataAccessLevel::Metadata {
        omitted = out.matches.len();
        truncated = omitted > 0;
        out.matches.clear();
    } else {
        let header_policy = hint.header_line.and_then(|hdr| {
            let policy =
                build_header_policy(hdr, hint.delimiter, level, hint.header_truncated, true)?;
            policy.has_active_enforcement().then_some(policy)
        });

        let match_budget = max_bytes.saturating_sub(512).max(256);
        let mut used_bytes = 0usize;
        let mut kept = Vec::new();
        for mut m in out.matches.into_iter() {
            let (clean, hits) = if let Some(ref policy) = header_policy {
                if m.line_number == 1 {
                    redact_text(&m.preview, level)
                } else {
                    let mut st = CsvQuoteState::default();
                    redact_delimited_row_stateful(&m.preview, policy, level, &mut st)
                }
            } else {
                redact_text(&m.preview, level)
            };
            redactions += hits;
            m.preview = truncate_utf8_bytes(&clean, 512).to_string();
            let item_bytes = m.preview.len() + 48;
            if used_bytes + item_bytes > match_budget {
                omitted += 1;
                truncated = true;
                continue;
            }
            used_bytes += item_bytes;
            kept.push(m);
        }
        out.matches = kept;
    }

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.matches.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

/// 按数据等级与字节预算清洗 `ChkVerifyResult`（含清单可选业务字段的凭据/路径清理）。
pub fn sanitize_chk_verify_result(
    result: &ChkVerifyResult,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (ChkVerifyResult, BudgetMeta, usize) {
    let mut out = result.clone();
    out.chk_path = sanitize_file_label(&result.chk_path);

    let mut redactions = 0usize;
    redactions += sanitize_chk_manifest_fields(&mut out.expected, level);
    redactions += sanitize_chk_manifest_fields(&mut out.actual, level);

    let mut omitted = 0usize;
    let mut truncated = false;
    let mismatch_budget = max_bytes.saturating_sub(1024).max(256);
    let mut used_bytes = 0usize;
    let mut kept = Vec::new();

    for msg in out.mismatches.into_iter() {
        let (no_paths, path_hits) = strip_absolute_paths_in_text(&msg);
        let (clean, hits) = redact_secrets(&no_paths);
        redactions += path_hits + hits;
        let clipped = truncate_utf8_bytes(&clean, 512).to_string();
        if used_bytes + clipped.len() + 16 > mismatch_budget {
            omitted += 1;
            truncated = true;
            continue;
        }
        used_bytes += clipped.len() + 16;
        kept.push(clipped);
    }
    out.mismatches = kept;

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.mismatches.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

fn sanitize_chk_manifest_fields(manifest: &mut ChkManifest, level: DataAccessLevel) -> usize {
    manifest.file_name = sanitize_file_label(&manifest.file_name);
    let effective_level = if level == DataAccessLevel::Metadata {
        DataAccessLevel::Masked
    } else {
        level
    };
    let mut hits = 0usize;
    for slot in [
        &mut manifest.tenant_id,
        &mut manifest.batch_no,
        &mut manifest.file_group_code,
        &mut manifest.biz_date,
        &mut manifest.generated_at,
    ] {
        if let Some(val) = slot.as_mut() {
            let (no_paths, p_hits) = strip_absolute_paths_in_text(val);
            let (clean, r_hits) = redact_text(&no_paths, effective_level);
            hits += p_hits + r_hits;
            *val = truncate_utf8_bytes(&clean, 256).to_string();
        }
    }
    hits
}

/// 按数据等级与字节预算清洗 `DirectoryChkVerifyReport`（剥离全部绝对目录路径）。
pub fn sanitize_directory_chk_report(
    report: &DirectoryChkVerifyReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (DirectoryChkVerifyReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.directory = sanitize_file_label(&report.directory);

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = false;
    let item_budget = max_bytes.saturating_sub(512).max(256);
    let mut used_bytes = 0usize;
    let mut kept = Vec::new();

    for mut item in out.items.into_iter() {
        let orig_file_path = item.file_path.clone();
        let orig_chk_path = item.chk_path.clone();
        let known = [
            Path::new(&report.directory),
            Path::new(&orig_file_path),
            Path::new(&orig_chk_path),
        ];
        item.file_name = sanitize_file_label(&item.file_name);
        item.file_path = sanitize_file_label(&orig_file_path);
        item.chk_path = sanitize_file_label(&orig_chk_path);
        let (no_paths, path_hits) = strip_known_paths_in_text(&item.detail, &known);
        let (clean_detail, hits) = redact_secrets(&no_paths);
        redactions += path_hits + hits;
        item.detail = truncate_utf8_bytes(&clean_detail, 256).to_string();

        let item_bytes = item.file_name.len()
            + item.file_path.len()
            + item.chk_path.len()
            + item.detail.len()
            + 64;
        if used_bytes + item_bytes > item_budget {
            omitted += 1;
            truncated = true;
            continue;
        }
        used_bytes += item_bytes;
        kept.push(item);
    }
    out.items = kept;

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.items.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

/// 按数据等级与字节预算清洗 `ReconcileReport`。
pub fn sanitize_reconcile_report(
    report: &ReconcileReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (ReconcileReport, BudgetMeta, usize) {
    sanitize_reconcile_report_with_header(report, level, &[], None, None, max_bytes)
}

/// 带主键列与可选首行表头提示的 `ReconcileReport` 脱敏入口（向后兼容包装）。
pub fn sanitize_reconcile_report_with_header(
    report: &ReconcileReport,
    level: DataAccessLevel,
    key_columns: &[usize],
    delimiter: Option<char>,
    header_line: Option<&str>,
    max_bytes: usize,
) -> (ReconcileReport, BudgetMeta, usize) {
    sanitize_reconcile_report_with_header_hint(
        report,
        level,
        key_columns,
        HeaderHint {
            delimiter,
            header_line,
            header_truncated: false,
        },
        max_bytes,
    )
}

/// 带主键列与表头截断感知（`HeaderHint`）的 `ReconcileReport` 脱敏入口（支持 >1,024 列与截断表头 fail-closed）。
pub fn sanitize_reconcile_report_with_header_hint(
    report: &ReconcileReport,
    level: DataAccessLevel,
    key_columns: &[usize],
    hint: HeaderHint<'_>,
    max_bytes: usize,
) -> (ReconcileReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.left_file = sanitize_file_label(&report.left_file);
    out.right_file = sanitize_file_label(&report.right_file);
    out.exported_path = None;

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = false;

    if level == DataAccessLevel::Metadata {
        omitted = out.diffs.len();
        truncated = omitted > 0;
        out.diffs.clear();
    } else {
        let header_policy = hint.header_line.and_then(|hdr| {
            build_header_policy(hdr, hint.delimiter, level, hint.header_truncated, true)
        });

        let diff_budget = max_bytes.saturating_sub(512).max(256);
        let mut used_bytes = 0usize;
        let mut kept = Vec::new();
        for mut diff in out.diffs.into_iter() {
            let (clean_key, k_hits) =
                redact_reconcile_key(&diff.key, key_columns, header_policy.as_ref(), level);
            let (no_paths_detail, p_hits) = strip_absolute_paths_in_text(&diff.detail);
            let (clean_detail, d_hits) = redact_text(&no_paths_detail, level);
            redactions += k_hits + p_hits + d_hits;
            diff.key = truncate_utf8_bytes(&clean_key, 256).to_string();
            diff.detail = truncate_utf8_bytes(&clean_detail, 512).to_string();
            let item_bytes = diff.key.len() + diff.detail.len() + 64;
            if used_bytes + item_bytes > diff_budget {
                omitted += 1;
                truncated = true;
                continue;
            }
            used_bytes += item_bytes;
            kept.push(diff);
        }
        out.diffs = kept;
    }

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.diffs.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

fn redact_reconcile_key(
    key: &str,
    key_columns: &[usize],
    policy: Option<&HeaderPolicy>,
    level: DataAccessLevel,
) -> (String, usize) {
    let Some(policy) = policy else {
        return redact_text(key, level);
    };
    if key_columns.is_empty() || !policy.has_active_enforcement() {
        return redact_text(key, level);
    }
    if key_columns.len() == 1 {
        let col = key_columns[0];
        return mask_single_cell(key, col, &policy.rules, policy.fail_closed_from_col, level);
    }
    let parts: Vec<&str> = key.split('|').collect();
    if parts.len() != key_columns.len() {
        return redact_text(key, level);
    }
    let mut hits = 0usize;
    let mut out_parts = Vec::with_capacity(parts.len());
    for (part, &col) in parts.into_iter().zip(key_columns.iter()) {
        let (clean, h) =
            mask_single_cell(part, col, &policy.rules, policy.fail_closed_from_col, level);
        hits += h;
        out_parts.push(clean);
    }
    (out_parts.join("|"), hits)
}

/// 按数据等级与字节预算清洗 `LogAnalyzeReport`。
pub fn sanitize_log_analyze_report(
    report: &LogAnalyzeReport,
    level: DataAccessLevel,
    max_bytes: usize,
) -> (LogAnalyzeReport, BudgetMeta, usize) {
    let mut out = report.clone();
    out.path = sanitize_file_label(&report.path);

    let mut redactions = 0usize;
    let mut omitted = 0usize;
    let mut truncated = false;

    // 先限制分钟桶数量避免超字节预算
    if out.minute_buckets.len() > 120 {
        omitted += out.minute_buckets.len() - 120;
        out.minute_buckets.truncate(120);
        truncated = true;
    }

    if level == DataAccessLevel::Metadata {
        omitted += out.top_errors.len();
        if !out.top_errors.is_empty() {
            truncated = true;
        }
        out.top_errors.clear();
    } else {
        let base_bytes = serde_json::to_vec(&out.minute_buckets)
            .map(|v| v.len())
            .unwrap_or(0)
            + 512;
        let err_budget = max_bytes.saturating_sub(base_bytes).max(256);
        let mut used_bytes = 0usize;
        let mut kept = Vec::new();
        for mut cluster in out.top_errors.into_iter() {
            let (fp_no_path, fp_p) = strip_absolute_paths_in_text(&cluster.fingerprint);
            let (clean_fp, fp_hits) = redact_text(&fp_no_path, level);
            let (sn_no_path, sn_p) = strip_absolute_paths_in_text(&cluster.sample_snippet);
            let (clean_snip, sn_hits) = redact_text(&sn_no_path, level);
            redactions += fp_p + fp_hits + sn_p + sn_hits;
            cluster.fingerprint = truncate_utf8_bytes(&clean_fp, 256).to_string();
            cluster.sample_snippet = truncate_utf8_bytes(&clean_snip, 1024).to_string();
            let item_bytes = cluster.fingerprint.len() + cluster.sample_snippet.len() + 96;
            if used_bytes + item_bytes > err_budget {
                omitted += 1;
                truncated = true;
                continue;
            }
            used_bytes += item_bytes;
            kept.push(cluster);
        }
        out.top_errors = kept;
    }

    let returned_bytes = serde_json::to_vec(&out).map(|v| v.len()).unwrap_or(0);
    let meta = BudgetMeta {
        truncated,
        returned_bytes,
        returned_lines: out.top_errors.len(),
        omitted_items: omitted,
        data_level: level,
    };
    (out, meta, redactions)
}

// ================= 内部辅助：数值标识判定、表头启发式、格式化与连续数字 PII 扫描 =================

fn is_synthetic_col_name(name: &str) -> bool {
    name.starts_with("列 ") || name.starts_with("col_")
}

fn is_integer_with_at_least_digits(val: &str, min_digits: usize) -> bool {
    let trimmed = val.trim();
    if trimmed.contains('.') {
        return false;
    }
    let digits = trimmed.strip_prefix('-').unwrap_or(trimmed);
    digits.len() >= min_digits && digits.bytes().all(|b| b.is_ascii_digit())
}

fn is_likely_numeric_identifier(col: &ColumnProfile) -> bool {
    if col.has_sensitive_pattern {
        return true;
    }
    if col.numeric_count == 0 {
        return false;
    }
    // 直接校验 numeric_min / numeric_max 整数位数（不受 hasHeader: false 混入短文本表头影响）
    let min_is_long_int = col
        .numeric_min
        .as_deref()
        .is_some_and(|v| is_integer_with_at_least_digits(v, 8));
    let max_is_long_int = col
        .numeric_max
        .as_deref()
        .is_some_and(|v| is_integer_with_at_least_digits(v, 8));
    if min_is_long_int || max_is_long_int {
        return true;
    }
    // 若 top_values 中存在命中手机号/身份证/银行卡等 PII 的值，也按标识符列抑制数值统计
    col.top_values
        .iter()
        .any(|vf| redact_text(&vf.value, DataAccessLevel::Masked).1 > 0)
}

fn looks_like_raw_data_value(val: &str) -> bool {
    let t = val.trim();
    if t.is_empty() {
        return false;
    }
    if redact_text(t, DataAccessLevel::Masked).1 > 0 {
        return true;
    }
    // 纯数字/小数/负号/日期形态（如 `1`, `100.50`, `2026-12-29`）
    if t.bytes()
        .all(|b| b.is_ascii_digit() || matches!(b, b'.' | b'-' | b'+' | b'/' | b':'))
        && t.bytes().any(|b| b.is_ascii_digit())
    {
        return true;
    }
    false
}

fn strip_hash_truncation_suffix(s: &str) -> &str {
    if let Some((prefix, hex)) = s.rsplit_once("…#")
        && hex.len() == 8
        && hex.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return prefix;
    }
    s
}

fn is_ascii_identifier_label(s: &str) -> bool {
    let core = strip_hash_truncation_suffix(s);
    let mut bytes = core.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    if !(first.is_ascii_alphabetic() || first == b'_') {
        return false;
    }
    core.len() <= 512
        && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b' '))
}

fn is_known_chinese_schema_label(s: &str) -> bool {
    const KEYWORDS: [&str; 28] = [
        "姓名",
        "户名",
        "手机",
        "电话",
        "证件",
        "身份证",
        "账号",
        "卡号",
        "银行卡",
        "邮箱",
        "金额",
        "编号",
        "状态",
        "日期",
        "时间",
        "备注",
        "名称",
        "类型",
        "渠道",
        "订单",
        "流水",
        "商户",
        "客户",
        "机构",
        "币种",
        "余额",
        "笔数",
        "说明",
    ];
    KEYWORDS.iter().any(|kw| s.contains(kw))
}

fn is_safe_schema_column_name(name: &str) -> bool {
    let t = name.trim();
    if t.is_empty() || t.len() > 256 {
        return false;
    }
    if is_synthetic_col_name(t) {
        return true;
    }
    if looks_like_raw_data_value(t) {
        return false;
    }
    is_ascii_identifier_label(t) || is_known_chinese_schema_label(t)
}

fn row1_looks_like_data(columns: &[ColumnProfile]) -> bool {
    columns
        .iter()
        .any(|c| !is_synthetic_col_name(&c.name) && looks_like_raw_data_value(&c.name))
}

fn guess_line_delimiter(header_line: &str) -> Option<char> {
    [',', '|', '\t', ';']
        .into_iter()
        .find(|&delim| header_line.contains(delim))
}

fn mask_ipv4(ip: &str) -> String {
    let mut parts = ip.split('.');
    match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some(a), Some(_), Some(_), Some(d)) => format!("{a}.***.***.{d}"),
        _ => "***.***.***.***".to_string(),
    }
}

/// 脱敏带国际区号或连字符/空格分隔的手机号与分组银行卡号（如 `+8613812345678`、`138-1234-5678`、`6222 0212 3456 7890`）。
/// 采用零消费边界校验，避免相邻两个用单空格或逗号隔开的号码互相吞掉分隔符导致漏检。
fn redact_formatted_numeric_pii(input: &str) -> (String, usize) {
    let mut current = input.to_string();
    let mut count = 0usize;

    if let Some(re) = formatted_card_regex() {
        let (next, hits) = replace_ascii_bounded(&current, re, |raw| {
            let digits: String = raw.chars().filter(char::is_ascii_digit).collect();
            if (16..=19).contains(&digits.len()) {
                Some(apply_mask(&digits, MaskStrategy::BankCard))
            } else {
                None
            }
        });
        if hits > 0 {
            current = next;
            count += hits;
        }
    }

    if let Some(re) = formatted_phone_regex() {
        let (next, hits) = replace_ascii_bounded(&current, re, |raw| {
            let has_cn_prefix = raw.starts_with("+86");
            let digits: String = raw
                .strip_prefix("+86")
                .unwrap_or(raw)
                .chars()
                .filter(char::is_ascii_digit)
                .collect();
            if digits.len() == 11 {
                let masked = apply_mask(&digits, MaskStrategy::Phone);
                Some(if has_cn_prefix {
                    format!("+86{masked}")
                } else {
                    masked
                })
            } else {
                None
            }
        });
        if hits > 0 {
            current = next;
            count += hits;
        }
    }

    (current, count)
}

fn replace_ascii_bounded<F>(input: &str, re: &Regex, mut replacer: F) -> (String, usize)
where
    F: FnMut(&str) -> Option<String>,
{
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut last = 0usize;
    let mut pos = 0usize;
    let mut hits = 0usize;

    while let Some(m) = re.find_at(input, pos) {
        let left_ok = m.start() == 0 || !bytes[m.start() - 1].is_ascii_alphanumeric();
        let right_ok = m.end() == bytes.len() || !bytes[m.end()].is_ascii_alphanumeric();
        if left_ok
            && right_ok
            && let Some(replacement) = replacer(m.as_str())
        {
            out.push_str(&input[last..m.start()]);
            out.push_str(&replacement);
            last = m.end();
            pos = m.end();
            hits += 1;
            continue;
        }
        // 边界未命中时仅前进到下一个字符边界，避免吞掉紧随其后的独立号码
        pos = m.start().saturating_add(1);
        while pos < bytes.len() && !input.is_char_boundary(pos) {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
    }

    if hits == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[last..]);
    (out, hits)
}

/// 识别贴合在数字 PII 左侧的常见短标签前缀（如 `ID110101...`、`TEL138...`、`CARD6222...`），避免把 64 位十六进制哈希误判为 PII。
fn is_known_pii_alpha_prefix(prefix: &str) -> bool {
    let bytes = prefix.as_bytes();
    let mut start = bytes.len();
    while start > 0 && bytes[start - 1].is_ascii_alphabetic() {
        start -= 1;
    }
    if start == bytes.len() {
        return false;
    }
    // 前缀标签本身左侧不能紧贴数字（防止 `9a138...` 这类哈希片段误匹配）
    if start > 0 && bytes[start - 1].is_ascii_alphanumeric() {
        return false;
    }
    let tag = prefix[start..].to_ascii_lowercase();
    matches!(
        tag.as_str(),
        "id" | "no" | "tel" | "mob" | "mobile" | "phone" | "card" | "acct" | "cert" | "sfz"
    )
}

/// 线性扫描连续 ASCII 数字串（含 18 位身份证末尾 `X`/`x`），避免相邻逗号、中文字符或 `ID` 前缀导致边界漏检。
fn redact_numeric_pii(input: &str) -> (String, usize) {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0usize;
    let mut last_copied = 0usize;
    let mut hits = 0usize;

    while i < len {
        if !bytes[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let start = i;
        while i < len && bytes[i].is_ascii_digit() {
            i += 1;
        }
        // 检查是否为 18 位中国身份证末尾校验位 X/x
        let mut end = i;
        if end - start == 17 && end < len && matches!(bytes[end], b'X' | b'x') {
            end += 1;
            i = end;
        }

        let left_ascii_alnum = start > 0 && bytes[start - 1].is_ascii_alphanumeric();
        let right_ascii_alnum = end < len && bytes[end].is_ascii_alphanumeric();
        if right_ascii_alnum {
            continue;
        }
        if left_ascii_alnum && !is_known_pii_alpha_prefix(&input[..start]) {
            continue;
        }

        let token = &input[start..end];
        let replacement = classify_and_mask_numeric_token(token);
        if let Some(masked) = replacement {
            out.push_str(&input[last_copied..start]);
            out.push_str(&masked);
            last_copied = end;
            hits += 1;
        }
    }

    if hits == 0 {
        return (input.to_string(), 0);
    }
    out.push_str(&input[last_copied..]);
    (out, hits)
}

fn classify_and_mask_numeric_token(token: &str) -> Option<String> {
    let b = token.as_bytes();
    // 1. 18 位中国大陆居民身份证号
    if b.len() == 18 && is_valid_cn_id_shape(b) {
        return Some(apply_mask(token, MaskStrategy::IdCard));
    }
    // 2. 16~19 位银行卡号（纯数字）
    if (16..=19).contains(&b.len()) && b.iter().all(u8::is_ascii_digit) {
        return Some(apply_mask(token, MaskStrategy::BankCard));
    }
    // 3. 11 位中国大陆手机号（1[3-9]xxxxxxxxx）
    if b.len() == 11
        && b[0] == b'1'
        && (b'3'..=b'9').contains(&b[1])
        && b.iter().all(u8::is_ascii_digit)
    {
        return Some(apply_mask(token, MaskStrategy::Phone));
    }
    None
}

fn is_valid_cn_id_shape(b: &[u8]) -> bool {
    if b.len() != 18 {
        return false;
    }
    if !(b'1'..=b'9').contains(&b[0]) {
        return false;
    }
    if !b[..17].iter().all(u8::is_ascii_digit) {
        return false;
    }
    if !(b[17].is_ascii_digit() || matches!(b[17], b'X' | b'x')) {
        return false;
    }
    let year_prefix = &b[6..8];
    if year_prefix != b"19" && year_prefix != b"20" {
        return false;
    }
    let month = (b[10] - b'0') * 10 + (b[11] - b'0');
    let day = (b[12] - b'0') * 10 + (b[13] - b'0');
    (1..=12).contains(&month) && (1..=31).contains(&day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inspect::LineIssue;
    use crate::log_ops::{LogErrorCluster, LogMinuteBucket};
    use crate::reconcile::{DiffKind, ReconcileDiffItem};
    use crate::search::SearchMatch;
    use crate::sniff::LineEndingStyle;

    #[test]
    fn static_regexes_all_compile() {
        assert!(pem_block_regex().is_some());
        assert!(pem_header_regex().is_some());
        assert!(bearer_regex().is_some());
        assert!(basic_auth_hdr_regex().is_some());
        assert!(basic_b64_regex().is_some());
        assert!(cookie_hdr_regex().is_some());
        assert!(url_userinfo_regex().is_some());
        assert!(jwt_regex().is_some());
        assert!(api_token_regex().is_some());
        assert!(kv_candidate_regex().is_some());
        assert!(email_regex().is_some());
        assert!(ipv4_regex().is_some());
        assert!(formatted_phone_regex().is_some());
        assert!(formatted_card_regex().is_some());
        assert!(win_abs_path_spaced_regex().is_some());
        assert!(win_abs_path_regex().is_some());
        assert!(posix_abs_path_spaced_regex().is_some());
        assert!(posix_abs_path_regex().is_some());
    }

    #[test]
    fn always_redacts_all_secret_families_in_raw_and_masked_modes() {
        // 动态拼装测试用合成凭据字面量，避免触发远端仓库 Push Protection 误报
        let synthetic_stripe = format!("{}{}", "sk_", "live_51AbCdEfGhIjKlMnOpQrStUv");
        let synthetic_ghp = format!("{}{}", "ghp_", "1234567890abcdef1234");
        let input = format!(
            "\
Authorization: Bearer super_secret_token_9999
Authorization: Basic dXNlcjpCYXNpY1Bhc3M5OQ==
Cookie: session=COOKIE_SESS_99; JSESSIONID=JSESS_SECRET_88
url=https://api.example.com/v1?token=URL_TOK_SECRET_99&api_key=abc12345
db=postgres://admin:PG_URL_PASS_99@db.internal:5432/prod
jwt=eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3OCJ9.abcdefgh12345
key1=sk-live1234567890 key2={synthetic_stripe} ak=ak-abcdef123456 gh={synthetic_ghp}
DB_PASSWORD=ENV_DB_PASS_99 JWT_SECRET=ENV_JWT_SECRET_99 AWS_SECRET_ACCESS_KEY=wJalrXUtnFEMI
secret_key: YAML_SECRET_KEY_99
-----BEGIN RSA PRIVATE KEY-----
PEM_PRIVATE_KEY_BODY_99
-----END RSA PRIVATE KEY-----
max_tokens=4096 prompt_tokens=120 total_tokens=512 phone=13812345678"
        );

        for level in [DataAccessLevel::Raw, DataAccessLevel::Masked] {
            let (out, hits) = redact_text(&input, level);
            assert!(hits >= 12, "level={level:?} hits={hits}");
            for secret in [
                "super_secret_token_9999",
                "dXNlcjpCYXNpY1Bhc3M5OQ==",
                "COOKIE_SESS_99",
                "JSESS_SECRET_88",
                "URL_TOK_SECRET_99",
                "abc12345",
                "PG_URL_PASS_99",
                "eyJhbGciOiJIUzI1NiJ9",
                "sk-live1234567890",
                synthetic_stripe.as_str(),
                "ak-abcdef123456",
                synthetic_ghp.as_str(),
                "ENV_DB_PASS_99",
                "ENV_JWT_SECRET_99",
                "wJalrXUtnFEMI",
                "YAML_SECRET_KEY_99",
                "PEM_PRIVATE_KEY_BODY_99",
            ] {
                assert!(
                    !out.contains(secret),
                    "level={level:?} leaked {secret}: {out}"
                );
            }
            // 无害计数键必须完整保留
            assert!(out.contains("max_tokens=4096"));
            assert!(out.contains("prompt_tokens=120"));
            assert!(out.contains("total_tokens=512"));
            if level == DataAccessLevel::Raw {
                assert!(out.contains("13812345678"));
            } else {
                assert!(!out.contains("13812345678"));
            }
        }
    }

    #[test]
    fn redacts_pii_including_formatted_and_prefixed_variants_in_masked_mode() {
        let sample = "手机13812345678,13987654321 +8613812345678 138-1234-5678 id=11010119900101123X ID110101199001011234 card=6222021234567890 6222 0212 3456 7890 email=alice@bank.example.com ip=10.20.30.40";
        let (masked, hits) = redact_text(sample, DataAccessLevel::Masked);
        assert!(hits >= 10, "hits={hits}, masked={masked}");
        for pii in [
            "13812345678",
            "13987654321",
            "138-1234-5678",
            "11010119900101123X",
            "110101199001011234",
            "6222021234567890",
            "6222 0212 3456 7890",
            "alice@bank.example.com",
            "10.20.30.40",
        ] {
            assert!(!masked.contains(pii), "PII leaked {pii} in: {masked}");
        }
        assert!(masked.contains("+86138****5678"));
        assert!(masked.contains("ID110101**********1234"));
        assert!(masked.contains("6222 **** **** 7890"));
        assert!(masked.contains("a***@bank.example.com"));
        assert!(masked.contains("10.***.***.40"));
    }

    #[test]
    fn closes_profile_pii_leaks_for_has_header_false_and_headerless_csv() {
        // Vector A: hasHeader=false 把首行 `name,phone,bank_card,password` 混入数据导致 min_byte_len=4
        let report_a = FileProfileReport {
            file_path: "/home/alice/users.csv".to_string(),
            total_rows: 11,
            column_count: 4,
            columns: vec![
                ColumnProfile {
                    column_index: 0,
                    name: "列 0".to_string(),
                    non_empty_count: 11,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 4,
                    max_byte_len: 7,
                    numeric_count: 0,
                    numeric_min: None,
                    numeric_max: None,
                    numeric_sum: None,
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: false,
                    header_mask_strategy: None,
                    top_values: vec![
                        ValueFrequency {
                            value: "张三0".to_string(),
                            count: 2,
                        },
                        ValueFrequency {
                            value: "name".to_string(),
                            count: 1,
                        },
                    ],
                },
                ColumnProfile {
                    column_index: 1,
                    name: "列 1".to_string(),
                    non_empty_count: 11,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 5, // "phone" 仅 5 字节
                    max_byte_len: 11,
                    numeric_count: 10,
                    numeric_min: Some("13812345670".to_string()),
                    numeric_max: Some("13812345679".to_string()),
                    numeric_sum: Some("138123456745".to_string()),
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: false,
                    header_mask_strategy: None,
                    top_values: vec![ValueFrequency {
                        value: "13812345670".to_string(),
                        count: 2,
                    }],
                },
                ColumnProfile {
                    column_index: 2,
                    name: "列 2".to_string(),
                    non_empty_count: 11,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 4,
                    max_byte_len: 16,
                    numeric_count: 10,
                    numeric_min: Some("6222021234567890".to_string()),
                    numeric_max: Some("6222021234567899".to_string()),
                    numeric_sum: Some("62220212345678945".to_string()),
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: false,
                    header_mask_strategy: None,
                    top_values: vec![ValueFrequency {
                        value: "6222021234567890".to_string(),
                        count: 2,
                    }],
                },
                ColumnProfile {
                    column_index: 3,
                    name: "列 3".to_string(),
                    non_empty_count: 11,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 8,
                    max_byte_len: 10,
                    numeric_count: 0,
                    numeric_min: None,
                    numeric_max: None,
                    numeric_sum: None,
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: false,
                    header_mask_strategy: None,
                    top_values: vec![
                        ValueFrequency {
                            value: "PlainPass0".to_string(),
                            count: 2,
                        },
                        ValueFrequency {
                            value: "password".to_string(),
                            count: 1,
                        },
                    ],
                },
            ],
            elapsed_ms: 1,
            omitted_columns: 0,
            truncated_headers: 0,
        };

        for level in [DataAccessLevel::Metadata, DataAccessLevel::Masked] {
            let (san, _, _) = sanitize_profile_report(&report_a, level, 16384);
            let json = serde_json::to_string(&san).unwrap();
            for leak in [
                "13812345670",
                "13812345679",
                "6222021234567890",
                "张三0",
                "PlainPass0",
            ] {
                assert!(
                    !json.contains(leak),
                    "Vector A level={level:?} leaked {leak}: {json}"
                );
            }
        }

        // Vector B: 无表头 CSV 但默认 hasHeader=true，导致第一行 PII 写入 columns[].name
        let report_b = FileProfileReport {
            file_path: "/home/alice/headerless.csv".to_string(),
            total_rows: 2,
            column_count: 5,
            columns: vec![
                ("张三丰", 0),
                ("13812345678", 1),
                ("110101199001011234", 2),
                ("6222021234567890", 3),
                ("alice@bank.com", 4),
            ]
            .into_iter()
            .map(|(name, idx)| ColumnProfile {
                column_index: idx,
                name: name.to_string(),
                non_empty_count: 2,
                empty_count: 0,
                empty_rate: 0.0,
                min_byte_len: name.len(),
                max_byte_len: name.len(),
                numeric_count: 0,
                numeric_min: None,
                numeric_max: None,
                numeric_sum: None,
                distinct_capped: false,
                has_sensitive_pattern: false,
                is_credential_header: false,
                header_mask_strategy: None,
                top_values: vec![],
            })
            .collect(),
            elapsed_ms: 1,
            omitted_columns: 0,
            truncated_headers: 0,
        };

        for level in [DataAccessLevel::Metadata, DataAccessLevel::Masked] {
            let (san, _, _) = sanitize_profile_report(&report_b, level, 16384);
            let json = serde_json::to_string(&san).unwrap();
            for leak in [
                "张三丰",
                "13812345678",
                "110101199001011234",
                "6222021234567890",
                "alice@bank.com",
            ] {
                assert!(
                    !json.contains(leak),
                    "Vector B level={level:?} leaked {leak}: {json}"
                );
            }
        }
    }

    #[test]
    fn sanitizes_multiline_quoted_csv_and_multiline_pem_blocks_in_preview() {
        let preview = BudgetedPreview {
            file_name: "/tmp/allow dir space/multiline.csv".to_string(),
            detected_encoding: "UTF-8".to_string(),
            start_line: Some(1),
            lines: vec![
                "id,desc,name,password".to_string(),
                "1,\"line1".to_string(),
                "line2\",张三丰,QuotePass99".to_string(),
                "-----BEGIN RSA PRIVATE KEY-----".to_string(),
                "PEM_PRIVATE_KEY_BODY_99".to_string(),
                "-----END RSA PRIVATE KEY-----".to_string(),
            ],
            has_more: false,
            truncated: false,
            truncated_lines: 0,
            returned_bytes: 200,
            returned_lines: 6,
            truncation_reason: None,
        };

        let (masked, _, hits) = sanitize_preview_with_header(
            &preview,
            DataAccessLevel::Masked,
            Some(','),
            None,
            true,
            8192,
        );
        assert!(hits >= 4);
        assert!(
            !masked.lines[2].contains("张三丰"),
            "line2={}",
            masked.lines[2]
        );
        assert!(
            !masked.lines[2].contains("QuotePass99"),
            "line2={}",
            masked.lines[2]
        );
        assert!(!masked.lines[4].contains("PEM_PRIVATE_KEY_BODY_99"));

        // 即使从续行（startLine = 3）开始预览，孤立续行也不得漏脱敏
        let mid_preview = BudgetedPreview {
            start_line: Some(3),
            lines: vec!["line2\",张三丰,QuotePass99".to_string()],
            returned_lines: 1,
            ..preview.clone()
        };
        let (mid_masked, _, mid_hits) = sanitize_preview_with_header(
            &mid_preview,
            DataAccessLevel::Masked,
            Some(','),
            Some("id,desc,name,password"),
            false,
            8192,
        );
        assert!(mid_hits >= 2);
        assert!(!mid_masked.lines[0].contains("张三丰"));
        assert!(!mid_masked.lines[0].contains("QuotePass99"));

        // Raw 模式下跨行 PEM 私钥体也必须强制擦除
        let (raw, _, _) = sanitize_preview_with_header(
            &preview,
            DataAccessLevel::Raw,
            Some(','),
            None,
            true,
            8192,
        );
        assert!(!raw.lines[4].contains("PEM_PRIVATE_KEY_BODY_99"));
    }

    #[test]
    fn sanitizes_search_and_reconcile_with_header_hints() {
        let header = "name,phone,password";
        let search = FileSearchReport {
            file_name: "/var/data/users.csv".to_string(),
            scanned_lines: 5,
            total_matches: 1,
            elapsed_ms: 1,
            exported_path: Some("/tmp/out.csv".to_string()),
            matches: vec![SearchMatch {
                line_number: 2,
                byte_offset: 20,
                preview: "张三0,13812345678,PlainPass0".to_string(),
            }],
        };
        let (san_s, _, hits_s) = sanitize_search_report_with_header(
            &search,
            DataAccessLevel::Masked,
            Some(','),
            Some(header),
            4096,
        );
        assert!(hits_s >= 3);
        assert!(!san_s.matches[0].preview.contains("张三0"));
        assert!(!san_s.matches[0].preview.contains("13812345678"));
        assert!(!san_s.matches[0].preview.contains("PlainPass0"));

        let rec = ReconcileReport {
            left_file: "/secret/left.csv".to_string(),
            right_file: "/secret/right.csv".to_string(),
            left_records: 2,
            right_records: 2,
            matched_count: 1,
            left_only_count: 1,
            right_only_count: 0,
            mismatch_count: 0,
            duplicate_left_keys: 0,
            duplicate_right_keys: 0,
            identical: false,
            key_limit_reached: false,
            elapsed_ms: 1,
            exported_path: None,
            diffs: vec![ReconcileDiffItem {
                kind: DiffKind::LeftOnly,
                key: "张三0".to_string(),
                left_line: Some(2),
                right_line: None,
                detail: "左侧独有".to_string(),
            }],
        };
        let (san_r, _, hits_r) = sanitize_reconcile_report_with_header(
            &rec,
            DataAccessLevel::Masked,
            &[0],
            Some(','),
            Some(header),
            4096,
        );
        assert!(hits_r >= 1);
        assert!(!san_r.diffs[0].key.contains("张三0"));
        assert_eq!(san_r.diffs[0].key, "张**");
    }

    #[test]
    fn strips_spaced_absolute_paths_and_sanitizes_chk_manifest_optional_fields() {
        let msg =
            "读写 .chk 文件失败 /private/var/folders/ab/allow dir space/x.csv.chk: invalid UTF-8";
        let (cleaned, hits) = strip_absolute_paths_in_text(msg);
        assert!(hits >= 1);
        assert!(!cleaned.contains("allow dir space"), "leaked: {cleaned}");
        assert!(!cleaned.contains("/private/var"), "leaked: {cleaned}");
        assert!(cleaned.contains("x.csv.chk"), "missing filename: {cleaned}");

        let known_dir = Path::new("/tmp/outside secret dir");
        let msg2 = "路径越权: /tmp/outside secret dir/secret file.csv";
        let (cleaned2, hits2) = strip_known_paths_in_text(msg2, &[known_dir]);
        assert!(hits2 >= 1);
        assert!(
            !cleaned2.contains("outside secret dir"),
            "leaked: {cleaned2}"
        );
        assert!(cleaned2.contains("secret file.csv"));

        // CJK + 空格目录路径（POSIX 与 Windows）
        let cjk_posix =
            "读写 .chk 文件失败 /tmp/allow dir space/财务 报表/c.csv.chk: invalid UTF-8";
        let (cjk_clean, cjk_hits) = strip_absolute_paths_in_text(cjk_posix);
        assert!(cjk_hits >= 1);
        assert!(
            !cjk_clean.contains("allow dir space"),
            "leaked: {cjk_clean}"
        );
        assert!(!cjk_clean.contains("财务 报表"), "leaked: {cjk_clean}");
        assert!(
            cjk_clean.contains("c.csv.chk"),
            "missing filename: {cjk_clean}"
        );

        let cjk_win = r"读写失败 C:\Users\张三 部门\财务 报表\c.csv.chk: invalid UTF-8";
        let (cjk_win_clean, cjk_win_hits) = strip_absolute_paths_in_text(cjk_win);
        assert!(cjk_win_hits >= 1);
        assert!(
            !cjk_win_clean.contains("张三 部门"),
            "leaked: {cjk_win_clean}"
        );
        assert!(
            !cjk_win_clean.contains("财务 报表"),
            "leaked: {cjk_win_clean}"
        );
        assert!(cjk_win_clean.contains("c.csv.chk"));

        // 双路径中文提示不误吞中间文案
        let two_paths =
            "输出路径 /tmp/dir one/out.csv 不能与输入路径 /tmp/dir two/in.csv 指向同一文件";
        let (two_clean, _) = strip_absolute_paths_in_text(two_paths);
        assert_eq!(
            two_clean,
            "输出路径 out.csv 不能与输入路径 in.csv 指向同一文件"
        );

        // sanitize_directory_chk_report 剥离 CJK + 空格目录路径
        let dir_chk = DirectoryChkVerifyReport {
            directory: "/tmp/allow dir space/财务 报表".to_string(),
            total_files: 1,
            verified_count: 0,
            missing_chk_count: 0,
            failed_count: 1,
            all_verified: false,
            items: vec![crate::sidecar::DirectoryChkItem {
                file_name: "c.csv".to_string(),
                file_path: "/tmp/allow dir space/财务 报表/c.csv".to_string(),
                chk_path: "/tmp/allow dir space/财务 报表/c.csv.chk".to_string(),
                status: crate::sidecar::FileArrivalIntegrityStatus::IntegrityFailed,
                size_bytes: Some(10),
                detail: "读写 .chk 文件失败 /tmp/allow dir space/财务 报表/c.csv.chk: stream did not contain valid UTF-8".to_string(),
            }],
        };
        let (san_dir_chk, _, dir_hits) =
            sanitize_directory_chk_report(&dir_chk, DataAccessLevel::Masked, 4096);
        assert!(dir_hits >= 1);
        assert!(!san_dir_chk.items[0].detail.contains("allow dir space"));
        assert!(!san_dir_chk.items[0].detail.contains("财务 报表"));
        assert!(san_dir_chk.items[0].detail.contains("c.csv.chk"));

        let manifest = ChkManifest {
            schema_version: crate::sidecar::SCHEMA_VERSION_INBOUND.to_string(),
            file_name: "data.csv".to_string(),
            size_bytes: 10,
            checksum_type: crate::sidecar::CHECKSUM_TYPE_SHA256.to_string(),
            checksum_value: "abc".to_string(),
            checksum_scope: crate::sidecar::CHECKSUM_SCOPE_RAW_OBJECT.to_string(),
            biz_date: Some("2026-12-29".to_string()),
            batch_no: Some("/Users/admin/secret/path/batch1".to_string()),
            record_count: Some(1),
            tenant_id: Some("Bearer SECRET_IN_TENANT_99".to_string()),
            file_group_code: Some("sk-secretInChkField12345".to_string()),
            generated_at: Some("2026-12-29T00:00:00Z".to_string()),
        };
        let chk_res = ChkVerifyResult {
            valid: true,
            chk_path: "/tmp/allow dir space/data.csv.chk".to_string(),
            expected: manifest.clone(),
            actual: manifest,
            mismatches: vec![],
        };
        let (san_chk, _, chk_hits) =
            sanitize_chk_verify_result(&chk_res, DataAccessLevel::Metadata, 4096);
        assert!(chk_hits >= 3);
        let serialized = serde_json::to_string(&san_chk).unwrap();
        assert!(!serialized.contains("SECRET_IN_TENANT_99"));
        assert!(!serialized.contains("/Users/admin/secret"));
        assert!(!serialized.contains("sk-secretInChkField12345"));
        assert!(serialized.contains("batch1"));
        assert!(serialized.contains("2026-12-29"));
    }

    #[test]
    fn metadata_level_strips_samples_and_sanitizes_paths() {
        assert_eq!(
            sanitize_file_label("/Users/alice/private/2026/orders.csv"),
            "orders.csv"
        );
        assert_eq!(
            sanitize_file_label(r"C:\Users\bob\secret\batch.dat"),
            "batch.dat"
        );

        let inspect = FileInspectReport {
            file_name: "/secret/dir/data.csv".to_string(),
            byte_size: 100,
            line_count: 10,
            blank_lines: 0,
            sha256: "abc".to_string(),
            has_utf8_bom: false,
            line_ending: LineEndingStyle::Lf,
            invalid_utf8_lines: 0,
            format_mismatch_lines: 1,
            expected_columns: Some(3),
            elapsed_ms: 1,
            throughput_mb_s: 1.0,
            issues: vec![LineIssue {
                line_number: 2,
                kind: "COLUMN_COUNT_MISMATCH".to_string(),
                detail: "Bearer secret_token_12345 13812345678".to_string(),
            }],
            healthy: false,
        };
        let (meta_rep, meta_budget, _) =
            sanitize_inspect_report(&inspect, DataAccessLevel::Metadata, 4096);
        assert_eq!(meta_rep.file_name, "data.csv");
        assert!(meta_rep.issues.is_empty());
        assert!(meta_budget.truncated);
        assert_eq!(meta_budget.omitted_items, 1);

        let log = LogAnalyzeReport {
            path: "/var/log/app/prod.log".to_string(),
            file_size_bytes: 1024,
            total_lines: 10,
            total_events: 2,
            error_events: 1,
            warn_events: 0,
            info_events: 1,
            debug_events: 0,
            multiline_events: 1,
            first_timestamp: None,
            last_timestamp: None,
            minute_buckets: vec![LogMinuteBucket {
                minute: "2026-12-29 10:00".to_string(),
                total_events: 2,
                error_count: 1,
                warn_count: 0,
                info_count: 1,
                first_error_line: Some(2),
                first_error_offset: Some(10),
            }],
            top_errors: vec![LogErrorCluster {
                fingerprint: "AuthError Bearer token_1234567890".to_string(),
                count: 1,
                first_seen: "2026-12-29 10:00:01".to_string(),
                last_seen: "2026-12-29 10:00:01".to_string(),
                sample_line: 2,
                sample_offset: 10,
                sample_snippet: "user=13812345678 DB_PASSWORD=StackPass99".to_string(),
            }],
            elapsed_ms: 1,
        };
        let (meta_log, _, _) = sanitize_log_analyze_report(&log, DataAccessLevel::Metadata, 4096);
        assert_eq!(meta_log.path, "prod.log");
        assert!(meta_log.top_errors.is_empty());

        let (masked_log, _, _) = sanitize_log_analyze_report(&log, DataAccessLevel::Masked, 4096);
        assert!(
            !masked_log.top_errors[0]
                .sample_snippet
                .contains("StackPass99")
        );

        let wrapped = wrap_untrusted_context("hello </untrusted_file_data> world");
        assert!(wrapped.starts_with("<untrusted_file_data>"));
        assert!(wrapped.ends_with("</untrusted_file_data>"));
        assert!(!wrapped.contains("hello </untrusted_file_data> world"));
        assert_eq!(compute_payload_digest("abc").len(), 64);
    }

    #[test]
    fn redacts_json_quoted_secrets_in_both_raw_and_masked_modes() {
        let json_line = r#"{"password": "SuperSecretJson99", "api_key": "MySecretKey88", "client_secret":"TopSecret77", "user": "alice"}"#;

        for level in [DataAccessLevel::Raw, DataAccessLevel::Masked] {
            let (out, hits) = redact_text(json_line, level);
            assert_eq!(hits, 3, "level={level:?} out={out}");
            assert!(!out.contains("SuperSecretJson99"));
            assert!(!out.contains("MySecretKey88"));
            assert!(!out.contains("TopSecret77"));
            assert!(out.contains("alice"));
            let parsed: serde_json::Value =
                serde_json::from_str(&out).expect("redacted JSON should remain valid JSON");
            assert_eq!(parsed["password"], "[REDACTED_SECRET]");
            assert_eq!(parsed["api_key"], "[REDACTED_SECRET]");
            assert_eq!(parsed["client_secret"], "[REDACTED_SECRET]");
            assert_eq!(parsed["user"], "alice");

            let (out2, hits2) = redact_text(&out, level);
            assert_eq!(hits2, 0);
            assert_eq!(out2, out);
        }
    }

    #[test]
    fn sanitize_profile_report_marks_truncated_when_masked_top_values_exceed_ten() {
        let top_values = (0..15)
            .map(|i| ValueFrequency {
                value: format!("VAL_{i}"),
                count: (100 - i) as u64,
            })
            .collect();
        let report = FileProfileReport {
            file_path: "/tmp/metrics.csv".to_string(),
            total_rows: 100,
            column_count: 1,
            columns: vec![ColumnProfile {
                column_index: 0,
                name: "status".to_string(),
                non_empty_count: 100,
                empty_count: 0,
                empty_rate: 0.0,
                min_byte_len: 5,
                max_byte_len: 6,
                numeric_count: 0,
                numeric_min: None,
                numeric_max: None,
                numeric_sum: None,
                distinct_capped: false,
                has_sensitive_pattern: false,
                is_credential_header: false,
                header_mask_strategy: None,
                top_values,
            }],
            elapsed_ms: 1,
            omitted_columns: 0,
            truncated_headers: 0,
        };

        let (sanitized, meta, _) = sanitize_profile_report(&report, DataAccessLevel::Masked, 16384);
        assert_eq!(sanitized.columns[0].top_values.len(), 10);
        assert!(meta.truncated);
        assert_eq!(meta.omitted_items, 5);
    }

    #[test]
    fn redacts_structured_credential_columns_even_in_raw_mode_across_all_sanitizers() {
        assert!(is_credential_header("password"));
        assert!(is_credential_header("api_key"));
        assert!(is_credential_header("access_key"));
        assert!(is_credential_header("session_id"));
        assert!(is_credential_header("口令"));
        assert!(is_credential_header("秘钥"));
        assert!(is_credential_header("令牌"));
        assert!(is_credential_header("凭证"));
        assert!(!is_credential_header("max_tokens"));
        assert!(!is_credential_header("prompt_tokens"));
        assert!(!is_credential_header("total_tokens"));
        assert!(!is_credential_header("token_count"));
        assert!(!is_credential_header("name"));
        assert!(!is_credential_header("phone"));

        let header = "name,phone,password,口令,max_tokens";
        let data_row = "张三丰,13812345678,PlainSecretPass99,CnPass888,4096";

        // 1. Preview (Raw): 凭据列强制 [REDACTED_SECRET]，普通 PII 与无害计数列保留原文
        let preview = BudgetedPreview {
            file_name: "/tmp/creds.csv".to_string(),
            detected_encoding: "UTF-8".to_string(),
            start_line: Some(1),
            lines: vec![header.to_string(), data_row.to_string()],
            has_more: false,
            truncated: false,
            truncated_lines: 0,
            returned_bytes: header.len() + data_row.len(),
            returned_lines: 2,
            truncation_reason: None,
        };
        let (raw_prev, _, prev_hits) = sanitize_preview_with_header(
            &preview,
            DataAccessLevel::Raw,
            Some(','),
            Some(header),
            true,
            4096,
        );
        assert!(prev_hits >= 2);
        assert!(raw_prev.lines[1].contains("张三丰"));
        assert!(raw_prev.lines[1].contains("13812345678"));
        assert!(raw_prev.lines[1].contains("4096"));
        assert!(!raw_prev.lines[1].contains("PlainSecretPass99"));
        assert!(!raw_prev.lines[1].contains("CnPass888"));
        assert!(raw_prev.lines[1].contains("[REDACTED_SECRET]"));

        // 2. Profile (Raw): 凭据列 topValues 强制擦除且 numericMin/Max/Sum 抑制，普通列保留
        let prof = FileProfileReport {
            file_path: "/tmp/creds.csv".to_string(),
            total_rows: 10,
            column_count: 3,
            columns: vec![
                ColumnProfile {
                    column_index: 0,
                    name: "phone".to_string(),
                    non_empty_count: 10,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 11,
                    max_byte_len: 11,
                    numeric_count: 10,
                    numeric_min: Some("13812345678".to_string()),
                    numeric_max: Some("13812345678".to_string()),
                    numeric_sum: Some("138123456780".to_string()),
                    distinct_capped: true,
                    has_sensitive_pattern: true,
                    is_credential_header: false,
                    header_mask_strategy: Some(MaskStrategy::Phone),
                    top_values: vec![ValueFrequency {
                        value: "13812345678".to_string(),
                        count: 10,
                    }],
                },
                ColumnProfile {
                    column_index: 1,
                    name: "password".to_string(),
                    non_empty_count: 10,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 6,
                    max_byte_len: 6,
                    numeric_count: 10,
                    numeric_min: Some("123456".to_string()),
                    numeric_max: Some("999999".to_string()),
                    numeric_sum: Some("5000000".to_string()),
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: true,
                    header_mask_strategy: Some(MaskStrategy::Redact),
                    top_values: vec![ValueFrequency {
                        value: "PlainSecretPass99".to_string(),
                        count: 5,
                    }],
                },
                ColumnProfile {
                    column_index: 2,
                    name: "max_tokens".to_string(),
                    non_empty_count: 10,
                    empty_count: 0,
                    empty_rate: 0.0,
                    min_byte_len: 4,
                    max_byte_len: 4,
                    numeric_count: 10,
                    numeric_min: Some("4096".to_string()),
                    numeric_max: Some("4096".to_string()),
                    numeric_sum: Some("40960".to_string()),
                    distinct_capped: false,
                    has_sensitive_pattern: false,
                    is_credential_header: false,
                    header_mask_strategy: None,
                    top_values: vec![ValueFrequency {
                        value: "4096".to_string(),
                        count: 10,
                    }],
                },
            ],
            elapsed_ms: 1,
            omitted_columns: 0,
            truncated_headers: 0,
        };
        let (raw_prof, raw_prof_meta, _) = sanitize_profile_report_with_header(
            &prof,
            DataAccessLevel::Raw,
            Some(','),
            Some("phone,password,max_tokens"),
            8192,
        );
        // distinct_capped 必须传播到 BudgetMeta.truncated
        assert!(raw_prof_meta.truncated);
        // phone 在 Raw 下保留
        assert_eq!(raw_prof.columns[0].top_values[0].value, "13812345678");
        // password 凭据列在 Raw 下数值与 topValues 均强制擦除
        assert!(raw_prof.columns[1].numeric_min.is_none());
        assert!(raw_prof.columns[1].numeric_max.is_none());
        assert!(raw_prof.columns[1].numeric_sum.is_none());
        assert_eq!(raw_prof.columns[1].top_values[0].value, "[REDACTED_SECRET]");
        // max_tokens 不受误伤
        assert_eq!(raw_prof.columns[2].numeric_min.as_deref(), Some("4096"));

        // Metadata 模式 + top_k=0（空 top_values）仍通过 has_sensitive_pattern 抑制敏感列数值统计
        let mut meta_zero_prof = prof.clone();
        meta_zero_prof.columns[0].name = "mixed_col".to_string();
        meta_zero_prof.columns[0].numeric_min = Some("1".to_string());
        meta_zero_prof.columns[0].numeric_max = Some("5".to_string());
        meta_zero_prof.columns[0].top_values.clear();
        let (meta_prof, _, _) =
            sanitize_profile_report(&meta_zero_prof, DataAccessLevel::Metadata, 8192);
        assert!(meta_prof.columns[0].numeric_min.is_none());

        // 3. Search (Raw): 凭据列擦除，普通列保留
        let search = FileSearchReport {
            file_name: "/tmp/creds.csv".to_string(),
            scanned_lines: 2,
            total_matches: 1,
            elapsed_ms: 1,
            exported_path: None,
            matches: vec![SearchMatch {
                line_number: 2,
                byte_offset: 30,
                preview: data_row.to_string(),
            }],
        };
        let (raw_search, _, _) = sanitize_search_report_with_header(
            &search,
            DataAccessLevel::Raw,
            Some(','),
            Some(header),
            4096,
        );
        assert!(raw_search.matches[0].preview.contains("张三丰"));
        assert!(!raw_search.matches[0].preview.contains("PlainSecretPass99"));
        assert!(!raw_search.matches[0].preview.contains("CnPass888"));

        // 4. Reconcile (Raw): 凭据主键列擦除，普通主键列保留
        let rec = ReconcileReport {
            left_file: "/tmp/l.csv".to_string(),
            right_file: "/tmp/r.csv".to_string(),
            left_records: 1,
            right_records: 0,
            matched_count: 0,
            left_only_count: 1,
            right_only_count: 0,
            mismatch_count: 0,
            duplicate_left_keys: 0,
            duplicate_right_keys: 0,
            identical: false,
            key_limit_reached: false,
            elapsed_ms: 1,
            exported_path: None,
            diffs: vec![ReconcileDiffItem {
                kind: DiffKind::LeftOnly,
                key: "张三丰|PlainSecretPass99".to_string(),
                left_line: Some(2),
                right_line: None,
                detail: "左侧独有".to_string(),
            }],
        };
        let (raw_rec, _, _) = sanitize_reconcile_report_with_header(
            &rec,
            DataAccessLevel::Raw,
            &[0, 2],
            Some(','),
            Some(header),
            4096,
        );
        assert_eq!(raw_rec.diffs[0].key, "张三丰|[REDACTED_SECRET]");
    }

    #[test]
    fn redacts_columns_past_1024_boundary_and_fails_closed_when_header_truncated() {
        // 边界：1,023 / 1,024 / 1,025 列（0-based index 1022, 1023, 1024 -> 1-based col 1025 为 password）
        let mut hdr_parts = Vec::with_capacity(1025);
        let mut row_parts = Vec::with_capacity(1025);
        for i in 0..1024 {
            hdr_parts.push(format!("c{i}"));
            row_parts.push("v".to_string());
        }
        hdr_parts.push("password".to_string());
        row_parts.push("Col1025SecretValue99".to_string());

        let header = hdr_parts.join(",");
        let data_row = row_parts.join(",");

        for level in [DataAccessLevel::Masked, DataAccessLevel::Raw] {
            // 1. Preview
            let preview = BudgetedPreview {
                file_name: "/tmp/wide1025.csv".to_string(),
                detected_encoding: "UTF-8".to_string(),
                start_line: Some(2),
                lines: vec![data_row.clone()],
                has_more: false,
                truncated: false,
                truncated_lines: 0,
                returned_bytes: data_row.len(),
                returned_lines: 1,
                truncation_reason: None,
            };
            let (san_prev, _, hits_p) = sanitize_preview_with_header_hint(
                &preview,
                level,
                HeaderHint {
                    delimiter: Some(','),
                    header_line: Some(&header),
                    header_truncated: false,
                },
                false,
                65_536,
            );
            assert!(hits_p >= 1, "level={level:?}");
            assert!(!san_prev.lines[0].contains("Col1025SecretValue99"));
            assert!(san_prev.lines[0].contains("[REDACTED_SECRET]"));

            // 2. Search
            let search = FileSearchReport {
                file_name: "/tmp/wide1025.csv".to_string(),
                scanned_lines: 2,
                total_matches: 1,
                elapsed_ms: 1,
                exported_path: None,
                matches: vec![SearchMatch {
                    line_number: 2,
                    byte_offset: 100,
                    preview: data_row.clone(),
                }],
            };
            let (san_search, _, hits_s) = sanitize_search_report_with_header_hint(
                &search,
                level,
                HeaderHint {
                    delimiter: Some(','),
                    header_line: Some(&header),
                    header_truncated: false,
                },
                65_536,
            );
            assert!(hits_s >= 1, "level={level:?}");
            assert!(
                !san_search.matches[0]
                    .preview
                    .contains("Col1025SecretValue99")
            );

            // 3. Reconcile (主键在第 1,025 列 / 0-based 1024)
            let rec = ReconcileReport {
                left_file: "/tmp/l.csv".to_string(),
                right_file: "/tmp/r.csv".to_string(),
                left_records: 1,
                right_records: 0,
                matched_count: 0,
                left_only_count: 1,
                right_only_count: 0,
                mismatch_count: 0,
                duplicate_left_keys: 0,
                duplicate_right_keys: 0,
                identical: false,
                key_limit_reached: false,
                elapsed_ms: 1,
                exported_path: None,
                diffs: vec![ReconcileDiffItem {
                    kind: DiffKind::LeftOnly,
                    key: "Col1025SecretValue99".to_string(),
                    left_line: Some(2),
                    right_line: None,
                    detail: "左侧独有".to_string(),
                }],
            };
            let (san_rec, _, hits_r) = sanitize_reconcile_report_with_header_hint(
                &rec,
                level,
                &[1024],
                HeaderHint {
                    delimiter: Some(','),
                    header_line: Some(&header),
                    header_truncated: false,
                },
                65_536,
            );
            assert!(hits_r >= 1, "level={level:?}");
            assert_eq!(san_rec.diffs[0].key, "[REDACTED_SECRET]");

            // 4. Truncated header fail-closed: 表头在第 3 列被截断为 `id,region,user_pass`（缺少 word），第 3/4 列必须强制擦除
            let trunc_header = "id,region,user_pass";
            let trunc_row = "1,CN-EAST,HiddenPass88,TrailingSecret99";
            let trunc_preview = BudgetedPreview {
                file_name: "/tmp/trunc.csv".to_string(),
                detected_encoding: "UTF-8".to_string(),
                start_line: Some(2),
                lines: vec![trunc_row.to_string()],
                has_more: false,
                truncated: false,
                truncated_lines: 0,
                returned_bytes: trunc_row.len(),
                returned_lines: 1,
                truncation_reason: None,
            };
            let (san_trunc, _, trunc_hits) = sanitize_preview_with_header_hint(
                &trunc_preview,
                level,
                HeaderHint {
                    delimiter: Some(','),
                    header_line: Some(trunc_header),
                    header_truncated: true,
                },
                false,
                4096,
            );
            assert!(trunc_hits >= 2, "level={level:?}");
            assert!(san_trunc.lines[0].contains("CN-EAST"));
            assert!(!san_trunc.lines[0].contains("HiddenPass88"));
            assert!(!san_trunc.lines[0].contains("TrailingSecret99"));
            if level == DataAccessLevel::Raw {
                assert!(san_trunc.lines[0].contains("[REDACTED_SECRET]"));
            } else {
                assert!(san_trunc.lines[0].contains("***"));
            }
        }
    }
}
