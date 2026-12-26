use std::collections::HashMap;

use super::{DiffKind, ReconcileDiffItem, RowFingerprint};

#[derive(Debug, Clone, Copy)]
pub(super) struct SideRow {
    pub(super) line_no: u64,
    pub(super) fp: RowFingerprint,
    pub(super) amt: Option<i128>,
}

/// 计数聚合后的同键记录槽位：相同 `(fp, amt)` 的海量热点重复行只占 1 个槽位（O(1) 内存）。
#[derive(Debug, Clone, Copy)]
struct RowSlot {
    first_line: u64,
    fp: RowFingerprint,
    amt: Option<i128>,
    count: u64,
}

/// 顺序无关的一对一多重集合对账索引：
/// - 彻底杜绝重复主键静默覆盖或右侧多条重复匹配同一条左侧记录；
/// - 开启金额容差时按 `(主键, 非金额指纹)` 分组并升序双指针最优匹配，严格满足排列顺序不变性；
/// - 热点主键自动计数聚合 + 精确模式下 `pending_right` 严格不超过剩余左侧条数，防止极端热点主键撑爆 RSS；
/// - 统一计入左右两侧索引内存占用，支持非对称超大右侧数据及时切换外部分桶；
/// - 严格满足记录数守恒：`matched + mismatch + left_only == left_records` 且 `matched + mismatch + right_only == right_records`。
pub(super) struct MultisetMatcher {
    left_map: HashMap<String, Vec<RowSlot>>,
    pending_right: HashMap<String, Vec<RowSlot>>,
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
            if let Some(slot) = list.iter_mut().find(|s| s.fp == row.fp && s.amt == row.amt) {
                slot.count += 1;
            } else {
                list.push(RowSlot {
                    first_line: row.line_no,
                    fp: row.fp,
                    amt: row.amt,
                    count: 1,
                });
                self.estimated_bytes += std::mem::size_of::<RowSlot>();
            }
        } else {
            self.estimated_bytes += key.len() + 96;
            self.left_map.insert(
                key,
                vec![RowSlot {
                    first_line: row.line_no,
                    fp: row.fp,
                    amt: row.amt,
                    count: 1,
                }],
            );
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
            let rem_left: u64 = left_list.iter().map(|s| s.count).sum();
            if rem_left == 0 {
                // 该主键左侧所有记录均已被匹配完毕，后续右侧同键记录必为 RightOnly，O(1) 内存即时结清
                self.right_only_count += 1;
                if diffs.len() < max_diffs {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::RightOnly,
                        key,
                        left_line: None,
                        right_line: Some(row.line_no),
                        detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                    });
                }
                return;
            }

            if tolerance_scaled.is_none() {
                // 精确相等为等价关系，1 对 1 消费天然满足排列顺序不变性
                if let Some(pos) = left_list.iter().position(|s| s.fp == row.fp && s.count > 0) {
                    left_list[pos].count -= 1;
                    if left_list[pos].count == 0 {
                        left_list.swap_remove(pos);
                    }
                    self.matched_count += 1;
                    return;
                }
                // 精确未命中：待配对池上限严格不超过剩余左侧条数，超出部分数学上必为 RightOnly
                let pending_count: u64 = self
                    .pending_right
                    .get(&key)
                    .map(|v| v.iter().map(|s| s.count).sum())
                    .unwrap_or(0);
                if pending_count >= rem_left {
                    self.right_only_count += 1;
                    if diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::RightOnly,
                            key,
                            left_line: None,
                            right_line: Some(row.line_no),
                            detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                        });
                    }
                    return;
                }
            }

            // 计数聚合写入 pending_right（海量相同热点行 O(1) 内存）
            let entry = self.pending_right.entry(key);
            if matches!(entry, std::collections::hash_map::Entry::Vacant(_)) {
                self.estimated_bytes += 64;
            }
            let list = entry.or_default();
            if let Some(slot) = list.iter_mut().find(|s| s.fp == row.fp && s.amt == row.amt) {
                slot.count += 1;
            } else {
                list.push(RowSlot {
                    first_line: row.line_no,
                    fp: row.fp,
                    amt: row.amt,
                    count: 1,
                });
                self.estimated_bytes += std::mem::size_of::<RowSlot>();
            }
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
            for mut r in unmatched_r {
                while r.count > 0 {
                    let paired = l_list.as_deref_mut().and_then(|ll| {
                        while let Some(last) = ll.last_mut() {
                            if last.count == 0 {
                                ll.pop();
                                continue;
                            }
                            let take = last.count.min(r.count);
                            let info = (last.first_line, last.fp, take);
                            last.count -= take;
                            if last.count == 0 {
                                ll.pop();
                            }
                            return Some(info);
                        }
                        None
                    });

                    if let Some((l_line, l_fp, take)) = paired {
                        self.mismatch_count += take;
                        r.count -= take;
                        let detail = if l_fp == r.fp {
                            "金额差异超出允许容差"
                        } else {
                            "同主键但字段内容不一致"
                        };
                        let to_emit = (take as usize).min(max_diffs.saturating_sub(diffs.len()));
                        for _ in 0..to_emit {
                            diffs.push(ReconcileDiffItem {
                                kind: DiffKind::ValueMismatch,
                                key: key.clone(),
                                left_line: Some(l_line),
                                right_line: Some(r.first_line),
                                detail: detail.to_string(),
                            });
                        }
                    } else {
                        self.right_only_count += r.count;
                        let to_emit = (r.count as usize).min(max_diffs.saturating_sub(diffs.len()));
                        for _ in 0..to_emit {
                            diffs.push(ReconcileDiffItem {
                                kind: DiffKind::RightOnly,
                                key: key.clone(),
                                left_line: None,
                                right_line: Some(r.first_line),
                                detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                            });
                        }
                        r.count = 0;
                    }
                }
            }
        }

        // 所有剩余未消费的左侧记录均为 LeftOnly
        for (key, l_list) in self.left_map {
            for l in l_list {
                if l.count == 0 {
                    continue;
                }
                self.left_only_count += l.count;
                let to_emit = (l.count as usize).min(max_diffs.saturating_sub(diffs.len()));
                for _ in 0..to_emit {
                    diffs.push(ReconcileDiffItem {
                        kind: DiffKind::LeftOnly,
                        key: key.clone(),
                        left_line: Some(l.first_line),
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

/// 等宽区间最大基数匹配（计数聚合 + 1D 双指针）：
/// 按非金额字段指纹分组，在每组内对有效金额升序排序后双指针配对 `|L[i] - R[j]| <= tol`，
/// 数学上保证最大匹配数、结果与输入行顺序完全无关，且对海量相同金额热点行保持 O(1) 内存。
fn optimal_tolerance_match(
    left_rows: Vec<RowSlot>,
    right_rows: Vec<RowSlot>,
    tol: i128,
) -> (u64, Vec<RowSlot>, Vec<RowSlot>) {
    let mut left_by_fp: HashMap<RowFingerprint, Vec<RowSlot>> = HashMap::new();
    for l in left_rows {
        if l.count > 0 {
            left_by_fp.entry(l.fp).or_default().push(l);
        }
    }
    let mut right_by_fp: HashMap<RowFingerprint, Vec<RowSlot>> = HashMap::new();
    for r in right_rows {
        if r.count > 0 {
            right_by_fp.entry(r.fp).or_default().push(r);
        }
    }

    let mut matched: u64 = 0;
    let mut rem_left = Vec::new();
    let mut rem_right = Vec::new();

    for (fp, mut r_group) in right_by_fp {
        let Some(mut l_group) = left_by_fp.remove(&fp) else {
            rem_right.extend(r_group);
            continue;
        };
        let mut l_valid: Vec<(i128, RowSlot)> = Vec::new();
        for l in l_group.drain(..) {
            if let Some(a) = l.amt {
                l_valid.push((a, l));
            } else {
                rem_left.push(l);
            }
        }
        let mut r_valid: Vec<(i128, RowSlot)> = Vec::new();
        for r in r_group.drain(..) {
            if let Some(a) = r.amt {
                r_valid.push((a, r));
            } else {
                rem_right.push(r);
            }
        }

        l_valid.sort_unstable_by_key(|(a, slot)| (*a, slot.first_line));
        r_valid.sort_unstable_by_key(|(a, slot)| (*a, slot.first_line));

        let (mut i, mut j) = (0usize, 0usize);
        while i < l_valid.len() && j < r_valid.len() {
            let la = l_valid[i].0;
            let ra = r_valid[j].0;
            if (la - ra).abs() <= tol {
                let take = l_valid[i].1.count.min(r_valid[j].1.count);
                matched += take;
                l_valid[i].1.count -= take;
                r_valid[j].1.count -= take;
                if l_valid[i].1.count == 0 {
                    i += 1;
                }
                if r_valid[j].1.count == 0 {
                    j += 1;
                }
            } else if la < ra {
                rem_left.push(l_valid[i].1);
                i += 1;
            } else {
                rem_right.push(r_valid[j].1);
                j += 1;
            }
        }
        while i < l_valid.len() {
            if l_valid[i].1.count > 0 {
                rem_left.push(l_valid[i].1);
            }
            i += 1;
        }
        while j < r_valid.len() {
            if r_valid[j].1.count > 0 {
                rem_right.push(r_valid[j].1);
            }
            j += 1;
        }
    }

    for (_, l_group) in left_by_fp {
        rem_left.extend(l_group);
    }

    (matched, rem_left, rem_right)
}
