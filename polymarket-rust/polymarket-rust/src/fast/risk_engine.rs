//! 风控系统 (RiskEngine)
//!
//! Polymarket 天气预测市场量化交易专用风控。覆盖路线图全部 5 项需求 + 补充能力。
//!
//! ## 路线图需求覆盖
//!
//! | # | 需求 | 实现 |
//! |---|------|------|
//! | 1 | 仓位硬限制 | `PositionLimits`: max_per_market / max_global_exposure |
//! | 2 | 时间窗口风控 | `TimeWindowGuard`: 结算前 2h 禁开新仓，只允许平仓 |
//! | 3 | 每日亏损限制 | `DailyLossLimit`: 3 级熔断 Warn→Limit→Halt |
//! | 4 | 预言机争议监控 | `OracleDisputeMonitor`: UMA 结算 vs 气象数据源偏差检测 |
//! | 5 | Gas 费保护 | `GasFeeProtector`: 单笔 Gas 上限，高拥堵时拒绝交易 |
//!
//! ## 补充能力
//!
//! - `DrawdownTracker`: 实时最大回撤 (peak-to-trough)
//! - `ConcentrationChecker`: 单一市场集中度 (portfolio %)
//! - `RiskEngine`: 整合所有检查器，pre_check / post_check / monitor 三阶段
//!
//! ## 集成点
//!
//! 挂在 `FastExecutor.execute_fast()` 中, 与 MempoolMonitor 并行检查:
//!
//! ```text
//! execute_fast()
//!   ├─ WalletUnlock
//!   ├─ TickLookup
//!   ├─ ★ RiskEngine.pre_check()  ← 新增
//!   ├─ Build + Sign
//!   ├─ Mempool Hook A
//!   ├─ HTTP
//!   ├─ Mempool Hook B
//!   └─ ★ RiskEngine.post_check() ← 新增
//! ```

use crate::clob::error::{ClobError, ClobResult};
use crate::fast::trade_lifecycle::{BoundedTradeStateMap, TradeObservation, TradeStatus};
use crate::types::enums::Side;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing;

// ============================================================================
// 常量
// ============================================================================

/// 结算前禁止开仓窗口 (2 小时)
pub const SETTLEMENT_FREEZE_WINDOW: Duration = Duration::from_secs(2 * 3600);

/// 默认单市场最大仓位 (USDC)
pub const DEFAULT_MAX_POSITION_PER_MARKET: f64 = 500.0;

/// 默认全局最大暴露 (USDC)
pub const DEFAULT_MAX_GLOBAL_EXPOSURE: f64 = 2000.0;

/// 默认单市场集中度上限 (portfolio %)
pub const DEFAULT_MAX_CONCENTRATION: f64 = 0.40; // 40%

/// 默认日亏损熔断阈值 (USDC)
pub const DEFAULT_DAILY_LOSS_WARN: f64 = 100.0;
pub const DEFAULT_DAILY_LOSS_LIMIT: f64 = 250.0;
pub const DEFAULT_DAILY_LOSS_HALT: f64 = 500.0;

/// UMA 预言机偏差预警阈值 (价格差 > 5%)
pub const DEFAULT_ORACLE_DEVIATION_THRESHOLD: f64 = 0.05;

/// Polygon 默认 Gas 上限 (gwei)
pub const DEFAULT_MAX_GAS_GWEI: u64 = 500;

/// 默认最大回撤告警阈值
pub const DEFAULT_MAX_DRAWDOWN_WARN: f64 = 0.10; // 10%

// ============================================================================
// 熔断级别
// ============================================================================

/// 熔断级别
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum BreachLevel {
    /// 正常
    Normal = 0,
    /// 警告：记录日志，继续交易
    Warning = 1,
    /// 限制：禁止开新仓，允许平仓
    Restricted = 2,
    /// 熔断：全部交易暂停
    Halted = 3,
}

impl std::fmt::Display for BreachLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            BreachLevel::Normal => write!(f, "normal"),
            BreachLevel::Warning => write!(f, "warning"),
            BreachLevel::Restricted => write!(f, "restricted"),
            BreachLevel::Halted => write!(f, "halted"),
        }
    }
}

// ============================================================================
// RiskConfig
// ============================================================================

/// 风控配置
#[derive(Debug, Clone)]
pub struct RiskConfig {
    /// 单市场最大仓位 (USDC)
    pub max_position_per_market: f64,
    /// 全局最大暴露 (USDC)
    pub max_global_exposure: f64,
    /// 单市场集中度上限 (0~1)
    pub max_concentration: f64,
    /// 日亏损三级阈值 (USDC)
    pub daily_loss_warn: f64,
    pub daily_loss_limit: f64,
    pub daily_loss_halt: f64,
    /// 最大回撤告警阈值 (0~1)
    pub max_drawdown_warn: f64,
    /// 结算前冻结窗口
    pub settlement_freeze_window: Duration,
    /// UMA 预言机偏差阈值 (0~1)
    pub oracle_deviation_threshold: f64,
    /// Gas 上限 (gwei)
    pub max_gas_gwei: u64,
}

impl Default for RiskConfig {
    fn default() -> Self {
        Self {
            max_position_per_market: DEFAULT_MAX_POSITION_PER_MARKET,
            max_global_exposure: DEFAULT_MAX_GLOBAL_EXPOSURE,
            max_concentration: DEFAULT_MAX_CONCENTRATION,
            daily_loss_warn: DEFAULT_DAILY_LOSS_WARN,
            daily_loss_limit: DEFAULT_DAILY_LOSS_LIMIT,
            daily_loss_halt: DEFAULT_DAILY_LOSS_HALT,
            max_drawdown_warn: DEFAULT_MAX_DRAWDOWN_WARN,
            settlement_freeze_window: SETTLEMENT_FREEZE_WINDOW,
            oracle_deviation_threshold: DEFAULT_ORACLE_DEVIATION_THRESHOLD,
            max_gas_gwei: DEFAULT_MAX_GAS_GWEI,
        }
    }
}

impl RiskConfig {
    /// P0-009：配置校验——拒绝 NaN/Inf/负值/非法比例，非法配置 fail-fast。
    pub fn validate(&self) -> ClobResult<()> {
        fn pos(name: &str, v: f64) -> ClobResult<()> {
            if !v.is_finite() || v <= 0.0 {
                return Err(ClobError::OrderFailed(format!(
                    "RiskConfig.{name} 非法: {v}"
                )));
            }
            Ok(())
        }
        fn nonneg(name: &str, v: f64) -> ClobResult<()> {
            if !v.is_finite() || v < 0.0 {
                return Err(ClobError::OrderFailed(format!(
                    "RiskConfig.{name} 非法: {v}"
                )));
            }
            Ok(())
        }
        fn ratio(name: &str, v: f64) -> ClobResult<()> {
            if !v.is_finite() || v <= 0.0 || v > 1.0 {
                return Err(ClobError::OrderFailed(format!(
                    "RiskConfig.{name} 非法: {v}"
                )));
            }
            Ok(())
        }

        pos("max_position_per_market", self.max_position_per_market)?;
        pos("max_global_exposure", self.max_global_exposure)?;
        ratio("max_concentration", self.max_concentration)?;
        nonneg("daily_loss_warn", self.daily_loss_warn)?;
        nonneg("daily_loss_limit", self.daily_loss_limit)?;
        nonneg("daily_loss_halt", self.daily_loss_halt)?;
        ratio("max_drawdown_warn", self.max_drawdown_warn)?;
        ratio(
            "oracle_deviation_threshold",
            self.oracle_deviation_threshold,
        )?;
        if self.max_gas_gwei == 0 {
            return Err(ClobError::OrderFailed(
                "RiskConfig.max_gas_gwei 必须 > 0".into(),
            ));
        }
        Ok(())
    }
}

/// P0-009：下单输入校验——拒绝 NaN/Inf/≤0 的 notional/qty。
fn validate_order_inputs(notional: f64, qty: f64) -> ClobResult<()> {
    for (name, v) in [("notional", notional), ("qty", qty)] {
        if !v.is_finite() {
            return Err(ClobError::OrderFailed(format!(
                "风控输入校验: {name} 含 NaN/Inf"
            )));
        }
        if v <= 0.0 {
            return Err(ClobError::OrderFailed(format!(
                "风控输入校验: {name} 必须 > 0"
            )));
        }
    }
    Ok(())
}

// ============================================================================
// PositionLimits — 仓位硬限制
// ============================================================================

/// 预留/占位扣减的浮点比较容差（仅容忍舍入误差，真实缺口仍 fail-closed）。
const RISK_FLOAT_EPS: f64 = 1e-9;

/// NEX-003 Pass 1C：三态成交风控错误（Display + Error；所有错误分支在任何 mutation 前返回）。
#[derive(Debug, Clone, PartialEq)]
pub enum RiskTradeError {
    /// 输入非法（空身份字段 / NaN / Inf / qty≤0 / filled_notional<0 / reserve_release≤0 等）。
    InvalidInput(String),
    /// 订单级预留不存在（未知 order_id，或已全释放并移除）。
    MissingOrderReserve { order_id: String },
    /// 订单级预留释放超额（或 token 池 reserved 不足）；绝不允许跨订单挪用或静默截断。
    InsufficientReserve {
        order_id: String,
        requested: f64,
        available: f64,
    },
    /// 生命周期状态冲突（来自 `trade_lifecycle` 状态机拒绝的矛盾跃迁）。
    StateConflict(String),
    /// CONFIRMED 传入事实与 pending 记录不一致。
    PendingMismatch { trade_id: String, detail: String },
    /// 内部状态不一致（例如状态机为 MATCHED 但缺少 pending_trades 记录）。
    InternalInconsistency(String),
}

impl std::fmt::Display for RiskTradeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RiskTradeError::InvalidInput(reason) => write!(f, "成交风控输入非法: {reason}"),
            RiskTradeError::MissingOrderReserve { order_id } => {
                write!(f, "订单预留不存在或已释放: order_id={order_id}")
            }
            RiskTradeError::InsufficientReserve {
                order_id,
                requested,
                available,
            } => write!(
                f,
                "预留释放超额: order_id={order_id} requested={requested} available={available}"
            ),
            RiskTradeError::StateConflict(reason) => write!(f, "成交生命周期状态冲突: {reason}"),
            RiskTradeError::PendingMismatch { trade_id, detail } => {
                write!(f, "pending 成交事实不一致 trade_id={trade_id}: {detail}")
            }
            RiskTradeError::InternalInconsistency(reason) => {
                write!(f, "内部状态不一致: {reason}")
            }
        }
    }
}

impl std::error::Error for RiskTradeError {}

/// NEX-003 Pass 1C：三态成交风控方法的结果。
#[derive(Debug, Clone, PartialEq)]
pub enum TradeRiskOutcome {
    /// 首次 MATCHED 占位 / CONFIRMED 转正或直接入账已生效。
    Applied,
    /// 同态重复，幂等无变更。
    Duplicate,
    /// CONFIRMED 后迟到 MATCHED：幂等忽略，状态保持 CONFIRMED，无变更。
    LateMatchedIgnored,
    /// FAILED 首次见到且无 pending：仅登记 failed 终态，无冲销。
    FailedNoop,
    /// FAILED 释放了 pending 占位（携带被释放记录供上层/审计）；confirmed 不变。
    Released(PendingTrade),
}

/// MATCHED 待确认占位记录（NEX-003 Pass 1C）。
#[derive(Debug, Clone, PartialEq)]
pub struct PendingTrade {
    pub trade_id: String,
    pub order_id: String,
    pub token_id: String,
    pub side: Side,
    pub qty: f64,
    pub filled_notional: f64,
    /// MATCHED 时传入的预留释放额（仅供审计；CONFIRMED/FAILED 不会再次释放/恢复预留）。
    pub reserve_release: Option<f64>,
}

impl PendingTrade {
    /// signed 占位数量：Buy 为正、Sell 为负。
    fn signed_qty(&self) -> f64 {
        match self.side {
            Side::Buy => self.qty,
            Side::Sell => -self.qty,
        }
    }

    /// signed 占位名义：Buy 为正、Sell 为负。
    fn signed_notional(&self) -> f64 {
        match self.side {
            Side::Buy => self.filled_notional,
            Side::Sell => -self.filled_notional,
        }
    }
}

/// 订单级预留归属（NEX-003 Pass 1C）：新路径按 order_id 精确释放，禁止跨订单挪用。
#[derive(Debug, Clone, PartialEq)]
pub struct OrderReserve {
    pub token_id: String,
    pub side: Side,
    pub remaining_reserved: f64,
}

/// 单市场持仓 + 预留 + pending 占位状态。
///
/// - `qty` / `notional`: 已真实成交的 confirmed 持仓（filled）
/// - `reserved`: 已预留、尚未成交的名义价值（legacy 池化预留 + 新路径订单预留之和）
/// - `pending_qty` / `pending_notional`: MATCHED 未确认的 signed 占位增量
///   （Buy 为正、Sell 为负；不进入 confirmed `qty`/`notional`）
#[derive(Debug, Clone, Copy, Default)]
struct PositionEntry {
    qty: f64,
    notional: f64,
    reserved: f64,
    pending_qty: f64,
    pending_notional: f64,
}

/// PositionLimits 的单一写锁状态（持仓 + pending 占位 + 订单预留 + 生命周期状态去重）。
#[derive(Debug, Default)]
struct RiskState {
    positions: HashMap<String, PositionEntry>,
    /// MATCHED 待确认占位（trade_id → PendingTrade）。
    pending_trades: HashMap<String, PendingTrade>,
    /// 新路径订单级预留归属（order_id → OrderReserve），与 token.reserved 同步维护。
    order_reserves: HashMap<String, OrderReserve>,
    /// 每个 token 的 trade 生命周期状态去重（复用 `fast::trade_lifecycle`）。
    trade_states: HashMap<String, BoundedTradeStateMap>,
}

impl RiskState {
    /// 单市场 committed 暴露 = confirmed notional + reserved + pending_notional（signed 净额）。
    fn committed_for(&self, token_id: &str) -> f64 {
        self.positions
            .get(token_id)
            .map(|e| e.notional + e.reserved + e.pending_notional)
            .unwrap_or(0.0)
    }

    /// 全局 committed 暴露 = Σ (confirmed notional + reserved + pending_notional 净额)。
    fn committed_total(&self) -> f64 {
        self.positions
            .values()
            .map(|e| e.notional + e.reserved + e.pending_notional)
            .sum()
    }
}

/// 输入校验：trade_id / order_id / token_id 必须 trim 后非空。
fn validate_trade_identity(trade_id: &str, order_id: &str, token_id: &str) -> Result<(), RiskTradeError> {
    for (name, value) in [
        ("trade_id", trade_id),
        ("order_id", order_id),
        ("token_id", token_id),
    ] {
        if value.trim().is_empty() {
            return Err(RiskTradeError::InvalidInput(format!("{name} 不能为空")));
        }
    }
    Ok(())
}

/// 输入校验：qty 必须 finite>0；filled_notional 必须 finite>=0。
fn validate_trade_amounts(qty: f64, filled_notional: f64) -> Result<(), RiskTradeError> {
    if !qty.is_finite() || qty <= 0.0 {
        return Err(RiskTradeError::InvalidInput(format!(
            "qty 必须为有限正数: {qty}"
        )));
    }
    if !filled_notional.is_finite() || filled_notional < 0.0 {
        return Err(RiskTradeError::InvalidInput(format!(
            "filled_notional 必须为有限非负数: {filled_notional}"
        )));
    }
    Ok(())
}

/// 输入校验：reserve_release 若提供必须 finite>0（0/负/NaN/Inf 全部拒绝）。
fn validate_reserve_release(reserve_release: Option<f64>) -> Result<(), RiskTradeError> {
    if let Some(x) = reserve_release {
        if !x.is_finite() || x <= 0.0 {
            return Err(RiskTradeError::InvalidInput(format!(
                "reserve_release 若提供必须为有限正数: {x}"
            )));
        }
    }
    Ok(())
}

/// 浮点事实比较（仅容忍 1e-9 级舍入误差）。
fn float_close(a: f64, b: f64) -> bool {
    if a.to_bits() == b.to_bits() {
        return true;
    }
    (a - b).abs() <= RISK_FLOAT_EPS * (1.0 + a.abs().max(b.abs()))
}

/// 校验传入事实与已存 pending 一致（token/order/side/qty/filled_notional）。
fn pending_matches(
    pending: &PendingTrade,
    trade_id: &str,
    order_id: &str,
    token_id: &str,
    side: Side,
    qty: f64,
    filled_notional: f64,
) -> Result<(), RiskTradeError> {
    let mut diffs: Vec<&'static str> = Vec::new();
    if pending.trade_id != trade_id {
        diffs.push("trade_id");
    }
    if pending.order_id != order_id {
        diffs.push("order_id");
    }
    if pending.token_id != token_id {
        diffs.push("token_id");
    }
    if pending.side != side {
        diffs.push("side");
    }
    if !float_close(pending.qty, qty) {
        diffs.push("qty");
    }
    if !float_close(pending.filled_notional, filled_notional) {
        diffs.push("filled_notional");
    }
    if diffs.is_empty() {
        Ok(())
    } else {
        Err(RiskTradeError::PendingMismatch {
            trade_id: trade_id.to_string(),
            detail: format!("字段不一致 [{}]", diffs.join(", ")),
        })
    }
}

