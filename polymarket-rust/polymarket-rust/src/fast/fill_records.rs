//! 成交记录账簿 (FillLedger)
//!
//! 统一记录「我的每笔订单」从下单 → 成交 → 结算 的完整生命周期，
//! 补齐成交记录所需的完整字段：
//!
//! | 字段 | 含义 |
//! |------|------|
//! | order_id     | 统一订单 ID（交易所 orderID） |
//! | placed_at    | 下单时间（unix 秒） |
//! | filled_at    | 成交时间（unix 秒） |
//! | settled_at   | 结算时间（unix 秒，结算后才有） |
//! | side         | 方向 BUY / SELL |
//! | token_id     | 市场（token id） |
//! | limit_price  | 下单价（预期价） |
//! | filled_price | 实际成交价 |
//! | size         | 成交数量（shares） |
//! | fee          | 手续费（USDC） |
//! | slippage     | 滑点金额（USDC） |
//! | slippage_pct | 滑点百分比（%） |
//! | pnl          | 盈亏（USDC，结算后才有） |
//!
//! ## 生命周期
//!
//! ```text
//! new() ── 下单，记录 placed_at + limit_price
//!   └─ mark_filled() ── 成交，记录 filled_at + filled_price + fee + slippage
//!       └─ mark_settled() ── 结算，记录 settled_at + pnl
//! ```

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::fast::fill_identity::{
    fill_set_digest, quantize, CanonicalFill, FEE_RATE_SCALE, FEE_SCALE, PRICE_SCALE, SIZE_SCALE,
};

/// 当前 unix 秒
pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

// ============================================================================
// 成交状态
// ============================================================================

/// 成交状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FillStatus {
    /// 已成交，未结算
    Filled,
    /// 已结算
    Settled,
    /// 已取消（未成交）
    Cancelled,
}

impl std::fmt::Display for FillStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FillStatus::Filled => write!(f, "filled"),
            FillStatus::Settled => write!(f, "settled"),
            FillStatus::Cancelled => write!(f, "cancelled"),
        }
    }
}

// ============================================================================
// FillRecord
// ============================================================================

/// 单笔成交记录 —— 完整字段
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FillRecord {
    /// 统一订单 ID（交易所 orderID）
    pub order_id: String,
    /// 成交唯一标识（trade id，fill 级 identity，P0-015 幂等 key）
    pub trade_id: String,
    /// 市场 token id
    pub token_id: String,
    /// 方向 BUY / SELL
    pub side: String,
    /// 下单时间（unix 秒）
    pub placed_at: u64,
    /// 成交时间（unix 秒）
    pub filled_at: u64,
    /// 结算时间（unix 秒，结算后才有）
    pub settled_at: Option<u64>,
    /// 下单价（预期价）
    pub limit_price: f64,
    /// 实际成交价
    pub filled_price: f64,
    /// 成交数量（shares）
    pub size: f64,
    /// 手续费（USDC）
    pub fee: f64,
    /// 滑点金额（USDC）= |filled - limit| * size
    pub slippage: f64,
    /// 滑点百分比（%）
    pub slippage_pct: f64,
    /// 盈亏（USDC，结算后才有）
    pub pnl: Option<f64>,
    /// 状态
    pub status: FillStatus,
    /// 客户端订单 ID（P1-01：完整身份；旧 JSON 缺失时为 None）
    #[serde(default)]
    pub client_order_id: Option<String>,
    /// 权威方向 `BUY_YES` / `BUY_NO`（None 表示未知）
    #[serde(default)]
    pub direction: Option<String>,
    /// 原始费率（bps），None 表示未知
    #[serde(default)]
    pub fee_rate_bps: Option<u64>,
}

impl FillRecord {
    /// 从下单信息创建（下单时）。
    ///
    /// `placed_at` 与 `filled_at` 初始均为当前时刻；成交详情由 [`mark_filled`]
    /// 后续填充。
    pub fn new(
        order_id: String,
        token_id: String,
        side: String,
        limit_price: f64,
        size: f64,
    ) -> Self {
        let now = now_secs();
        Self {
            order_id,
            trade_id: String::new(),
            token_id,
            side,
            placed_at: now,
            filled_at: now,
            settled_at: None,
            limit_price,
            filled_price: limit_price,
            size,
            fee: 0.0,
            slippage: 0.0,
            slippage_pct: 0.0,
            pnl: None,
            status: FillStatus::Filled,
            client_order_id: None,
            direction: None,
            fee_rate_bps: None,
        }
    }

    /// 记录成交（填充成交价、手续费、滑点）。
    pub fn mark_filled(&mut self, filled_price: f64, fee: f64) {
        self.filled_at = now_secs();
        self.filled_price = filled_price;
        self.fee = fee;
        let (slip_amt, slip_pct) = compute_slippage(self.limit_price, filled_price, self.size);
        self.slippage = slip_amt;
        self.slippage_pct = slip_pct;
        self.status = FillStatus::Filled;
    }

    /// 由规范化 `FillFact` 构造内存成交记录（A2 / P1-01）。
    ///
    /// WAL 与 FillLedger 必须来自**同一个** fact，避免限价/成交时间/费用口径分叉。
    pub fn from_fact(fact: &crate::fast::fill_wal::FillFact) -> Self {
        let mut rec = Self::new(
            fact.exchange_order_id.clone(),
            fact.token_id.clone(),
            fact.side.clone(),
            fact.limit_price,
            fact.size,
        );
        rec.trade_id = fact.trade_id.clone();
        rec.filled_at = fact.filled_at;
        rec.filled_price = fact.filled_price;
        rec.fee = fact.fee;
        rec.client_order_id = fact.client_order_id.clone();
        rec.direction = fact.direction.clone();
        rec.fee_rate_bps = fact.fee_rate_bps;
        let (slippage, slippage_pct) =
            compute_slippage(fact.limit_price, fact.filled_price, fact.size);
        rec.slippage = slippage;
        rec.slippage_pct = slippage_pct;
        rec.settled_at = None;
        rec.pnl = None;
        rec.status = FillStatus::Filled;
        rec
    }

    /// 记录结算（填充结算时间 + 盈亏）。
    pub fn mark_settled(&mut self, pnl: f64) {
        self.settled_at = Some(now_secs());
        self.pnl = Some(pnl);
        self.status = FillStatus::Settled;
    }

    /// 标记取消。
    pub fn mark_cancelled(&mut self) {
        self.status = FillStatus::Cancelled;
    }

    /// 名义价值 = filled_price * size。
    pub fn notional(&self) -> f64 {
        self.filled_price * self.size
    }
}

// ============================================================================
// OrderFill —— 订单级成交聚合（P1-029）
// ============================================================================

/// 订单级成交聚合。
///
/// 一个订单可能被多笔 partial fill 成交（每笔有不同的成交价/数量/手续费），
/// `FillRecord` 是「单笔成交」记录，`OrderFill` 则是「订单」维度的累计汇总，
/// 供订单级 API（`get` / `settle` / `cancel`）使用；每笔 fill 明细存于
/// `FillLedger.fills`。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrderFill {
    /// 统一订单 ID（交易所 orderID）
    pub order_id: String,
    /// 市场 token id
    pub token_id: String,
    /// 方向 BUY / SELL
    pub side: String,
    /// 下单时间（unix 秒）
    pub placed_at: u64,
    /// 下单价（预期价）
    pub limit_price: f64,
    /// 累计成交量
    pub total_size: f64,
    /// 加权平均成交价（按 size 加权）
    pub avg_filled_price: f64,
    /// 累计手续费（USDC）
    pub total_fee: f64,
    /// 累计滑点金额（USDC）
    pub total_slippage: f64,
    /// 累计滑点百分比（%）
    pub total_slippage_pct: f64,
    /// 状态
    pub status: FillStatus,
    /// 结算时间（unix 秒，结算后才有）
    pub settled_at: Option<u64>,
    /// 盈亏（USDC，结算后才有）
    pub pnl: Option<f64>,
    /// 已成交的 fill 笔数
    pub fill_count: usize,
}

impl OrderFill {
    /// 从首笔 fill 建立聚合。
    fn from_fill(rec: &FillRecord) -> Self {
        Self {
            order_id: rec.order_id.clone(),
            token_id: rec.token_id.clone(),
            side: rec.side.clone(),
            placed_at: rec.placed_at,
            limit_price: rec.limit_price,
            total_size: rec.size,
            avg_filled_price: rec.filled_price,
            total_fee: rec.fee,
            total_slippage: rec.slippage,
            total_slippage_pct: rec.slippage_pct,
            status: rec.status,
            settled_at: rec.settled_at,
            pnl: rec.pnl,
            fill_count: 1,
        }
    }

