use std::collections::HashMap;

use super::{DiffKind, ReconcileDiffItem, RowFingerprint};

#[derive(Debug, Clone, Copy)]
pub(super) struct SideRow {
    pub(super) line_no: u64,
    pub(super) fp: RowFingerprint,
    pub(super) amt: Option<i128>,
}

/// 顺序无关的一对一多重集合对账索引：
/// - 彻底杜绝重复主键静默覆盖或右侧多条重复匹配同一条左侧记录；
/// - 严格满足记录数守恒：`matched + mismatch + left_only == left_records` 且 `matched + mismatch + right_only == right_records`。
pub(super) struct MultisetMatcher {
    left_map: HashMap<String, Vec<SideRow>>,
    pending_right: HashMap<String, Vec<SideRow>>,
    right_seen_keys: std::collections::HashSet<String>,
    pub(super) estimated_bytes: usize,
    pub duplicate_left_keys: u64,
    pub duplicate_right_keys: u64,
    pub matched_count: u64,
    pub left_only_count: u64,
    pub right_only_count: u64,
    pub mismatch_count: u64,
}

impl MultisetMatcher {
    pub(super) fn new(cap: usize) -> Self {
        Self {
            left_map: HashMap::with_capacity(cap),
            pending_right: HashMap::new(),
            right_seen_keys: std::collections::HashSet::with_capacity(cap),
            estimated_bytes: 0,
            duplicate_left_keys: 0,
            duplicate_right_keys: 0,
            matched_count: 0,
            left_only_count: 0,
            right_only_count: 0,
            mismatch_count: 0,
        }
    }

    pub(super) fn insert_left(&mut self, key: String, row: SideRow) {
        if let Some(list) = self.left_map.get_mut(&key) {
            self.duplicate_left_keys += 1;
            list.push(row);
            self.estimated_bytes += std::mem::size_of::<SideRow>();
        } else {
            self.estimated_bytes += key.len() + 96;
            self.left_map.insert(key, vec![row]);
        }
    }

    pub(super) fn match_right(
        &mut self,
        key: String,
        row: SideRow,
        tolerance_scaled: Option<i128>,
        max_diffs: usize,
        diffs: &mut Vec<ReconcileDiffItem>,
    ) {
        if !self.right_seen_keys.insert(key.clone()) {
            self.duplicate_right_keys += 1;
        }
        if let Some(left_list) = self.left_map.get_mut(&key) {
            // 优先寻找完全一致（指纹一致且金额在容差内）的左侧未消费记录，实现顺序无关 1 对 1 消费
            if let Some(pos) = left_list.iter().position(|l| {
                let within_tol = match (tolerance_scaled, l.amt, row.amt) {
                    (Some(tol), Some(la), Some(ra)) => (la - ra).abs() <= tol,
                    (None, _, _) => true,
                    _ => false,
                };
                l.fp == row.fp && within_tol
            }) {
                left_list.swap_remove(pos);
                self.matched_count += 1;
                return;
            }
            // 同键暂未精确匹配：先挂起，待右侧扫完后再与剩余左侧配对，避免误抢后续精确匹配
            self.pending_right.entry(key).or_default().push(row);
        } else {
            self.right_only_count += 1;
            if diffs.len() < max_diffs {
                diffs.push(ReconcileDiffItem {
                    kind: DiffKind::RightOnly,
                    key,
                    left_line: None,
                    right_line: Some(row.line_no),
                    detail: "仅存在于右侧文件".to_string(),
                });
            }
        }
    }

    pub(super) fn finalize(
        mut self,
        max_diffs: usize,
        diffs: &mut Vec<ReconcileDiffItem>,
    ) -> (u64, u64, u64, u64, u64, u64) {
        // 先消费挂起的同键未精确匹配右侧记录：与剩余左侧 1 对 1 配对为 ValueMismatch，超出部分记 RightOnly
        for (key, r_list) in self.pending_right {
            let mut l_list = self.left_map.get_mut(&key);
            for r in r_list {
                if let Some(l) = l_list.as_deref_mut().and_then(Vec::pop) {
                    self.mismatch_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::ValueMismatch,
                            key: key.clone(),
                            left_line: Some(l.line_no),
                            right_line: Some(r.line_no),
                            detail: if l.fp == r.fp {
                                "金额差异超出允许容差".to_string()
                            } else {
                                "同主键但字段内容不一致".to_string()
                            },
                        });
                    }
                } else {
                    self.right_only_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::RightOnly,
                            key: key.clone(),
                            left_line: None,
                            right_line: Some(r.line_no),
                            detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                        });
                    }
                }
            }
        }

        // 所有剩余未消费的左侧记录均为 LeftOnly
        for (key, l_list) in self.left_map {
            for l in l_list {
                self.left_only_count += 1;
                if diffs.len() < max_diffs {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::LeftOnly,
                        key: key.clone(),
                        left_line: Some(l.line_no),
                        right_line: None,
                        detail: "仅存在于左侧文件".to_string(),
                    });
                }
            }
        }

        (
            self.matched_count,
            self.left_only_count,
            self.right_only_count,
            self.mismatch_count,
            self.duplicate_left_keys,
            self.duplicate_right_keys,
        )
    }
}