/// 从非负预留精确扣减 `requested`：仅容忍浮点舍入误差；真实缺口返回 `None`（fail-closed）。
///
/// 绝不在缺口场景下静默截断为 0，也绝不从其他订单/其他 token 的预留池挪用。
fn checked_reserve_sub(available: f64, requested: f64) -> Option<f64> {
    if !available.is_finite() || available < 0.0 || !requested.is_finite() || requested <= 0.0 {
        return None;
    }
    if requested <= available {
        let remaining = available - requested;
        return Some(if remaining > 0.0 { remaining } else { 0.0 });
    }
    // requested > available：只允许 available > 0 且差值为浮点舍入级容差；否则是真实缺口。
    let diff = requested - available;
    let tolerance = RISK_FLOAT_EPS * (1.0 + available.abs().max(requested.abs()));
    if available > 0.0 && diff <= tolerance {
        Some(0.0)
    } else {
        None
    }
}

/// 订单级预留释放方案（在 mutation 前计算完成，所有错误均在改动前返回）。
struct OrderReleasePlan {
    new_order_remaining: f64,
    new_token_reserved: f64,
}

/// 校验并计算 `order_id` 的预留释放：只允许同一 token 的 Buy 订单，且不得超额。
fn plan_order_release(
    state: &RiskState,
    order_id: &str,
    token_id: &str,
    requested: f64,
) -> Result<OrderReleasePlan, RiskTradeError> {
    let order = state.order_reserves.get(order_id).ok_or_else(|| {
        RiskTradeError::MissingOrderReserve {
            order_id: order_id.to_string(),
        }
    })?;
    if order.token_id != token_id || order.side != Side::Buy {
        return Err(RiskTradeError::StateConflict(format!(
            "订单预留归属不一致: order_id={order_id} reserve_token={} reserve_side={:?} requested_token={token_id}",
            order.token_id, order.side
        )));
    }
    let new_order_remaining = checked_reserve_sub(order.remaining_reserved, requested)
        .ok_or(RiskTradeError::InsufficientReserve {
            order_id: order_id.to_string(),
            requested,
            available: order.remaining_reserved,
        })?;
    let entry = state.positions.get(token_id).ok_or_else(|| {
        RiskTradeError::InsufficientReserve {
            order_id: order_id.to_string(),
            requested,
            available: 0.0,
        }
    })?;
    let new_token_reserved = checked_reserve_sub(entry.reserved, requested)
        .ok_or(RiskTradeError::InsufficientReserve {
            order_id: order_id.to_string(),
            requested,
            available: entry.reserved,
        })?;
    Ok(OrderReleasePlan {
        new_order_remaining,
        new_token_reserved,
    })
}

/// 在全部校验通过后应用订单级预留释放（同步减 token.reserved；订单全释放后移除条目）。
fn apply_order_release(
    state: &mut RiskState,
    order_id: &str,
    token_id: &str,
    plan: OrderReleasePlan,
) {
    if plan.new_order_remaining <= 0.0 {
        state.order_reserves.remove(order_id);
    } else if let Some(order) = state.order_reserves.get_mut(order_id) {
        order.remaining_reserved = plan.new_order_remaining;
    }
    if let Some(entry) = state.positions.get_mut(token_id) {
        entry.reserved = plan.new_token_reserved;
    }
}

/// 把 pending 占位加入 token 的 signed pending 暴露字段。
fn add_pending_to_entry(entry: &mut PositionEntry, pending: &PendingTrade) {
    entry.pending_qty += pending.signed_qty();
    entry.pending_notional += pending.signed_notional();
}

/// 从 token 的 signed pending 暴露字段精确移除该 pending 占位。
fn remove_pending_from_entry(entry: &mut PositionEntry, pending: &PendingTrade) {
    entry.pending_qty -= pending.signed_qty();
    entry.pending_notional -= pending.signed_notional();
}

/// 把 confirmed 成交应用到 confirmed `qty` / `notional`（Buy 累加；Sell 按旧语义饱和减至不低于 0）。
fn apply_confirmed_to_entry(
    entry: &mut PositionEntry,
    side: Side,
    qty: f64,
    filled_notional: f64,
) {
    match side {
        Side::Buy => {
            entry.qty += qty;
            entry.notional += filled_notional;
        }
        Side::Sell => {
            entry.qty = (entry.qty - qty).max(0.0);
            entry.notional = (entry.notional - filled_notional).max(0.0);
        }
    }
}

/// 仓位硬限制检查器
///
/// 路线图 #1: 单市场最大仓位 + 全局最大暴露
pub struct PositionLimits {
    config: RiskConfig,
    /// 单一写锁下的持仓 + pending 占位 + 订单级预留 + trade 生命周期去重状态
    state: RwLock<RiskState>,
}

impl PositionLimits {
    pub fn new(config: RiskConfig) -> Self {
        Self {
            config,
            state: RwLock::new(RiskState::default()),
        }
    }

    /// 预检：新开仓是否超限
    ///
    /// `side`: Buy = 增加暴露, Sell = 减少暴露
    /// `notional`: 名义价值 (USDC)
    ///
    /// NEX-003：committed 口径 = confirmed notional + reserved + pending_notional（signed 净额）。
    pub fn pre_check(&self, token_id: &str, side: Side, notional: f64) -> ClobResult<()> {
        let state = self.state.read().unwrap();
        let current_pos = state.committed_for(token_id);

        if matches!(side, Side::Buy) {
            // 新增仓位: 检查单市场上限
            let new_market_pos = current_pos + notional;
            if new_market_pos > self.config.max_position_per_market {
                return Err(ClobError::OrderFailed(format!(
                    "仓位硬限制: {} 市场仓位 {:.2} > 上限 {:.2} USDC",
                    token_id, new_market_pos, self.config.max_position_per_market
                )));
            }

            // 检查全局暴露（含已预留 + pending 占位净额）
            let current_global = state.committed_total();
            let new_global = current_global + notional;
            if new_global > self.config.max_global_exposure {
                return Err(ClobError::OrderFailed(format!(
                    "全局暴露限制: {:.2} > 上限 {:.2} USDC",
                    new_global, self.config.max_global_exposure
                )));
            }
        }
        Ok(())
    }

    /// 原子「检查 + 预留」（P0-008）：在单次写锁内完成仓位上限校验与
    /// notional 预留，杜绝两个并发订单同时通过检查、双双成交导致超限。
    ///
    /// - Buy：校验市场/全局上限后，把 notional 计入 `reserved`
    /// - Sell：减少暴露，无需预留（仅校验输入）
    pub fn check_and_reserve(
        &self,
        token_id: &str,
        side: Side,
        notional: f64,
    ) -> ClobResult<()> {
        validate_order_inputs(notional, notional)?;

        let mut state = self.state.write().unwrap();
        if matches!(side, Side::Buy) {
            // 先算全局 committed（含各市场 filled+reserved+pending 净额），再取当前市场 entry，避免借用冲突
            let committed_global = state.committed_total();
            let new_global = committed_global + notional;
            if new_global > self.config.max_global_exposure {
                return Err(ClobError::OrderFailed(format!(
                    "全局暴露限制: {:.2} > 上限 {:.2} USDC",
                    new_global, self.config.max_global_exposure
                )));
            }

            let entry = state.positions.entry(token_id.to_string()).or_default();
            let committed_market = entry.notional + entry.reserved + entry.pending_notional;
            let new_market = committed_market + notional;
            if new_market > self.config.max_position_per_market {
                return Err(ClobError::OrderFailed(format!(
                    "仓位硬限制: {} 市场仓位(含预留) {:.2} > 上限 {:.2} USDC",
                    token_id, new_market, self.config.max_position_per_market
                )));
            }

            entry.reserved += notional;
        }
        Ok(())
    }

    /// 释放预留（订单被拒/取消/过期，未成交时回退预留额度）。
    ///
    /// legacy 池化预留接口，保持旧行为；新路径请使用 [`Self::release_order_reserve`]。
    pub fn release_reserve(&self, token_id: &str, notional: f64) {
        if !notional.is_finite() || notional <= 0.0 {
            return;
        }
        let mut state = self.state.write().unwrap();
        if let Some(entry) = state.positions.get_mut(token_id) {
            entry.reserved = (entry.reserved - notional).max(0.0);
        }
    }

    /// 后检：更新持仓（成交后把预留额度冲抵为真实持仓）
    pub fn post_check(&self, token_id: &str, side: Side, qty: f64, notional: f64) {
        let mut state = self.state.write().unwrap();
        let entry = state.positions.entry(token_id.to_string()).or_default();
        match side {
            Side::Buy => {
                // 预留 → 成交：先冲抵 reserved，再累加 filled
                let moved = entry.reserved.min(notional);
                entry.reserved -= moved;
                entry.qty += qty;
                entry.notional += notional;
            }
            Side::Sell => {
                entry.qty = (entry.qty - qty).max(0.0);
                entry.notional = (entry.notional - notional).max(0.0);
            }
        }
    }

    /// B1 / P1-008：**订单级**成交记账（legacy 接口，保留旧行为）。
    ///
    /// 与 [`PositionLimits::post_check`] 的关键区别：预留释放按**订单 limit price**
    /// 计算（`reserve_release = limit_price × 本笔增量`），而成交暴露按**实际执行价**
    /// （`filled_notional = execution_price × 本笔增量`）计入。旧实现用执行名义去冲抵
    /// limit 预留，在 price improvement（BUY 执行价 < 限价）时留下无法回收的残余预留，
    /// 并在执行价 > 限价时过度释放。
    ///
    /// `reserve_release` 语义（冻结）：
    /// - `Some(x)`：订单身份/限价已知，从 `reserved` 释放 `x`（仅 Buy）；
    /// - `None`：订单身份或限价未知 → **保守持有预留**（不精确释放），交由
    ///   对账/reconciliation（B2）以权威信息修正；**绝不**静默按执行名义释放。
    ///
    /// Sell 不产生开仓预留，忽略 `reserve_release`。
    ///
    /// 订单归属守恒：per-token 池化 `reserved` 满足
    /// `Σ_orders release_i = Σ_orders limit_i × filled_qty_i`（每笔挂在各自 order
    /// 的限价上），因此多订单同 token、不同限价也能正确守恒。
    pub fn apply_fill_order(
        &self,
        token_id: &str,
        side: Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) {
        if !qty.is_finite() || qty <= 0.0 || !filled_notional.is_finite() || filled_notional < 0.0 {
            return;
        }
        let mut state = self.state.write().unwrap();
        let entry = state.positions.entry(token_id.to_string()).or_default();
        match side {
            Side::Buy => {
                if let Some(release) = reserve_release {
                    if release.is_finite() && release > 0.0 {
                        entry.reserved = (entry.reserved - release).max(0.0);
                    }
                }
                entry.qty += qty;
                entry.notional += filled_notional;
            }
            Side::Sell => {
                entry.qty = (entry.qty - qty).max(0.0);
                entry.notional = (entry.notional - filled_notional).max(0.0);
            }
        }
    }

    /// 当前全局暴露（已成交的 filled notional；不含 reserved / pending）。
    pub fn global_exposure(&self) -> f64 {
        self.state
            .read()
            .unwrap()
            .positions
            .values()
            .map(|e| e.notional)
            .sum()
    }

    /// R5-001 / NEX-003：全市场 committed 暴露 = filled notional + reserved + pending_notional（signed 净额）。
    ///
    /// 集中度检查的分母必须用此口径，否则并发 pending 预留/待确认占位被漏计、
    /// 组合总暴露被低估，集中度门禁（`future_total > 2 × 单市场上限`）可能
    /// 被错误跳过。与 `global_exposure()`（仅 filled，供快照展示）区分。
    pub fn committed_total(&self) -> f64 {
        self.state.read().unwrap().committed_total()
    }

    /// P0-007B：对账恢复——以远端为权威重建/删除指定市场仓位。
    ///
    /// 与 `post_check` 的增量累加不同，本方法把 `(qty, notional)` 直接覆盖为
    /// 权威值，并清空该市场的 `reserved`（可能是下线前残留的幽灵预留）与对应
    /// 订单级预留归属。`qty` 与 `notional` 均为 0 时删除该市场条目；
    /// 若该 token 仍有 MATCHED pending 占位则保留条目（qty/notional/reserved 置 0），
    /// 避免丢失未确认暴露与 pending_trades 的一致性。
    pub fn sync_position(&self, token_id: &str, qty: f64, notional: f64) {
        if !qty.is_finite() || !notional.is_finite() {
            return;
        }
        let mut state = self.state.write().unwrap();
        state.order_reserves.retain(|_, r| r.token_id != token_id);
        if qty.abs() < 1e-9 && notional.abs() < 1e-9 {
            let has_pending = state
                .positions
                .get(token_id)
                .map(|e| e.pending_qty.abs() >= 1e-9 || e.pending_notional.abs() >= 1e-9)
                .unwrap_or(false)
                || state.pending_trades.values().any(|p| p.token_id == token_id);
            if has_pending {
                let entry = state.positions.entry(token_id.to_string()).or_default();
                entry.qty = 0.0;
                entry.notional = 0.0;
                entry.reserved = 0.0;
            } else {
                state.positions.remove(token_id);
            }
        } else {
            let entry = state.positions.entry(token_id.to_string()).or_default();
            entry.qty = qty;
            entry.notional = notional.max(0.0);
            entry.reserved = 0.0;
        }
    }

    /// P1-031：重建预留额度。
    ///
    /// `sync_position` 重建仓位时会清空 `reserved`（下线前残留的幽灵预留），
    /// 但远端仍 open 的 BUY 订单（本地下单、未成交、仍在挂单）对应的 pending
    /// 预留没有随之重建，导致恢复后全局暴露检查遗漏这些 open 订单的额度。
    ///
    /// 本方法按 token 累加 `reserved`，跳过上限校验——恢复时以远端为权威，
    /// 不在恢复路径重复做下单前的上限判断（避免因顺序/权威性误拒）。
    pub fn rebuild_reserve(&self, token_id: &str, notional: f64) {
        if !notional.is_finite() || notional <= 0.0 {
            return;
        }
        let mut state = self.state.write().unwrap();
        let entry = state.positions.entry(token_id.to_string()).or_default();
        entry.reserved += notional;
    }

    /// 获取指定市场 confirmed 仓位 (quantity, notional)（不含 pending 占位）。
    pub fn market_position(&self, token_id: &str) -> Option<(f64, f64)> {
        self.state
            .read()
            .unwrap()
            .positions
            .get(token_id)
            .map(|e| (e.qty, e.notional))
    }

    /// A7 / NEX-003：单市场 committed 暴露 = filled notional + reserved + pending_notional（signed 净额）。
    ///
    /// 集中度检查的**分子**必须用此口径（与分母 `committed_total` 统一），
    /// 否则同市场 pending 预留/待确认占位被漏计入分子，集中度被低估。
    pub fn market_committed(&self, token_id: &str) -> f64 {
        self.state.read().unwrap().committed_for(token_id)
    }

    /// 返回当前所有市场的 confirmed 仓位数量快照。
    ///
    /// key: token_id
    /// value: token quantity（仅 confirmed `qty`，不含 pending 占位）
    pub fn snapshot_positions(&self) -> HashMap<String, f64> {
        self.state
            .read()
            .unwrap()
            .positions
            .iter()
            .map(|(token_id, e)| (token_id.clone(), e.qty))
            .collect()
    }

    // ========================================================================
    // NEX-003 Pass 1C：order-level 预留 + Trade 三态占位/转正/冲销
    // ========================================================================

    /// 原子「检查 + order-level 预留」：与旧 [`Self::check_and_reserve`] 相同的上限与
    /// 集中度校验（committed 计入 pending_notional 净额），成功时同时增加
    /// `positions[token].reserved` 与 `order_reserves[order_id]`。
    ///
    /// - `order_id` 已存在于 `order_reserves` → fail-closed（不重复累计）；
    /// - Buy：成功预留 `notional` 并登记订单归属；Sell：与旧语义一致不产生预留、
    ///   不登记订单归属，仅做集中度检查；
    /// - 所有失败分支在任何 mutation 前返回（不会留下半截预留）。
    pub fn check_and_reserve_order(
        &self,
        order_id: &str,
        token_id: &str,
        side: Side,
        notional: f64,
        limit_price: f64,
    ) -> ClobResult<()> {
        if order_id.trim().is_empty() {
            return Err(ClobError::OrderFailed("order_id 不能为空".into()));
        }
        if token_id.trim().is_empty() {
            return Err(ClobError::OrderFailed("token_id 不能为空".into()));
        }
        validate_order_inputs(notional, limit_price)?;

        let mut state = self.state.write().unwrap();
        if state.order_reserves.contains_key(order_id) {
            return Err(ClobError::OrderFailed(format!(
                "订单预留重复/冲突: order_id={order_id} 已存在预留"
            )));
        }

        match side {
            Side::Buy => {
                let committed_global = state.committed_total();
                let new_global = committed_global + notional;
                if new_global > self.config.max_global_exposure {
                    return Err(ClobError::OrderFailed(format!(
                        "全局暴露限制: {:.2} > 上限 {:.2} USDC",
                        new_global, self.config.max_global_exposure
                    )));
                }

                let committed_market = state.committed_for(token_id);
                let new_market = committed_market + notional;
                if new_market > self.config.max_position_per_market {
                    return Err(ClobError::OrderFailed(format!(
                        "仓位硬限制: {} 市场仓位(含预留/pending) {:.2} > 上限 {:.2} USDC",
                        token_id, new_market, self.config.max_position_per_market
                    )));
                }

                // 集中度：与旧 check_and_reserve 预留后的 prospective committed 同口径。
                if new_global > self.config.max_position_per_market * 2.0 {
                    let checker = ConcentrationChecker::new(self.config.max_concentration);
                    checker.check(new_market, new_global)?;
                }

                {
                    let entry = state.positions.entry(token_id.to_string()).or_default();
                    entry.reserved += notional;
                }
                state.order_reserves.insert(
                    order_id.to_string(),
                    OrderReserve {
                        token_id: token_id.to_string(),
                        side,
                        remaining_reserved: notional,
                    },
                );
                Ok(())
            }
            Side::Sell => {
                // 与旧 check_and_reserve 一致：Sell 不产生预留/不登记 order_reserves；
                // 仍按旧口径执行集中度检查（future_total 尚未含本单）。
                let committed_market = state.committed_for(token_id);
                let new_market = (committed_market - notional).max(0.0);
                let future_total = state.committed_total() + notional;
                if future_total > self.config.max_position_per_market * 2.0 {
                    let checker = ConcentrationChecker::new(self.config.max_concentration);
                    checker.check(new_market, future_total)?;
                }
                Ok(())
            }
        }
    }