    /// 累加一笔 fill（累计 size / 加权平均价 / 累计 fee / 累计滑点）。
    fn accumulate(&mut self, rec: &FillRecord) {
        let new_total = self.total_size + rec.size;
        if new_total > 0.0 {
            self.avg_filled_price = (self.avg_filled_price * self.total_size
                + rec.filled_price * rec.size)
                / new_total;
        }
        self.total_size = new_total;
        self.total_fee += rec.fee;
        self.total_slippage += rec.slippage;
        self.total_slippage_pct += rec.slippage_pct;
        self.fill_count += 1;
        // 状态随最新 fill 推进（Cancelled 优先保持终态，不倒退）
        if self.status != FillStatus::Cancelled && rec.status != FillStatus::Cancelled {
            self.status = rec.status;
        }
    }

    /// 标记结算（使用权威结算时间戳，M1 / P0-RISK-001）。
    fn mark_settled_at(&mut self, pnl: f64, settled_at: u64) {
        self.settled_at = Some(settled_at);
        self.pnl = Some(pnl);
        self.status = FillStatus::Settled;
    }

    /// 标记结算。
    fn mark_settled(&mut self, pnl: f64) {
        self.mark_settled_at(pnl, now_secs());
    }

    /// 标记取消。
    fn mark_cancelled(&mut self) {
        self.status = FillStatus::Cancelled;
    }
}

// ============================================================================
// 滑点计算
// ============================================================================

/// 计算滑点。
///
/// 返回 `(滑点金额, 滑点百分比)`。
/// 滑点定义为「实际成交价相对下单价（预期价）的绝对偏差」，
/// 始终 ≥ 0：0 表示按预期价成交，正值表示价格劣化。
pub fn compute_slippage(limit: f64, filled: f64, size: f64) -> (f64, f64) {
    if limit <= 0.0 {
        return (0.0, 0.0);
    }
    let per_share = (filled - limit).abs();
    let pct = per_share / limit * 100.0;
    (per_share * size, pct)
}

// ============================================================================
// 盈亏计算
// ============================================================================

/// `compute_pnl` 的错误（P2-05：未知 side 必须显式报错，禁止默认 0）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PnlError {
    UnknownSide(String),
    Invalid(String),
}

impl std::fmt::Display for PnlError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            PnlError::UnknownSide(side) => write!(f, "未知成交方向 side={side}"),
            PnlError::Invalid(reason) => write!(f, "成交字段非法: {reason}"),
        }
    }
}

impl std::error::Error for PnlError {}

/// 计算单笔成交的结算盈亏。
///
/// `settlement` 为该 token 的最终结算价（二元市场为 0.0 或 1.0）。
///
/// - `BUY`（做多）：pnl = size × (settlement − filled_price) − fee
/// - `SELL`（做空）：pnl = size × (filled_price − settlement) − fee
/// - 其它 side → [`PnlError::UnknownSide`]（不得静默返回 0）
pub fn compute_pnl(
    side: &str,
    size: f64,
    filled_price: f64,
    settlement: f64,
    fee: f64,
) -> Result<f64, PnlError> {
    match side {
        "BUY" => Ok(size * (settlement - filled_price) - fee),
        "SELL" => Ok(size * (filled_price - settlement) - fee),
        other => Err(PnlError::UnknownSide(other.to_string())),
    }
}

// ============================================================================
// FillLedger
// ============================================================================

/// 成交记录账簿。
///
/// 线程安全；`fills` / `orders` / `seen_trade_ids` 由**同一把** `RwLock` 保护，
/// 保证「成交明细 + 订单聚合 + 去重集合」三者原子一致（MT-P3 Batch 1 / FR-004）。
///
/// ## 双索引结构（P1-029）
///
/// - `fills`：fill 级历史，每笔成交独立（key = `trade_id`，**不再回退** `order_id`），
///   供 `list` / `stats` / `to_json` 输出「每笔成交」明细。
/// - `orders`：订单级聚合，`order_id → OrderFill`，累计该订单所有 fill 的
///   成交量/加权平均价/手续费/滑点，供订单级 API（`get` / `settle` / `cancel`）使用。
#[derive(Debug, Default)]
pub struct FillLedger {
    inner: RwLock<LedgerInner>,
}

#[derive(Debug, Default)]
struct LedgerInner {
    fills: HashMap<String, FillRecord>,
    orders: HashMap<String, OrderFill>,
    seen_trade_ids: HashSet<String>,
}

/// [`FillLedger::record`] 的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordOutcome {
    /// 首次写入；`fills` / `orders` / `seen` 已在同一锁内更新。
    Inserted,
    /// 同 `trade_id` 且事实一致；未重复累计订单聚合。
    Duplicate,
}

/// [`FillLedger::record`] 的拒绝原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecordError {
    /// 空 `trade_id`：无法建立成交身份，禁止回退到 `order_id`。
    EmptyTradeId,
    /// 成交字段非法（side / 价格 / 数量 / 费用 / 时间）。
    Invalid { field: &'static str, reason: String },
    /// 同 `trade_id` 但事实不一致；不覆盖原成交。
    Conflict {
        trade_id: String,
        fields: Vec<&'static str>,
    },
}

impl std::fmt::Display for RecordError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RecordError::EmptyTradeId => write!(f, "成交缺少 trade_id（拒绝入账）"),
            RecordError::Invalid { field, reason } => {
                write!(f, "成交字段非法 {field}: {reason}")
            }
            RecordError::Conflict { trade_id, fields } => write!(
                f,
                "成交身份冲突 trade_id={trade_id}: 字段不一致 [{}]",
                fields.join(", ")
            ),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillLedgerCommitError {
    /// Fill 集合身份/字段/PnL 在 Preview 与 Commit 间发生变化；不得局部修改内存账本。
    PreviewMismatch,
}

impl std::fmt::Display for FillLedgerCommitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FillLedgerCommitError::PreviewMismatch => {
                write!(f, "Preview 与 Commit 的成交快照不一致")
            }
        }
    }
}

/// 结算候选快照（只读生成；`fills` 按 `trade_id` 升序稳定排列）。
#[derive(Debug, Clone, PartialEq)]
pub struct SettlementPreview {
    pub token_id: String,
    pub outcome: f64,
    /// 按 `trade_id` 升序；Commit 必须逐笔一致。
    pub fills: Vec<PreviewFill>,
    /// 按上述稳定顺序累加所得总 PnL。
    pub total_pnl: f64,
    /// 覆盖身份 + 关键字段 + 顺序 + 金额 bit 的摘要。
    pub digest: String,
}

/// 快照中的单笔成交（完整身份 + 该笔 PnL）。
#[derive(Debug, Clone, PartialEq)]
pub struct PreviewFill {
    /// 完整规范化身份（digest 唯一来源）。
    pub canonical: CanonicalFill,
    pub pnl: f64,
}

impl FillLedger {
    pub fn new() -> Self {
        Self {
            inner: RwLock::new(LedgerInner::default()),
        }
    }

    /// 只读检查某 `trade_id` 是否已在内存账簿登记（用于 WAL `append_fill` 前快速判重）。
    ///
    /// 该检查**不构成**幂等提交；真正的幂等提交由 [`Self::record`] 原子完成。
    pub fn has_trade(&self, trade_id: &str) -> bool {
        if trade_id.trim().is_empty() {
            return false;
        }
        self.inner.read().unwrap().seen_trade_ids.contains(trade_id)
    }

    /// 已登记成交的 `filled_at`（用于交易所时间缺失时的稳定回退，P1-06）。
    pub fn existing_filled_at(&self, trade_id: &str) -> Option<u64> {
        self.inner
            .read()
            .unwrap()
            .fills
            .get(trade_id)
            .map(|r| r.filled_at)
    }

    /// 只读判断某笔待入账成交与已存在记录的关系：
    /// `None` = 未见过的 `trade_id`；`Some(true)` = 事实一致（Duplicate）；
    /// `Some(false)` = 同 ID 异内容（Conflict）。
    ///
    /// 与 [`Self::record`] 使用**同一套**字段集合（含 `filled_at`），避免
    /// “预检通过、最终判冲突”的口径分叉（P1-06）。
    pub fn known_trade_matches(&self, rec: &FillRecord) -> Option<bool> {
        if rec.trade_id.trim().is_empty() {
            return None;
        }
        self.inner
            .read()
            .unwrap()
            .fills
            .get(&rec.trade_id)
            .map(|existing| fact_mismatches(existing, rec, true).is_empty())
    }

    /// MT-P3-01：由已校验的 WAL `FillFact` 列表幂等重建 `FillLedger`。
    ///
    /// 每笔 fact 通过 [`Self::record`] **一次性**完成「去重 + 明细 + 聚合」，
    /// 不再使用「先 claim 再 record」的两步流程（FR-003），因此不存在
    /// “已 claim、未写入、重放又跳过”的窗口。返回本次新写入的 fill 数量；
    /// 同 ID 异内容返回 [`RecordError::Conflict`]。
    pub fn rebuild_from_wal_facts(
        &self,
        facts: &[crate::fast::fill_wal::FillFact],
    ) -> Result<usize, RecordError> {
        let mut applied = 0usize;
        for fact in facts {
            // P1-01：必须由同一个 FillFact 生成，保留 client/direction/fee_rate_bps。
            let rec = FillRecord::from_fact(fact);
            match self.record(rec)? {
                RecordOutcome::Inserted => applied += 1,
                RecordOutcome::Duplicate => {}
            }
        }
        Ok(applied)
    }

