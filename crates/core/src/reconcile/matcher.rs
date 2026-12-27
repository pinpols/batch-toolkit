use std::collections::{HashMap, VecDeque};

use super::{DiffKind, ReconcileDiffItem, RowFingerprint};

/// 每个完全相同行分组最多保留的真实物理行号样本数，既保证差异明细指向真实不同行号，又防止海量重复行占用内存。
const MAX_SAMPLE_LINES_PER_GROUP: usize = 64;

#[derive(Debug, Clone, Copy)]
pub(super) struct SideRow {
    pub(super) line_no: u64,
    pub(super) fp: RowFingerprint,
    pub(super) amt: Option<i128>,
}

/// 同一 `(key, fp, amt)` 分组内的计数聚合与有界真实行号样本队列。
/// 单行分组完全内联、零额外堆分配，显著降低高基数热点主键时的 RSS 占用；
/// 通过 `sampled_count` 严格区分真实不重复行号样本与超采样聚合尾差，绝不重复伪造同一物理行号。
#[derive(Debug, Clone)]
pub(super) struct RowGroup {
    first_line: u64,
    // 用 Box 把 Option<VecDeque> 压缩到 8B，避免海量单行分组各占 32B 栈/槽位空间
    #[allow(clippy::box_collection)]
    extra_lines: Option<Box<VecDeque<u64>>>,
    last_line: u64,
    pub(super) count: u64,
    sampled_count: u8,
}

impl RowGroup {
    pub(super) fn new(line_no: u64) -> Self {
        Self {
            first_line: line_no,
            extra_lines: None,
            last_line: line_no,
            count: 1,
            sampled_count: 1,
        }
    }

    pub(super) fn push(&mut self, line_no: u64) -> usize {
        self.count += 1;
        self.last_line = line_no;
        if (self.sampled_count as usize) < MAX_SAMPLE_LINES_PER_GROUP {
            if self.sampled_count == 0 {
                self.first_line = line_no;
                self.sampled_count = 1;
                0
            } else {
                let mut added = 8usize;
                let q = self.extra_lines.get_or_insert_with(|| {
                    added += 48;
                    Box::new(VecDeque::with_capacity(4))
                });
                q.push_back(line_no);
                self.sampled_count += 1;
                added
            }
        } else {
            0
        }
    }

    fn pop_front_sampled(&mut self) -> Option<u64> {
        if self.sampled_count == 0 {
            return None;
        }
        let line = self.first_line;
        self.sampled_count -= 1;
        if let Some(extra) = self.extra_lines.as_mut() {
            if let Some(next) = extra.pop_front() {
                self.first_line = next;
                if extra.is_empty() {
                    self.extra_lines = None;
                }
            } else {
                self.extra_lines = None;
            }
        }
        Some(line)
    }

    /// 消费 `n` 条已匹配记录（从队首弹出对应行号，使剩余队列仅保留未匹配行的真实物理行号）。
    pub(super) fn consume(&mut self, n: u64) {
        let take = n.min(self.count);
        self.count -= take;
        if take >= self.sampled_count as u64 {
            self.extra_lines = None;
            self.sampled_count = 0;
            // 若恰剩最后 1 条记录，则 `last_line` 就是该条记录的精确物理行号
            if self.count == 1 {
                self.first_line = self.last_line;
                self.sampled_count = 1;
            }
        } else {
            for _ in 0..(take as usize) {
                let _ = self.pop_front_sampled();
            }
        }
    }

    /// 弹出 `take` 条记录用于差异上报：
    /// 返回 `(不重复真实物理行号列表, 因采样上限未展开的聚合条数, 末行示例行号)`。
    pub(super) fn take_diff_lines(
        &mut self,
        take: u64,
        want_samples: usize,
    ) -> (Vec<u64>, u64, u64) {
        let actual = take.min(self.count);
        self.count -= actual;
        let real_emit = want_samples
            .min(actual as usize)
            .min(self.sampled_count as usize);
        let mut lines = Vec::with_capacity(real_emit);
        for _ in 0..real_emit {
            if let Some(line) = self.pop_front_sampled() {
                lines.push(line);
            }
        }
        // 丢弃本次 `take` 中未输出但已被消费掉的剩余采样行号
        let remaining_to_drop = (actual as usize).saturating_sub(lines.len());
        if remaining_to_drop >= self.sampled_count as usize {
            self.extra_lines = None;
            self.sampled_count = 0;
            if self.count == 1 {
                self.first_line = self.last_line;
                self.sampled_count = 1;
            }
        } else {
            for _ in 0..remaining_to_drop {
                let _ = self.pop_front_sampled();
            }
        }
        // 仅当本次想要输出的行数超过真实可用采样数时，返回需聚合的剩余条数（绝不重复填充同一行号）
        let unsampled_agg = if lines.len() < want_samples.min(actual as usize) {
            actual.saturating_sub(lines.len() as u64)
        } else {
            0
        };
        (lines, unsampled_agg, self.last_line)
    }