    /// 只从指定订单的预留归属释放 `notional`，并同步减 token.reserved。
    ///
    /// - 订单不存在 / 已全释放移除 → [`RiskTradeError::MissingOrderReserve`]；
    /// - `notional` 超过该订单剩余预留或 token 池 reserved → [`RiskTradeError::InsufficientReserve`]；
    /// - 订单归属 token 不一致 / 非 Buy → [`RiskTradeError::StateConflict`]；
    /// - 全释放后移除订单条目；返回该订单释放后的剩余预留（全释放为 `0.0`）。
    /// - 所有错误分支不修改任何预留（绝不跨订单挪用、绝不 `.max(0)` 截断真实缺口）。
    pub fn release_order_reserve(
        &self,
        order_id: &str,
        token_id: &str,
        notional: f64,
    ) -> Result<f64, RiskTradeError> {
        if order_id.trim().is_empty() || token_id.trim().is_empty() {
            return Err(RiskTradeError::InvalidInput(
                "order_id/token_id 不能为空".into(),
            ));
        }
        if !notional.is_finite() || notional <= 0.0 {
            return Err(RiskTradeError::InvalidInput(format!(
                "release notional 必须为有限正数: {notional}"
            )));
        }
        let mut state = self.state.write().unwrap();
        let plan = plan_order_release(&state, order_id, token_id, notional)?;
        let remaining = plan.new_order_remaining;
        apply_order_release(&mut state, order_id, token_id, plan);
        Ok(remaining)
    }

    /// NEX-003 Pass 1C：观察 MATCHED（乐观占位，不进入 confirmed 真实账本）。
    ///
    /// - 输入校验：qty finite>0、filled_notional finite≥0、reserve_release 若 Some 必须 finite>0；
    /// - 状态去重复用 `trade_lifecycle::BoundedTradeStateMap`（每 token 一份，克隆后观察，
    ///   仅在全部校验/预留检查通过后才提交）；
    /// - Buy + `reserve_release Some(x)`：从 `order_reserves[order_id]` 精确释放 x 并同步减
    ///   token.reserved（订单缺失/归属不符/超额 → Err，不改任何状态）；None 保守持有；
    /// - Sell 忽略 reserve_release，不触碰 reserved，仅记录负向 signed pending；
    /// - 首次 MATCHED：插入 `pending_trades` 并在 token pending fields 增加 signed 占位
    ///   （Buy +qty/+filled_notional；Sell −qty/−filled_notional）→ `Applied`；
    /// - 同态重复 MATCHED：核对 pending 事实一致后 `Duplicate`；冲突 → `PendingMismatch`；
    /// - CONFIRMED 后迟到 MATCHED → `LateMatchedIgnored`（无变更）；矛盾跃迁 → `StateConflict`。
    pub fn on_trade_matched(
        &self,
        trade_id: &str,
        order_id: &str,
        token_id: &str,
        side: Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        validate_trade_identity(trade_id, order_id, token_id)?;
        validate_trade_amounts(qty, filled_notional)?;
        validate_reserve_release(reserve_release)?;

        let mut state = self.state.write().unwrap();
        let mut working_map = state
            .trade_states
            .get(token_id)
            .cloned()
            .unwrap_or_default();
        let observation = working_map
            .observe(trade_id, TradeStatus::Matched)
            .map_err(|e| RiskTradeError::StateConflict(e.to_string()))?;

        match observation {
            TradeObservation::FirstMatched => {
                if state.pending_trades.contains_key(trade_id) {
                    return Err(RiskTradeError::InternalInconsistency(format!(
                        "trade_id={trade_id} 首次观察为 MATCHED 但 pending_trades 已存在"
                    )));
                }
                let pending = PendingTrade {
                    trade_id: trade_id.to_string(),
                    order_id: order_id.to_string(),
                    token_id: token_id.to_string(),
                    side,
                    qty,
                    filled_notional,
                    reserve_release,
                };
                // 预留释放方案：仅 Buy + Some(x) 才触碰 order_reserves；Sell 忽略 release；
                // None 保守持有预留。plan 在 mutation 前完成全部校验。
                let release_plan = match (side, reserve_release) {
                    (Side::Buy, Some(x)) => Some(plan_order_release(&state, order_id, token_id, x)?),
                    _ => None,
                };

                if let Some(plan) = release_plan {
                    apply_order_release(&mut state, order_id, token_id, plan);
                }
                {
                    let entry = state.positions.entry(token_id.to_string()).or_default();
                    add_pending_to_entry(entry, &pending);
                }
                state.pending_trades.insert(trade_id.to_string(), pending);
                state.trade_states.insert(token_id.to_string(), working_map);
                Ok(TradeRiskOutcome::Applied)
            }
            TradeObservation::Duplicate(TradeStatus::Matched) => {
                let Some(pending) = state.pending_trades.get(trade_id) else {
                    return Err(RiskTradeError::InternalInconsistency(format!(
                        "trade_id={trade_id} 状态为 MATCHED(Duplicate) 但缺少 pending_trades 记录"
                    )));
                };
                pending_matches(
                    pending,
                    trade_id,
                    order_id,
                    token_id,
                    side,
                    qty,
                    filled_notional,
                )?;
                Ok(TradeRiskOutcome::Duplicate)
            }
            TradeObservation::LateMatchedIgnored => Ok(TradeRiskOutcome::LateMatchedIgnored),
            other => Err(RiskTradeError::StateConflict(format!(
                "trade_id={trade_id} 非法 MATCHED 观察结果: {other:?}"
            ))),
        }
    }

    /// NEX-003 Pass 1C：观察 CONFIRMED（pending→confirmed 转正，或首次直接 confirmed 入账）。
    ///
    /// - 若存在 pending：校验传入事实与 pending 一致（不一致 → `PendingMismatch` 不改状态），
    ///   移除 pending 并精确减去其 signed 占位，再把 qty/filled_notional 应用到 confirmed；
    ///   **不得再次释放预留**（MATCHED 时已释放），order reserve 剩余保持不变；
    /// - 若无 pending（first-seen CONFIRMED 且状态观察为 `FirstConfirmed`）：允许直接 confirmed；
    ///   Buy + `reserve_release Some(x)` 从 order reserve 精确释放（缺失/超额 → Err 不改状态），
    ///   None 保守持有；Sell 忽略 release；
    /// - 已 confirmed 同态重复 → `Duplicate`；已 failed / 矛盾跃迁 → `StateConflict`；
    /// - 状态机为 Matched→Confirmed 但缺少 pending → `InternalInconsistency`（fail-closed）。
    pub fn on_trade_confirmed(
        &self,
        trade_id: &str,
        order_id: &str,
        token_id: &str,
        side: Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        validate_trade_identity(trade_id, order_id, token_id)?;
        validate_trade_amounts(qty, filled_notional)?;
        validate_reserve_release(reserve_release)?;

        let mut state = self.state.write().unwrap();
        let mut working_map = state
            .trade_states
            .get(token_id)
            .cloned()
            .unwrap_or_default();
        let observation = working_map
            .observe(trade_id, TradeStatus::Confirmed)
            .map_err(|e| RiskTradeError::StateConflict(e.to_string()))?;

        match observation {
            TradeObservation::Duplicate(TradeStatus::Confirmed) => {
                if state.pending_trades.contains_key(trade_id) {
                    return Err(RiskTradeError::InternalInconsistency(format!(
                        "trade_id={trade_id} 状态已 CONFIRMED 但 pending_trades 仍有残留"
                    )));
                }
                Ok(TradeRiskOutcome::Duplicate)
            }
            TradeObservation::Confirmed | TradeObservation::FirstConfirmed => {
                if let Some(pending) = state.pending_trades.get(trade_id).cloned() {
                    pending_matches(
                        &pending,
                        trade_id,
                        order_id,
                        token_id,
                        side,
                        qty,
                        filled_notional,
                    )?;
                    let Some(entry) = state.positions.get_mut(token_id) else {
                        return Err(RiskTradeError::InternalInconsistency(format!(
                            "trade_id={trade_id} 存在 pending 但 token={token_id} 缺少仓位条目"
                        )));
                    };
                    remove_pending_from_entry(entry, &pending);
                    apply_confirmed_to_entry(entry, side, qty, filled_notional);
                    state.pending_trades.remove(trade_id);
                    state.trade_states.insert(token_id.to_string(), working_map);
                    Ok(TradeRiskOutcome::Applied)
                } else {
                    // 状态机显示 Matched→Confirmed 但无 pending：内部不一致，fail-closed。
                    if matches!(observation, TradeObservation::Confirmed) {
                        return Err(RiskTradeError::InternalInconsistency(format!(
                            "trade_id={trade_id} 状态由 MATCHED→CONFIRMED 但缺少 pending_trades 记录"
                        )));
                    }
                    // FirstConfirmed 且无 pending：首次直接 CONFIRMED 允许入账。
                    let release_plan = match (side, reserve_release) {
                        (Side::Buy, Some(x)) => {
                            Some(plan_order_release(&state, order_id, token_id, x)?)
                        }
                        _ => None,
                    };
                    if let Some(plan) = release_plan {
                        apply_order_release(&mut state, order_id, token_id, plan);
                    }
                    {
                        let entry = state.positions.entry(token_id.to_string()).or_default();
                        apply_confirmed_to_entry(entry, side, qty, filled_notional);
                    }
                    state.trade_states.insert(token_id.to_string(), working_map);
                    Ok(TradeRiskOutcome::Applied)
                }
            }
            other => Err(RiskTradeError::StateConflict(format!(
                "trade_id={trade_id} 非法 CONFIRMED 观察结果: {other:?}"
            ))),
        }
    }

    /// NEX-003 Pass 1C：观察 FAILED（幂等冲销 pending 占位一次，不回滚 confirmed）。
    ///
    /// - `trade_id`/`token_id` 空 → `InvalidInput`；
    /// - 已 confirmed → `StateConflict`（不冲销已确认事实，不改任何状态）；
    /// - 有 pending（`Matched→Failed` 或状态被淘汰后的 `FirstFailed`）：移除 pending 并精确
    ///   减去其 signed 占位，**不恢复已释放的 order reserve**，confirmed 不变；
    ///   返回 `Released(pending)`；
    /// - 无 pending 且 `FirstFailed`：仅登记 failed 终态 → `FailedNoop`；
    /// - 重复 FAILED → `Duplicate`；状态机为 `Matched→Failed` 但无 pending → fail-closed；
    /// - 所有错误分支在任何 mutation 前返回。
    pub fn on_trade_failed(
        &self,
        trade_id: &str,
        token_id: &str,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        if trade_id.trim().is_empty() || token_id.trim().is_empty() {
            return Err(RiskTradeError::InvalidInput(
                "trade_id/token_id 不能为空".into(),
            ));
        }

        let mut state = self.state.write().unwrap();
        let mut working_map = state
            .trade_states
            .get(token_id)
            .cloned()
            .unwrap_or_default();
        let observation = working_map
            .observe(trade_id, TradeStatus::Failed)
            .map_err(|e| RiskTradeError::StateConflict(e.to_string()))?;

        match observation {
            TradeObservation::Failed | TradeObservation::FirstFailed => {
                if let Some(pending) = state.pending_trades.get(trade_id).cloned() {
                    if pending.token_id != token_id {
                        return Err(RiskTradeError::StateConflict(format!(
                            "trade_id={trade_id} pending 归属 token={} 与传入 token={token_id} 不一致",
                            pending.token_id
                        )));
                    }
                    let Some(entry) = state.positions.get_mut(token_id) else {
                        return Err(RiskTradeError::InternalInconsistency(format!(
                            "trade_id={trade_id} 存在 pending 但 token={token_id} 缺少仓位条目"
                        )));
                    };
                    remove_pending_from_entry(entry, &pending);
                    state.pending_trades.remove(trade_id);
                    state.trade_states.insert(token_id.to_string(), working_map);
                    Ok(TradeRiskOutcome::Released(pending))
                } else if matches!(observation, TradeObservation::Failed) {
                    Err(RiskTradeError::InternalInconsistency(format!(
                        "trade_id={trade_id} 状态由 MATCHED→FAILED 但缺少 pending_trades 记录"
                    )))
                } else {
                    state.trade_states.insert(token_id.to_string(), working_map);
                    Ok(TradeRiskOutcome::FailedNoop)
                }
            }
            TradeObservation::Duplicate(TradeStatus::Failed) => {
                if state.pending_trades.contains_key(trade_id) {
                    return Err(RiskTradeError::InternalInconsistency(format!(
                        "trade_id={trade_id} 状态已 FAILED 但 pending_trades 仍有残留"
                    )));
                }
                Ok(TradeRiskOutcome::Duplicate)
            }
            other => Err(RiskTradeError::StateConflict(format!(
                "trade_id={trade_id} 非法 FAILED 观察结果: {other:?}"
            ))),
        }
    }

    /// 只读查询 pending trade 占位。
    pub fn pending_trade(&self, trade_id: &str) -> Option<PendingTrade> {
        self.state.read().unwrap().pending_trades.get(trade_id).cloned()
    }

    /// 当前 pending trade 占位数量。
    pub fn pending_trade_count(&self) -> usize {
        self.state.read().unwrap().pending_trades.len()
    }

    /// 当前全市场 pending 占位名义净额（signed：Buy 正 / Sell 负）。
    pub fn pending_exposure_total(&self) -> f64 {
        self.state
            .read()
            .unwrap()
            .positions
            .values()
            .map(|e| e.pending_notional)
            .sum()
    }

    /// 指定 token 的 pending 占位 `(pending_qty, pending_notional)`（signed）。
    pub fn market_pending_position(&self, token_id: &str) -> Option<(f64, f64)> {
        self.state
            .read()
            .unwrap()
            .positions
            .get(token_id)
            .map(|e| (e.pending_qty, e.pending_notional))
    }

    /// 只读查询订单级预留归属。
    pub fn order_reserve(&self, order_id: &str) -> Option<OrderReserve> {
        self.state.read().unwrap().order_reserves.get(order_id).cloned()
    }

    /// 只读查询订单级剩余预留额。
    pub fn order_reserved(&self, order_id: &str) -> Option<f64> {
        self.state
            .read()
            .unwrap()
            .order_reserves
            .get(order_id)
            .map(|r| r.remaining_reserved)
    }

    /// 只读查询某 token 下某 trade 的生命周期状态（状态机已观察到的状态）。
    pub fn trade_lifecycle_status(&self, token_id: &str, trade_id: &str) -> Option<TradeStatus> {
        self.state
            .read()
            .unwrap()
            .trade_states
            .get(token_id)
            .and_then(|m| m.get(trade_id))
    }
}

// ============================================================================
// TimeWindowGuard — 时间窗口风控
// ============================================================================

/// 结算时间窗口守卫
///
/// 路线图 #2: 事件结算前 2 小时自动禁止新开仓。
///
/// Polymarket 预测市场在结算前流动性急剧下降，
/// 价格可能被操纵，新开仓风险极高。
/// 此窗口内只允许平仓（Sell），禁止建仓（Buy）。
///
/// 每个市场的结算时间需要外部注入（从 Polymarket API 获取 `endTime`）。
pub struct TimeWindowGuard {
    freeze_window: Duration,
    /// {token_id: settlement_unix_timestamp}
    settlements: RwLock<HashMap<String, u64>>,
}

impl TimeWindowGuard {
    pub fn new(freeze_window: Duration) -> Self {
        Self {
            freeze_window,
            settlements: RwLock::new(HashMap::new()),
        }
    }

    /// 注册市场的结算时间
    pub fn set_settlement(&self, token_id: &str, unix_timestamp: u64) {
        self.settlements
            .write()
            .unwrap()
            .insert(token_id.to_string(), unix_timestamp);
    }

    /// 批量注册结算时间
    pub fn set_settlements(&self, map: HashMap<String, u64>) {
        let mut s = self.settlements.write().unwrap();
        s.extend(map);
    }

    /// 检查是否在结算冻结窗口内
    ///
    /// 返回 Err 表示在窗口内且是开仓方向（Buy），应拒绝。
    /// 返回 Ok 表示安全或方向是平仓（Sell）。
    pub fn pre_check(&self, token_id: &str, side: crate::types::enums::Side) -> ClobResult<()> {
        // Sell 方向（平仓）始终允许
        if matches!(side, crate::types::enums::Side::Sell) {
            return Ok(());
        }

        let settlements = self.settlements.read().unwrap();
        if let Some(&settlement_ts) = settlements.get(token_id) {
            let now = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let time_until = settlement_ts.saturating_sub(now);

            if time_until <= self.freeze_window.as_secs() {
                let mins = time_until / 60;
                return Err(ClobError::OrderFailed(format!(
                    "结算窗口保护: {} 距结算剩余 {} 分钟，禁止新开仓",
                    token_id, mins
                )));
            }
        }
        Ok(())
    }