    /// 记录一笔成交（原子幂等）。
    ///
    /// 1. **拒绝空 `trade_id`**（无法建立成交身份，禁止回退到 `order_id`）；
    /// 2. 同 `trade_id` 且事实一致 → [`RecordOutcome::Duplicate`]，不重复累计订单聚合；
    /// 3. 同 `trade_id` 但事实不一致 → [`RecordError::Conflict`]，不覆盖原成交；
    /// 4. 首次写入时 `fills` / `orders` / `seen_trade_ids` 在同一把写锁内更新。
    pub fn record(&self, rec: FillRecord) -> Result<RecordOutcome, RecordError> {
        if rec.trade_id.trim().is_empty() {
            return Err(RecordError::EmptyTradeId);
        }
        // P1-07：字段级合法性（finite / 正数 / side / 时间）。
        if !matches!(rec.side.as_str(), "BUY" | "SELL") {
            return Err(RecordError::Invalid {
                field: "side",
                reason: rec.side.clone(),
            });
        }
        if !rec.size.is_finite() || rec.size <= 0.0 {
            return Err(RecordError::Invalid {
                field: "size",
                reason: rec.size.to_string(),
            });
        }
        if !rec.filled_price.is_finite() || rec.filled_price <= 0.0 {
            return Err(RecordError::Invalid {
                field: "filled_price",
                reason: rec.filled_price.to_string(),
            });
        }
        if !rec.limit_price.is_finite() || rec.limit_price <= 0.0 {
            return Err(RecordError::Invalid {
                field: "limit_price",
                reason: rec.limit_price.to_string(),
            });
        }
        if !rec.fee.is_finite() || rec.fee < 0.0 {
            return Err(RecordError::Invalid {
                field: "fee",
                reason: rec.fee.to_string(),
            });
        }
        if rec.filled_at == 0 {
            return Err(RecordError::Invalid {
                field: "filled_at",
                reason: "0".into(),
            });
        }
        let mut inner = self.inner.write().unwrap();
        if let Some(existing) = inner.fills.get(&rec.trade_id) {
            let fields = fact_mismatches(existing, &rec, true);
            if fields.is_empty() {
                return Ok(RecordOutcome::Duplicate);
            }
            return Err(RecordError::Conflict {
                trade_id: rec.trade_id.clone(),
                fields,
            });
        }
        // P1-07：订单聚合的 token/side 必须与成交一致（防止混单）。
        if let Some(order) = inner.orders.get(&rec.order_id) {
            let mut fields = Vec::new();
            if order.token_id != rec.token_id {
                fields.push("orders.token_id");
            }
            if order.side != rec.side {
                fields.push("orders.side");
            }
            if !fields.is_empty() {
                return Err(RecordError::Conflict {
                    trade_id: rec.trade_id.clone(),
                    fields,
                });
            }
        }
        match inner.orders.get_mut(&rec.order_id) {
            Some(order) => order.accumulate(&rec),
            None => {
                inner
                    .orders
                    .insert(rec.order_id.clone(), OrderFill::from_fill(&rec));
            }
        }
        inner.seen_trade_ids.insert(rec.trade_id.clone());
        inner.fills.insert(rec.trade_id.clone(), rec);
        Ok(RecordOutcome::Inserted)
    }

    /// 获取订单级成交聚合。
    pub fn get(&self, order_id: &str) -> Option<OrderFill> {
        self.inner.read().unwrap().orders.get(order_id).cloned()
    }

    /// 结算：更新指定订单的盈亏（返回是否命中）。
    ///
    /// - `Cancelled` / `Settled` 为终态，返回 `false`（不得非法转换）；
    /// - 只把 `Filled` 的 fill 置为 `Settled`；`Cancelled` fill 保持不变（P1-15/FR-012）。
    pub fn settle(&self, order_id: &str, pnl: f64) -> bool {
        let mut inner = self.inner.write().unwrap();
        let Some(order) = inner.orders.get_mut(order_id) else {
            return false;
        };
        if matches!(order.status, FillStatus::Settled | FillStatus::Cancelled) {
            return false;
        }
        order.mark_settled(pnl);
        let now = now_secs();
        for rec in inner.fills.values_mut() {
            if rec.order_id == order_id && rec.status == FillStatus::Filled {
                rec.status = FillStatus::Settled;
                rec.settled_at = Some(now);
            }
        }
        true
    }

    /// 按 token 批量结算：给定某市场的结算结果（outcome 0.0 或 1.0），
    /// 自动结算该市场下所有未结算的成交记录，回填 `settled_at` 与 `pnl`。
    ///
    /// P1-029：遍历 fill 级历史，每笔 fill 独立计算盈亏并回填（成交价不同，
    /// 盈亏分别计算更精确），再聚合到订单级。返回结算的 fill 笔数。
    ///
    /// 兼容包装：内部委托 [`Self::settle_by_token_with_pnl`] 并丢弃 `pnl_delta`；
    /// 结算路径的权威时间戳请改用 `settle_by_token_with_pnl`（M1 / P0-RISK-001）。
    pub fn settle_by_token(&self, token_id: &str, outcome: f64) -> Result<usize, PnlError> {
        Ok(self
            .settle_by_token_with_pnl(token_id, outcome, now_secs())?
            .0)
    }

    /// 按 token 批量结算并返回权威 `pnl_delta`（M1 / P0-RISK-001）。
    ///
    /// - 只结算 `status == FillStatus::Filled` 的记录（已结算的跳过 → 进程内幂等，
    ///   重复调用返回 `(0, 0.0)`，不重复累加）；
    /// - `settled_at` 使用**传入的权威结算时间戳**（不再使用 `now_secs()`）；
    /// - 返回 `(settled_count, total_pnl_delta)`，`pnl_delta` 为本次新结算 fill 的
    ///   盈亏合计（权威口径 = [`compute_pnl`]，含 `-fee`，与既有 net 口径一致）。
    pub fn settle_by_token_with_pnl(
        &self,
        token_id: &str,
        settlement_price: f64,
        settled_at: u64,
    ) -> Result<(usize, f64), PnlError> {
        let mut inner = self.inner.write().unwrap();
        // 两阶段：先按 `trade_id` 稳定顺序计算全部 PnL（未知 side 直接报错、不落任何修改），
        // 再统一写回，避免部分结算。
        let mut candidates: Vec<(String, String, f64)> = Vec::new();
        for rec in inner.fills.values() {
            if rec.token_id == token_id && rec.status == FillStatus::Filled {
                let pnl = compute_pnl(
                    &rec.side,
                    rec.size,
                    rec.filled_price,
                    settlement_price,
                    rec.fee,
                )?;
                candidates.push((rec.trade_id.clone(), rec.order_id.clone(), pnl));
            }
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0));

        let mut order_pnl: BTreeMap<String, f64> = BTreeMap::new();
        let mut total_pnl = 0.0f64;
        for (key, order_id, pnl) in &candidates {
            let rec = inner
                .fills
                .get_mut(key)
                .expect("key 来自同一把写锁内的快照");
            rec.settled_at = Some(settled_at);
            rec.pnl = Some(*pnl);
            rec.status = FillStatus::Settled;
            *order_pnl.entry(order_id.clone()).or_insert(0.0) += pnl;
            total_pnl += pnl;
        }