    pub(super) fn first_line(&self) -> u64 {
        if self.sampled_count > 0 {
            self.first_line
        } else {
            self.last_line
        }
    }

    /// 迭代输出所有剩余记录的 `(可选真实行号, 末行号, 条数)`，用于外部分桶溢写未匹配记录。
    pub(super) fn into_remaining_lines(mut self) -> Vec<(Option<u64>, u64, u64)> {
        if self.count == 0 {
            return Vec::new();
        }
        let distinct_samples = (self.count as usize).min(self.sampled_count as usize);
        let mut out = Vec::with_capacity(distinct_samples + 1);
        for _ in 0..distinct_samples {
            if let Some(line) = self.pop_front_sampled() {
                self.count -= 1;
                out.push((Some(line), line, 1));
            }
        }
        if self.count > 0 {
            out.push((None, self.last_line, self.count));
            self.count = 0;
        }
        out
    }
}

/// 单 `RowFingerprint` 下的金额分组：绝大多数场景（无金额容差或单指纹仅对应单金额）走零堆分配的 `Single`，
/// 仅在同指纹存在多不同金额时才升级为 `Multi(HashMap)`，把高基数热点主键的内存占用压低约 6 倍。
#[derive(Debug, Clone)]
pub(super) enum AmtBucket {
    Single(Option<i128>, RowGroup),
    Multi(HashMap<Option<i128>, RowGroup>),
}

impl AmtBucket {
    fn insert(&mut self, amt: Option<i128>, line_no: u64) -> usize {
        match self {
            AmtBucket::Single(existing_amt, group) => {
                if *existing_amt == amt {
                    group.push(line_no)
                } else {
                    let prev_amt = *existing_amt;
                    let prev_group = std::mem::replace(group, RowGroup::new(0));
                    let mut map = HashMap::with_capacity(2);
                    map.insert(prev_amt, prev_group);
                    map.insert(amt, RowGroup::new(line_no));
                    *self = AmtBucket::Multi(map);
                    256
                }
            }
            AmtBucket::Multi(map) => {
                if let Some(group) = map.get_mut(&amt) {
                    group.push(line_no)
                } else {
                    map.insert(amt, RowGroup::new(line_no));
                    96
                }
            }
        }
    }

    fn consume_any(&mut self) -> bool {
        match self {
            AmtBucket::Single(_, group) => {
                if group.count == 0 {
                    return false;
                }
                group.consume(1);
                true
            }
            AmtBucket::Multi(map) => {
                let mut remove_amt: Option<Option<i128>> = None;
                let mut consumed = false;
                if let Some((&amt_key, group)) = map.iter_mut().next() {
                    group.consume(1);
                    consumed = true;
                    if group.count == 0 {
                        remove_amt = Some(amt_key);
                    }
                }
                if let Some(k) = remove_amt {
                    map.remove(&k);
                }
                consumed
            }
        }
    }