    /// 列出即将结算的市场
    pub fn upcoming_settlements(&self) -> Vec<(String, u64)> {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let threshold = now + self.freeze_window.as_secs();
        self.settlements
            .read()
            .unwrap()
            .iter()
            .filter(|(_, &ts)| ts <= threshold)
            .map(|(tid, ts)| (tid.clone(), *ts))
            .collect()
    }
}

// ============================================================================
// DailyLossLimit — 每日亏损限制
// ============================================================================

/// 日亏损追踪与熔断
///
/// 路线图 #3: 达到阈值后自动切断交易权限。
/// 三级熔断: Warning(日志) → Restricted(禁开仓) → Halted(全部停止)
pub struct DailyLossLimit {
    warn: f64,
    limit: f64,
    halt: f64,
    /// 当日累计盈亏
    daily_pnl: RwLock<f64>,
    /// 当日峰值权益 (用于回撤计算)
    daily_peak: RwLock<f64>,
    /// 当前熔断级别
    breach_level: RwLock<BreachLevel>,
    /// 上次重置日 (YYYY-MM-DD)
    last_reset: RwLock<String>,
    /// 熔断日志
    breach_count: AtomicU64,
}

impl DailyLossLimit {
    pub fn new(config: &RiskConfig) -> Self {
        let today = date_util::today_utc();
        Self {
            warn: config.daily_loss_warn,
            limit: config.daily_loss_limit,
            halt: config.daily_loss_halt,
            daily_pnl: RwLock::new(0.0),
            daily_peak: RwLock::new(0.0),
            breach_level: RwLock::new(BreachLevel::Normal),
            last_reset: RwLock::new(today),
            breach_count: AtomicU64::new(0),
        }
    }

    /// 每日重置检测
    fn maybe_reset(&self) {
        let today = date_util::today_utc();
        let mut last = self.last_reset.write().unwrap();
        if *last != today {
            tracing::info!("risk_engine: 日亏损追踪重置 ({} → {})", *last, today);
            *self.daily_pnl.write().unwrap() = 0.0;
            *self.daily_peak.write().unwrap() = 0.0;
            *self.breach_level.write().unwrap() = BreachLevel::Normal;
            *last = today;
        }
    }

    /// 上报交易盈亏并检查熔断
    pub fn report_pnl(&self, pnl: f64) -> BreachLevel {
        self.maybe_reset();

        let mut daily = self.daily_pnl.write().unwrap();
        *daily += pnl;

        // 更新峰值
        let mut peak = self.daily_peak.write().unwrap();
        if *daily > *peak {
            *peak = *daily;
        }

        // 判断熔断级别
        let loss = -(*daily); // 负表示亏损
        let new_level = if loss >= self.halt {
            BreachLevel::Halted
        } else if loss >= self.limit {
            BreachLevel::Restricted
        } else if loss >= self.warn {
            BreachLevel::Warning
        } else {
            BreachLevel::Normal
        };

        let mut level = self.breach_level.write().unwrap();
        if new_level > *level {
            *level = new_level;
            self.breach_count.fetch_add(1, Ordering::Relaxed);
            tracing::warn!(
                "risk_engine: 日亏损触发 {} 级熔断 (loss={:.2} USDC, 阈值 warn={} limit={} halt={})",
                new_level,
                loss,
                self.warn,
                self.limit,
                self.halt,
            );
        }

        *level
    }

    /// 获取当前熔断级别
    pub fn current_level(&self) -> BreachLevel {
        *self.breach_level.read().unwrap()
    }

    /// 当前日盈亏
    pub fn daily_pnl(&self) -> f64 {
        *self.daily_pnl.read().unwrap()
    }

    /// 日最大回撤 (从峰值)
    pub fn daily_drawdown(&self) -> f64 {
        let daily = *self.daily_pnl.read().unwrap();
        let peak = *self.daily_peak.read().unwrap();
        if peak <= 0.0 {
            return 0.0;
        }
        (peak - daily) / peak
    }
}

// ============================================================================
// OracleDisputeMonitor — UMA 预言机争议监控
// ============================================================================

/// 预言机结算争议检测结果
#[derive(Debug, Clone)]
pub struct OracleStatus {
    pub token_id: String,
    /// UMA 结算价格 (0~1 for binary markets)
    pub uma_price: Option<f64>,
    /// 气象数据源推断结果 (0~1)
    pub weather_price: Option<f64>,
    /// 价格偏差
    pub deviation: Option<f64>,
    /// 是否触发预警
    pub alert: bool,
    /// 建议：是否发起争议
    pub suggest_dispute: bool,
}

/// 预言机争议监控器
///
/// 路线图 #4: UMA 结算异常时自动预警并评估是否发起争议。
///
/// Polymarket 使用 UMA Optimistic Oracle 结算二元市场。
/// 如果 UMA 返回结果与气象数据源严重不符, 本项目可发起争议
/// 以纠正结算结果——这是量化交易在 Polymarket 上的独特优势。
pub struct OracleDisputeMonitor {
    deviation_threshold: f64,
    /// 缓存的气象推断结果 {token_id: expected_outcome}
    expected_outcomes: RwLock<HashMap<String, f64>>,
    /// UMA 结算结果 {token_id: (price, timestamp)}
    uma_results: RwLock<HashMap<String, (f64, u64)>>,
}

impl OracleDisputeMonitor {
    pub fn new(deviation_threshold: f64) -> Self {
        Self {
            deviation_threshold,
            expected_outcomes: RwLock::new(HashMap::new()),
            uma_results: RwLock::new(HashMap::new()),
        }
    }

    /// 注入气象数据源的预期结果 (由 Python 策略引擎推送)
    pub fn set_expected_outcome(&self, token_id: &str, expected: f64) {
        self.expected_outcomes
            .write()
            .unwrap()
            .insert(token_id.to_string(), expected);
    }

    /// 注入 UMA 结算结果 (由链上事件或 API 获取)
    pub fn set_uma_result(&self, token_id: &str, price: f64) {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        self.uma_results
            .write()
            .unwrap()
            .insert(token_id.to_string(), (price, now));
    }

    /// 检测单个市场的预言机偏差
    pub fn check(&self, token_id: &str) -> OracleStatus {
        let outcomes = self.expected_outcomes.read().unwrap();
        let uma = self.uma_results.read().unwrap();

        let expected = outcomes.get(token_id).copied();
        let uma_price = uma.get(token_id).map(|(p, _)| *p);

        let deviation = match (expected, uma_price) {
            (Some(e), Some(u)) if u > 0.0 || e > 0.0 => Some((e - u).abs()),
            _ => None,
        };

        let alert = deviation.unwrap_or(0.0) > self.deviation_threshold;
        let suggest_dispute = alert && expected.unwrap_or(0.0).abs() > 0.02;

        if alert {
            tracing::warn!(
                "risk_engine: 预言机偏差预警 {} deviation={:.4} expected={:.4} uma={:.4} suggest_dispute={}",
                token_id,
                deviation.unwrap_or(0.0),
                expected.unwrap_or(0.0),
                uma_price.unwrap_or(0.0),
                suggest_dispute,
            );
        }

        OracleStatus {
            token_id: token_id.to_string(),
            uma_price,
            weather_price: expected,
            deviation,
            alert,
            suggest_dispute,
        }
    }

    /// 检测所有已知市场的预言机偏差
    pub fn check_all(&self) -> Vec<OracleStatus> {
        let outcomes = self.expected_outcomes.read().unwrap();
        outcomes.keys().map(|tid| self.check(tid)).collect()
    }
}

// ============================================================================
// GasFeeProtector — Gas 费保护
// ============================================================================

/// Gas 费保护器
///
/// 路线图 #5: 单笔 Gas 上限，防止极端拥堵时的高额手续费。
///
/// Polygon 上 Gas 通常 < 100 gwei，但网络拥堵时可能飙升至数千 gwei。
/// 此保护器拒绝 Gas 超过阈值的交易。
pub struct GasFeeProtector {
    max_gas_gwei: AtomicU64,
    /// 统计：拒绝次数
    rejected: AtomicU64,
}

impl GasFeeProtector {
    pub fn new(max_gas_gwei: u64) -> Self {
        Self {
            max_gas_gwei: AtomicU64::new(max_gas_gwei),
            rejected: AtomicU64::new(0),
        }
    }

    /// 检查 Gas 价格是否在安全范围内
    ///
    /// 如果超过上限，返回 Err 并记录。
    pub fn pre_check(&self, gas_gwei: u64) -> ClobResult<()> {
        let max = self.max_gas_gwei.load(Ordering::Acquire);
        if gas_gwei > max {
            self.rejected.fetch_add(1, Ordering::Relaxed);
            return Err(ClobError::OrderFailed(format!(
                "Gas 费保护: 当前 Gas {} gwei > 上限 {} gwei, 拒绝交易",
                gas_gwei, max
            )));
        }
        Ok(())
    }

    /// 更新上限（动态调整）
    pub fn set_max_gas(&self, gwei: u64) {
        self.max_gas_gwei.store(gwei, Ordering::Release);
    }

    /// 获取上限
    pub fn max_gas(&self) -> u64 {
        self.max_gas_gwei.load(Ordering::Acquire)
    }

    /// 拒绝次数
    pub fn rejected_count(&self) -> u64 {
        self.rejected.load(Ordering::Relaxed)
    }
}

// ============================================================================
// DrawdownTracker — 最大回撤追踪
// ============================================================================

/// 实时最大回撤追踪器
///
/// 补充能力: 追踪 portfolio 权益的峰值→谷值最大跌幅。
/// 当回撤超过阈值时发出告警。
pub struct DrawdownTracker {
    /// 历史最高权益
    peak_equity: RwLock<f64>,
    /// 当前最大回撤
    max_drawdown: RwLock<f64>,
    /// 告警阈值
    warn_threshold: f64,
}

impl DrawdownTracker {
    pub fn new(warn_threshold: f64) -> Self {
        Self {
            peak_equity: RwLock::new(0.0),
            max_drawdown: RwLock::new(0.0),
            warn_threshold,
        }
    }

    /// 更新权益并计算回撤
    pub fn update(&self, equity: f64) {
        let mut peak = self.peak_equity.write().unwrap();

        if equity > *peak {
            *peak = equity;
        }

        let drawdown = if *peak > 0.0 {
            (*peak - equity) / *peak
        } else {
            0.0
        };
        let mut max_dd = self.max_drawdown.write().unwrap();
        if drawdown > *max_dd {
            *max_dd = drawdown;
        }

        if drawdown > self.warn_threshold && drawdown > *max_dd {
            tracing::warn!(
                "risk_engine: 回撤告警 {:.2}% (max={:.2}%, peak={:.2})",
                drawdown * 100.0,
                *max_dd * 100.0,
                *peak,
            );
        }
    }

    pub fn current_drawdown(&self) -> f64 {
        *self.max_drawdown.read().unwrap()
    }

    pub fn peak_equity(&self) -> f64 {
        *self.peak_equity.read().unwrap()
    }
}

// ============================================================================
// ConcentrationChecker — 集中度检查
// ============================================================================

/// 单一市场集中度检查器
///
/// 补充能力: 确保没有单一市场占比超过 portfolio 的 X%
pub struct ConcentrationChecker {
    max_concentration: f64,
}

impl ConcentrationChecker {
    pub fn new(max_concentration: f64) -> Self {
        Self { max_concentration }
    }

    /// 检查单个市场是否集中度过高
    pub fn check(&self, market_exposure: f64, total_exposure: f64) -> ClobResult<()> {
        if total_exposure <= 0.0 {
            return Ok(());
        }
        let concentration = market_exposure / total_exposure;
        if concentration > self.max_concentration {
            return Err(ClobError::OrderFailed(format!(
                "集中度限制: {:.1}% > 上限 {:.1}%",
                concentration * 100.0,
                self.max_concentration * 100.0,
            )));
        }
        Ok(())
    }
}

// ============================================================================
// RiskEngine — 整合层
// ============================================================================

/// 风控引擎
///
/// 整合所有风控子模块，提供两个核心钩子：
/// - `pre_check()`: 下单前全面检查
/// - `post_check()`: 下单后更新状态
pub struct RiskEngine {
    config: RiskConfig,
    position_limits: PositionLimits,
    time_window: TimeWindowGuard,
    daily_loss: DailyLossLimit,
    oracle_monitor: OracleDisputeMonitor,
    gas_protector: GasFeeProtector,
    drawdown_tracker: DrawdownTracker,
    concentration_checker: ConcentrationChecker,
}

impl RiskEngine {
    pub fn new(config: RiskConfig) -> Self {
        // P0-009：启动即校验配置，非法配置 fail-fast
        config
            .validate()
            .expect("RiskConfig 校验失败: 风控配置非法（NaN/Inf/负值/非法比例）");

        Self {
            position_limits: PositionLimits::new(config.clone()),
            time_window: TimeWindowGuard::new(config.settlement_freeze_window),
            daily_loss: DailyLossLimit::new(&config),
            oracle_monitor: OracleDisputeMonitor::new(config.oracle_deviation_threshold),
            gas_protector: GasFeeProtector::new(config.max_gas_gwei),
            drawdown_tracker: DrawdownTracker::new(config.max_drawdown_warn),
            concentration_checker: ConcentrationChecker::new(config.max_concentration),
            config,
        }
    }

    // ========================================================================
    // 钩子 A: 下单前预检 (pre_check)
    // ========================================================================

    /// 下单前全面风控检查（只读，不预留）。
    ///
    /// 并发下单场景应使用 [`RiskEngine::check_and_reserve`]——本方法只做
    /// 只读检查，不保证并发下单下不会超限。
    pub fn pre_check(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        notional: f64,
        qty: f64,
        gas_gwei: u64,
    ) -> ClobResult<()> {
        self.check_gates(token_id, side, notional, qty, gas_gwei)?;
        self.position_limits.pre_check(token_id, side, notional)?;
        self.check_concentration(token_id, side, notional, false)?;
        Ok(())
    }

    /// 原子「检查 + 预留」（P0-008）：下单前全面风控检查 + 原子预留仓位额度。
    ///
    /// 并发下单场景唯一安全入口——两个并发订单不会同时通过仓位上限检查。
    pub fn check_and_reserve(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        notional: f64,
        qty: f64,
        gas_gwei: u64,
    ) -> ClobResult<()> {
        self.check_gates(token_id, side, notional, qty, gas_gwei)?;
        self.position_limits
            .check_and_reserve(token_id, side, notional)?;
        // P1-033①：集中度检查在「预留」之后执行，若失败须回滚刚才的预留额度，
        // 否则预留泄漏（订单不会成交，也没有后续冲抵）。
        //
        // R5-001：`already_reserved` 仅对 **Buy** 成立——Buy 在上一步已把 notional 计入
        // `reserved`（`committed_total` 已含本单）；而 **Sell 不预留**，若同样传 `true`
        // 会漏算本单 notional，使 `future_total` 偏小，集中度门禁（`> 2 × 单市场上限`）
        // 与比率检查被低估，与 `pre_check(.., false)` 口径不一致。
        let already_reserved = matches!(side, crate::types::enums::Side::Buy);
        if let Err(e) = self.check_concentration(token_id, side, notional, already_reserved) {
            // 仅 Buy 会预留（Sell 不预留；对 Sell 调用 release 会误扣其他 pending 预留）。
            if matches!(side, crate::types::enums::Side::Buy) {
                self.position_limits.release_reserve(token_id, notional);
            }
            return Err(e);
        }
        Ok(())
    }

    /// 释放预留额度（订单被拒/取消/过期）。
    pub fn release_reserve(&self, token_id: &str, notional: f64) {
        self.position_limits.release_reserve(token_id, notional);
    }

    /// P1-031：重建预留额度（对账恢复后，远端仍 open 的 BUY 订单需重建 pending 预留）。
    pub fn rebuild_reserve(&self, token_id: &str, notional: f64) {
        self.position_limits.rebuild_reserve(token_id, notional);
    }

    // ========================================================================
    // NEX-003 Pass 1C：order-level 预留 + Trade 三态风控（供 Stage 2 接线）
    // ========================================================================

    /// 原子「检查 + order-level 预留」（新路径入口，保留旧 [`Self::check_and_reserve`] 行为）。
    ///
    /// 与旧入口相同：输入校验 → 熔断 → Gas → 时间窗口 → 单市场上限 / 全局暴露上限 /
    /// 集中度检查（committed 口径均计入 pending_notional signed 净额）；成功时在
    /// 同一把写锁内同时增加 token `reserved` 与 `order_reserves[order_id]`。
    /// 重复 `order_id`、上限/集中度/门槛失败均 fail-closed 且不产生任何预留。
    pub fn check_and_reserve_order(
        &self,
        order_id: &str,
        token_id: &str,
        side: Side,
        notional: f64,
        limit_price: f64,
        gas_gwei: u64,
    ) -> ClobResult<()> {
        if order_id.trim().is_empty() {
            return Err(ClobError::OrderFailed("order_id 不能为空".into()));
        }
        if token_id.trim().is_empty() {
            return Err(ClobError::OrderFailed("token_id 不能为空".into()));
        }
        // check_gates 校验 notional 与 limit_price 均为 finite>0，并检查熔断/Gas/时间窗口。
        self.check_gates(token_id, side, notional, limit_price, gas_gwei)?;
        self.position_limits
            .check_and_reserve_order(order_id, token_id, side, notional, limit_price)
    }

    /// 只从指定订单的预留归属释放 notional（新路径；旧 [`Self::release_reserve`] 保持 legacy）。
    ///
    /// 订单不存在/超额/归属不符均 fail-closed 返回 [`RiskTradeError`]，不跨订单挪用；
    /// 返回该订单释放后的剩余预留（全释放为 `0.0`，并移除订单条目）。
    pub fn release_order_reserve(
        &self,
        order_id: &str,
        token_id: &str,
        notional: f64,
    ) -> Result<f64, RiskTradeError> {
        self.position_limits
            .release_order_reserve(order_id, token_id, notional)
    }