        for (order_id, pnl) in order_pnl {
            if let Some(o) = inner.orders.get_mut(&order_id) {
                o.mark_settled_at(pnl, settled_at);
            }
        }
        Ok((candidates.len(), total_pnl))
    }

    /// 只读生成结算候选快照。
    ///
    /// - 仅包含 `status == Filled` 且 `token_id` 匹配的成交；
    /// - 按 `trade_id` 升序稳定排列，`total_pnl` 按该顺序累加；
    /// - `digest` 覆盖身份、关键字段与金额 bit，用于 Commit 校验；
    /// - 未知 side → [`PnlError`]（不生成快照）。
    pub fn preview_settlement(
        &self,
        token_id: &str,
        outcome: f64,
    ) -> Result<SettlementPreview, PnlError> {
        build_settlement_preview(&self.inner.read().unwrap(), token_id, outcome)
    }

    /// 已结算快照（同一 `settled_at`）：用于内存已提交后的 `AlreadyApplied` 复核。
    pub fn preview_settled(
        &self,
        token_id: &str,
        outcome: f64,
        settled_at: u64,
    ) -> Result<SettlementPreview, PnlError> {
        build_settled_preview(&self.inner.read().unwrap(), token_id, outcome, settled_at)
    }

    /// P0-02：启动恢复后核对「FillLedger 当前成交集合」与「WAL 事实集合」完全一致。
    ///
    /// Replay 成功 ≠ 恢复完整；必须逐笔、顺序无关地比较规范化集合摘要。
    pub fn verify_matches_wal(
        &self,
        facts: &[crate::fast::fill_wal::FillFact],
    ) -> Result<(), String> {
        let inner = self.inner.read().unwrap();
        let mut ledger: Vec<CanonicalFill> = inner
            .fills
            .values()
            .map(canonical_from_record)
            .collect::<Result<Vec<_>, PnlError>>()
            .map_err(|e| format!("Ledger 成交规范化失败: {e}"))?;
        let mut wal: Vec<CanonicalFill> = facts
            .iter()
            .map(CanonicalFill::from_fact)
            .collect::<Result<Vec<_>, String>>()?;
        let ledger_digest = fill_set_digest(&mut ledger)?;
        let wal_digest = fill_set_digest(&mut wal)?;
        if ledger_digest != wal_digest {
            return Err(format!(
                "WAL 与 FillLedger 成交集合不一致（ledger_n={}, wal_n={}, ledger={}, wal={}）",
                ledger.len(),
                wal.len(),
                &ledger_digest[..12.min(ledger_digest.len())],
                &wal_digest[..12.min(wal_digest.len())],
            ));
        }
        Ok(())
    }

    /// 内存结算提交。必须在持久 D1 COMMIT 成功后调用。
    ///
    /// 只有在当前成交快照与 Preview **完全一致**（集合身份、关键字段、顺序、金额 bit）
    /// 时才修改内存；否则不修改任何 fill 并返回 [`FillLedgerCommitError::PreviewMismatch`]。
    pub fn commit_settlement(
        &self,
        preview: &SettlementPreview,
        settled_at: u64,
    ) -> Result<(usize, f64), FillLedgerCommitError> {
        let mut inner = self.inner.write().unwrap();
        let actual = build_settlement_preview(&inner, &preview.token_id, preview.outcome)
            .map_err(|_| FillLedgerCommitError::PreviewMismatch)?;
        // Preview 自身必须自洽：digest 覆盖逐笔字段，total 必须等于按序累加。
        let expected_digest = settlement_digest(&preview.fills);
        let expected_total = preview.fills.iter().fold(0.0f64, |acc, f| acc + f.pnl);
        if preview.digest != expected_digest
            || preview.total_pnl.to_bits() != expected_total.to_bits()
            || actual.digest != expected_digest
            || actual.fills.len() != preview.fills.len()
        {
            return Err(FillLedgerCommitError::PreviewMismatch);
        }

        let mut order_pnl: BTreeMap<String, f64> = BTreeMap::new();
        for f in &actual.fills {
            let Some(rec) = inner.fills.get_mut(&f.canonical.trade_id) else {
                return Err(FillLedgerCommitError::PreviewMismatch);
            };
            rec.settled_at = Some(settled_at);
            rec.pnl = Some(f.pnl);
            rec.status = FillStatus::Settled;
            *order_pnl.entry(f.canonical.order_id.clone()).or_insert(0.0) += f.pnl;
        }
        for (order_id, pnl) in order_pnl {
            if let Some(order) = inner.orders.get_mut(&order_id) {
                order.mark_settled_at(pnl, settled_at);
            }
        }
        Ok((actual.fills.len(), actual.total_pnl))
    }

    /// 取消：标记指定订单为已取消（返回是否命中）。
    ///
    /// P1-15：只取消**未成交剩余**；已成交 fill 保持 `Filled`（Settlement Preview
    /// 仍必须包含这些成交）。`Settled` / `Cancelled` 为终态，重复取消返回 `false`。
    pub fn cancel(&self, order_id: &str) -> bool {
        let mut inner = self.inner.write().unwrap();
        let Some(order) = inner.orders.get_mut(order_id) else {
            return false;
        };
        if matches!(order.status, FillStatus::Settled | FillStatus::Cancelled) {
            return false;
        }
        order.mark_cancelled();
        true
    }

    /// 列出全部成交记录（fill 级，每笔成交一条，按下单时间/`trade_id` 升序）。
    ///
    /// P1-029：返回 fill 级历史，同订单多笔 fill 各自独立，不再互相覆盖。
    pub fn list(&self) -> Vec<FillRecord> {
        let mut v: Vec<FillRecord> = self.inner.read().unwrap().fills.values().cloned().collect();
        v.sort_by(|a, b| {
            a.placed_at
                .cmp(&b.placed_at)
                .then_with(|| a.trade_id.cmp(&b.trade_id))
        });
        v
    }

    /// 成交笔数（fill 级）。
    pub fn len(&self) -> usize {
        self.inner.read().unwrap().fills.len()
    }

    /// 是否为空。
    pub fn is_empty(&self) -> bool {
        self.inner.read().unwrap().fills.is_empty()
    }

    /// 序列化为 JSON（供 gRPC / 文件持久化）。
    pub fn to_json(&self) -> String {
        let list = self.list();
        serde_json::to_string_pretty(&list).unwrap_or_else(|_| "[]".to_string())
    }

    /// 汇总统计。
    ///
    /// P1-029：`total`/`total_fee`/`total_slippage`/`avg_slippage_pct` 基于 fill 级历史；
    /// `settled`/`total_pnl` 基于订单级聚合（盈亏是订单维度的）。
    pub fn stats(&self) -> FillStats {
        let inner = self.inner.read().unwrap();
        let mut list: Vec<&FillRecord> = inner.fills.values().collect();
        list.sort_by(|a, b| a.trade_id.cmp(&b.trade_id));
        let total = list.len();
        let settled = inner
            .orders
            .values()
            .filter(|o| o.status == FillStatus::Settled)
            .count();
        let total_fee: f64 = list.iter().map(|r| r.fee).sum();
        let total_slippage: f64 = list.iter().map(|r| r.slippage).sum();
        let total_pnl: f64 = inner.orders.values().filter_map(|o| o.pnl).sum();
        let avg_slippage_pct = if total > 0 {
            list.iter().map(|r| r.slippage_pct).sum::<f64>() / total as f64
        } else {
            0.0
        };
        FillStats {
            total,
            settled,
            total_fee,
            total_slippage,
            total_pnl,
            avg_slippage_pct,
        }
    }
}

/// 比较同一 `trade_id` 的账务关键字段（不含 `placed_at`/`settled_at`/`pnl` 等
/// 生命周期间可变字段，也不含 `slippage` 等派生值）。
fn fact_mismatches(a: &FillRecord, b: &FillRecord, compare_filled_at: bool) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if a.order_id != b.order_id {
        fields.push("order_id");
    }
    if a.token_id != b.token_id {
        fields.push("token_id");
    }
    if a.side != b.side {
        fields.push("side");
    }
    if a.limit_price.to_bits() != b.limit_price.to_bits() {
        fields.push("limit_price");
    }
    if a.filled_price.to_bits() != b.filled_price.to_bits() {
        fields.push("filled_price");
    }
    if a.size.to_bits() != b.size.to_bits() {
        fields.push("size");
    }
    if a.fee.to_bits() != b.fee.to_bits() {
        fields.push("fee");
    }
    if a.client_order_id != b.client_order_id {
        fields.push("client_order_id");
    }
    if a.direction != b.direction {
        fields.push("direction");
    }
    if a.fee_rate_bps != b.fee_rate_bps {
        fields.push("fee_rate_bps");
    }
    if compare_filled_at && a.filled_at != b.filled_at {
        fields.push("filled_at");
    }
    fields
}

/// 在给定锁状态下构造结算候选快照（调用方必须已持有读锁或写锁）。
fn build_settlement_preview(
    inner: &LedgerInner,
    token_id: &str,
    outcome: f64,
) -> Result<SettlementPreview, PnlError> {
    build_preview_filtered(inner, token_id, outcome, |rec| {
        rec.status == FillStatus::Filled
    })
}

/// 已结算成交快照（同一 `settled_at`），用于内存已提交后的 `AlreadyApplied` 复核。
fn build_settled_preview(
    inner: &LedgerInner,
    token_id: &str,
    outcome: f64,
    settled_at: u64,
) -> Result<SettlementPreview, PnlError> {
    build_preview_filtered(inner, token_id, outcome, |rec| {
        rec.status == FillStatus::Settled && rec.settled_at == Some(settled_at)
    })
}

fn build_preview_filtered<F>(
    inner: &LedgerInner,
    token_id: &str,
    outcome: f64,
    keep: F,
) -> Result<SettlementPreview, PnlError>
where
    F: Fn(&FillRecord) -> bool,
{
    let mut fills: Vec<PreviewFill> = Vec::new();
    for rec in inner
        .fills
        .values()
        .filter(|rec| rec.token_id == token_id && keep(rec))
    {
        let canonical = canonical_from_record(rec)?;
        let pnl = compute_pnl(&rec.side, rec.size, rec.filled_price, outcome, rec.fee)?;
        fills.push(PreviewFill { canonical, pnl });
    }
    fills.sort_by(|a, b| a.canonical.trade_id.cmp(&b.canonical.trade_id));
    let total_pnl = fills.iter().fold(0.0f64, |acc, f| acc + f.pnl);
    let digest = settlement_digest(&fills);
    Ok(SettlementPreview {
        token_id: token_id.to_string(),
        outcome,
        fills,
        total_pnl,
        digest,
    })
}