    fn pop_up_to(&mut self, want: u64, want_samples: usize) -> Option<(Vec<u64>, u64, u64, u64)> {
        match self {
            AmtBucket::Single(_, group) => {
                if group.count == 0 || want == 0 {
                    return None;
                }
                let take = group.count.min(want);
                let (lines, unsampled, last_line) = group.take_diff_lines(take, want_samples);
                Some((lines, unsampled, last_line, take))
            }
            AmtBucket::Multi(map) => {
                let (&amt_key, group) = map.iter_mut().next()?;
                let take = group.count.min(want);
                let (lines, unsampled, last_line) = group.take_diff_lines(take, want_samples);
                if group.count == 0 {
                    map.remove(&amt_key);
                }
                Some((lines, unsampled, last_line, take))
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            AmtBucket::Single(_, group) => group.count == 0,
            AmtBucket::Multi(map) => map.is_empty(),
        }
    }

    fn collect_valid_amounts(&self) -> Vec<(i128, u64, u64)> {
        match self {
            AmtBucket::Single(amt, group) => {
                if group.count == 0 {
                    return Vec::new();
                }
                amt.map(|a| vec![(a, group.first_line(), group.count)])
                    .unwrap_or_default()
            }
            AmtBucket::Multi(map) => map
                .iter()
                .filter_map(|(amt, group)| amt.map(|a| (a, group.first_line(), group.count)))
                .collect(),
        }
    }

    fn consume_amount(&mut self, amt: i128, take: u64) {
        match self {
            AmtBucket::Single(existing_amt, group) => {
                if *existing_amt == Some(amt) {
                    group.consume(take);
                }
            }
            AmtBucket::Multi(map) => {
                if let Some(g) = map.get_mut(&Some(amt)) {
                    g.consume(take);
                    if g.count == 0 {
                        map.remove(&Some(amt));
                    }
                }
            }
        }
    }

    pub(super) fn into_groups(self) -> Vec<RowGroup> {
        match self {
            AmtBucket::Single(_, group) => {
                if group.count == 0 {
                    Vec::new()
                } else {
                    vec![group]
                }
            }
            AmtBucket::Multi(map) => map.into_values().filter(|g| g.count > 0).collect(),
        }
    }
}

/// 单主键下的 O(1) 计数聚合桶：按 `RowFingerprint -> AmtBucket` 分层索引，
/// 彻底消除热点主键下高基数不同值时的 O(N²) 线性扫描，同时保留有界真实物理行号样本。
#[derive(Default)]
pub(super) struct KeyBucket {
    pub(super) by_fp: HashMap<RowFingerprint, AmtBucket>,
    pub(super) total_count: u64,
}

impl KeyBucket {
    pub(super) fn insert(&mut self, row: SideRow) -> usize {
        self.total_count += 1;
        if let Some(amt_bucket) = self.by_fp.get_mut(&row.fp) {
            amt_bucket.insert(row.amt, row.line_no)
        } else {
            self.by_fp.insert(
                row.fp,
                AmtBucket::Single(row.amt, RowGroup::new(row.line_no)),
            );
            // 精确计入 HashMap 槽位 + 负载因子与分配器开销，防止内存预算低估
            144
        }
    }

    /// 精确模式下 O(1) 消费一条与 `fp` 相同的记录。
    pub(super) fn consume_exact_fp(&mut self, fp: RowFingerprint) -> bool {
        let Some(amt_bucket) = self.by_fp.get_mut(&fp) else {
            return false;
        };
        let consumed = amt_bucket.consume_any();
        if consumed {
            self.total_count -= 1;
            if amt_bucket.is_empty() {
                self.by_fp.remove(&fp);
            }
        }
        consumed
    }