    /// NEX-003 Pass 1C：MATCHED 乐观占位（不进入 confirmed 账本/已实现 PnL）。
    ///
    /// 语义详见 [`PositionLimits::on_trade_matched`]：
    /// - Buy + reserve_release Some(x) 精确从该 order 预留释放 x（禁止 `.max(0)`/跨订单挪用）；
    /// - None 保守持有预留；Sell 忽略 reserve_release、不触碰 reserved；
    /// - 首次 MATCHED → `Applied`；同态重复 → `Duplicate`；CONFIRMED 后迟到 → `LateMatchedIgnored`；
    /// - 冲突/非法输入/预留缺口全部 fail-closed 返回 Err 且不修改状态。
    pub fn on_trade_matched(
        &self,
        trade_id: &str,
        order_id: &str,
        token_id: &str,
        side: Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        self.position_limits.on_trade_matched(
            trade_id,
            order_id,
            token_id,
            side,
            qty,
            filled_notional,
            reserve_release,
        )
    }

    /// NEX-003 Pass 1C：CONFIRMED 转正（pending→confirmed）或首次直接 confirmed 入账。
    ///
    /// 语义详见 [`PositionLimits::on_trade_confirmed`]：有 pending 时先核对事实一致后
    /// 在同一写锁内移除 pending 并写入 confirmed（不再释放预留，committed 守恒）；
    /// 无 pending 的 FirstConfirmed 允许直接入账（Buy Some(release) 需精确释放 order reserve）。
    pub fn on_trade_confirmed(
        &self,
        trade_id: &str,
        order_id: &str,
        token_id: &str,
        side: Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        self.position_limits.on_trade_confirmed(
            trade_id,
            order_id,
            token_id,
            side,
            qty,
            filled_notional,
            reserve_release,
        )
    }

    /// NEX-003 Pass 1C：FAILED 幂等冲销 pending 占位一次（不冲销 confirmed、不恢复预留）。
    ///
    /// 语义详见 [`PositionLimits::on_trade_failed`]。
    pub fn on_trade_failed(
        &self,
        trade_id: &str,
        token_id: &str,
    ) -> Result<TradeRiskOutcome, RiskTradeError> {
        self.position_limits.on_trade_failed(trade_id, token_id)
    }

    /// 只读查询 pending trade 占位。
    pub fn pending_trade(&self, trade_id: &str) -> Option<PendingTrade> {
        self.position_limits.pending_trade(trade_id)
    }

    /// 当前 pending trade 占位数量。
    pub fn pending_trade_count(&self) -> usize {
        self.position_limits.pending_trade_count()
    }

    /// 当前全市场 pending 占位名义净额（signed：Buy 正 / Sell 负）。
    pub fn pending_exposure_total(&self) -> f64 {
        self.position_limits.pending_exposure_total()
    }

    /// 指定 token 的 pending 占位 `(pending_qty, pending_notional)`（signed）。
    pub fn market_pending_position(&self, token_id: &str) -> Option<(f64, f64)> {
        self.position_limits.market_pending_position(token_id)
    }

    /// 只读查询订单级预留归属。
    pub fn order_reserve(&self, order_id: &str) -> Option<OrderReserve> {
        self.position_limits.order_reserve(order_id)
    }

    /// 只读查询订单级剩余预留额。
    pub fn order_reserved(&self, order_id: &str) -> Option<f64> {
        self.position_limits.order_reserved(order_id)
    }

    /// 只读查询某 token 下某 trade 的生命周期状态。
    pub fn trade_lifecycle_status(&self, token_id: &str, trade_id: &str) -> Option<TradeStatus> {
        self.position_limits
            .trade_lifecycle_status(token_id, trade_id)
    }

    /// 公共门槛检查：输入校验 → 熔断 → Gas → 时间窗口。
    fn check_gates(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        notional: f64,
        qty: f64,
        gas_gwei: u64,
    ) -> ClobResult<()> {
        // 0. P0-009 输入校验（NaN/Inf/负值全拒）
        validate_order_inputs(notional, qty)?;

        // 1. 熔断检查 (最高优先级)
        let level = self.daily_loss.current_level();
        match level {
            BreachLevel::Halted => {
                return Err(ClobError::OrderFailed(
                    "风控熔断: 日亏损触及 HALT 阈值，全部交易暂停".to_string(),
                ));
            }
            BreachLevel::Restricted => {
                // Restricted 只允许平仓
                if matches!(side, crate::types::enums::Side::Buy) {
                    return Err(ClobError::OrderFailed(
                        "风控限制: 日亏损触及 LIMIT 阈值，仅允许平仓".to_string(),
                    ));
                }
            }
            BreachLevel::Warning => {
                tracing::warn!("risk_engine: 日亏损达到 WARNING 级别，继续交易但需关注");
            }
            BreachLevel::Normal => {}
        }

        // 2. Gas 费检查
        self.gas_protector.pre_check(gas_gwei)?;

        // 3. 时间窗口检查 (结算前 2h)
        self.time_window.pre_check(token_id, side)?;

        Ok(())
    }

    /// 集中度检查 (仅在总暴露 > 2 倍单市场上限时生效，避免空仓第一笔被拦截)。
    ///
    /// R5-001 / NEX-003：分母统一采用 committed 口径（filled + reserved + pending_notional signed 净额），杜绝
    /// 并发 pending 预留/待确认占位漏计导致的暴露低估。`already_reserved` 表明本单 notional
    /// 是否已写入 `reserved`：
    /// - `check_and_reserve` 在预留之后调用 → `true`，本单已含在 committed 中，不再重复加；
    /// - `pre_check` 在预留之前调用 → `false`，本单尚未计入，需补 notional。
    ///
    /// 两者得到同一个「下单后的 prospective committed total」，禁止混用口径。
    fn check_concentration(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        notional: f64,
        already_reserved: bool,
    ) -> ClobResult<()> {
        // A7 / NEX-003：分子改用 committed（filled + reserved + pending_notional signed 净额），
        // 与分母 committed_total 统一口径。
        // `already_reserved=true` 表示本单 notional 已进入 reserved（Buy 预留后调用），
        // 此时不得再重复加 notional。
        let market_committed = self.position_limits.market_committed(token_id);
        let new_market = match side {
            crate::types::enums::Side::Buy => {
                if already_reserved {
                    market_committed
                } else {
                    market_committed + notional
                }
            }
            crate::types::enums::Side::Sell => (market_committed - notional).max(0.0),
        };
        let committed = self.position_limits.committed_total();
        let future_total = if already_reserved {
            committed
        } else {
            committed + notional
        };
        // 仅当 portfolio 已经有一定规模时才检查集中度
        if future_total > self.config.max_position_per_market * 2.0 {
            self.concentration_checker.check(new_market, future_total)?;
        }
        Ok(())
    }

    // ========================================================================
    // 钩子 B: 下单后更新 (post_check)
    // ========================================================================

    /// 下单后更新风控状态
    ///
    /// `pnl`: 此笔交易的盈亏（正=盈利，负=亏损）
    #[deprecated(
        note = "Do not call in fill/settlement path; duplicates position updates with on_fill. Use report_pnl for PnL-only wiring (M1 / P0-RISK-001)."
    )]
    pub fn post_check(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        qty: f64,
        notional: f64,
        pnl: f64,
        equity: f64,
    ) {
        // 更新持仓
        self.position_limits
            .post_check(token_id, side, qty, notional);

        // 更新日盈亏和熔断
        let level = self.daily_loss.report_pnl(pnl);
        if level >= BreachLevel::Restricted {
            tracing::warn!(
                "risk_engine: 触发熔断 level={} pnl={:.2} daily={:.2}",
                level,
                pnl,
                self.daily_loss.daily_pnl(),
            );
        }

        // 更新回撤
        self.drawdown_tracker.update(equity);
    }

    /// M1 / P0-RISK-001：结算路径上报已实现盈亏并触发日亏熔断检查。
    ///
    /// 纯接线转发 [`DailyLossLimit::report_pnl`]——不更新仓位、不更新回撤。
    /// 调用方（service 适配层）负责：权威 `pnl_delta` 来源、同 UTC 日校验与幂等。
    pub fn report_pnl(&self, pnl: f64) -> BreachLevel {
        self.daily_loss.report_pnl(pnl)
    }

    /// M1 / P0-RISK-001：当日累计盈亏读取接口（供投影同步）。
    pub fn daily_pnl(&self) -> f64 {
        self.daily_loss.daily_pnl()
    }

    /// M1 / P0-RISK-001：当前熔断级别读取接口（供投影同步）。
    pub fn daily_breach_level(&self) -> BreachLevel {
        self.daily_loss.current_level()
    }
    // ========================================================================
    // 钩子 C: 真实成交后更新持仓
    // ========================================================================
    /// 真实成交后更新 RiskEngine 的仓位暴露。
    ///
    /// 与 post_check() 不同：
    /// - 只更新 PositionLimits
    /// - 不修改日 PnL
    /// - 不修改 Equity / Drawdown
    ///
    /// 用于实时成交路径，避免在缺少可靠 PnL / Equity 数据时
    /// 错误污染风控状态。
    ///
    /// B1 / P1-008：`filled_notional` 为**实际执行价**计入的成交暴露；
    /// `reserve_release` 为**订单限价**计算的预留释放额（`None` = 身份/限价未知，
    /// 保守持有预留）。调用方（service 适配层）负责解析订单身份与限价。
    pub fn on_fill(
        &self,
        token_id: &str,
        side: crate::types::enums::Side,
        qty: f64,
        filled_notional: f64,
        reserve_release: Option<f64>,
    ) {
        self.position_limits
            .apply_fill_order(token_id, side, qty, filled_notional, reserve_release);
    }

    /// B1 / NEX-003：暴露当前全市场 committed（filled notional + reserved + pending_notional signed 净额）口径，
    /// 供成交/对账链路与测试断言预留释放/转正/冲销是否精确。
    pub fn committed_total(&self) -> f64 {
        self.position_limits.committed_total()
    }

    /// 当前全局 confirmed filled 暴露（不含 reserved / pending；既有快照口径）。
    pub fn global_exposure(&self) -> f64 {
        self.position_limits.global_exposure()
    }

    /// 指定 token 的 confirmed 仓位 `(qty, notional)`（不含 pending 占位）。
    pub fn market_position(&self, token_id: &str) -> Option<(f64, f64)> {
        self.position_limits.market_position(token_id)
    }

    /// 指定 token 的 committed 暴露（filled notional + reserved + pending_notional signed 净额）。
    pub fn market_committed(&self, token_id: &str) -> f64 {
        self.position_limits.market_committed(token_id)
    }

    /// P0-007B：对账恢复——以远端为权威重建指定市场仓位。
    ///
    /// 用于 StateSync 恢复计划（`RebuildPosition`），直接覆盖仓位并清空残留预留。
    pub fn sync_position(&self, token_id: &str, qty: f64, notional: f64) {
        self.position_limits.sync_position(token_id, qty, notional);
    }

    /// 当前所有市场的仓位数量快照（token_id → quantity）。
    pub fn snapshot_positions(&self) -> HashMap<String, f64> {
        self.position_limits.snapshot_positions()
    }
    // ========================================================================
    // 辅助方法
    // ========================================================================

    /// 设置市场结算时间
    pub fn set_settlement(&self, token_id: &str, unix_ts: u64) {
        self.time_window.set_settlement(token_id, unix_ts);
    }

    /// 批量设置结算时间
    pub fn set_settlements(&self, settlements: HashMap<String, u64>) {
        self.time_window.set_settlements(settlements);
    }

    /// 注入气象预期结果 (由 Python 策略引擎推送)
    pub fn set_expected_outcome(&self, token_id: &str, expected: f64) {
        self.oracle_monitor.set_expected_outcome(token_id, expected);
    }

    /// 注入 UMA 结算结果
    pub fn set_uma_result(&self, token_id: &str, price: f64) {
        self.oracle_monitor.set_uma_result(token_id, price);
    }

    /// 检测预言机偏差
    pub fn check_oracle(&self, token_id: &str) -> OracleStatus {
        self.oracle_monitor.check(token_id)
    }

    /// 检查所有市场的预言机偏差
    pub fn check_oracle_all(&self) -> Vec<OracleStatus> {
        self.oracle_monitor.check_all()
    }

    /// 更新 Gas 上限
    pub fn set_max_gas(&self, gwei: u64) {
        self.gas_protector.set_max_gas(gwei);
    }

    /// 完整风控状态摘要
    pub fn snapshot(&self) -> RiskSnapshot {
        RiskSnapshot {
            breach_level: self.daily_loss.current_level(),
            daily_pnl: self.daily_loss.daily_pnl(),
            daily_drawdown: self.daily_loss.daily_drawdown(),
            global_exposure: self.position_limits.global_exposure(),
            max_drawdown: self.drawdown_tracker.current_drawdown(),
            peak_equity: self.drawdown_tracker.peak_equity(),
            gas_rejected: self.gas_protector.rejected_count(),
            upcoming_settlements: self.time_window.upcoming_settlements(),
            oracle_alerts: self
                .oracle_monitor
                .check_all()
                .into_iter()
                .filter(|s| s.alert)
                .count(),
        }
    }
}

/// 风控状态快照
#[derive(Debug, Clone)]
pub struct RiskSnapshot {
    pub breach_level: BreachLevel,
    pub daily_pnl: f64,
    pub daily_drawdown: f64,
    pub global_exposure: f64,
    pub max_drawdown: f64,
    pub peak_equity: f64,
    pub gas_rejected: u64,
    pub upcoming_settlements: Vec<(String, u64)>,
    pub oracle_alerts: usize,
}

// ============================================================================
// chrono dependency check — use a minimal date helper
// ============================================================================

mod date_util {
    use std::time::{SystemTime, UNIX_EPOCH};

    /// Returns today's date as "YYYY-MM-DD" string (UTC)
    pub fn today_utc() -> String {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let days = secs / 86400;
        // Days since 1970-01-01
        let (y, m, d) = civil_from_days(days as i64 + 719468);
        format!("{:04}-{:02}-{:02}", y, m, d)
    }

    fn civil_from_days(days: i64) -> (i64, u32, u32) {
        let z = days + 719468;
        let era = if z >= 0 { z } else { z - 146096 } / 146097;
        let doe = (z - era * 146097) as u32;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        (y + (m as i64 <= 2) as i64, m, d)
    }
}