fn canonical_from_record(rec: &FillRecord) -> Result<CanonicalFill, PnlError> {
    Ok(CanonicalFill {
        trade_id: rec.trade_id.clone(),
        order_id: rec.order_id.clone(),
        client_order_id: rec.client_order_id.clone(),
        direction: rec.direction.clone(),
        token_id: rec.token_id.clone(),
        side: rec.side.clone(),
        limit_price: quantize(rec.limit_price, PRICE_SCALE, "limit_price")
            .map_err(PnlError::Invalid)?,
        filled_price: quantize(rec.filled_price, PRICE_SCALE, "filled_price")
            .map_err(PnlError::Invalid)?,
        size: quantize(rec.size, SIZE_SCALE, "size").map_err(PnlError::Invalid)?,
        fee: quantize(rec.fee, FEE_SCALE, "fee").map_err(PnlError::Invalid)?,
        fee_rate_bps: rec
            .fee_rate_bps
            .map(|v| quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps"))
            .transpose()
            .map_err(PnlError::Invalid)?,
        filled_at: i64::try_from(rec.filled_at)
            .map_err(|_| PnlError::Invalid(format!("filled_at 超出 i64: {}", rec.filled_at)))?,
    })
}

/// 快照摘要：v2 长度前缀编码（见 `fill_identity`）。
fn settlement_digest(fills: &[PreviewFill]) -> String {
    let mut canonical: Vec<CanonicalFill> = fills.iter().map(|f| f.canonical.clone()).collect();
    fill_set_digest(&mut canonical).unwrap_or_else(|_| "invalid".to_string())
}

/// 成交账簿统计。
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct FillStats {
    pub total: usize,
    pub settled: usize,
    pub total_fee: f64,
    pub total_slippage: f64,
    pub total_pnl: f64,
    pub avg_slippage_pct: f64,
}

// ============================================================================
// 测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_compute_slippage_zero_when_same_price() {
        let (amt, pct) = compute_slippage(0.50, 0.50, 10.0);
        assert_eq!(amt, 0.0);
        assert_eq!(pct, 0.0);
    }

    #[test]
    fn test_compute_slippage_positive() {
        // 下单价 0.50，成交价 0.55，数量 10 → 每股偏差 0.05，10% 偏差
        let (amt, pct) = compute_slippage(0.50, 0.55, 10.0);
        assert!((amt - 0.5).abs() < 1e-9, "amt={}", amt);
        assert!((pct - 10.0).abs() < 1e-9, "pct={}", pct);
    }

    #[test]
    fn test_compute_slippage_negative_improvement() {
        // 下单价 0.50，成交价 0.45（更优），数量 10 → 仍是 10% 偏差幅度
        let (amt, pct) = compute_slippage(0.50, 0.45, 10.0);
        assert!((amt - 0.5).abs() < 1e-9);
        assert!((pct - 10.0).abs() < 1e-9);
    }

    #[test]
    fn test_compute_slippage_zero_limit() {
        let (amt, pct) = compute_slippage(0.0, 0.5, 10.0);
        assert_eq!(amt, 0.0);
        assert_eq!(pct, 0.0);
    }

    #[test]
    fn test_fill_record_lifecycle() {
        let mut rec = FillRecord::new(
            "ord-1".to_string(),
            "token-1".to_string(),
            "BUY".to_string(),
            0.50,
            10.0,
        );
        assert_eq!(rec.status, FillStatus::Filled);
        assert_eq!(rec.limit_price, 0.50);
        assert!(rec.pnl.is_none());
        assert!(rec.settled_at.is_none());

        rec.mark_filled(0.55, 0.0);
        assert!((rec.filled_price - 0.55).abs() < 1e-9);
        assert!((rec.slippage - 0.5).abs() < 1e-9);
        assert!((rec.slippage_pct - 10.0).abs() < 1e-9);

        rec.mark_settled(0.45);
        assert!(rec.settled_at.is_some());
        assert!((rec.pnl.unwrap() - 0.45).abs() < 1e-9);
        assert_eq!(rec.status, FillStatus::Settled);
    }

    #[test]
    fn test_fill_record_notional() {
        let rec = FillRecord::new(
            "ord-2".to_string(),
            "token-2".to_string(),
            "SELL".to_string(),
            0.40,
            25.0,
        );
        assert!((rec.notional() - 10.0).abs() < 1e-9);
    }

    #[test]
    fn test_ledger_record_and_list() {
        let ledger = FillLedger::new();
        assert!(ledger.is_empty());

        let mut a = FillRecord::new(
            "ord-a".to_string(),
            "t1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        a.trade_id = "tr-a".to_string();
        a.mark_filled(0.5, 0.0);
        ledger.record(a).unwrap();

        let mut b = FillRecord::new(
            "ord-b".to_string(),
            "t2".to_string(),
            "SELL".to_string(),
            0.6,
            5.0,
        );
        b.trade_id = "tr-b".to_string();
        b.mark_filled(0.6, 0.0);
        ledger.record(b).unwrap();

        assert_eq!(ledger.len(), 2);
        assert_eq!(ledger.list().len(), 2);
        assert!(ledger.get("ord-a").is_some());
        assert!(ledger.get("missing").is_none());
    }

    #[test]
    fn test_ledger_settle_and_cancel() {
        let ledger = FillLedger::new();
        let mut s = FillRecord::new(
            "ord-s".to_string(),
            "t1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        s.trade_id = "tr-s".to_string();
        s.mark_filled(0.5, 0.0);
        ledger.record(s).unwrap();

        assert!(ledger.settle("ord-s", 3.0));
        let rec = ledger.get("ord-s").unwrap();
        assert_eq!(rec.status, FillStatus::Settled);
        assert!(rec.pnl.is_some());

        let mut c = FillRecord::new(
            "ord-c".to_string(),
            "t2".to_string(),
            "SELL".to_string(),
            0.5,
            10.0,
        );
        c.trade_id = "tr-c".to_string();
        c.mark_filled(0.5, 0.0);
        ledger.record(c).unwrap();
        assert!(ledger.cancel("ord-c"));
        assert_eq!(ledger.get("ord-c").unwrap().status, FillStatus::Cancelled);
        assert!(!ledger.settle("missing", 1.0));
    }

    #[test]
    fn test_ledger_stats() {
        let ledger = FillLedger::new();
        let mut r1 = FillRecord::new(
            "o1".to_string(),
            "t1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        r1.trade_id = "tr-o1".to_string();
        r1.mark_filled(0.5, 1.0);
        r1.mark_settled(2.0);
        ledger.record(r1).unwrap();

        let mut r2 = FillRecord::new(
            "o2".to_string(),
            "t2".to_string(),
            "SELL".to_string(),
            0.5,
            10.0,
        );
        r2.trade_id = "tr-o2".to_string();
        r2.mark_filled(0.5, 1.0);
        ledger.record(r2).unwrap();

        let stats = ledger.stats();
        assert_eq!(stats.total, 2);
        assert_eq!(stats.settled, 1);
        assert!((stats.total_fee - 2.0).abs() < 1e-9);
        assert!((stats.total_pnl - 2.0).abs() < 1e-9);
    }

    #[test]
    fn test_ledger_to_json() {
        let ledger = FillLedger::new();
        let mut r = FillRecord::new(
            "o1".to_string(),
            "t1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        r.trade_id = "tr-json".to_string();
        r.mark_filled(0.5, 0.0);
        ledger.record(r).unwrap();
        let json = ledger.to_json();
        assert!(json.contains("o1"));
        assert!(json.contains("token"));
    }

    #[test]
    fn test_compute_pnl_buy_win() {
        // 做多 10 股 @ 0.5，结算 1.0，fee 0 → 盈利 5.0
        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 0.0).unwrap();
        assert!((pnl - 5.0).abs() < 1e-9, "pnl={}", pnl);
    }

    #[test]
    fn test_compute_pnl_buy_loss() {
        // 做多 10 股 @ 0.5，结算 0.0，fee 0 → 亏损 -5.0
        let pnl = compute_pnl("BUY", 10.0, 0.5, 0.0, 0.0).unwrap();
        assert!((pnl + 5.0).abs() < 1e-9, "pnl={}", pnl);
    }

    #[test]
    fn test_compute_pnl_sell() {
        // 做空 10 股 @ 0.5，结算 1.0（做空方向看错）→ 亏损 -5.0
        let pnl = compute_pnl("SELL", 10.0, 0.5, 1.0, 0.0).unwrap();
        assert!((pnl + 5.0).abs() < 1e-9, "pnl={}", pnl);
        // 做空 10 股 @ 0.5，结算 0.0（做空方向看对）→ 盈利 5.0
        let pnl2 = compute_pnl("SELL", 10.0, 0.5, 0.0, 0.0).unwrap();
        assert!((pnl2 - 5.0).abs() < 1e-9, "pnl={}", pnl2);
    }

    #[test]
    fn test_compute_pnl_with_fee() {
        // 做多 10 股 @ 0.5，结算 1.0，fee 1.0 → 盈利 5.0 - 1.0 = 4.0
        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 1.0).unwrap();
        assert!((pnl - 4.0).abs() < 1e-9, "pnl={}", pnl);
    }

    #[test]
    fn test_ledger_settle_by_token() {
        let ledger = FillLedger::new();
        // 两条同市场记录 + 一条其他市场
        let mut r1 = FillRecord::new(
            "o1".to_string(),
            "t1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        r1.trade_id = "tr-sbt-1".to_string();
        r1.mark_filled(0.5, 0.0);
        ledger.record(r1).unwrap();

        let mut r2 = FillRecord::new(
            "o2".to_string(),
            "t1".to_string(),
            "SELL".to_string(),
            0.4,
            20.0,
        );
        r2.trade_id = "tr-sbt-2".to_string();
        r2.mark_filled(0.4, 0.0);
        ledger.record(r2).unwrap();

        let mut r3 = FillRecord::new(
            "o3".to_string(),
            "t2".to_string(),
            "BUY".to_string(),
            0.6,
            5.0,
        );
        r3.trade_id = "tr-sbt-3".to_string();
        r3.mark_filled(0.6, 0.0);
        ledger.record(r3).unwrap();

        // 结算 t1（outcome=1.0）
        let n = ledger.settle_by_token("t1", 1.0).unwrap();
        assert_eq!(n, 2, "应结算 2 条 t1 记录");

        let o1 = ledger.get("o1").unwrap();
        assert_eq!(o1.status, FillStatus::Settled);
        assert!(o1.settled_at.is_some());
        // BUY 10 @ 0.5，结算 1.0 → +5.0
        assert!((o1.pnl.unwrap() - 5.0).abs() < 1e-9);

        let o2 = ledger.get("o2").unwrap();
        assert_eq!(o2.status, FillStatus::Settled);
        // SELL 20 @ 0.4，结算 1.0 → 20*(0.4-1.0) = -12.0
        assert!((o2.pnl.unwrap() + 12.0).abs() < 1e-9);

        // t2 不应被结算
        let o3 = ledger.get("o3").unwrap();
        assert_eq!(o3.status, FillStatus::Filled);
        assert!(o3.pnl.is_none());
    }

    #[test]
    fn test_fill_record_from_fact_preserves_identity_fields() {
        use crate::fast::fill_wal::FillFact;

        let fact = FillFact {
            account_id: "acct".into(),
            trade_id: "tr-from-fact".into(),
            exchange_order_id: "ex-1".into(),
            client_order_id: Some("cli-1".into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok".into(),
            side: "BUY".into(),
            limit_price: 0.4,
            filled_price: 0.5,
            size: 10.0,
            fee: 0.01,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_123,
        };
        let rec = FillRecord::from_fact(&fact);

        assert_eq!(rec.trade_id, "tr-from-fact");
        assert_eq!(rec.order_id, "ex-1");
        assert_eq!(rec.limit_price, 0.4, "限价不得被成交价覆盖");
        assert_eq!(rec.filled_price, 0.5);
        assert_eq!(rec.filled_at, 1_700_000_123, "必须保留交易所时间");
        assert_eq!(rec.fee, 0.01);
        assert!((rec.slippage - 1.0).abs() < 1e-9);
        assert_eq!(rec.status, FillStatus::Filled);
        assert!(rec.pnl.is_none());
    }

    #[test]
    fn test_record_rejects_invalid_fields_and_mixed_order() {
        let ledger = FillLedger::new();

        let mut bad_side = FillRecord::new("o-bad".into(), "t1".into(), "HOLD".into(), 0.5, 1.0);
        bad_side.trade_id = "tr-bad".into();
        assert!(matches!(
            ledger.record(bad_side),
            Err(RecordError::Invalid { field: "side", .. })
        ));

        let mut zero_size = FillRecord::new("o-zero".into(), "t1".into(), "BUY".into(), 0.5, 1.0);
        zero_size.trade_id = "tr-zero".into();
        zero_size.size = 0.0;
        assert!(matches!(
            ledger.record(zero_size),
            Err(RecordError::Invalid { field: "size", .. })
        ));

        let mut first = FillRecord::new("o-mix".into(), "t1".into(), "BUY".into(), 0.5, 1.0);
        first.trade_id = "tr-mix-1".into();
        ledger.record(first).unwrap();

        let mut second = FillRecord::new("o-mix".into(), "t1".into(), "SELL".into(), 0.5, 1.0);
        second.trade_id = "tr-mix-2".into();
        match ledger.record(second) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"orders.side"), "fields={fields:?}");
            }
            other => panic!("expected Conflict, got {other:?}"),
        }
        assert_eq!(ledger.get("o-mix").unwrap().fill_count, 1);
    }

    #[test]
    fn test_compute_pnl_unknown_side_is_error() {
        assert!(matches!(
            compute_pnl("HOLD", 1.0, 0.5, 1.0, 0.0),
            Err(PnlError::UnknownSide(_))
        ));
        assert!(matches!(
            compute_pnl("", 1.0, 0.5, 1.0, 0.0),
            Err(PnlError::UnknownSide(_))
        ));
    }

    /// P1-15：取消只影响“未成交剩余”；已成交 fill 必须保持 `Filled`，
    /// 且 `Cancelled` / `Settled` 为终态。
    #[test]
    fn test_cancel_keeps_filled_fills_and_is_terminal() {
        let ledger = FillLedger::new();
        let mut f = FillRecord::new("o-cx".into(), "t".into(), "BUY".into(), 0.5, 10.0);
        f.trade_id = "tr-cx".into();
        f.mark_filled(0.5, 0.0);
        ledger.record(f).unwrap();

        assert!(ledger.cancel("o-cx"));
        assert_eq!(ledger.get("o-cx").unwrap().status, FillStatus::Cancelled);
        assert_eq!(
            ledger.list()[0].status,
            FillStatus::Filled,
            "已成交 fill 不得被取消"
        );
        assert!(!ledger.cancel("o-cx"), "终态不可重复取消");
        assert!(!ledger.settle("o-cx", 1.0), "Cancelled 不可再结算");

        // 结算仍必须包含该笔已成交 fill（Preview 不得排除）。
        let preview = ledger.preview_settlement("t", 1.0).unwrap();
        assert_eq!(preview.fills.len(), 1);
    }

    #[test]
    fn test_verify_matches_wal_detects_set_differences() {
        use crate::fast::fill_wal::FillFact;

        let mk = |trade: &str, price: f64| FillFact {
            account_id: "acct".into(),
            trade_id: trade.into(),
            exchange_order_id: format!("ex-{trade}"),
            client_order_id: Some("cli".into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok".into(),
            side: "BUY".into(),
            limit_price: 0.5,
            filled_price: price,
            size: 1.0,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_000,
        };

        let ledger = FillLedger::new();
        let f1 = mk("tr-wal-a", 0.5);
        ledger.rebuild_from_wal_facts(std::slice::from_ref(&f1)).unwrap();
        assert!(ledger.verify_matches_wal(std::slice::from_ref(&f1)).is_ok());

        // Ledger 多出一条（WAL 没有）→ 不一致
        assert!(ledger.verify_matches_wal(&[]).is_err());

        // WAL 多出一条（Ledger 缺失）→ 不一致
        assert!(ledger
            .verify_matches_wal(&[f1.clone(), mk("tr-wal-b", 0.5)])
            .is_err());

        // 同 trade_id 异事实 → 不一致
        assert!(ledger.verify_matches_wal(&[mk("tr-wal-a", 0.9)]).is_err());
    }

    #[test]
    fn test_record_rejects_empty_trade_id() {
        let ledger = FillLedger::new();
        let rec = FillRecord::new(
            "o-empty".to_string(),
            "t-empty".to_string(),
            "BUY".to_string(),
            0.5,
            1.0,
        );
        assert_eq!(ledger.record(rec), Err(RecordError::EmptyTradeId));
        assert!(ledger.is_empty());
        assert!(ledger.get("o-empty").is_none());
        assert!(!ledger.has_trade(""));
    }

    #[test]
    fn test_record_duplicate_does_not_double_count_order() {
        let ledger = FillLedger::new();
        let mut r = FillRecord::new(
            "o-dup".to_string(),
            "t-dup".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        r.trade_id = "tr-dup".to_string();
        r.mark_filled(0.5, 0.0);
        assert_eq!(ledger.record(r.clone()), Ok(RecordOutcome::Inserted));
        assert_eq!(ledger.record(r), Ok(RecordOutcome::Duplicate));

        let agg = ledger.get("o-dup").unwrap();
        assert_eq!(agg.fill_count, 1, "重复成交不得重复累计订单聚合");
        assert!((agg.total_size - 10.0).abs() < 1e-9);
        assert!((agg.total_fee - 0.0).abs() < 1e-12);
    }

    #[test]
    fn test_record_conflict_does_not_overwrite() {
        let ledger = FillLedger::new();
        let mut a = FillRecord::new(
            "o-conf".to_string(),
            "t-conf".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        a.trade_id = "tr-conf".to_string();
        a.mark_filled(0.5, 0.0);
        ledger.record(a).unwrap();

        let mut b = FillRecord::new(
            "o-conf".to_string(),
            "t-conf".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        b.trade_id = "tr-conf".to_string();
        b.mark_filled(0.52, 0.0);
        match ledger.record(b) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"filled_price"), "fields={fields:?}");
            }
            other => panic!("expected Conflict, got {other:?}"),
        }

        let agg = ledger.get("o-conf").unwrap();
        assert_eq!(agg.fill_count, 1);
        assert!((agg.avg_filled_price - 0.5).abs() < 1e-12, "不得覆盖原成交");
    }

    /// P1-01：完整身份字段（client_order_id / direction / fee_rate_bps）参与冲突判定。
    #[test]
    fn test_record_conflicts_on_full_identity_fields() {
        let ledger = FillLedger::new();
        let mut base = FillRecord::new(
            "o-ident".to_string(),
            "t-ident".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        base.trade_id = "tr-ident".to_string();
        base.client_order_id = Some("cli-ident".to_string());
        base.direction = Some("BUY_YES".to_string());
        base.fee_rate_bps = Some(0);
        base.mark_filled(0.5, 0.0);
        ledger.record(base.clone()).unwrap();

        let mut client = base.clone();
        client.client_order_id = Some("cli-other".to_string());
        match ledger.record(client) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"client_order_id"), "fields={fields:?}")
            }
            other => panic!("client_order_id 变化必须 Conflict，实际 {other:?}"),
        }

        let mut direction = base.clone();
        direction.direction = Some("BUY_NO".to_string());
        match ledger.record(direction) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"direction"), "fields={fields:?}")
            }
            other => panic!("direction 变化必须 Conflict，实际 {other:?}"),
        }

        let mut fee_rate = base.clone();
        fee_rate.fee_rate_bps = Some(10);
        match ledger.record(fee_rate) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"fee_rate_bps"), "fields={fields:?}")
            }
            other => panic!("fee_rate_bps 变化必须 Conflict，实际 {other:?}"),
        }

        // NULL 与 0 也必须区分
        let mut null_rate = base;
        null_rate.fee_rate_bps = None;
        match ledger.record(null_rate) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"fee_rate_bps"), "fields={fields:?}")
            }
            other => panic!("NULL fee_rate_bps 必须 Conflict，实际 {other:?}"),
        }

        assert_eq!(ledger.get("o-ident").unwrap().fill_count, 1);
    }

    /// P1-01：filled_at 参与身份比较。
    #[test]
    fn test_record_conflicts_on_filled_at() {
        let ledger = FillLedger::new();
        let mut base = FillRecord::new(
            "o-time".to_string(),
            "t-time".to_string(),
            "BUY".to_string(),
            0.5,
            1.0,
        );
        base.trade_id = "tr-time".to_string();
        base.filled_at = 1_700_000_000;
        ledger.record(base.clone()).unwrap();

        let mut later = base;
        later.filled_at += 1;
        match ledger.record(later) {
            Err(RecordError::Conflict { fields, .. }) => {
                assert!(fields.contains(&"filled_at"), "fields={fields:?}")
            }
            other => panic!("filled_at 变化必须 Conflict，实际 {other:?}"),
        }
    }

    #[test]
    fn test_record_concurrent_duplicate_inserts_once() {
        let ledger = std::sync::Arc::new(FillLedger::new());
        let mut rec = FillRecord::new(
            "o-conc".to_string(),
            "t-conc".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.trade_id = "tr-conc".to_string();
        rec.mark_filled(0.5, 0.0);

        let mut handles = Vec::new();
        for _ in 0..8 {
            let l = ledger.clone();
            let r = rec.clone();
            handles.push(std::thread::spawn(move || l.record(r)));
        }
        let mut inserted = 0;
        for h in handles {
            match h.join().unwrap() {
                Ok(RecordOutcome::Inserted) => inserted += 1,
                Ok(RecordOutcome::Duplicate) => {}
                Err(e) => panic!("unexpected error: {e}"),
            }
        }
        assert_eq!(inserted, 1, "并发重复只允许一次插入");
        let agg = ledger.get("o-conc").unwrap();
        assert_eq!(agg.fill_count, 1);
        assert!((agg.total_size - 10.0).abs() < 1e-9);
    }

    /// P1-029：同订单多笔 fill 不互相覆盖——fill 级历史 3 条独立，订单级聚合累计。
    #[test]
    fn test_ledger_multi_fill_not_overwritten() {
        let ledger = FillLedger::new();

        let mut f1 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 30.0);
        f1.trade_id = "trade-1".to_string();
        f1.mark_filled(0.50, 0.1);
        ledger.record(f1).unwrap();

        let mut f2 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 20.0);
        f2.trade_id = "trade-2".to_string();
        f2.mark_filled(0.55, 0.1);
        ledger.record(f2).unwrap();

        let mut f3 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 50.0);
        f3.trade_id = "trade-3".to_string();
        f3.mark_filled(0.45, 0.1);
        ledger.record(f3).unwrap();

        // fill 级历史：3 笔独立，不覆盖
        assert_eq!(ledger.len(), 3, "同订单 3 笔 fill 应各自独立，不覆盖");
        assert_eq!(ledger.list().len(), 3);

        // 订单级聚合
        let agg = ledger.get("ord-x").unwrap();
        assert_eq!(agg.fill_count, 3);
        assert!((agg.total_size - 100.0).abs() < 1e-9, "累计成交量应为 100");
        // 加权平均价 = (0.50*30 + 0.55*20 + 0.45*50) / 100
        let expected_avg = (0.50 * 30.0 + 0.55 * 20.0 + 0.45 * 50.0) / 100.0;
        assert!(
            (agg.avg_filled_price - expected_avg).abs() < 1e-9,
            "avg={} expected={}",
            agg.avg_filled_price,
            expected_avg
        );
        assert!((agg.total_fee - 0.3).abs() < 1e-9, "累计手续费应为 0.3");
    }

    /// P1-029：同订单多笔 fill 结算——每笔独立算盈亏，订单级聚合累加。
    #[test]
    fn test_ledger_multi_fill_settle_by_token() {
        let ledger = FillLedger::new();

        let mut f1 = FillRecord::new("ord-y".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 30.0);
        f1.trade_id = "trade-1".to_string();
        f1.mark_filled(0.50, 0.0);
        ledger.record(f1).unwrap();

        let mut f2 = FillRecord::new("ord-y".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 20.0);
        f2.trade_id = "trade-2".to_string();
        f2.mark_filled(0.60, 0.0);
        ledger.record(f2).unwrap();

        // 结算 t1（outcome=1.0），应结算 2 笔 fill
        let n = ledger.settle_by_token("t1", 1.0).unwrap();
        assert_eq!(n, 2, "应结算 2 笔 fill");

        // 每笔 fill 独立盈亏之和：30*(1.0-0.5) + 20*(1.0-0.6) = 15 + 8 = 23
        let fills = ledger.list();
        let fill_pnl_sum: f64 = fills.iter().filter_map(|r| r.pnl).sum();
        assert!(
            (fill_pnl_sum - 23.0).abs() < 1e-9,
            "每笔 fill 盈亏之和应为 23.0，实际 {}",
            fill_pnl_sum
        );

        // 订单级聚合盈亏 = 23.0
        let agg = ledger.get("ord-y").unwrap();
        assert_eq!(agg.status, FillStatus::Settled);
        assert!(
            (agg.pnl.unwrap() - 23.0).abs() < 1e-9,
            "订单级盈亏应为 23.0"
        );
    }

    /// M1 / P0-RISK-001：`settle_by_token_with_pnl` 返回权威 `(count, delta)`，
    /// `settled_at` 使用传入的权威时间戳，且重复调用幂等返回 `(0, 0.0)`。
    #[test]
    fn test_settle_by_token_with_pnl_authoritative_ts_and_delta() {
        let ledger = FillLedger::new();
        let mut f1 = FillRecord::new(
            "oa".to_string(),
            "t".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        f1.trade_id = "tr1".to_string();
        f1.mark_filled(0.50, 0.0);
        ledger.record(f1).unwrap();
        let mut f2 = FillRecord::new(
            "ob".to_string(),
            "t".to_string(),
            "SELL".to_string(),
            0.4,
            20.0,
        );
        f2.trade_id = "tr2".to_string();
        f2.mark_filled(0.40, 0.0);
        ledger.record(f2).unwrap();

        let ts = 1_700_000_000u64; // 权威结算时间戳（非 now_secs()）
        let (count, delta) = ledger.settle_by_token_with_pnl("t", 1.0, ts).unwrap();
        assert_eq!(count, 2);
        // BUY 10@0.5 → +5.0；SELL 20@0.4 → 20*(0.4-1.0) = -12.0 → 合计 -7.0
        assert!(
            (delta + 7.0).abs() < 1e-9,
            "权威 pnl_delta 应为 -7.0，实际 {}",
            delta
        );

        for r in ledger.list() {
            assert_eq!(r.settled_at, Some(ts), "settled_at 必须为权威时间戳");
            assert_eq!(r.status, FillStatus::Settled);
        }
        assert_eq!(ledger.get("oa").unwrap().settled_at, Some(ts));
        assert_eq!(ledger.get("ob").unwrap().settled_at, Some(ts));

        // 幂等：二次调用返回 (0, 0.0)
        let (c2, d2) = ledger.settle_by_token_with_pnl("t", 1.0, ts).unwrap();
        assert_eq!((c2, d2), (0, 0.0), "重复结算必须幂等返回 (0, 0.0)");
    }

    #[test]
    fn test_preview_settlement_is_read_only_and_commit_checks_snapshot() {
        let ledger = FillLedger::new();
        let mut fill = FillRecord::new(
            "order-preview".to_string(),
            "token-preview".to_string(),
            "BUY".to_string(),
            0.25,
            8.0,
        );
        fill.trade_id = "trade-preview".to_string();
        fill.mark_filled(0.25, 0.0);
        ledger.record(fill).unwrap();

        let preview = ledger.preview_settlement("token-preview", 0.0).unwrap();
        assert_eq!(preview.fills.len(), 1);
        assert!((preview.total_pnl + 2.0).abs() < 1e-9);
        let before = ledger.get("order-preview").unwrap();
        assert_eq!(before.status, FillStatus::Filled);
        assert!(before.pnl.is_none());
        assert!(before.settled_at.is_none());

        // 数量/总 PnL 相同但集合身份不同 → 必须拒绝（FR-002）。
        let mut tampered = preview.clone();
        tampered.fills[0].canonical.trade_id = "other-trade".to_string();
        assert_eq!(
            ledger.commit_settlement(&tampered, 1_700_000_000),
            Err(FillLedgerCommitError::PreviewMismatch)
        );

        // 数量相同但总 PnL 被篡改 → 拒绝。
        let mut tampered_pnl = preview.clone();
        tampered_pnl.total_pnl += 1.0;
        tampered_pnl.digest = crate::fast::fill_wal::sha256_hex(b"bad");
        assert_eq!(
            ledger.commit_settlement(&tampered_pnl, 1_700_000_000),
            Err(FillLedgerCommitError::PreviewMismatch)
        );

        let after_mismatch = ledger.get("order-preview").unwrap();
        assert_eq!(after_mismatch.status, FillStatus::Filled);
        assert!(after_mismatch.pnl.is_none());
        assert!(after_mismatch.settled_at.is_none());

        let committed = ledger.commit_settlement(&preview, 1_700_000_000).unwrap();
        assert_eq!(committed.0, 1);
        assert!((committed.1 - preview.total_pnl).abs() < 1e-9);
        let after_commit = ledger.get("order-preview").unwrap();
        assert_eq!(after_commit.status, FillStatus::Settled);
        assert_eq!(after_commit.settled_at, Some(1_700_000_000));
        assert!((after_commit.pnl.unwrap() - preview.total_pnl).abs() < 1e-9);
    }

    /// FR-002/FR-008：数量相同、总 PnL 相同，但成交集合不同 → 必须拒绝。
    #[test]
    fn test_preview_commit_rejects_same_count_and_pnl_but_different_set() {
        let ledger = FillLedger::new();
        for (trade, price, size) in [("tr-x", 0.40, 10.0), ("tr-y", 0.60, 10.0)] {
            let mut r = FillRecord::new(
                format!("o-{trade}"),
                "tok-z".to_string(),
                "BUY".to_string(),
                price,
                size,
            );
            r.trade_id = trade.to_string();
            r.mark_filled(price, 0.0);
            ledger.record(r).unwrap();
        }
        // outcome=0.5 → 两笔 PnL 分别为 +1.0 / -1.0，合计 0；且各自为 0。
        let preview = ledger.preview_settlement("tok-z", 0.5).unwrap();
        assert_eq!(preview.fills.len(), 2);
        assert_eq!(preview.total_pnl.to_bits(), 0.0f64.to_bits());

        // 去掉一笔、加入另一笔（order/price 不同但 PnL 同为 0），数量与总额仍相同。
        let mut tampered = preview.clone();
        let mut other = preview.fills[0].canonical.clone();
        other.trade_id = "tr-other".into();
        other.order_id = "o-other".into();
        other.limit_price = "0.900000".into();
        other.filled_price = "0.900000".into();
        other.size = "1.000000".into();
        tampered.fills[0] = PreviewFill {
            canonical: other,
            pnl: 0.0,
        };
        assert_eq!(
            ledger.commit_settlement(&tampered, 1_700_000_000),
            Err(FillLedgerCommitError::PreviewMismatch)
        );
        assert_eq!(ledger.len(), 2);
        assert_eq!(ledger.get("o-tr-x").unwrap().status, FillStatus::Filled);
    }

    /// FR-008：Preview 后并发生成新成交 → Commit 必须拒绝，且不修改任何 fill。
    #[test]
    fn test_preview_commit_rejects_after_concurrent_fill() {
        let ledger = FillLedger::new();
        let mut first = FillRecord::new(
            "o-c1".to_string(),
            "tok-c".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        first.trade_id = "tr-c1".to_string();
        first.mark_filled(0.5, 0.0);
        ledger.record(first).unwrap();

        let preview = ledger.preview_settlement("tok-c", 1.0).unwrap();

        // Preview 之后新增一笔成交（模拟并发 fill 到达）。
        let mut late = FillRecord::new(
            "o-c2".to_string(),
            "tok-c".to_string(),
            "BUY".to_string(),
            0.5,
            4.0,
        );
        late.trade_id = "tr-c2".to_string();
        late.mark_filled(0.5, 0.0);
        ledger.record(late).unwrap();

        assert_eq!(
            ledger.commit_settlement(&preview, 1_700_000_000),
            Err(FillLedgerCommitError::PreviewMismatch)
        );
        assert_eq!(ledger.get("o-c1").unwrap().status, FillStatus::Filled);
        assert_eq!(ledger.get("o-c2").unwrap().status, FillStatus::Filled);
    }

    /// FR-008：不同插入顺序 → 相同摘要与总 PnL。
    #[test]
    fn test_rebuild_from_wal_facts_conflict_is_reported_and_replay_safe() {
        use crate::fast::fill_wal::FillFact;

        let ledger = FillLedger::new();
        let fact = |trade: &str, price: f64| FillFact {
            account_id: "acct".into(),
            trade_id: trade.into(),
            exchange_order_id: format!("ex-{trade}"),
            client_order_id: Some("cli".into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok".into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size: 1.0,
            fee: 0.0,
            fee_rate_bps: None,
            filled_at: 1_700_000_000,
        };
        let good = fact("tr-good", 0.5);
        let bad = fact("tr-good", 0.6);

        let err = ledger
            .rebuild_from_wal_facts(&[good.clone(), bad.clone()])
            .unwrap_err();
        assert!(matches!(err, RecordError::Conflict { .. }), "{err}");
        assert_eq!(ledger.len(), 1, "冲突笔不得写入");
        assert_eq!(ledger.get("ex-tr-good").unwrap().fill_count, 1);

        // 中断后重放：首笔 Duplicate、冲突笔仍报错，且不重复累计。
        assert!(ledger.rebuild_from_wal_facts(&[good, bad]).is_err());
        assert_eq!(ledger.len(), 1);
        assert_eq!(ledger.get("ex-tr-good").unwrap().fill_count, 1);
    }

    /// FR-008：不同插入顺序 → 相同摘要与总 PnL。
    #[test]
    fn test_preview_digest_is_order_independent() {
        fn build(order: &[(&str, f64)]) -> SettlementPreview {
            let ledger = FillLedger::new();
            for (trade, price) in order {
                let mut r = FillRecord::new(
                    format!("o-{trade}"),
                    "tok-o".to_string(),
                    "BUY".to_string(),
                    *price,
                    3.0,
                );
                r.trade_id = (*trade).to_string();
                r.mark_filled(*price, 0.0);
                r.filled_at = 1_700_000_000;
                ledger.record(r).unwrap();
            }
            ledger.preview_settlement("tok-o", 1.0).unwrap()
        }

        let a = build(&[("tr-1", 0.2), ("tr-2", 0.3), ("tr-3", 0.4)]);
        let b = build(&[("tr-3", 0.4), ("tr-1", 0.2), ("tr-2", 0.3)]);
        assert_eq!(a.digest, b.digest);
        assert_eq!(a.total_pnl.to_bits(), b.total_pnl.to_bits());
        assert_eq!(
            a.fills
                .iter()
                .map(|f| f.canonical.trade_id.as_str())
                .collect::<Vec<_>>(),
            vec!["tr-1", "tr-2", "tr-3"]
        );
    }
}
