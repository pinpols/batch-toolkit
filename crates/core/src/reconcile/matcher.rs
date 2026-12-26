use std::collections::HashMap;

use super::{DiffKind, ReconcileDiffItem, RowFingerprint};

#[derive(Debug, Clone, Copy)]
pub(super) struct SideRow {
    pub(super) line_no: u64,
    pub(super) fp: RowFingerprint,
    pub(super) amt: Option<i128>,
}

/// 单主键下的 O(1) 计数聚合桶：按 `RowFingerprint -> Option<i128> -> (first_line, count)` 分层索引，
/// 彻底消除热点主键下高基数不同值时的 O(N²) 线性扫描，同时对海量相同行保持 O(1) 内存。
#[derive(Default)]
struct KeyBucket {
    by_fp: HashMap<RowFingerprint, HashMap<Option<i128>, (u64, u64)>>,
    total_count: u64,
}

impl KeyBucket {
    fn insert(&mut self, row: SideRow) -> usize {
        let mut added_bytes = 0usize;
        let amt_map = self.by_fp.entry(row.fp).or_insert_with(|| {
            added_bytes += 64;
            HashMap::new()
        });
        amt_map
            .entry(row.amt)
            .and_modify(|(_, c)| *c += 1)
            .or_insert_with(|| {
                added_bytes += 40;
                (row.line_no, 1)
            });
        self.total_count += 1;
        added_bytes
    }

    /// 精确模式下 O(1) 消费一条与 `fp` 相同的记录。
    fn consume_exact_fp(&mut self, fp: RowFingerprint) -> bool {
        let Some(amt_map) = self.by_fp.get_mut(&fp) else {
            return false;
        };
        let mut remove_amt: Option<Option<i128>> = None;
        let mut consumed = false;
        if let Some((&amt_key, (_, count))) = amt_map.iter_mut().next() {
            *count -= 1;
            self.total_count -= 1;
            consumed = true;
            if *count == 0 {
                remove_amt = Some(amt_key);
            }
        }
        if let Some(k) = remove_amt {
            amt_map.remove(&k);
            if amt_map.is_empty() {
                self.by_fp.remove(&fp);
            }
        }
        consumed
    }

    /// 从剩余记录中弹出至多 `want` 条用于与对侧配对为 `ValueMismatch`。
    fn pop_up_to(&mut self, want: u64) -> Option<(u64, RowFingerprint, u64)> {
        if self.total_count == 0 || want == 0 {
            return None;
        }
        let (&fp, amt_map) = self.by_fp.iter_mut().next()?;
        let (&amt_key, (first_line, count)) = amt_map.iter_mut().next()?;
        let take = (*count).min(want);
        let line = *first_line;
        *count -= take;
        self.total_count -= take;
        if *count == 0 {
            amt_map.remove(&amt_key);
            if amt_map.is_empty() {
                self.by_fp.remove(&fp);
            }
        }
        Some((line, fp, take))
    }
}