// ============================================================================
// 测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::enums::Side;

    fn make_engine() -> RiskEngine {
        RiskEngine::new(RiskConfig::default())
    }

    // ========== PositionLimits ==========

    #[test]
    #[allow(deprecated)] // post_check 仅测试保留：验证旧「下单后」钩子的仓位语义（M1 起 fill/settlement 路径禁用）
    fn test_position_limit_per_market() {
        let engine = make_engine();
        // 开仓 400 USDC (上限 500)
        assert!(engine
            .pre_check("market-1", Side::Buy, 400.0, 400.0, 50)
            .is_ok());
        engine.post_check("market-1", Side::Buy, 400.0, 400.0, 0.0, 10000.0);
        // 再开 200 → 600 > 500 上限
        assert!(engine
            .pre_check("market-1", Side::Buy, 200.0, 200.0, 50)
            .is_err());
    }

    #[test]
    #[allow(deprecated)] // post_check 仅测试保留（M1 起 fill/settlement 路径禁用）
    fn test_position_limit_global() {
        let cfg = RiskConfig {
            max_position_per_market: 10000.0, // 放宽单市场限制
            max_global_exposure: 1000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        assert!(engine.pre_check("m1", Side::Buy, 600.0, 600.0, 50).is_ok());
        engine.post_check("m1", Side::Buy, 600.0, 600.0, 0.0, 10000.0);
        assert!(engine.pre_check("m2", Side::Buy, 500.0, 500.0, 50).is_err()); // 600+500 > 1000
    }

    #[test]
    #[allow(deprecated)] // post_check 仅测试保留（M1 起 fill/settlement 路径禁用）
    fn test_sell_reduces_exposure() {
        let engine = make_engine();
        engine.post_check("m1", Side::Buy, 400.0, 400.0, 0.0, 10000.0);
        // Sell 应该始终通过
        assert!(engine.pre_check("m1", Side::Sell, 100.0, 100.0, 50).is_ok());
    }

    // ========== TimeWindowGuard ==========

    #[test]
    fn test_settlement_freeze_new_buy() {
        let guard = TimeWindowGuard::new(Duration::from_secs(3600)); // 1h
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        // 30 分钟后结算 → 在冻结窗口内
        guard.set_settlement("near", now + 1800);
        assert!(guard.pre_check("near", Side::Buy).is_err());
    }

    #[test]
    fn test_settlement_freeze_sell_ok() {
        let guard = TimeWindowGuard::new(Duration::from_secs(3600));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        guard.set_settlement("near", now + 600); // 10 分钟后结算
                                                 // Sell 始终允许
        assert!(guard.pre_check("near", Side::Sell).is_ok());
    }

    #[test]
    fn test_settlement_far_future_ok() {
        let guard = TimeWindowGuard::new(Duration::from_secs(3600));
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs();
        guard.set_settlement("far", now + 86400 * 7); // 7 天后
        assert!(guard.pre_check("far", Side::Buy).is_ok());
    }

    // ========== DailyLossLimit ==========

    #[test]
    fn test_daily_loss_normal() {
        let cfg = RiskConfig::default();
        let dll = DailyLossLimit::new(&cfg);
        let level = dll.report_pnl(-50.0); // 亏 50
        assert_eq!(level, BreachLevel::Normal);
    }

    #[test]
    fn test_daily_loss_warning() {
        let cfg = RiskConfig {
            daily_loss_warn: 50.0,
            ..Default::default()
        };
        let dll = DailyLossLimit::new(&cfg);
        let level = dll.report_pnl(-75.0);
        assert_eq!(level, BreachLevel::Warning);
    }

    #[test]
    fn test_daily_loss_halted() {
        let cfg = RiskConfig {
            daily_loss_halt: 100.0,
            ..Default::default()
        };
        let dll = DailyLossLimit::new(&cfg);
        let level = dll.report_pnl(-150.0);
        assert_eq!(level, BreachLevel::Halted);
    }

    #[test]
    fn test_daily_loss_progression() {
        let cfg = RiskConfig {
            daily_loss_warn: 50.0,
            daily_loss_limit: 150.0,
            daily_loss_halt: 300.0,
            ..Default::default()
        };
        let dll = DailyLossLimit::new(&cfg);
        assert_eq!(dll.report_pnl(-60.0), BreachLevel::Warning);
        assert_eq!(dll.report_pnl(-100.0), BreachLevel::Restricted);
        assert_eq!(dll.report_pnl(-200.0), BreachLevel::Halted);
    }

    // ========== GasFeeProtector ==========

    #[test]
    fn test_gas_ok() {
        let gp = GasFeeProtector::new(500);
        assert!(gp.pre_check(100).is_ok());
    }

    #[test]
    fn test_gas_blocked() {
        let gp = GasFeeProtector::new(500);
        assert!(gp.pre_check(800).is_err());
        assert_eq!(gp.rejected_count(), 1);
    }

    // ========== DrawdownTracker ==========

    #[test]
    fn test_drawdown_tracking() {
        let dt = DrawdownTracker::new(0.05);
        dt.update(10000.0); // peak=10000
        dt.update(9500.0); // dd=5%
        dt.update(9000.0); // dd=10%
        dt.update(10500.0); // new peak
        let dd = dt.current_drawdown();
        assert!(dd >= 0.05);
    }

    // ========== ConcentrationChecker ==========

    #[test]
    fn test_concentration_ok() {
        let cc = ConcentrationChecker::new(0.5);
        assert!(cc.check(400.0, 1000.0).is_ok()); // 40%
    }

    #[test]
    fn test_concentration_blocked() {
        let cc = ConcentrationChecker::new(0.3);
        assert!(cc.check(400.0, 1000.0).is_err()); // 40% > 30%
    }

    // ========== RiskEngine 集成 ==========

    #[test]
    fn test_engine_pre_check_all_pass() {
        let cfg = RiskConfig {
            max_position_per_market: 10000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        assert!(engine.pre_check("t", Side::Buy, 100.0, 100.0, 50).is_ok());
    }

    #[test]
    #[allow(deprecated)] // post_check 仅测试保留（M1 起 fill/settlement 路径禁用）
    fn test_engine_pre_check_halted() {
        let cfg = RiskConfig {
            daily_loss_halt: 1.0, // 极低阈值，一亏就熔断
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        engine.post_check("t", Side::Buy, 100.0, 100.0, -50.0, 10000.0);
        assert!(engine.pre_check("t", Side::Buy, 100.0, 100.0, 50).is_err());
    }

    /// M1 / P0-RISK-001：`report_pnl` 纯接线转发（不加仓、不改回撤），
    /// `daily_pnl()` / `daily_breach_level()` 读取接口一致。
    #[test]
    fn test_report_pnl_forwards_to_daily_loss() {
        let cfg = RiskConfig {
            daily_loss_warn: 1.0,
            daily_loss_limit: 5.0,
            daily_loss_halt: 10.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        assert_eq!(engine.report_pnl(-3.0), BreachLevel::Warning);
        assert!((engine.daily_pnl() + 3.0).abs() < 1e-9);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Warning);

        assert_eq!(engine.report_pnl(-4.0), BreachLevel::Restricted); // 累计 -7
        assert!((engine.daily_pnl() + 7.0).abs() < 1e-9);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Restricted);

        assert_eq!(engine.report_pnl(-5.0), BreachLevel::Halted); // 累计 -12
        assert_eq!(engine.daily_breach_level(), BreachLevel::Halted);

        // 日内单调升级：盈利回补不降级
        assert_eq!(engine.report_pnl(100.0), BreachLevel::Halted);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Halted);
    }

    #[test]
    fn test_engine_snapshot() {
        let engine = make_engine();
        let snap = engine.snapshot();
        assert_eq!(snap.breach_level, BreachLevel::Normal);
        assert_eq!(snap.daily_pnl, 0.0);
    }

    #[test]
    fn test_oracle_status() {
        let engine = make_engine();
        engine.set_expected_outcome("t-1", 0.52);
        engine.set_uma_result("t-1", 0.50);
        let status = engine.check_oracle("t-1");
        assert!(!status.alert); // 0.02 偏差 < 0.05 阈值

        engine.set_uma_result("t-1", 0.40);
        let status2 = engine.check_oracle("t-1");
        assert!(status2.alert); // 0.12 > 0.05
        assert!(status2.suggest_dispute); // 大偏差 + expected > 0.02
    }

    #[test]
    fn test_date_util_today_format() {
        let today = date_util::today_utc();
        assert_eq!(today.len(), 10);
        assert!(today.chars().nth(4) == Some('-'));
        assert!(today.chars().nth(7) == Some('-'));
    }

    // ========== P0-009：输入校验（NaN/Inf/负值全拒） ==========

    #[test]
    fn test_reject_nan_notional() {
        let engine = make_engine();
        assert!(engine
            .check_and_reserve("t", Side::Buy, f64::NAN, 1.0, 50)
            .is_err());
        assert!(engine.pre_check("t", Side::Buy, f64::NAN, 1.0, 50).is_err());
    }

    #[test]
    fn test_reject_inf_notional() {
        let engine = make_engine();
        assert!(engine
            .check_and_reserve("t", Side::Buy, f64::INFINITY, 1.0, 50)
            .is_err());
    }

    #[test]
    fn test_reject_negative_notional() {
        let engine = make_engine();
        assert!(engine
            .check_and_reserve("t", Side::Buy, -100.0, 1.0, 50)
            .is_err());
    }

    #[test]
    fn test_reject_zero_or_negative_qty() {
        let engine = make_engine();
        assert!(engine
            .check_and_reserve("t", Side::Buy, 100.0, 0.0, 50)
            .is_err());
        assert!(engine
            .check_and_reserve("t", Side::Buy, 100.0, -1.0, 50)
            .is_err());
    }

    #[test]
    fn test_risk_config_validate_invalid() {
        let cfg = RiskConfig {
            max_position_per_market: f64::NAN,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let cfg2 = RiskConfig {
            max_global_exposure: -1.0,
            ..Default::default()
        };
        assert!(cfg2.validate().is_err());

        let cfg3 = RiskConfig {
            max_concentration: 1.5, // > 1
            ..Default::default()
        };
        assert!(cfg3.validate().is_err());

        assert!(RiskConfig::default().validate().is_ok());
    }

    // ========== P0-008：check-and-reserve 原子 ==========

    #[test]
    fn test_check_and_reserve_blocks_second_order() {
        let engine = make_engine();
        // 第一笔预留 400（上限 500）
        assert!(engine
            .check_and_reserve("m", Side::Buy, 400.0, 400.0, 50)
            .is_ok());
        // 第二笔 200 → 400 + 200 = 600 > 500，被拒
        assert!(engine
            .check_and_reserve("m", Side::Buy, 200.0, 200.0, 50)
            .is_err());
    }

    #[test]
    fn test_check_and_reserve_global_limit() {
        let cfg = RiskConfig {
            max_position_per_market: 10000.0,
            max_global_exposure: 1000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        assert!(engine
            .check_and_reserve("m1", Side::Buy, 600.0, 600.0, 50)
            .is_ok());
        // 600 已预留，再 500 → 1100 > 1000
        assert!(engine
            .check_and_reserve("m2", Side::Buy, 500.0, 500.0, 50)
            .is_err());
    }

    #[test]
    fn test_on_fill_converts_reserve_to_filled() {
        let engine = make_engine();
        engine
            .check_and_reserve("m", Side::Buy, 400.0, 400.0, 50)
            .unwrap();
        // 成交路径：预留 → 成交（限价 1.0 × 400 = 释放 400）
        engine.on_fill("m", Side::Buy, 400.0, 400.0, Some(400.0));
        // 成交后 global_exposure = 400（预留已冲抵）
        assert_eq!(engine.snapshot().global_exposure, 400.0);
    }

    #[test]
    fn test_release_reserve_frees_capacity() {
        let engine = make_engine();
        engine
            .check_and_reserve("m", Side::Buy, 400.0, 400.0, 50)
            .unwrap();
        // 释放预留
        engine.release_reserve("m", 400.0);
        // 现在又能再预留 400
        assert!(engine
            .check_and_reserve("m", Side::Buy, 400.0, 400.0, 50)
            .is_ok());
    }

    /// P1-033①：集中度检查失败后回滚预留，不泄漏。
    ///
    /// 集中度检查在 `position_limits.check_and_reserve`（已预留）之后执行，失败时必须
    /// 回滚，否则该市场 reserved 泄漏，后续下单被误拒。
    #[test]
    fn test_check_and_reserve_concentration_failure_rolls_back() {
        let cfg = RiskConfig {
            max_position_per_market: 1000.0,
            max_global_exposure: 10000.0,
            max_concentration: 0.3, // 30%
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // 另一市场已持仓 2000（全局 filled = 2000）
        engine.on_fill("other", Side::Buy, 2000.0, 2000.0, None);

        // 集中度失败：new_market=900, future_total=2900 → 900/2900 ≈ 31% > 30%
        assert!(engine
            .check_and_reserve("t", Side::Buy, 900.0, 900.0, 50)
            .is_err());

        // 关键断言：回滚后 reserved("t") 应为 0。
        // 若泄漏 900，则下面 500 会让 market = 900 + 500 = 1400 > 1000 → Err；
        // 回滚成功则 market = 0 + 500 = 500 ≤ 1000，且 concentration 500/2500=20% 不触发 → Ok。
        assert!(engine
            .check_and_reserve("t", Side::Buy, 500.0, 500.0, 50)
            .is_ok());
    }

    /// R5-001：集中度检查分母必须计入 pending 预留（`committed_total`）。
    ///
    /// 旧实现分母用 `global_exposure()`（仅 filled），并发 pending 预留被漏计，
    /// 组合暴露被低估，集中度门禁（`future_total > 2 × 单市场上限`）可能被错误跳过。
    #[test]
    fn test_concentration_counts_pending_reserves() {
        let cfg = RiskConfig {
            max_position_per_market: 5000.0,
            max_global_exposure: 100_000.0,
            max_concentration: 0.4,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // 两笔 pending 预留（未成交），合计 6000：只计入 committed_total，
        // 不计入 global_exposure（filled 暴露仍为 0）。
        engine
            .check_and_reserve("a1", Side::Buy, 3000.0, 3000.0, 50)
            .unwrap();
        engine
            .check_and_reserve("a2", Side::Buy, 3000.0, 3000.0, 50)
            .unwrap();
        assert_eq!(engine.snapshot().global_exposure, 0.0);
        assert_eq!(engine.position_limits.committed_total(), 6000.0);

        // 下单 B：committed 将达 10500 > 2 × 5000，new_market = 4500，
        // 4500 / 10500 ≈ 42.9% > 40% → 必须拒绝。
        // 若分母漏计 pending（旧口径 future_total = 0 + 4500 = 4500 未过门禁），
        // 集中度检查被跳过、此单会被错误放行。
        assert!(engine
            .check_and_reserve("b", Side::Buy, 4500.0, 4500.0, 50)
            .is_err());
    }

    /// A7：集中度**分子**必须计入同 token 的 pending reserve（committed 口径）。
    ///
    /// 旧实现分子用 `market_position()`（仅 filled）→ 同 token pending 预留被漏计，
    /// 集中度被低估而错误放行。
    #[test]
    fn test_a7_concentration_numerator_counts_pending_reserve() {
        let cfg = RiskConfig {
            max_position_per_market: 10_000.0,
            max_global_exposure: 1_000_000.0,
            max_concentration: 0.3,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // 另一市场 X 已成交 21000（> 2×max 以触发集中度门禁）
        engine.on_fill("X", Side::Buy, 21000.0, 21000.0, None);
        // 同 token "t" 已有 pending 预留 7500（filled=0）
        engine
            .check_and_reserve("t", Side::Buy, 7500.0, 7500.0, 0)
            .unwrap();

        // 再下 Buy 2000：position limit PASS（t committed 9500 ≤ 10000）、
        // global PASS；A7 分子 = market_committed(t) = 9500 → 9500/30500 ≈ 31.2% > 30% → 拒。
        // 旧（filled-only）分子 = 0 + 2000 = 2000 → 2000/30500 ≈ 6.6% → 错误放行。
        assert!(
            engine
                .check_and_reserve("t", Side::Buy, 2000.0, 2000.0, 0)
                .is_err(),
            "同 token pending reserve 必须计入集中度分子"
        );
    }

    /// R5-001（Test A）：Sell 只因**集中度**被拒——Position Limit / Global Exposure 均 PASS。
    ///
    /// 构造：committed = 9900 ≤ 2×5000，加入本单 Sell 200 → future_total = 10100 > 10000
    /// 才触发集中度门禁；new_market = 4000 - 200 = 3800 → 3800/10100 ≈ 37.6% > 30% → 拒。
    /// 旧实现（对 Sell 传 `already_reserved=true`）→ future_total = 9900 ≤ 10000 → 门禁被跳过 → 错误放行。
    #[test]
    fn test_sell_concentration_rejected_without_position_limit_breach() {
        let cfg = RiskConfig {
            max_position_per_market: 5000.0,
            max_global_exposure: 100_000.0,
            max_concentration: 0.3,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // "t" 持仓 4000（< 5000 → Position Limit PASS）；另一市场 5900（Global Exposure PASS）
        engine.on_fill("t", Side::Buy, 4000.0, 4000.0, None);
        engine.on_fill("other", Side::Buy, 5900.0, 5900.0, None);
        assert_eq!(engine.position_limits.committed_total(), 9900.0);

        // 唯一拒绝原因必须是「集中度」
        let pre = engine
            .pre_check("t", Side::Sell, 200.0, 200.0, 50)
            .unwrap_err();
        assert!(
            pre.to_string().contains("集中度限制"),
            "pre_check 应因集中度拒绝，实际: {pre}"
        );
        assert!(!pre.to_string().contains("仓位硬限制"));
        assert!(!pre.to_string().contains("全局暴露限制"));

        let res = engine
            .check_and_reserve("t", Side::Sell, 200.0, 200.0, 50)
            .unwrap_err();
        assert!(
            res.to_string().contains("集中度限制"),
            "check_and_reserve 应因集中度拒绝，实际: {res}"
        );

        // Sell 不产生预留
        assert_eq!(engine.position_limits.committed_total(), 9900.0);
    }

    /// R5-001（Test B）：Sell 集中度失败**不得释放**已存在的 Buy 预留。
    #[test]
    fn test_sell_concentration_failure_does_not_release_existing_reserve() {
        let cfg = RiskConfig {
            max_position_per_market: 5000.0,
            max_global_exposure: 100_000.0,
            max_concentration: 0.3,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // 已存在的 Buy 预留（另一 token）：reserved = 500
        engine
            .check_and_reserve("r", Side::Buy, 500.0, 500.0, 50)
            .unwrap();
        // 持仓：t=4000、other=5400 → committed = 4000 + 5400 + 500 = 9900
        engine.on_fill("t", Side::Buy, 4000.0, 4000.0, None);
        engine.on_fill("other", Side::Buy, 5400.0, 5400.0, None);
        let before = engine.position_limits.committed_total();
        assert_eq!(before, 9900.0);

        // Sell 因集中度失败
        assert!(engine
            .check_and_reserve("t", Side::Sell, 200.0, 200.0, 50)
            .is_err());

        // 既有 Buy 预留未被释放（回滚仅作用于 Buy 分支）
        assert_eq!(engine.position_limits.committed_total(), before);
    }

    /// P0-007B：sync_position 以远端为权威重建/删除仓位，并清空残留 reserved。
    #[test]
    fn test_sync_position_rebuild_and_remove() {
        let engine = make_engine();
        // 先制造一笔真实成交 + 一笔残留预留
        engine
            .check_and_reserve("m1", Side::Buy, 400.0, 400.0, 50)
            .unwrap();
        engine.on_fill("m1", Side::Buy, 400.0, 400.0, Some(400.0));
        engine
            .check_and_reserve("m1", Side::Buy, 50.0, 50.0, 50)
            .unwrap(); // 残留 reserved=50

        // 远端权威：qty=300, notional=150（覆盖本地，清空 reserved）
        engine.sync_position("m1", 300.0, 150.0);
        assert_eq!(engine.snapshot_positions().get("m1"), Some(&300.0));
        assert_eq!(engine.snapshot().global_exposure, 150.0);

        // 删除：qty=0 notional=0 → 条目移除
        engine.sync_position("m1", 0.0, 0.0);
        assert!(!engine.snapshot_positions().contains_key("m1"));
        assert_eq!(engine.snapshot().global_exposure, 0.0);
    }

    /// sync_position 忽略 NaN/Inf，避免污染风控状态。
    #[test]
    fn test_sync_position_ignores_non_finite() {
        let engine = make_engine();
        engine.sync_position("m1", f64::NAN, 100.0);
        engine.sync_position("m1", 100.0, f64::INFINITY);
        assert!(!engine.snapshot_positions().contains_key("m1"));
        assert_eq!(engine.snapshot().global_exposure, 0.0);
    }

    /// P1-031：rebuild_reserve 重建预留额度，计入后续 check_and_reserve 的暴露检查。
    #[test]
    fn test_rebuild_reserve_blocks_subsequent_order() {
        let cfg = RiskConfig {
            max_position_per_market: 1000.0,
            max_global_exposure: 1000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);

        // 重建 reserved = 600（模拟远端仍 open 的订单预留）
        engine.rebuild_reserve("t1", 600.0);

        // 再 reserve 500 → 600 + 500 = 1100 > 1000 → Err（暴露检查计入重建的预留）
        assert!(engine
            .check_and_reserve("t1", Side::Buy, 500.0, 500.0, 50)
            .is_err());

        // 再 reserve 400 → 600 + 400 = 1000 = 上限（不大于）→ Ok
        assert!(engine
            .check_and_reserve("t1", Side::Buy, 400.0, 400.0, 50)
            .is_ok());
    }

    /// P1-031：rebuild_reserve 忽略非法 notional（NaN / ≤0），不污染风控状态。
    #[test]
    fn test_rebuild_reserve_ignores_invalid() {
        let engine = make_engine();
        engine.rebuild_reserve("t1", f64::NAN);
        engine.rebuild_reserve("t1", -5.0);
        engine.rebuild_reserve("t1", 0.0);
        // 未污染：仍能正常预留
        assert!(engine
            .check_and_reserve("t1", Side::Buy, 100.0, 100.0, 50)
            .is_ok());
    }

    // ========== B1 / P1-008：订单级预留释放（按 limit price） ==========

    /// B1 核心：price improvement 下预留按**限价**完整释放，不留残余。
    ///
    /// 预留 = limit(0.60) × 100 = 60；执行价 0.50 全额成交 → filled notional = 50。
    /// 释放必须按限价 0.60 × 100 = 60（而非执行 50），否则残留 reserved=10。
    ///
    /// **Mutation guard**：若把 `on_fill` 的释放回退为「执行名义抵扣预留」，
    /// `committed_total()` 会变成 60（reserved 10 + filled 50），本断言即失败。
    #[test]
    fn test_b1_price_improvement_releases_limit_reserve() {
        let engine = make_engine();
        engine
            .check_and_reserve("m", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        // 执行价 0.50，全成交，释放 60（=0.60×100）
        engine.on_fill("m", Side::Buy, 100.0, 50.0, Some(60.0));

        assert_eq!(engine.snapshot().global_exposure, 50.0, "filled 暴露按执行价");
        assert_eq!(
            engine.committed_total(),
            50.0,
            "预留必须按限价完整释放（无残余）"
        );
    }

    /// B1：多笔 partial fill 按各自增量的限价释放，累计恰好冲抵整单预留。
    #[test]
    fn test_b1_partial_fills_then_full_releases_limit_reserve() {
        let engine = make_engine();
        // limit 0.60, qty 100 → reserve 60
        engine
            .check_and_reserve("m", Side::Buy, 60.0, 100.0, 50)
            .unwrap();

        // 第一笔 30 @0.50：释放 0.60×30=18，filled += 15
        engine.on_fill("m", Side::Buy, 30.0, 15.0, Some(18.0));
        // reserved=42, filled=15 → committed=57
        assert_eq!(engine.committed_total(), 57.0);

        // 第二笔 70 @0.50：释放 0.60×70=42，filled += 35
        engine.on_fill("m", Side::Buy, 70.0, 35.0, Some(42.0));
        assert_eq!(engine.committed_total(), 50.0, "整单预留精确冲抵");
        assert_eq!(engine.snapshot().global_exposure, 50.0);
    }

    /// B1：同 token 两笔不同限价的订单，各自按自身限价释放，归属守恒。
    #[test]
    fn test_b1_two_orders_different_limits_same_token() {
        let engine = make_engine();
        // order A: limit 0.4, qty 100 → reserve 40
        engine
            .check_and_reserve("m", Side::Buy, 40.0, 100.0, 50)
            .unwrap();
        // order B: limit 0.6, qty 100 → reserve 60
        engine
            .check_and_reserve("m", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        assert_eq!(engine.committed_total(), 100.0);

        // A 全额成交 @0.4 → 释放 40
        engine.on_fill("m", Side::Buy, 100.0, 40.0, Some(40.0));
        // B 全额成交 @0.6 → 释放 60
        engine.on_fill("m", Side::Buy, 100.0, 60.0, Some(60.0));

        assert_eq!(engine.committed_total(), 100.0);
        assert_eq!(engine.snapshot().global_exposure, 100.0, "两单 filled 累加");
    }

    /// B1：身份/限价未知时**保守持有**预留，不按执行名义释放。
    #[test]
    fn test_b1_unknown_limit_holds_reserve_conservatively() {
        let engine = make_engine();
        engine
            .check_and_reserve("m", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        // reserve_release = None（限价未知）→ 不释放预留
        engine.on_fill("m", Side::Buy, 100.0, 50.0, None);

        assert_eq!(engine.snapshot().global_exposure, 50.0);
        assert_eq!(
            engine.committed_total(),
            110.0,
            "限价未知时预留保守持有（60 reserved + 50 filled）"
        );
    }

    /// B1：Sell 不释放同 token 的 Buy 开仓预留。
    #[test]
    fn test_b1_sell_does_not_release_buy_reserve() {
        let engine = make_engine();
        // Buy 全额成交，预留清零：filled=50
        engine
            .check_and_reserve("m", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        engine.on_fill("m", Side::Buy, 100.0, 50.0, Some(60.0));
        // 新的 Buy 挂单预留 40
        engine
            .check_and_reserve("m", Side::Buy, 40.0, 100.0, 50)
            .unwrap();

        // Sell 30 @0.5：不得触碰 reserved
        engine.on_fill("m", Side::Sell, 30.0, 15.0, None);

        assert_eq!(engine.snapshot().global_exposure, 35.0, "filled 50-15");
        assert_eq!(
            engine.committed_total(),
            75.0,
            "reserved 40 保持不变 + filled 35"
        );
    }

    // ========== NEX-003 Pass 1C：三态占位/转正/冲销 + order-level 预留守恒 ==========

    #[test]
    fn test_matched_buy_pending_then_confirmed_conserves_committed() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-1", "tok-1", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        assert_eq!(engine.order_reserved("ord-1"), Some(100.0));
        assert_eq!(engine.market_committed("tok-1"), 100.0);

        // MATCHED: qty 40, filled_notional 38, release 40
        let out = engine
            .on_trade_matched("tr-1", "ord-1", "tok-1", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(out, TradeRiskOutcome::Applied);
        assert_eq!(engine.order_reserved("ord-1"), Some(60.0));
        assert_eq!(engine.market_pending_position("tok-1"), Some((40.0, 38.0)));
        assert_eq!(engine.pending_trade_count(), 1);
        let pending = engine.pending_trade("tr-1").expect("pending 应存在");
        assert_eq!(pending.order_id, "ord-1");
        assert_eq!(pending.token_id, "tok-1");
        assert_eq!(pending.side, Side::Buy);
        assert_eq!(pending.qty, 40.0);
        assert_eq!(pending.filled_notional, 38.0);
        assert_eq!(pending.reserve_release, Some(40.0));
        assert_eq!(engine.market_committed("tok-1"), 98.0); // reserved 60 + pending 38
        assert_eq!(engine.committed_total(), 98.0);
        assert_eq!(engine.pending_exposure_total(), 38.0);
        // confirmed 口径未变
        assert_eq!(engine.global_exposure(), 0.0);
        assert_eq!(engine.market_position("tok-1"), Some((0.0, 0.0)));
        assert_eq!(
            engine.snapshot_positions().get("tok-1").copied().unwrap_or(0.0),
            0.0
        );
        assert_eq!(
            engine.trade_lifecycle_status("tok-1", "tr-1"),
            Some(TradeStatus::Matched)
        );

        // 重复 MATCHED 幂等
        let dup = engine
            .on_trade_matched("tr-1", "ord-1", "tok-1", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(dup, TradeRiskOutcome::Duplicate);
        assert_eq!(engine.order_reserved("ord-1"), Some(60.0));
        assert_eq!(engine.pending_trade_count(), 1);
        assert_eq!(engine.market_committed("tok-1"), 98.0);

        // CONFIRM：pending 清空、confirmed qty/notional 入库；不得再次释放预留
        let conf = engine
            .on_trade_confirmed("tr-1", "ord-1", "tok-1", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(conf, TradeRiskOutcome::Applied);
        assert!(engine.pending_trade("tr-1").is_none());
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.market_pending_position("tok-1"), Some((0.0, 0.0)));
        assert_eq!(engine.market_position("tok-1"), Some((40.0, 38.0)));
        assert_eq!(engine.global_exposure(), 38.0);
        assert_eq!(
            engine.order_reserved("ord-1"),
            Some(60.0),
            "confirm 不得再次释放预留"
        );
        assert_eq!(
            engine.market_committed("tok-1"),
            98.0,
            "pending→confirmed committed 守恒"
        );
        assert_eq!(engine.committed_total(), 98.0);
        assert_eq!(engine.pending_exposure_total(), 0.0);
        assert_eq!(
            engine.trade_lifecycle_status("tok-1", "tr-1"),
            Some(TradeStatus::Confirmed)
        );

        // 重复 CONFIRM 幂等
        let dup_conf = engine
            .on_trade_confirmed("tr-1", "ord-1", "tok-1", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(dup_conf, TradeRiskOutcome::Duplicate);
        assert_eq!(engine.market_position("tok-1"), Some((40.0, 38.0)));
        assert_eq!(engine.order_reserved("ord-1"), Some(60.0));
        assert_eq!(engine.committed_total(), 98.0);
    }

    #[test]
    fn test_matched_to_failed_releases_pending_once_and_keeps_reserve() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-f", "tok-f", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        engine
            .on_trade_matched("tr-f", "ord-f", "tok-f", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(engine.market_committed("tok-f"), 98.0);

        match engine.on_trade_failed("tr-f", "tok-f").unwrap() {
            TradeRiskOutcome::Released(p) => {
                assert_eq!(p.trade_id, "tr-f");
                assert_eq!(p.order_id, "ord-f");
                assert_eq!(p.token_id, "tok-f");
                assert_eq!(p.qty, 40.0);
                assert_eq!(p.filled_notional, 38.0);
            }
            other => panic!("期望 Released，实际 {other:?}"),
        }
        assert!(engine.pending_trade("tr-f").is_none());
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.market_pending_position("tok-f"), Some((0.0, 0.0)));
        // 占位释放；不恢复已释放的 order reserve；confirmed 不变
        assert_eq!(engine.order_reserved("ord-f"), Some(60.0));
        assert_eq!(engine.market_position("tok-f"), Some((0.0, 0.0)));
        assert_eq!(engine.global_exposure(), 0.0);
        assert_eq!(engine.market_committed("tok-f"), 60.0);
        assert_eq!(engine.committed_total(), 60.0);
        assert_eq!(
            engine.trade_lifecycle_status("tok-f", "tr-f"),
            Some(TradeStatus::Failed)
        );

        // 重复 FAILED 幂等
        assert_eq!(
            engine.on_trade_failed("tr-f", "tok-f").unwrap(),
            TradeRiskOutcome::Duplicate
        );
        assert_eq!(engine.order_reserved("ord-f"), Some(60.0));
        assert_eq!(engine.market_committed("tok-f"), 60.0);

        // FAILED 后 confirm / matched 必须 Err 且不改状态
        let err = engine
            .on_trade_confirmed("tr-f", "ord-f", "tok-f", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap_err();
        assert!(matches!(err, RiskTradeError::StateConflict(_)), "err={err:?}");
        assert_eq!(engine.market_position("tok-f"), Some((0.0, 0.0)));
        assert_eq!(engine.order_reserved("ord-f"), Some(60.0));
        assert_eq!(engine.pending_trade_count(), 0);
        assert!(matches!(
            engine.on_trade_matched("tr-f", "ord-f", "tok-f", Side::Buy, 40.0, 38.0, Some(40.0)),
            Err(RiskTradeError::StateConflict(_))
        ));
    }

    #[test]
    fn test_order_level_reserve_never_crosses_orders_or_clamps_gap() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-A", "tok", Side::Buy, 50.0, 1.0, 50)
            .unwrap();
        // 重复 order_id fail-closed 不重复累计
        assert!(engine
            .check_and_reserve_order("ord-A", "tok", Side::Buy, 10.0, 1.0, 50)
            .is_err());
        assert_eq!(engine.order_reserved("ord-A"), Some(50.0));
        assert_eq!(engine.market_committed("tok"), 50.0);

        engine
            .check_and_reserve_order("ord-B", "tok", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        assert_eq!(engine.order_reserved("ord-B"), Some(100.0));
        assert_eq!(engine.market_committed("tok"), 150.0);
        assert_eq!(engine.committed_total(), 150.0);

        // ord-A 请求释放 80 > A remaining 50：必须 Err，不得从 B 挪用，不得 clamp 成 70
        let err = engine
            .on_trade_matched("tr-A", "ord-A", "tok", Side::Buy, 80.0, 80.0, Some(80.0))
            .unwrap_err();
        match err {
            RiskTradeError::InsufficientReserve {
                ref order_id,
                requested,
                available,
            } => {
                assert_eq!(order_id, "ord-A");
                assert!((requested - 80.0).abs() < 1e-12);
                assert!((available - 50.0).abs() < 1e-12);
            }
            other => panic!("期望 InsufficientReserve，实际 {other:?}"),
        }
        assert_eq!(engine.order_reserved("ord-A"), Some(50.0));
        assert_eq!(engine.order_reserved("ord-B"), Some(100.0));
        assert_eq!(engine.market_committed("tok"), 150.0);
        assert_eq!(engine.committed_total(), 150.0);
        assert!(engine.pending_trade("tr-A").is_none());
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.market_pending_position("tok"), Some((0.0, 0.0)));
        assert_eq!(
            engine.trade_lifecycle_status("tok", "tr-A"),
            None,
            "失败预留不得写入状态机"
        );

        // 取消/全释放 ord-A 后迟到 MATCHED：order reserve 不存在 → Err，committed 不变
        assert_eq!(
            engine.release_order_reserve("ord-A", "tok", 50.0).unwrap(),
            0.0
        );
        assert!(engine.order_reserve("ord-A").is_none());
        assert_eq!(engine.order_reserved("ord-B"), Some(100.0));
        assert_eq!(engine.committed_total(), 100.0);
        let err = engine
            .on_trade_matched("tr-A2", "ord-A", "tok", Side::Buy, 10.0, 9.0, Some(10.0))
            .unwrap_err();
        assert!(
            matches!(err, RiskTradeError::MissingOrderReserve { .. }),
            "err={err:?}"
        );
        assert_eq!(engine.order_reserved("ord-B"), Some(100.0));
        assert_eq!(engine.market_committed("tok"), 100.0);
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.trade_lifecycle_status("tok", "tr-A2"), None);

        // release_order_reserve 超额 / 错 token / 非法输入均 fail-closed 不改预留
        engine
            .check_and_reserve_order("ord-C", "tok", Side::Buy, 30.0, 1.0, 50)
            .unwrap();
        assert_eq!(engine.order_reserved("ord-C"), Some(30.0));
        assert_eq!(
            engine.release_order_reserve("ord-C", "tok", 10.0).unwrap(),
            20.0
        );
        assert_eq!(engine.order_reserved("ord-C"), Some(20.0));
        let err = engine.release_order_reserve("ord-C", "tok", 30.0).unwrap_err();
        assert!(
            matches!(err, RiskTradeError::InsufficientReserve { .. }),
            "err={err:?}"
        );
        assert_eq!(engine.order_reserved("ord-C"), Some(20.0));
        assert!(matches!(
            engine.release_order_reserve("ord-C", "other-tok", 5.0),
            Err(RiskTradeError::StateConflict(_))
        ));
        assert_eq!(engine.order_reserved("ord-C"), Some(20.0));
        assert!(matches!(
            engine.release_order_reserve("ord-C", "tok", f64::NAN),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert!(matches!(
            engine.release_order_reserve("ord-C", "tok", 0.0),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert_eq!(
            engine
                .release_order_reserve("missing", "tok", 1.0)
                .unwrap_err(),
            RiskTradeError::MissingOrderReserve {
                order_id: "missing".into()
            }
        );
        assert_eq!(engine.order_reserved("ord-C"), Some(20.0));
        // 全释放后移除
        assert_eq!(
            engine.release_order_reserve("ord-C", "tok", 20.0).unwrap(),
            0.0
        );
        assert!(engine.order_reserve("ord-C").is_none());
        assert_eq!(engine.order_reserved("ord-B"), Some(100.0));
        assert_eq!(engine.market_committed("tok"), 100.0);
    }

    #[test]
    fn test_first_seen_confirmed_direct_and_duplicate() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-d", "tok-d", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        let out = engine
            .on_trade_confirmed("tr-d", "ord-d", "tok-d", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        assert_eq!(out, TradeRiskOutcome::Applied);
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.order_reserved("ord-d"), Some(60.0));
        assert_eq!(engine.market_position("tok-d"), Some((40.0, 38.0)));
        assert_eq!(engine.market_committed("tok-d"), 98.0);
        assert_eq!(
            engine.trade_lifecycle_status("tok-d", "tr-d"),
            Some(TradeStatus::Confirmed)
        );
        assert_eq!(
            engine
                .on_trade_confirmed("tr-d", "ord-d", "tok-d", Side::Buy, 40.0, 38.0, None)
                .unwrap(),
            TradeRiskOutcome::Duplicate
        );
        assert_eq!(engine.market_position("tok-d"), Some((40.0, 38.0)));
        assert_eq!(engine.order_reserved("ord-d"), Some(60.0));

        // first-seen CONFIRMED with None release：保守持有预留，直接 confirmed
        let engine2 = make_engine();
        engine2
            .check_and_reserve_order("ord-d2", "tok-d2", Side::Buy, 50.0, 1.0, 50)
            .unwrap();
        assert_eq!(
            engine2
                .on_trade_confirmed("tr-d2", "ord-d2", "tok-d2", Side::Buy, 10.0, 9.0, None)
                .unwrap(),
            TradeRiskOutcome::Applied
        );
        assert_eq!(engine2.order_reserved("ord-d2"), Some(50.0));
        assert_eq!(engine2.market_position("tok-d2"), Some((10.0, 9.0)));
        assert_eq!(engine2.market_committed("tok-d2"), 59.0);

        // missing order reserve / 超额：Err 不改状态
        let engine3 = make_engine();
        let err = engine3
            .on_trade_confirmed("tr-x", "missing", "tok-x", Side::Buy, 1.0, 1.0, Some(1.0))
            .unwrap_err();
        assert!(
            matches!(err, RiskTradeError::MissingOrderReserve { .. }),
            "err={err:?}"
        );
        assert_eq!(engine3.trade_lifecycle_status("tok-x", "tr-x"), None);
        assert_eq!(engine3.market_position("tok-x"), None);
        assert_eq!(engine3.pending_trade_count(), 0);

        engine3
            .check_and_reserve_order("ord-small", "tok-x", Side::Buy, 10.0, 1.0, 50)
            .unwrap();
        let err = engine3
            .on_trade_confirmed("tr-y", "ord-small", "tok-x", Side::Buy, 20.0, 20.0, Some(20.0))
            .unwrap_err();
        assert!(
            matches!(err, RiskTradeError::InsufficientReserve { .. }),
            "err={err:?}"
        );
        assert_eq!(engine3.order_reserved("ord-small"), Some(10.0));
        assert_eq!(engine3.market_position("tok-x"), Some((0.0, 0.0)));
        assert_eq!(engine3.market_committed("tok-x"), 10.0);
        assert_eq!(engine3.trade_lifecycle_status("tok-x", "tr-y"), None);
    }

    #[test]
    fn test_first_seen_failed_noop_duplicate_and_invalid_inputs() {
        let engine = make_engine();
        assert_eq!(
            engine.on_trade_failed("tr-f", "tok-f").unwrap(),
            TradeRiskOutcome::FailedNoop
        );
        assert_eq!(
            engine.trade_lifecycle_status("tok-f", "tr-f"),
            Some(TradeStatus::Failed)
        );
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.market_position("tok-f"), None);
        assert_eq!(
            engine.on_trade_failed("tr-f", "tok-f").unwrap(),
            TradeRiskOutcome::Duplicate
        );
        // failed 后 confirm 拒绝，不改 confirmed
        assert!(matches!(
            engine.on_trade_confirmed("tr-f", "ord-f", "tok-f", Side::Buy, 1.0, 1.0, None),
            Err(RiskTradeError::StateConflict(_))
        ));
        assert_eq!(engine.market_position("tok-f"), None);
        assert_eq!(engine.pending_trade_count(), 0);

        // 非法输入：任何 mutation 前返回；不污染状态机 / pending / 预留
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-i", "tok-i", Side::Buy, 50.0, 1.0, 50)
            .unwrap();
        let before_committed = engine.committed_total();
        for (qty, filled, release) in [
            (f64::NAN, 10.0, None),
            (0.0, 10.0, None),
            (-1.0, 10.0, None),
            (10.0, f64::NAN, None),
            (10.0, -1.0, None),
            (10.0, f64::INFINITY, None),
            (10.0, 10.0, Some(0.0)),
            (10.0, 10.0, Some(-1.0)),
            (10.0, 10.0, Some(f64::NAN)),
        ] {
            assert!(
                matches!(
                    engine.on_trade_matched(
                        "tr-i", "ord-i", "tok-i", Side::Buy, qty, filled, release
                    ),
                    Err(RiskTradeError::InvalidInput(_))
                ),
                "qty={qty} filled={filled} release={release:?}"
            );
            assert!(matches!(
                engine.on_trade_confirmed(
                    "tr-i", "ord-i", "tok-i", Side::Buy, qty, filled, release
                ),
                Err(RiskTradeError::InvalidInput(_))
            ));
        }
        // 空身份字段
        assert!(matches!(
            engine.on_trade_matched("", "ord-i", "tok-i", Side::Buy, 1.0, 1.0, None),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert!(matches!(
            engine.on_trade_matched("tr-i", " ", "tok-i", Side::Buy, 1.0, 1.0, None),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert!(matches!(
            engine.on_trade_matched("tr-i", "ord-i", "", Side::Buy, 1.0, 1.0, None),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert!(matches!(
            engine.on_trade_failed("", "tok-i"),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert!(matches!(
            engine.on_trade_failed("tr-i", "  "),
            Err(RiskTradeError::InvalidInput(_))
        ));
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.trade_lifecycle_status("tok-i", "tr-i"), None);
        assert_eq!(engine.order_reserved("ord-i"), Some(50.0));
        assert_eq!(engine.committed_total(), before_committed);
    }

    #[test]
    fn test_pending_blocks_pre_check_and_reserve_then_failure_restores() {
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 1000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        engine
            .check_and_reserve_order("ord-p", "tok-p", Side::Buy, 60.0, 1.0, 50)
            .unwrap();
        // MATCHED 全额释放预留（60），pending_notional=60 → committed=60
        engine
            .on_trade_matched("tr-p", "ord-p", "tok-p", Side::Buy, 60.0, 60.0, Some(60.0))
            .unwrap();
        assert_eq!(engine.order_reserved("ord-p"), None);
        assert_eq!(engine.market_pending_position("tok-p"), Some((60.0, 60.0)));
        assert_eq!(engine.market_committed("tok-p"), 60.0);
        assert_eq!(engine.global_exposure(), 0.0, "pending 不进入 confirmed filled 口径");

        // pre_check 与 check_and_reserve_order 都必须计入 pending 占位：60+50=110 > 100
        let err = engine.pre_check("tok-p", Side::Buy, 50.0, 50.0, 50).unwrap_err();
        assert!(err.to_string().contains("仓位硬限制"), "{err}");
        let err = engine
            .check_and_reserve_order("ord-p2", "tok-p", Side::Buy, 50.0, 1.0, 50)
            .unwrap_err();
        assert!(err.to_string().contains("仓位硬限制"), "{err}");
        assert!(engine.order_reserve("ord-p2").is_none());
        assert_eq!(engine.market_committed("tok-p"), 60.0);

        // FAILED 释放 pending 后恢复可下单
        engine.on_trade_failed("tr-p", "tok-p").unwrap();
        assert_eq!(engine.market_committed("tok-p"), 0.0);
        assert!(engine.pre_check("tok-p", Side::Buy, 50.0, 50.0, 50).is_ok());
        assert!(engine
            .check_and_reserve_order("ord-p2", "tok-p", Side::Buy, 50.0, 1.0, 50)
            .is_ok());
        assert_eq!(engine.order_reserved("ord-p2"), Some(50.0));

        // 全局 cap 被 pending 占用：新 token 也受全局暴露上限约束
        let cfg_g = RiskConfig {
            max_position_per_market: 10_000.0,
            max_global_exposure: 100.0,
            ..Default::default()
        };
        let engine_g = RiskEngine::new(cfg_g);
        engine_g
            .check_and_reserve_order("og", "tg", Side::Buy, 80.0, 1.0, 50)
            .unwrap();
        engine_g
            .on_trade_matched("tr-g", "og", "tg", Side::Buy, 80.0, 80.0, Some(80.0))
            .unwrap();
        assert_eq!(engine_g.pending_exposure_total(), 80.0);
        let err = engine_g
            .check_and_reserve_order("og2", "tg2", Side::Buy, 30.0, 1.0, 50)
            .unwrap_err();
        assert!(err.to_string().contains("全局暴露限制"), "{err}");
        assert!(engine_g.order_reserve("og2").is_none());
        assert_eq!(engine_g.committed_total(), 80.0);
    }

    #[test]
    fn test_pending_counts_in_concentration_checks() {
        let cfg = RiskConfig {
            max_position_per_market: 5000.0,
            max_global_exposure: 100_000.0,
            max_concentration: 0.4,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        // 其他市场已 confirmed 6000
        engine.on_fill("other", Side::Buy, 6000.0, 6000.0, None);
        // token "t" 预留 1500 后 MATCHED 全额释放 → pending_notional=1500
        engine
            .check_and_reserve_order("o-pend", "t", Side::Buy, 1500.0, 1.0, 50)
            .unwrap();
        engine
            .on_trade_matched("tr-p", "o-pend", "t", Side::Buy, 100.0, 1500.0, Some(1500.0))
            .unwrap();
        assert_eq!(engine.order_reserved("o-pend"), None);
        assert_eq!(engine.market_committed("t"), 1500.0);
        assert_eq!(engine.committed_total(), 7500.0);
        assert_eq!(engine.global_exposure(), 6000.0);

        // 新 Buy 3000：单市场上限 1500+3000=4500<=5000；future_total=7500+3000=10500>2*5000
        // 分子 4500 / 分母 10500 ≈ 42.9% > 40% → 仅因 pending 计入而拒绝
        let err = engine.pre_check("t", Side::Buy, 3000.0, 3000.0, 50).unwrap_err();
        assert!(err.to_string().contains("集中度限制"), "{err}");
        let err = engine
            .check_and_reserve_order("o-new", "t", Side::Buy, 3000.0, 1.0, 50)
            .unwrap_err();
        assert!(err.to_string().contains("集中度限制"), "{err}");
        assert!(
            engine.order_reserve("o-new").is_none(),
            "集中度失败不得留下预留/归属"
        );
        assert_eq!(engine.market_committed("t"), 1500.0);
        assert_eq!(engine.committed_total(), 7500.0);

        // FAILED 冲销 pending 后恢复可下单
        engine.on_trade_failed("tr-p", "t").unwrap();
        assert_eq!(engine.market_committed("t"), 0.0);
        assert_eq!(engine.committed_total(), 6000.0);
        assert!(engine.pre_check("t", Side::Buy, 3000.0, 3000.0, 50).is_ok());
        assert!(engine
            .check_and_reserve_order("o-new", "t", Side::Buy, 3000.0, 1.0, 50)
            .is_ok());
        assert_eq!(engine.order_reserved("o-new"), Some(3000.0));
        assert_eq!(engine.committed_total(), 9000.0);
    }

    #[test]
    fn test_sell_trade_signed_pending_and_reserve_untouched() {
        let engine = make_engine();
        // 已 confirmed 持仓 10 @0.5 (notional 5)
        engine.on_fill("tok-s", Side::Buy, 10.0, 5.0, None);
        // 同 token 另一 Buy 订单有预留 30（Sell 不得触碰）
        engine
            .check_and_reserve_order("ord-buy", "tok-s", Side::Buy, 30.0, 1.0, 50)
            .unwrap();
        assert_eq!(engine.market_position("tok-s"), Some((10.0, 5.0)));
        assert_eq!(engine.order_reserved("ord-buy"), Some(30.0));
        assert_eq!(engine.market_committed("tok-s"), 35.0);

        // Sell MATCHED：reserve_release Some(999) 被忽略（不要求 order 存在）
        let out = engine
            .on_trade_matched("tr-s", "ord-sell", "tok-s", Side::Sell, 4.0, 2.0, Some(999.0))
            .unwrap();
        assert_eq!(out, TradeRiskOutcome::Applied);
        assert_eq!(engine.market_pending_position("tok-s"), Some((-4.0, -2.0)));
        assert_eq!(engine.pending_exposure_total(), -2.0);
        assert_eq!(engine.order_reserved("ord-buy"), Some(30.0));
        assert_eq!(engine.market_committed("tok-s"), 33.0); // 5 + 30 - 2
        assert_eq!(
            engine.market_position("tok-s"),
            Some((10.0, 5.0)),
            "pending 不改 confirmed"
        );

        // Sell CONFIRMED：pending 清零；confirmed qty 10-4=6, notional 5-2=3；reserved 30 不变；committed 守恒 33
        assert_eq!(
            engine
                .on_trade_confirmed("tr-s", "ord-sell", "tok-s", Side::Sell, 4.0, 2.0, Some(999.0))
                .unwrap(),
            TradeRiskOutcome::Applied
        );
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.market_pending_position("tok-s"), Some((0.0, 0.0)));
        assert_eq!(engine.market_position("tok-s"), Some((6.0, 3.0)));
        assert_eq!(engine.order_reserved("ord-buy"), Some(30.0));
        assert_eq!(engine.market_committed("tok-s"), 33.0);

        // Sell MATCHED→FAILED：signed 占位回滚到 0，confirmed/reserved 不变
        assert_eq!(
            engine
                .on_trade_matched("tr-s2", "ord-sell2", "tok-s", Side::Sell, 3.0, 1.5, None)
                .unwrap(),
            TradeRiskOutcome::Applied
        );
        assert_eq!(engine.market_pending_position("tok-s"), Some((-3.0, -1.5)));
        assert_eq!(engine.market_committed("tok-s"), 31.5); // 3 + 30 - 1.5
        match engine.on_trade_failed("tr-s2", "tok-s").unwrap() {
            TradeRiskOutcome::Released(p) => {
                assert_eq!(p.side, Side::Sell);
                assert_eq!(p.qty, 3.0);
            }
            other => panic!("期望 Released，实际 {other:?}"),
        }
        assert_eq!(engine.market_pending_position("tok-s"), Some((0.0, 0.0)));
        assert_eq!(engine.market_position("tok-s"), Some((6.0, 3.0)));
        assert_eq!(engine.order_reserved("ord-buy"), Some(30.0));
        assert_eq!(engine.market_committed("tok-s"), 33.0);

        // first-seen Sell CONFIRMED：直接扣减 confirmed（旧饱和语义），不触碰预留
        assert_eq!(
            engine
                .on_trade_confirmed("tr-s3", "ord-sell3", "tok-s", Side::Sell, 2.0, 1.0, None)
                .unwrap(),
            TradeRiskOutcome::Applied
        );
        assert_eq!(engine.market_position("tok-s"), Some((4.0, 2.0)));
        assert_eq!(engine.order_reserved("ord-buy"), Some(30.0));
        assert_eq!(engine.market_committed("tok-s"), 32.0);
    }

    #[test]
    fn test_confirm_pending_mismatch_fails_closed_without_state_change() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-m", "tok-m", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        engine
            .on_trade_matched("tr-m", "ord-m", "tok-m", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        let before_committed = engine.committed_total();
        for (oid, side, qty, filled) in [
            ("ord-m", Side::Buy, 41.0, 38.0),
            ("ord-m", Side::Buy, 40.0, 39.0),
            ("ord-other", Side::Buy, 40.0, 38.0),
            ("ord-m", Side::Sell, 40.0, 38.0),
        ] {
            let err = engine
                .on_trade_confirmed("tr-m", oid, "tok-m", side, qty, filled, None)
                .unwrap_err();
            assert!(
                matches!(err, RiskTradeError::PendingMismatch { .. }),
                "err={err:?}"
            );
        }
        // 状态未变：pending 仍在，未 confirmed，预留未二次释放，committed 不变
        assert!(engine.pending_trade("tr-m").is_some());
        assert_eq!(engine.market_pending_position("tok-m"), Some((40.0, 38.0)));
        assert_eq!(engine.market_position("tok-m"), Some((0.0, 0.0)));
        assert_eq!(engine.order_reserved("ord-m"), Some(60.0));
        assert_eq!(engine.committed_total(), before_committed);
        assert_eq!(
            engine.trade_lifecycle_status("tok-m", "tr-m"),
            Some(TradeStatus::Matched)
        );

        // 重复 MATCHED 传不同事实也 fail-closed 不改状态
        let err = engine
            .on_trade_matched("tr-m", "ord-m", "tok-m", Side::Buy, 41.0, 38.0, Some(40.0))
            .unwrap_err();
        assert!(
            matches!(err, RiskTradeError::PendingMismatch { .. }),
            "err={err:?}"
        );
        assert_eq!(engine.committed_total(), before_committed);
        assert_eq!(engine.pending_trade("tr-m").unwrap().qty, 40.0);
        assert_eq!(
            engine.trade_lifecycle_status("tok-m", "tr-m"),
            Some(TradeStatus::Matched)
        );
    }

    #[test]
    fn test_late_matched_after_confirmed_ignored_in_risk() {
        let engine = make_engine();
        engine
            .check_and_reserve_order("ord-l", "tok-l", Side::Buy, 100.0, 1.0, 50)
            .unwrap();
        engine
            .on_trade_confirmed("tr-l", "ord-l", "tok-l", Side::Buy, 40.0, 38.0, Some(40.0))
            .unwrap();
        let before = engine.committed_total();
        assert_eq!(
            engine
                .on_trade_matched("tr-l", "ord-l", "tok-l", Side::Buy, 40.0, 38.0, Some(40.0))
                .unwrap(),
            TradeRiskOutcome::LateMatchedIgnored
        );
        assert_eq!(engine.committed_total(), before);
        assert_eq!(engine.market_position("tok-l"), Some((40.0, 38.0)));
        assert_eq!(engine.pending_trade_count(), 0);
        assert_eq!(engine.order_reserved("ord-l"), Some(60.0));
        assert_eq!(
            engine.trade_lifecycle_status("tok-l", "tr-l"),
            Some(TradeStatus::Confirmed)
        );
    }
}