    /// 从剩余记录中弹出至多 `want` 条用于与对侧配对为 `ValueMismatch`，
    /// 返回 `(真实行号样本, 末行号, fp, 实际弹出条数)`。
    fn pop_up_to(
        &mut self,
        want: u64,
        want_samples: usize,
    ) -> Option<(Vec<u64>, u64, RowFingerprint, u64)> {
        if self.total_count == 0 || want == 0 {
            return None;
        }
        let (&fp, amt_bucket) = self.by_fp.iter_mut().next()?;
        let (lines, _unsampled, last_line, take) = amt_bucket.pop_up_to(want, want_samples)?;
        self.total_count -= take;
        if amt_bucket.is_empty() {
            self.by_fp.remove(&fp);
        }
        Some((lines, last_line, fp, take))
    }
}

/// 顺序无关的一对一多重集合对账索引：
/// - 彻底杜绝重复主键静默覆盖或右侧多条重复匹配同一条左侧记录；
/// - 开启金额容差时按 `(主键, 非金额指纹)` 分组并升序双指针最优匹配，严格满足排列顺序不变性；
/// - O(1) 热点主键计数聚合 + 无法匹配记录上限受剩余左侧条数约束，防止极端热点主键撑爆 RSS 或退化为 O(N²)；
/// - 保留有界真实物理行号样本，避免重复行差异明细全部指向同一个首行号；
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
            for (r_fp, amt_bucket) in r_bucket.by_fp {
                for mut r_group in amt_bucket.into_groups() {
                    while r_group.count > 0 {
                        let remaining_budget = max_diffs.saturating_sub(diffs.len());
                        let paired = l_bucket
                            .as_deref_mut()
                            .and_then(|lb| lb.pop_up_to(r_group.count, remaining_budget));
                        if let Some((l_lines, l_last, l_fp, take)) = paired {
                            self.mismatch_count += take;
                            let to_emit = (take as usize).min(remaining_budget);
                            let (r_lines, _r_unsampled, r_last) =
                                r_group.take_diff_lines(take, to_emit);
                            let detail = if l_fp == r_fp {
                                "金额差异超出允许容差"
                            } else {
                                "同主键但字段内容不一致"
                            };
                            let exact_pairs = to_emit.min(l_lines.len()).min(r_lines.len());
                            for idx in 0..exact_pairs {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::ValueMismatch,
                                    key: key.clone(),
                                    left_line: Some(l_lines[idx]),
                                    right_line: Some(r_lines[idx]),
                                    detail: detail.to_string(),
                                });
                            }
                            let agg_rem = take.saturating_sub(exact_pairs as u64);
                            if agg_rem > 0 && exact_pairs < to_emit && diffs.len() < max_diffs {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::ValueMismatch,
                                    key: key.clone(),
                                    left_line: Some(l_last),
                                    right_line: Some(r_last),
                                    detail: format!(
                                        "{detail}（同内容重复记录聚合 {agg_rem} 条，含左第 {l_last} 行 / 右第 {r_last} 行）"
                                    ),
                                });
                            }
                        } else {
                            let rem = r_group.count;
                            self.right_only_count += rem;
                            let to_emit = (rem as usize).min(remaining_budget);
                            let (r_lines, r_unsampled, r_last) =
                                r_group.take_diff_lines(rem, to_emit);
                            for r_line in r_lines {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::RightOnly,
                                    key: key.clone(),
                                    left_line: None,
                                    right_line: Some(r_line),
                                    detail: "仅存在于右侧文件（重复主键多出记录）".to_string(),
                                });
                            }
                            if r_unsampled > 0 && diffs.len() < max_diffs {
                                diffs.push(ReconcileDiffItem {
                                    kind: DiffKind::RightOnly,
                                    key: key.clone(),
                                    left_line: None,
                                    right_line: Some(r_last),
                                    detail: format!(
                                        "仅存在于右侧文件（同内容重复记录聚合 {r_unsampled} 条，含第 {r_last} 行）"
                                    ),
                                });
                            }
                        }
                    }
                }
            }
        }

        // 所有剩余未消费的左侧记录均为 LeftOnly，输出真实物理行号
        for (key, l_bucket) in self.left_map {
            for (_, amt_bucket) in l_bucket.by_fp {
                for mut l_group in amt_bucket.into_groups() {
                    if l_group.count == 0 {
                        continue;
                    }
                    let rem = l_group.count;
                    self.left_only_count += rem;
                    let to_emit = (rem as usize).min(max_diffs.saturating_sub(diffs.len()));
                    let (l_lines, l_unsampled, l_last) = l_group.take_diff_lines(rem, to_emit);
                    for l_line in l_lines {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::LeftOnly,
                            key: key.clone(),
                            left_line: Some(l_line),
                            right_line: None,
                            detail: "仅存在于左侧文件".to_string(),
                        });
                    }
                    if l_unsampled > 0 && diffs.len() < max_diffs {
                        diffs.push(ReconcileDiffItem {
                            kind: DiffKind::LeftOnly,
                            key: key.clone(),
                            left_line: Some(l_last),
                            right_line: None,
                            detail: format!(
                                "仅存在于左侧文件（同内容重复记录聚合 {l_unsampled} 条，含第 {l_last} 行）"
                            ),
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
pub(super) fn optimal_tolerance_match(
    l_bucket: &mut KeyBucket,
    r_bucket: &mut KeyBucket,
    tol: i128,
) -> u64 {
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

        let mut l_valid = l_amts.collect_valid_amounts();
        let mut r_valid = r_amts.collect_valid_amounts();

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
                l_amts.consume_amount(la, take);
                r_amts.consume_amount(ra, take);
                l_bucket.total_count -= take;
                r_bucket.total_count -= take;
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
