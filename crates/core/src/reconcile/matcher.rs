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
/// - 开启金额容差时按 `(主键, 非金额指纹)` 分组并升序双指针最优匹配，严格满足排列顺序不变性；
/// - 统一计入左右两侧索引内存占用，支持非对称超大右侧数据及时切换外部分桶；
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
        if self.right_seen_keys.insert(key.clone()) {
            // 将右侧去重集合纳入统一内存预算，防止“左小右大”非对称数据导致 RSS 超标
            self.estimated_bytes += key.len() + 48;
        } else {
            self.duplicate_right_keys += 1;
        }
        if let Some(left_list) = self.left_map.get_mut(&key) {
            if tolerance_scaled.is_none() {
                // 精确相等为等价关系，1 对 1 消费天然满足排列顺序不变性
                if let Some(pos) = left_list.iter().position(|l| l.fp == row.fp) {
                    left_list.swap_remove(pos);
                    self.matched_count += 1;
                    return;
                }
            }
            // 开启金额容差或精确未命中时先挂起，待 finalize 时统一执行顺序无关最优配对
            let entry = self.pending_right.entry(key);
            if matches!(entry, std::collections::hash_map::Entry::Vacant(_)) {
                self.estimated_bytes += 64;
            }
            self.estimated_bytes += std::mem::size_of::<SideRow>();
            entry.or_default().push(row);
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
        tolerance_scaled: Option<i128>,
        max_diffs: usize,
        diffs: &mut Vec<ReconcileDiffItem>,
    ) -> (u64, u64, u64, u64, u64, u64) {
        // 先消费挂起的同键右侧记录：若开启金额容差，按非金额指纹分组后升序双指针最大匹配
        for (key, r_list) in self.pending_right {
            let mut unmatched_r = r_list;
            if let Some(tol) = tolerance_scaled {
                if let Some(l_list) = self.left_map.get_mut(&key) {
                    let (matched, rem_l, rem_r) =
                        optimal_tolerance_match(std::mem::take(l_list), unmatched_r, tol);
                    self.matched_count += matched;
                    *l_list = rem_l;
                    unmatched_r = rem_r;
                }
            }

            let mut l_list = self.left_map.get_mut(&key);
            for r in unmatched_r {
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

/// 等宽区间最大基数匹配（1D 双指针）：
/// 按非金额字段指纹分组，在每组内对有效金额升序排序后双指针配对 `|L[i] - R[j]| <= tol`，
/// 数学上保证最大匹配数且结果与输入行顺序完全无关。
fn optimal_tolerance_match(
    left_rows: Vec<SideRow>,
    right_rows: Vec<SideRow>,
    tol: i128,
) -> (u64, Vec<SideRow>, Vec<SideRow>) {
    let mut left_by_fp: HashMap<RowFingerprint, Vec<SideRow>> = HashMap::new();
    for l in left_rows {
        left_by_fp.entry(l.fp).or_default().push(l);
    }
    let mut right_by_fp: HashMap<RowFingerprint, Vec<SideRow>> = HashMap::new();
    for r in right_rows {
        right_by_fp.entry(r.fp).or_default().push(r);
    }

    let mut matched: u64 = 0;
    let mut rem_left = Vec::new();
    let mut rem_right = Vec::new();

    for (fp, mut r_group) in right_by_fp {
        let Some(mut l_group) = left_by_fp.remove(&fp) else {
            rem_right.extend(r_group);
            continue;
        };
        let mut l_valid: Vec<(i128, SideRow)> = Vec::new();
        for l in l_group.drain(..) {
            if let Some(a) = l.amt {
                l_valid.push((a, l));
            } else {
                rem_left.push(l);
            }
        }
        let mut r_valid: Vec<(i128, SideRow)> = Vec::new();
        for r in r_group.drain(..) {
            if let Some(a) = r.amt {
                r_valid.push((a, r));
            } else {
                rem_right.push(r);
            }
        }

        l_valid.sort_unstable_by_key(|(a, row)| (*a, row.line_no));
        r_valid.sort_unstable_by_key(|(a, row)| (*a, row.line_no));

        let (mut i, mut j) = (0usize, 0usize);
        while i < l_valid.len() && j < r_valid.len() {
            let la = l_valid[i].0;
            let ra = r_valid[j].0;
            if (la - ra).abs() <= tol {
                matched += 1;
                i += 1;
                j += 1;
            } else if la < ra {
                rem_left.push(l_valid[i].1);
                i += 1;
            } else {
                rem_right.push(r_valid[j].1);
                j += 1;
            }
        }
        while i < l_valid.len() {
            rem_left.push(l_valid[i].1);
            i += 1;
        }
        while j < r_valid.len() {
            rem_right.push(r_valid[j].1);
            j += 1;
        }
    }

    for (_, l_group) in left_by_fp {
        rem_left.extend(l_group);
    }

    (matched, rem_left, rem_right)
}