/// 顺序无关的一对一多重集合对账索引：
/// - 彻底杜绝重复主键静默覆盖或右侧多条重复匹配同一条左侧记录；
/// - 开启金额容差时按 `(主键, 非金额指纹)` 分组并升序双指针最优匹配，严格满足排列顺序不变性；
/// - O(1) 热点主键计数聚合 + 无法匹配记录上限受剩余左侧条数约束，防止极端热点主键撑爆 RSS 或退化为 O(N²)；
/// - 统一计入左右两侧索引内存占用，支持非对称超大右侧数据及时切换外部分桶；
/// - 严格满足记录数守恒：`matched + mismatch + left_only == left_records` 且 `matched + mismatch + right_only == right_records`。
pub(super) struct MultisetMatcher {
    left_map: HashMap<String, KeyBucket>,
    pending_right: HashMap<String, KeyBucket>,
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
        if let Some(bucket) = self.left_map.get_mut(&key) {
            self.duplicate_left_keys += 1;
            self.estimated_bytes += bucket.insert(row);
        } else {
            let mut bucket = KeyBucket::default();
            let added = bucket.insert(row);
            self.estimated_bytes += key.len() + 96 + added;
            self.left_map.insert(key, bucket);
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

        if let Some(left_bucket) = self.left_map.get_mut(&key) {
            if left_bucket.total_count == 0 {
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
                if left_bucket.consume_exact_fp(row.fp) {
                    self.matched_count += 1;
                    return;
                }
                let pending_count = self
                    .pending_right
                    .get(&key)
                    .map(|b| b.total_count)
                    .unwrap_or(0);
                if pending_count >= left_bucket.total_count {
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
            } else if !left_bucket.by_fp.contains_key(&row.fp) {
                // 容差模式下，若非金额指纹在左侧不存在，该行绝无可能匹配成功；超过剩余左侧条数即必为 RightOnly
                let pending_count = self
                    .pending_right
                    .get(&key)
                    .map(|b| b.total_count)
                    .unwrap_or(0);
                if pending_count >= left_bucket.total_count {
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

            let entry = self.pending_right.entry(key);
            if matches!(entry, std::collections::hash_map::Entry::Vacant(_)) {
                self.estimated_bytes += 64;
            }
            let added = entry.or_default().insert(row);
            self.estimated_bytes += added;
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
        for (key, mut r_bucket) in self.pending_right {
            if let Some(tol) = tolerance_scaled {
                if let Some(l_bucket) = self.left_map.get_mut(&key) {
                    self.matched_count += optimal_tolerance_match(l_bucket, &mut r_bucket, tol);
                }
            }

            let mut l_bucket = self.left_map.get_mut(&key);
            for (r_fp, amt_map) in r_bucket.by_fp {
                for (_, (r_line, mut r_count)) in amt_map {
                    while r_count > 0 {
                        let paired = l_bucket.as_deref_mut().and_then(|lb| lb.pop_up_to(r_count));
                        if let Some((l_line, l_fp, take)) = paired {
                            self.mismatch_count += take;
                            r_count -= take;
                            let detail = if l_fp == r_fp {
                                "金额差异超出允许容差"
                            } else {
                                "同主键但字段内容不一致"
                            };
                            let to_emit =
                                (take as usize).min(max_diffs.saturating_sub(diffs.len()));
                            for _ in 0..to_emit {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::ValueMismatch,
                                    key: key.clone(),
                                    left_line: Some(l_line),
                                    right_line: Some(r_line),
                                    detail: detail.to_string(),
                                });
                            }
                        } else {
                            self.right_only_count += r_count;
                            let to_emit =
                                (r_count as usize).min(max_diffs.saturating_sub(diffs.len()));
                            for _ in 0..to_emit {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::RightOnly,
                                    key: key.clone(),
                                    left_line: None,
                                    right_line: Some(r_line),
                                    detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                                });
                            }
                            r_count = 0;
                        }
                    }
                }
            }
        }

        // 所有剩余未消费的左侧记录均为 LeftOnly
        for (key, l_bucket) in self.left_map {
            for (_, amt_map) in l_bucket.by_fp {
                for (_, (l_line, l_count)) in amt_map {
                    if l_count == 0 {
                        continue;
                    }
                    self.left_only_count += l_count;
                    let to_emit = (l_count as usize).min(max_diffs.saturating_sub(diffs.len()));
                    for _ in 0..to_emit {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::LeftOnly,
                            key: key.clone(),
                            left_line: Some(l_line),
                            right_line: None,
                            detail: "仅存在于左侧文件".to_string(),
                        });
                    }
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

/// 等宽区间最大基数匹配（按非金额指纹分组 + 计数聚合 1D 升序双指针）：
/// 数学上保证最大匹配数、结果与输入行顺序完全无关，且无 O(N²) 退化。
fn optimal_tolerance_match(l_bucket: &mut KeyBucket, r_bucket: &mut KeyBucket, tol: i128) -> u64 {
    let common_fps: Vec<RowFingerprint> = r_bucket
        .by_fp
        .keys()
        .filter(|fp| l_bucket.by_fp.contains_key(fp))
        .copied()
        .collect();

    let mut matched: u64 = 0;
    for fp in common_fps {
        let Some(l_amts) = l_bucket.by_fp.get_mut(&fp) else {
            continue;
        };
        let Some(r_amts) = r_bucket.by_fp.get_mut(&fp) else {
            continue;
        };

        let mut l_valid: Vec<(i128, u64, u64)> = l_amts
            .iter()
            .filter_map(|(amt, &(line, cnt))| amt.map(|a| (a, line, cnt)))
            .collect();
        let mut r_valid: Vec<(i128, u64, u64)> = r_amts
            .iter()
            .filter_map(|(amt, &(line, cnt))| amt.map(|a| (a, line, cnt)))
            .collect();

        l_valid.sort_unstable_by_key(|&(a, line, _)| (a, line));
        r_valid.sort_unstable_by_key(|&(a, line, _)| (a, line));

        let (mut i, mut j) = (0usize, 0usize);
        while i < l_valid.len() && j < r_valid.len() {
            let (la, _, ref mut l_cnt) = l_valid[i];
            let (ra, _, ref mut r_cnt) = r_valid[j];
            if (la - ra).abs() <= tol {
                let take = (*l_cnt).min(*r_cnt);
                matched += take;
                *l_cnt -= take;
                *r_cnt -= take;
                l_bucket.total_count -= take;
                r_bucket.total_count -= take;
                if let Some((_, c)) = l_amts.get_mut(&Some(la)) {
                    *c -= take;
                    if *c == 0 {
                        l_amts.remove(&Some(la));
                    }
                }
                if let Some((_, c)) = r_amts.get_mut(&Some(ra)) {
                    *c -= take;
                    if *c == 0 {
                        r_amts.remove(&Some(ra));
                    }
                }
                if *l_cnt == 0 {
                    i += 1;
                }
                if *r_cnt == 0 {
                    j += 1;
                }
            } else if la < ra {
                i += 1;
            } else {
                j += 1;
            }
        }

        if l_amts.is_empty() {
            l_bucket.by_fp.remove(&fp);
        }
        if r_amts.is_empty() {
            r_bucket.by_fp.remove(&fp);
        }
    }

    matched
}
