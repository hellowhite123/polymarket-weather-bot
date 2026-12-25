//! ExecutionService 实现 -- gRPC 服务核心。
//!
//! 接收 Python 策略引擎的 AggregatedOrder, 转换为 PlaceOrderParams,
//! 调用 OrderFlow 执行下单, 返回 OrderResult。
//!
//! 同时维护内部风控状态 (持仓、PnL), 供 Python 端查询。

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use chrono::{TimeZone, Utc};
use tokio::sync::{broadcast, Mutex};
use tonic::{Request, Response, Status};

use crate::clob::client::ClobConfig;
use crate::fast::executor::FastExecutor;
use crate::fast::fill_records::{
    compute_slippage, now_secs, FailOutcome, FillLedger, FillRecord, RecordOutcome, SettlementPreview,
};
use crate::fast::fill_wal::{
    FillFact, FillWal, TradeLifecycleFact, TradeLifecycleWal, WalAppendError,
};
use crate::fast::market_events::{MarketEvent, TradeEvent};
use crate::fast::order_state::OrderStore;
use crate::fast::risk_engine::{BreachLevel, RiskEngine, TradeRiskOutcome};
use crate::fast::settlement_repo::{
    CommitOutcome, SettlementCommitRequest, SettlementRepo, SettlementRepoError, SettlementStatus,
    TradeFailedReversalAudit, TradeFailedReversalBackfill,
};
use crate::fast::state_sync::{InDoubtOrder, InDoubtResolution, RecoveryAction, RecoveryPlan};
use crate::fast::trade_lifecycle::{parse_trade_status, TradeStatus};
use crate::fast::trading_gate::TradingGate;
use crate::order::OrderFlow;
use crate::types::enums::{OrderType, Side};
use crate::wallet::WalletManager;

use super::polymarket as pb;

/// 方向映射: proto Direction -> Rust Side
///
/// BUY_YES: 买入 YES token -> Side::Buy
/// BUY_NO:  买入 NO token  -> Side::Buy（token_id 已指向正确的 outcome token）
///
/// 关键语义（P0-02 修复）：BUY_NO 绝不等同于 SELL YES。
/// Python 发送 BUY_NO 时必须传入 no_token_id；Rust 侧无论 BUY_YES / BUY_NO
/// 都是 Side::Buy，差别仅在于 token_id 指向 YES 还是 NO。
/// 未来若需平仓，应新增独立的 SELL_YES / SELL_NO 方向。
fn direction_to_side(direction: i32) -> Result<Side, Status> {
    match direction {
        x if x == pb::Direction::BuyYes as i32 => Ok(Side::Buy),
        x if x == pb::Direction::BuyNo as i32 => Ok(Side::Buy),
        _ => Err(Status::invalid_argument(format!("未知方向: {}", direction))),
    }
}

/// MT-P3-02-01：proto Direction → PostgreSQL `orders.direction` 权威值。
///
/// 未知方向一律 `Err`（fail-closed），**不得**回退到任何默认值。
/// 返回 `String` 错误而非 `Status`，避免把体积较大的 `tonic::Status` 带入本函数 Err 通道。
fn direction_to_db_direction(direction: i32) -> Result<&'static str, String> {
    match direction {
        x if x == pb::Direction::BuyYes as i32 => Ok("BUY_YES"),
        x if x == pb::Direction::BuyNo as i32 => Ok("BUY_NO"),
        _ => Err(format!("未知方向: {direction}")),
    }
}

/// 结算结果（MT-P3-03）。
#[derive(Debug, Clone, PartialEq)]
pub struct SettlementOutcome {
    pub settled_count: usize,
    pub pnl_delta: f64,
    /// DB 已存在且内容一致（未重复写入、未重复上报 PnL）。
    pub already_applied: bool,
}

impl SettlementOutcome {
    pub fn noop() -> Self {
        Self {
            settled_count: 0,
            pnl_delta: 0.0,
            already_applied: false,
        }
    }
}

/// 结算错误（必须沿调用链传播，禁止退化为 `(0, 0.0)`）。
#[derive(Debug, Clone, PartialEq)]
pub enum SettlementError {
    /// 非法输入（outcome/时间戳）；不改变风控状态。
    InvalidInput(String),
    /// 缺少生产 `settlement_id`（POC-3 前不得推导）。
    IdentityUnavailable(String),
    /// 成交缺少订单身份/方向，无法建立 PG 外键。
    UnresolvedFillIdentity(String),
    /// 同一结算身份内容冲突。
    Conflict(String),
    /// 持久化失败；`retryable` 表示可安全重试。
    Persistence { retryable: bool, detail: String },
    /// COMMIT 结果不确定且无法从权威状态判定。
    Uncertain(String),
    /// DB 已提交但内存提交失败。
    LedgerCommit(String),
}

impl std::fmt::Display for SettlementError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettlementError::InvalidInput(s) => write!(f, "结算输入非法: {s}"),
            SettlementError::IdentityUnavailable(s) => write!(f, "结算身份不可用: {s}"),
            SettlementError::UnresolvedFillIdentity(s) => write!(f, "成交身份不完整: {s}"),
            SettlementError::Conflict(s) => write!(f, "结算内容冲突: {s}"),
            SettlementError::Persistence { retryable, detail } => {
                write!(f, "结算持久化失败 (retryable={retryable}): {detail}")
            }
            SettlementError::Uncertain(s) => write!(f, "结算结果不确定: {s}"),
            SettlementError::LedgerCommit(s) => write!(f, "内存结算提交失败: {s}"),
        }
    }
}

impl SettlementError {
    /// 是否属于需要 fail-closed（Halt）的关键故障。
    pub fn is_fatal(&self) -> bool {
        !matches!(self, SettlementError::InvalidInput(_))
    }
}

/// Halt 持久化结果（P1-04）：区分“内存已关闭”与“durable 已落库”。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HaltDurability {
    /// 内存闩锁已关闭，且 `settlement_gate_state` 已持久化。
    MemoryAndDurable,
    /// 内存闩锁已关闭，但 durable 写入失败/未配置；重启可能丢失。
    MemoryOnly(String),
}

/// 把 CanonicalFill 的定点十进制文本还原为 f64（仅用于重建 FillFact；失败即 fail-closed）。
fn parse_canonical_f64(text: &str, field: &str) -> Result<f64, SettlementError> {
    text.parse::<f64>()
        .map_err(|e| SettlementError::InvalidInput(format!("{field} 规范化值解析失败 ({text}): {e}")))
}

/// 单条恢复动作结果（P2-07）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecoveryItemOutcome {
    Applied,
    Skipped(String),
    Failed(String),
}

/// 恢复计划逐项结果（P2-07：不得只返回动作数量）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecoveryApplyReport {
    pub items: Vec<RecoveryItemOutcome>,
    pub applied: usize,
    pub skipped: usize,
    pub failed: usize,
}

impl RecoveryApplyReport {
    fn push(&mut self, outcome: RecoveryItemOutcome) {
        match &outcome {
            RecoveryItemOutcome::Applied => self.applied += 1,
            RecoveryItemOutcome::Skipped(_) => self.skipped += 1,
            RecoveryItemOutcome::Failed(_) => self.failed += 1,
        }
        self.items.push(outcome);
    }
}

/// 已有订单状态 → 幂等返回的 OrderResult。
fn existing_order_result(existing: &crate::fast::order_state::OrderState) -> pb::OrderResult {
    use crate::fast::order_state::OrderStateStatus;
    let status = match existing.status {
        OrderStateStatus::Filled => pb::ExecutionStatus::Filled as i32,
        OrderStateStatus::PartialFilled => pb::ExecutionStatus::Partial as i32,
        OrderStateStatus::Live => pb::ExecutionStatus::Live as i32,
        OrderStateStatus::Rejected => pb::ExecutionStatus::Rejected as i32,
        OrderStateStatus::Cancelled => pb::ExecutionStatus::Cancelled as i32,
        _ => pb::ExecutionStatus::Pending as i32,
    };
    pb::OrderResult {
        order_id: existing.client_order_id.clone(),
        success: true,
        exchange_order_id: existing.exchange_order_id.clone().unwrap_or_default(),
        error_message: String::new(),
        timestamp: Utc::now().to_rfc3339(),
        filled_price: 0.0,
        filled_size: existing.filled_size,
        status,
        ..Default::default()
    }
}

/// unix 秒 → ISO 8601 字符串。
fn format_unix(secs: u64) -> String {
    chrono::DateTime::<chrono::Utc>::from_timestamp(secs as i64, 0)
        .map(|dt| dt.to_rfc3339())
        .unwrap_or_default()
}

/// A2 + B2：对账后的 TradingGate 输入决策（fail-closed，可单测）。
///
/// - 预留重建失败 → `(false, false)`（A2 冻结语义：预留不一致不得进入 READY）；
/// - 存在 unresolved（in-doubt 未唯一命中 / 无法分类的消失订单）→ 订单视为未同步，
///   闸门不得进入 READY（B2 冻结语义）；
/// - 否则透传 positions / orders 的同步结论。
pub fn gate_after_reconcile(
    pos_in_sync: bool,
    orders_in_sync: bool,
    reserve_rebuild_ok: bool,
    unresolved_count: usize,
) -> (bool, bool) {
    if !reserve_rebuild_ok {
        return (false, false);
    }
    if unresolved_count > 0 {
        return (pos_in_sync, false);
    }
    (pos_in_sync, orders_in_sync)
}

/// 根据 CLOB order status 映射执行状态（P0-03 修复：accepted ≠ filled）。
///
/// - matched → Filled（真实成交）
/// - live → Live（挂单未成交）
/// - delayed/pending → Pending
/// - 其他 → Rejected（或 success 时退化为 Pending）
fn map_execution_status(status: &str, success: bool) -> pb::ExecutionStatus {
    match status.to_lowercase().as_str() {
        "matched" => pb::ExecutionStatus::Filled,
        "live" => pb::ExecutionStatus::Live,
        "delayed" | "pending" => pb::ExecutionStatus::Pending,
        "cancelled" | "canceled" => pb::ExecutionStatus::Cancelled,
        "rejected" => pb::ExecutionStatus::Rejected,
        "expired" => pb::ExecutionStatus::Expired,
        _ if success => pb::ExecutionStatus::Pending,
        _ => pb::ExecutionStatus::Rejected,
    }
}

/// 根据 CLOB order status 判断真实成交数量（P0-04 修复：只记真实 fill）。
///
/// - matched → 从 making/taking 推导真实成交数量（R2-P0-03：matched ≠ 全额）
/// - live/pending 等 → 0（未成交）
fn filled_size_from_status(
    status: &str,
    _requested: f64,
    side: Side,
    making: &str,
    taking: &str,
) -> f64 {
    match status.to_lowercase().as_str() {
        "matched" => derive_filled_size(side, making, taking).unwrap_or(0.0),
        _ => 0.0,
    }
}

/// 根据 side 从 making/taking 推导真实成交数量（R2-P0-03：partial fill 正确）。
///
/// Polymarket CLOB 语义（maker 挂单 / taker 吃单）：
///   - BUY:  filled shares = takerAmount
///   - SELL: filled shares = makerAmount
fn derive_filled_size(side: Side, making: &str, taking: &str) -> Option<f64> {
    let maker = making.parse::<f64>().ok()?;
    let taker = taking.parse::<f64>().ok()?;
    if maker < 0.0 || taker < 0.0 {
        return None;
    }
    Some(match side {
        Side::Buy => taker,
        Side::Sell => maker,
    })
}

/// 根据 side 从 making/taking 推导成交价（R2-P0-21：不能无条件 maker/taker）。
///
/// Polymarket CLOB 语义：
///   - BUY:  price = makerAmount(USDC) / takerAmount(shares)
///   - SELL: price = takerAmount(USDC) / makerAmount(shares)
fn derive_price(side: Side, making: &str, taking: &str) -> Option<f64> {
    let maker = making.parse::<f64>().ok()?;
    let taker = taking.parse::<f64>().ok()?;
    if maker <= 0.0 || taker <= 0.0 {
        return None;
    }
    Some(match side {
        Side::Buy => maker / taker,
        Side::Sell => taker / maker,
    })
}

/// 返回 unix 秒对应的 UTC 日（"YYYY-MM-DD"），与 `risk_engine` 内部 `date_util` 口径一致。
///
/// 返回 `Option`：
/// - `Some(day)`：转换成功；
/// - `None`：`unix_secs` 超出 `i64` 范围（`i64::try_from` 失败）或超出 chrono 支持的
///   日期范围（`timestamp_opt(...).single() == None`）。**不得**以空串/默认值掩盖失败。
///
/// M1 / P0-RISK-001：`apply_settlement` 据此判定 `settlement_ts` 是否属于当日。
fn utc_day_of(unix_secs: u64) -> Option<String> {
    let secs = i64::try_from(unix_secs).ok()?;
    Utc.timestamp_opt(secs, 0)
        .single()
        .map(|dt| dt.format("%Y-%m-%d").to_string())
}

/// 结算日归属判定（纯函数，可单测）。
///
/// - `Ok(true)`：`settlement_ts` 与 `now` 属**同一 UTC 日** → 允许累加今日 `DailyLossLimit`；
/// - `Ok(false)`：`settlement_ts` 属**更早的 UTC 日**（历史跨日迟到）→ 跳过今日累加；
/// - `Err(e)`：任一时间戳无法转换为 UTC 日（溢出 / chrono 不支持），或 `settlement_ts`
///   属于**未来的 UTC 日**（入口容差内跨 UTC 午夜，异常时间戳）→ **FAIL-CLOSED**，
///   调用方不得将其视为跨日、不得静默跳过风控。
fn classify_settlement_day(settlement_ts: u64, now: u64) -> Result<bool, String> {
    let settle_day = utc_day_of(settlement_ts)
        .ok_or_else(|| format!("settlement_ts={settlement_ts} 无法转换为 UTC 日"))?;
    let today = utc_day_of(now).ok_or_else(|| format!("now={now} 无法转换为 UTC 日"))?;
    if settle_day == today {
        Ok(true)
    } else if settle_day > today {
        // 未来 UTC 日异常（YYYY-MM-DD 零填充，字符串序与日期序一致）：
        // 不得误标为「历史迟到」，按转换失败同等 FAIL-CLOSED 处理。
        Err(format!(
            "settlement_ts={settlement_ts} 属于未来 UTC 日 {settle_day}（今日 {today}），异常时间戳"
        ))
    } else {
        Ok(false)
    }
}

/// 执行服务实现。
#[derive(Clone)]
pub struct ExecutionServiceImpl {
    /// 下单流程 (内部封装了 ClobClient + WalletManager)
    order_flow: Arc<Mutex<OrderFlow>>,

    /// 钱包管理器
    wallet_manager: Arc<WalletManager>,

    /// 钱包地址
    wallet_address: String,

    /// 钱包密码
    password: String,

    /// 钱包是否已加载
    wallet_loaded: bool,

    /// API 凭证是否已设置
    api_creds_set: bool,

    /// 启动时间
    start_time: Instant,

    /// 内部风控状态
    risk_state: Arc<Mutex<RiskStateInternal>>,

    /// 亚秒级执行器（可选）。设置后 `place_order` 走 fast path，
    /// 消除 PBKDF2 与 tick 往返，本地计算压进 100ms 预算。
    fast_executor: Option<Arc<FastExecutor>>,

    /// 成交记录账簿 —— 统一记录每笔订单的下单/成交/结算完整字段。
    fill_ledger: Arc<FillLedger>,

    /// 订单状态存储 —— 状态机 + 幂等去重（R2-P0-05/06）。
    order_store: Arc<OrderStore>,

    /// 交易闸门 —— 未达到 READY 时禁止新订单进入执行路径。
    trading_gate: Arc<TradingGate>,

    /// 风控引擎（可选）—— 挂载后 place_order 强制走 pre_check（R2-P0-08）。
    risk_engine: Option<Arc<RiskEngine>>,

    /// 成交耐久日志（MT-P3-01，可选）—— 挂载后 `on_market_trade` 先 `append + fsync` 成功再更新内存。
    fill_wal: Option<Arc<FillWal>>,

    /// 独立 Trade 生命周期 WAL（NEX-003 Stage 2B-1，可选）——`set_fill_wal` 自动打开同目录
    /// sidecar（`<fill_wal_stem>.lifecycle.wal`）；已挂载 FillWal/require_fill_wal 时必须存在。
    trade_lifecycle_wal: Option<Arc<TradeLifecycleWal>>,

    /// 结算 D1 仓储（MT-P3-03，可选）—— 挂载后 `apply_settlement` 必须同步等待 PG COMMIT。
    settlement_repo: Option<Arc<SettlementRepo>>,

    /// P0-02：production 下成交处理必须先有耐久 WAL；未挂载时 fail-closed。
    require_fill_wal: bool,

    /// DEC-0012 v4：要求结算事件携带 condition/winner（生产启用后拒绝旧事件）。
    require_settlement_identity: bool,

    /// DEC-0007 / T-02：durable Halt 写库失败时的进程级致命信号。
    fatal_shutdown: Arc<crate::fast::fatal_shutdown::FatalShutdown>,
}

/// 内部风控状态 (对应 proto RiskState)。
#[derive(Default)]
struct RiskStateInternal {
    /// 持仓 {token_id: 数量}
    positions: HashMap<String, f64>,

    /// 当日盈亏 (USDC)
    daily_pnl: f64,

    /// 每日亏损熔断
    daily_circuit_breaker: bool,

    /// 手动熔断
    manual_halt: bool,

    /// 上次重置日期
    last_reset_date: String,
}

impl RiskStateInternal {
    fn to_proto(&self) -> pb::RiskState {
        let positions: Vec<pb::PositionEntry> = self
            .positions
            .iter()
            .map(|(tid, qty)| pb::PositionEntry {
                token_id: tid.clone(),
                quantity: *qty,
            })
            .collect();

        pb::RiskState {
            positions,
            settlement_times: Vec::new(), // TODO: 从市场数据获取
            daily_pnl: self.daily_pnl,
            daily_circuit_breaker: self.daily_circuit_breaker,
            manual_halt: self.manual_halt,
            last_reset_date: self.last_reset_date.clone(),
        }
    }

    fn snapshot(&self) -> pb::RiskState {
        self.to_proto()
    }
}

/// NEX-003 Stage 2B-1：单条 `TradeEvent` 的处理结果（内部用于 `on_market_trade` 与
/// `apply_recovery` 精确区分 Applied / Duplicate / 迟到忽略 / fail-closed）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TradeProcessOutcome {
    /// 首次生效（MATCHED 占位 / CONFIRMED 入账 / FAILED 冲销或首见登记）。
    Applied,
    /// 同态重复，幂等无变更。
    Duplicate,
    /// CONFIRMED 后迟到 MATCHED：幂等忽略，无变更。
    LateMatchedIgnored,
    /// 校验/WAL/账务/风控失败，已 fail-closed Halt（无部分内存变更）。
    FailedClosed,
}

impl ExecutionServiceImpl {
    /// 创建新的执行服务实例。
    ///
    /// Args:
    ///   order_flow: 已初始化的 OrderFlow (含 ClobClient + WalletManager)
    ///   wallet_address: 钱包地址
    ///   password: 钱包密码
    pub fn new(
        order_flow: OrderFlow,
        wallet_manager: Arc<WalletManager>,
        wallet_address: String,
        password: String,
        trading_gate: Arc<TradingGate>,
    ) -> Self {
        Self {
            order_flow: Arc::new(Mutex::new(order_flow)),
            wallet_manager,
            wallet_address,
            password,
            wallet_loaded: true,
            api_creds_set: false,
            start_time: Instant::now(),
            risk_state: Arc::new(Mutex::new(RiskStateInternal {
                last_reset_date: Utc::now().format("%Y-%m-%d").to_string(),
                ..Default::default()
            })),
            fast_executor: None,
            fill_ledger: Arc::new(FillLedger::new()),
            order_store: Arc::new(OrderStore::new()),
            trading_gate,
            risk_engine: None,
            fill_wal: None,
            trade_lifecycle_wal: None,
            settlement_repo: None,
            require_fill_wal: false,
            require_settlement_identity: false,
            fatal_shutdown: Arc::new(crate::fast::fatal_shutdown::FatalShutdown::new()),
        }
    }
    /// 获取当前本地仍处于活动状态的远端订单 ID。
    ///
    /// 用于 StateSync 启动对账。
    pub fn snapshot_pending_exchange_order_ids(&self) -> std::collections::HashSet<String> {
        self.order_store.pending_exchange_order_ids()
    }

    /// B2 / P1-009：in-doubt（下单结果未知）订单快照，供 StateSync 匹配远端 open order。
    ///
    /// in-doubt = Received 且无 exchange_order_id（submit 超时 / 5xx，结果未知）；
    /// 这类订单无法参与按 exchange id 的对账（P1-009 根因），必须单独解析。
    pub fn snapshot_in_doubt_orders(&self) -> Vec<InDoubtOrder> {
        self.order_store
            .in_doubt_orders()
            .iter()
            .map(|st| InDoubtOrder {
                client_order_id: st.client_order_id.clone(),
                token_id: st.token_id.clone(),
                side: st.side.clone(),
                price: st.limit_price,
                size: st.requested_size,
                created_at: st.created_at,
            })
            .collect()
    }

    /// B2：应用 in-doubt 解析结果（唯一命中 → Received→Submitted 绑定）。
    ///
    /// 幂等：重复应用为 no-op（`bind_remote_order` 对已绑定 / 一对一冲突返回 None），
    /// 重放对账不产生状态翻转、不改变预留。返回成功绑定数量。
    pub fn apply_in_doubt_resolution(&self, resolution: &InDoubtResolution) -> usize {
        let mut bound = 0usize;
        for b in &resolution.bindings {
            match self
                .order_store
                .bind_remote_order(&b.client_order_id, &b.exchange_order_id)
            {
                Some(_) => {
                    bound += 1;
                    tracing::info!(
                        client_order_id = %b.client_order_id,
                        exchange_order_id = %b.exchange_order_id,
                        via = ?b.via,
                        "B2: in-doubt 订单绑定远端 open order（Received → Submitted）"
                    );
                }
                None => tracing::warn!(
                    client_order_id = %b.client_order_id,
                    exchange_order_id = %b.exchange_order_id,
                    "B2: in-doubt 绑定跳过（幂等重放 / 一对一冲突），保持原状态"
                ),
            }
        }
        for c in &resolution.ambiguous {
            tracing::warn!(
                client_order_id = %c,
                "B2: in-doubt fingerprint 命中不唯一（ambiguous），保持 unresolved"
            );
        }
        for u in &resolution.unresolved {
            if !resolution.ambiguous.contains(u) {
                tracing::warn!(
                    client_order_id = %u,
                    "B2: in-doubt 无唯一命中，保持 unresolved（保守持有预留，TTL 到期不释放）"
                );
            }
        }
        bound
    }

    /// 获取当前本地风险状态中的仓位快照。
    ///
    /// 用于 StateSync 启动对账。
    pub async fn snapshot_positions(&self) -> std::collections::HashMap<String, f64> {
        self.risk_state.lock().await.positions.clone()
    }
    /// 创建用于测试的 Mock 实例 (不连接真实 API)。
    pub fn new_mock() -> Self {
        let wallet_mgr = Arc::new(WalletManager::new("keystore_mock.json"));
        let flow = OrderFlow::new(wallet_mgr.clone(), ClobConfig::default());
        Self {
            order_flow: Arc::new(Mutex::new(flow)),
            wallet_manager: wallet_mgr,
            wallet_address: String::new(),
            password: String::new(),
            wallet_loaded: false,
            api_creds_set: false,
            start_time: Instant::now(),
            risk_state: Arc::new(Mutex::new(RiskStateInternal {
                last_reset_date: Utc::now().format("%Y-%m-%d").to_string(),
                ..Default::default()
            })),
            fast_executor: None,
            fill_ledger: Arc::new(FillLedger::new()),
            order_store: Arc::new(OrderStore::new()),
            trading_gate: Arc::new(TradingGate::new()),
            risk_engine: None,
            fill_wal: None,
            trade_lifecycle_wal: None,
            settlement_repo: None,
            require_fill_wal: false,
            require_settlement_identity: false,
            fatal_shutdown: Arc::new(crate::fast::fatal_shutdown::FatalShutdown::new()),
        }
    }

    /// 挂载成交耐久日志（MT-P3-01）。此后 `on_market_trade` 强制先写 WAL + fsync 再改内存账簿。
    ///
    /// NEX-003 Stage 2B-1：同时自动打开同目录独立生命周期 WAL sidecar
    /// （`<fill_wal_stem>.lifecycle.wal`），使既有调用方仅调用本方法即可获得
    /// FillFact WAL + TradeLifecycle WAL 双写；打开失败则保持 None 并由 `on_market_trade` fail-closed。
    pub fn set_fill_wal(&mut self, wal: Arc<FillWal>) {
        let lifecycle_path = wal.path().with_extension("lifecycle.wal");
        match TradeLifecycleWal::open(&lifecycle_path) {
            Ok(lifecycle_wal) => {
                self.trade_lifecycle_wal = Some(Arc::new(lifecycle_wal));
            }
            Err(e) => {
                tracing::warn!(
                    "set_fill_wal: 打开生命周期 WAL sidecar 失败 path={}: {e}（on_market_trade 将 fail-closed）",
                    lifecycle_path.display()
                );
                self.trade_lifecycle_wal = None;
            }
        }
        self.fill_wal = Some(wal);
    }

    /// 显式挂载独立 Trade 生命周期 WAL（NEX-003 Stage 2B-1；测试/装配可注入自定义路径）。
    pub fn set_trade_lifecycle_wal(&mut self, wal: Arc<TradeLifecycleWal>) {
        self.trade_lifecycle_wal = Some(wal);
    }

    /// 只读访问已挂载的生命周期 WAL（供测试/运维断言追加结果）。
    pub fn trade_lifecycle_wal(&self) -> Option<&Arc<TradeLifecycleWal>> {
        self.trade_lifecycle_wal.as_ref()
    }

    /// 挂载结算 D1 仓储（MT-P3-03）。挂载后 `apply_settlement` 走 PG D1，必须携带 `settlement_id`。
    pub fn set_settlement_repo(&mut self, repo: Arc<SettlementRepo>) {
        self.settlement_repo = Some(repo);
    }

    /// P0-02：production 下要求成交必须先写耐久 WAL；未挂载时拒绝处理并 Halt。
    pub fn set_require_fill_wal(&mut self, required: bool) {
        self.require_fill_wal = required;
    }

    /// DEC-0012：要求结算事件携带 `condition_id/winning_asset_id`。
    /// 启用后旧事件（None）一律 fail-closed。
    pub fn set_require_settlement_identity(&mut self, required: bool) {
        self.require_settlement_identity = required;
    }

    /// DEC-0007 / T-02：durable Halt 写库失败 → 置进程级致命信号。
    ///
    /// 本方法**不退出进程**；由 `src/bin/server.rs` 的生命周期管理层执行
    /// 停止消费、写 sidecar、非零退出。
    pub fn trigger_fatal(&self, trade_id: &str, reason: &str) {
        self.fatal_shutdown.trigger(trade_id, reason);
    }

    /// 是否已进入致命关闭流程（消费循环据此停止接收新事件）。
    pub fn fatal_pending(&self) -> bool {
        self.fatal_shutdown.is_pending()
    }

    /// 供服务生命周期管理层等待/读取致命事件。
    pub fn fatal_shutdown(&self) -> Arc<crate::fast::fatal_shutdown::FatalShutdown> {
        self.fatal_shutdown.clone()
    }

    /// 结算账户 ID：生产使用钱包地址（小写）；未配置时回退 `default`（仅内存/测试）。
    fn settlement_account_id(&self) -> String {
        if self.wallet_address.trim().is_empty() {
            "default".to_string()
        } else {
            self.wallet_address.to_lowercase()
        }
    }

    /// 持久化 Halt（内存闩锁 + PG `settlement_gate_state`，后者 best-effort）。
    /// 持久化 Halt（内存闩锁 + PG `settlement_gate_state`）。
    ///
    /// 返回 [`HaltDurability`]，调用方可区分“仅内存 Halt”与“durable 已落库”；
    /// 持久化失败不得伪装成功（P1-04）。
    async fn halt_persisted(&self, reason: &str) -> HaltDurability {
        // 先关内存闸门：即使 durable 写入失败，当前进程也必须停单。
        self.trading_gate.halt(reason.to_string());
        let Some(repo) = self.settlement_repo.as_ref() else {
            return HaltDurability::MemoryOnly(
                "未配置 SettlementRepo（无 durable Halt）".to_string(),
            );
        };
        match repo
            .persist_halt(&self.settlement_account_id(), reason, "settlement")
            .await
        {
            Ok(()) => HaltDurability::MemoryAndDurable,
            Err(e) => {
                tracing::error!("持久化 Halt 失败（内存已 Halt，重启可能丢失）: {e}");
                HaltDurability::MemoryOnly(e.to_string())
            }
        }
    }

    /// 挂载亚秒级执行器。此后 `place_order` 优先走 fast path。
    ///
    /// 注意：应在挂载前对 `FastExecutor` 调用过 `init_api_key`（预热钱包/
    /// 连接/域分隔符），否则首笔单会付出一次 PBKDF2 代价。
    pub fn set_fast_executor(&mut self, fe: Arc<FastExecutor>) {
        self.fast_executor = Some(fe);
    }

    /// 挂载风控引擎。此后 `place_order` 强制走 pre_check（R2-P0-08）。
    pub fn set_risk_engine(&mut self, re: Arc<RiskEngine>) {
        self.risk_engine = Some(re);
    }

    /// 获取成交记录账簿引用。
    pub fn fill_ledger(&self) -> &Arc<FillLedger> {
        &self.fill_ledger
    }

    /// 列出全部成交记录（JSON 字符串）。
    pub fn list_fills_json(&self) -> String {
        self.fill_ledger.to_json()
    }

    /// NEX-003 Stage 2C-3：启动恢复——把 `FillLedger` 中由 lifecycle WAL 重放还原的
    /// pending trades 恢复到 `RiskEngine` pending 暴露与 `risk_state.positions` 净仓位。
    ///
    /// - **仅启动恢复使用**：pending 后续仍由 `on_market_trade` 的 CONFIRMED/FAILED 收敛；
    ///   本方法不写 WAL、不改 confirmed ledger/PnL、不发网络请求、不调用 cancel；
    /// - `risk_engine == None`（内存 mock/无风控）→ `Ok(0)`；
    /// - 每个 pending 调 `RiskEngine::on_trade_matched(..., reserve_release=None)`：
    ///   重启后没有订单级预留可释放，保守持有、不猜测/不释放预留；
    ///   使用 `rec.order_id` 作为 order_id；
    /// - `Applied` → `risk_state.positions` 加 signed qty（BUY +size / SELL -size，
    ///   与 `on_market_trade` MATCHED 路径一致）；`Duplicate` → 已恢复过（如 StateSync
    ///   `apply_recovery` 已处理），不再累加 `risk_state`；
    /// - 其他结果 / Err / 未知 side → 返回 `Err`（调用方 fail-closed Halt），不得静默忽略；
    /// - 重复调用幂等：第二次全部 `Duplicate`，返回 `Ok(0)` 且 `risk_state` 不重复累加。
    pub async fn restore_pending_risk_from_ledger(&self) -> Result<usize, String> {
        let Some(re) = self.risk_engine.as_ref() else {
            return Ok(0);
        };
        let pending = self.fill_ledger.pending_list();
        let mut restored = 0usize;
        for rec in pending {
            let side = match rec.side.as_str() {
                "BUY" => Side::Buy,
                "SELL" => Side::Sell,
                other => {
                    return Err(format!(
                        "恢复 pending 风控失败：未知 side trade_id={} order_id={} side={:?}",
                        rec.trade_id, rec.order_id, other
                    ));
                }
            };
            let filled_notional = rec.filled_price * rec.size;
            match re.on_trade_matched(
                &rec.trade_id,
                &rec.order_id,
                &rec.token_id,
                side,
                rec.size,
                filled_notional,
                None,
            ) {
                Ok(TradeRiskOutcome::Applied) => {
                    let mut rs = self.risk_state.lock().await;
                    let entry = rs.positions.entry(rec.token_id.clone()).or_insert(0.0);
                    match side {
                        Side::Buy => *entry += rec.size,
                        Side::Sell => *entry -= rec.size,
                    }
                    restored += 1;
                }
                Ok(TradeRiskOutcome::Duplicate) => {
                    // 已恢复过（如 StateSync apply_recovery / 上次 restore）：不重复累加 risk_state。
                }
                Ok(other) => {
                    return Err(format!(
                        "恢复 pending 风控结果异常 trade_id={} order_id={}: {:?}",
                        rec.trade_id, rec.order_id, other
                    ));
                }
                Err(e) => {
                    return Err(format!(
                        "恢复 pending 风控失败 trade_id={} order_id={}: {e}",
                        rec.trade_id, rec.order_id
                    ));
                }
            }
        }
        Ok(restored)
    }

    /// 结算事件统一入口（MT-P3-03）。
    ///
    /// **唯一性**：全仓唯一结算消费与风险入账入口。
    ///
    /// 两种模式：
    /// 1. **未挂载 `SettlementRepo`**：保持 M1 进程内闭环（仅内存，非生产）。
    /// 2. **已挂载 `SettlementRepo`**：`Preview → PG D1 COMMIT → 内存 commit → report_pnl`；
    ///    缺少 `settlement_id`、身份不完整、内容冲突或持久化失败均返回 `Err` 并 fail-closed。
    pub async fn apply_settlement(
        &self,
        token_id: &str,
        outcome: f64,
        settlement_ts: u64,
    ) -> Result<SettlementOutcome, SettlementError> {
        self.apply_settlement_with_id(token_id, outcome, settlement_ts, None)
            .await
    }

    /// 携带结算身份（`settlement_id`）的入口；由唯一消费者传入。
    pub async fn apply_settlement_with_id(
        &self,
        token_id: &str,
        outcome: f64,
        settlement_ts: u64,
        settlement_id: Option<&str>,
    ) -> Result<SettlementOutcome, SettlementError> {
        self.apply_settlement_with_resolution(
            token_id,
            outcome,
            settlement_ts,
            settlement_id,
            None,
            None,
        )
        .await
    }

    /// DEC-0012：携带逻辑身份（condition + winner）的入口。
    pub async fn apply_settlement_with_resolution(
        &self,
        token_id: &str,
        outcome: f64,
        settlement_ts: u64,
        settlement_id: Option<&str>,
        condition_id: Option<&str>,
        winning_asset_id: Option<&str>,
    ) -> Result<SettlementOutcome, SettlementError> {
        self.apply_settlement_at(
            token_id,
            outcome,
            settlement_ts,
            now_secs(),
            settlement_id,
            condition_id,
            winning_asset_id,
        )
        .await
    }

    /// 核心逻辑（`now` / 结算身份可注入）。
    #[allow(clippy::too_many_arguments)]
    async fn apply_settlement_at(
        &self,
        token_id: &str,
        outcome: f64,
        settlement_ts: u64,
        now: u64,
        settlement_id: Option<&str>,
        condition_id: Option<&str>,
        winning_asset_id: Option<&str>,
    ) -> Result<SettlementOutcome, SettlementError> {
        // DEC-0012：生产启用身份门禁后，旧事件（无 condition/winner）fail-closed。
        if self.require_settlement_identity
            && (condition_id.is_none() || winning_asset_id.is_none())
        {
            let detail = "缺少 condition_id/winning_asset_id（DEC-0012 身份门禁）".to_string();
            tracing::error!("apply_settlement: {detail} token={token_id}");
            self.halt_persisted(&detail).await;
            return Err(SettlementError::IdentityUnavailable(detail));
        }
        // 1. 入口 FAIL-CLOSED 校验（不改变风控状态）
        if !outcome.is_finite() || !(0.0..=1.0).contains(&outcome) {
            tracing::error!(
                "apply_settlement: 非法 outcome={} token={} 拒绝处理（FAIL-CLOSED）",
                outcome,
                token_id
            );
            return Err(SettlementError::InvalidInput(format!(
                "非法 outcome={outcome}"
            )));
        }
        if settlement_ts == 0 {
            tracing::error!(
                "apply_settlement: settlement_ts=0 token={} 拒绝处理（FAIL-CLOSED）",
                token_id
            );
            return Err(SettlementError::InvalidInput("settlement_ts=0".into()));
        }
        if settlement_ts > now + 3600 {
            tracing::error!(
                "apply_settlement: 未来异常 settlement_ts={} (now={}) token={} 拒绝处理（FAIL-CLOSED）",
                settlement_ts,
                now,
                token_id
            );
            return Err(SettlementError::InvalidInput(format!(
                "未来异常 settlement_ts={settlement_ts}"
            )));
        }

        // 2. 已挂载 D1 Repo → PostgreSQL 事务路径（Preview → COMMIT → 内存 commit）
        if let Some(repo) = self.settlement_repo.as_ref() {
            return self
                .apply_settlement_pg(
                    repo,
                    token_id,
                    outcome,
                    settlement_ts,
                    now,
                    settlement_id,
                    condition_id,
                    winning_asset_id,
                )
                .await;
        }

        // 3. 未挂载 Repo → 保持 M1 进程内闭环（非生产路径，仅内存）
        let (settled, pnl_delta) =
            match self
                .fill_ledger
                .settle_by_token_with_pnl(token_id, outcome, settlement_ts)
            {
                Ok(v) => v,
                Err(e) => {
                    let detail = format!("结算 PnL 计算失败（未知 side 等）: {e}");
                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                    self.halt_persisted(&detail).await;
                    return Err(SettlementError::LedgerCommit(detail));
                }
            };
        if settled == 0 {
            return Ok(SettlementOutcome::noop());
        }
        if !pnl_delta.is_finite() {
            tracing::error!(
                "apply_settlement: 非有限 pnl_delta={} token={}，不上报风控（FAIL-CLOSED 告警）",
                pnl_delta,
                token_id
            );
            return Err(SettlementError::InvalidInput(format!(
                "非有限 pnl_delta={pnl_delta}"
            )));
        }

        self.report_settlement_pnl(token_id, settlement_ts, settled, pnl_delta, now)
            .await;
        Ok(SettlementOutcome {
            settled_count: settled,
            pnl_delta,
            already_applied: false,
        })
    }

    /// COMMIT 已确认持久化后提交内存；失败必须 Halt 且返回 `LedgerCommit`（SVC-01/02）。
    async fn commit_memory_or_halt(
        &self,
        preview: &SettlementPreview,
        settled_at: u64,
    ) -> Result<(usize, f64), SettlementError> {
        match self.fill_ledger.commit_settlement(preview, settled_at) {
            Ok(v) => Ok(v),
            Err(e) => {
                let detail =
                    format!("DB 已 COMMIT 但内存结算提交失败（集合/字段/PnL 不一致，需恢复）: {e}");
                tracing::error!("apply_settlement: {detail}");
                self.halt_persisted(&detail).await;
                Err(SettlementError::LedgerCommit(detail))
            }
        }
    }

    /// 无待结算成交时的状态收敛：只有 `Missing` / `Accounted` 才算成功。
    /// `PENDING` / `RETRYABLE` / `FAILED` 一律不得伪装成成功 noop（SVC-03）。
    async fn settle_without_pending_fills(
        &self,
        repo: &SettlementRepo,
        account_id: &str,
        settlement_id: &str,
    ) -> Result<SettlementOutcome, SettlementError> {
        match repo.query_state(account_id, settlement_id).await {
            Ok(SettlementStatus::Accounted { pnl_delta }) => {
                // 内存没有任何成交事实：无法证明 DB 已 ACCOUNTED 的成交集合与本次
                // 请求一致。不得仅凭 ACCOUNTED 返回 AlreadyApplied（P0-01）。
                let detail = format!(
                    "内存无成交事实，无法证明与已 ACCOUNTED 结算一致（db_pnl={pnl_delta}；\
                     Schema v3.1 缺少 fills.settlement_id，需审批 migration）"
                );
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                Err(SettlementError::Conflict(detail))
            }
            Ok(SettlementStatus::Missing) => Ok(SettlementOutcome::noop()),
            Ok(SettlementStatus::Pending) | Ok(SettlementStatus::Retryable) => {
                let detail = "持久化结算处于 PENDING/RETRYABLE，但内存无待结算成交（不得视为成功）"
                    .to_string();
                let _ = repo
                    .mark_retryable(account_id, settlement_id, &detail, None)
                    .await;
                self.halt_persisted(&detail).await;
                Err(SettlementError::Persistence {
                    retryable: true,
                    detail,
                })
            }
            Ok(SettlementStatus::Failed) => {
                let detail = "持久化结算已 FAILED，但内存无待结算成交（需人工处置）".to_string();
                self.halt_persisted(&detail).await;
                Err(SettlementError::Persistence {
                    retryable: false,
                    detail,
                })
            }
            Err(e) => {
                let detail = format!("查询结算状态失败: {e}");
                self.halt_persisted(&detail).await;
                Err(SettlementError::Persistence {
                    retryable: true,
                    detail,
                })
            }
        }
    }

    /// 结算日归属 + 日亏上报（仅在结算事实已持久/已入账后调用）。
    async fn report_settlement_pnl(
        &self,
        token_id: &str,
        settlement_ts: u64,
        settled: usize,
        pnl_delta: f64,
        now: u64,
    ) {
        // 3. 结算日归属三态判定
        match classify_settlement_day(settlement_ts, now) {
            // 同 UTC 日 → 上报日亏风控 + 同步投影
            Ok(true) => {
                if let Some(re) = self.risk_engine.as_ref() {
                    let level = re.report_pnl(pnl_delta);
                    let mut rs = self.risk_state.lock().await;
                    rs.daily_pnl = re.daily_pnl();
                    rs.daily_circuit_breaker = level >= BreachLevel::Restricted;
                    tracing::info!(
                        "apply_settlement: token={} 结算 {} 笔 pnl_delta={:.4} 日亏级别={} daily_pnl={:.2}",
                        token_id,
                        settled,
                        pnl_delta,
                        level,
                        rs.daily_pnl
                    );
                } else {
                    tracing::error!(
                        "apply_settlement: RiskEngine 未挂载，结算 PnL 无法进入日亏风控（FAIL-CLOSED 告警）token={} pnl_delta={:.4}",
                        token_id,
                        pnl_delta
                    );
                }
            }
            // 跨日迟到 → 跳过今日累加（结算事实已按权威 settlement_ts 入账）
            Ok(false) => {
                tracing::warn!(
                    "apply_settlement: 跨日迟到结算 token={} settlement_ts={} pnl_delta={:.4} —— 跳过今日 DailyLossLimit 累加（权威归属交 PG accounting_effects）",
                    token_id,
                    settlement_ts,
                    pnl_delta
                );
            }
            // 日期转换失败 / 未来日异常 → FAIL-CLOSED halt 闩锁（后台对账不可恢复）；
            // 绝不视为跨日、绝不静默跳过风控；PnL 无自动追回（依赖 M2 PG accounting_effects）。
            Err(e) => {
                tracing::error!(
                    "apply_settlement: 结算日归属判定失败（FAIL-CLOSED halt 停新单，PnL 未自动追回）token={} settlement_ts={}: {e}",
                    token_id,
                    settlement_ts
                );
                self.trading_gate.halt(format!(
                    "结算日归属判定失败 token={} settlement_ts={}: {e}（PnL 未追回，需人工处置）",
                    token_id, settlement_ts
                ));
            }
        }
    }

    /// PG D1 路径：Preview（快照）→ COMMIT → 内存 commit → `report_pnl`。
    ///
    /// - Preview 生成稳定快照，Commit 用同一快照校验内存未被并发修改（FR-002/FR-008）；
    /// - COMMIT 明确失败（事务回滚）与结果不确定（`Ambiguous`）严格区分（SR-001）；
    /// - 所有 `Accounted` 恢复路径的内存 commit 失败都必须 Halt 并返回错误（SVC-01/02）。
    #[allow(clippy::too_many_arguments)]
    async fn apply_settlement_pg(
        &self,
        repo: &SettlementRepo,
        token_id: &str,
        outcome: f64,
        settlement_ts: u64,
        now: u64,
        settlement_id: Option<&str>,
        condition_id: Option<&str>,
        winning_asset_id: Option<&str>,
    ) -> Result<SettlementOutcome, SettlementError> {
        let account_id = self.settlement_account_id();
        let sid = settlement_id
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string);
        let Some(sid) = sid else {
            let detail = "缺少生产 settlement_id（POC-3 前禁止推导/硬编码）".to_string();
            tracing::error!("apply_settlement: {detail} token={token_id}（FAIL-CLOSED）");
            self.halt_persisted(&format!("{detail} token={token_id}"))
                .await;
            return Err(SettlementError::IdentityUnavailable(detail));
        };

        // 测试夹具：旧测试未提供逻辑身份时，由 sid 生成确定性 condition；
        // 生产构建不包含此分支（要求事件必须携带真实 condition/winner）。
        #[cfg(test)]
        let (condition_id, winning_asset_id) = if condition_id.is_none() {
            let cid: &'static str =
                Box::leak(crate::fast::fill_wal::sha256_hex(sid.as_bytes()).into_boxed_str());
            (Some(cid), Some("1"))
        } else {
            (condition_id, winning_asset_id)
        };
        #[cfg(test)]
        if let (Some(cid), Some(wid)) = (condition_id, winning_asset_id) {
            if let Err(e) = repo.seed_test_finality(cid, wid).await {
                let detail = format!("seed finality 失败: {e}");
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                return Err(SettlementError::Persistence {
                    retryable: true,
                    detail,
                });
            }
        }

        // Preview：只读快照（身份 + 关键字段 + 稳定顺序 + 摘要）
        let preview = match self.fill_ledger.preview_settlement(token_id, outcome) {
            Ok(p) => p,
            Err(e) => {
                let detail = format!("结算 Preview 失败（成交 side 非法等）: {e}");
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                return Err(SettlementError::LedgerCommit(detail));
            }
        };
        // 空 Preview 不能直接当作成功：内存可能已结算（需要按 settled_at 复核），
        // 也可能缺失成交事实（必须 fail-closed）。
        let mut expected = preview;
        let already_settled = expected.fills.is_empty();
        if already_settled {
            expected = match self
                .fill_ledger
                .preview_settled(token_id, outcome, settlement_ts)
            {
                Ok(p) => p,
                Err(e) => {
                    let detail = format!("已结算成交快照失败: {e}");
                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                    self.halt_persisted(&detail).await;
                    return Err(SettlementError::LedgerCommit(detail));
                }
            };
            if expected.fills.is_empty() {
                return self
                    .settle_without_pending_fills(repo, &account_id, &sid)
                    .await;
            }
        }

        // 构造逐笔事实；缺失订单身份/方向 → fail-closed（不得默认值）
        let mut facts: Vec<FillFact> = Vec::with_capacity(expected.fills.len());
        for rec in &expected.fills {
            let canonical = &rec.canonical;
            let existing = self
                .order_store
                .get_by_exchange_order_id(&canonical.order_id);
            let client_order_id = existing.as_ref().map(|s| s.client_order_id.clone());
            let direction = existing.as_ref().and_then(|s| s.direction.clone());
            let unresolved = client_order_id.as_deref().unwrap_or("").trim().is_empty()
                || !matches!(direction.as_deref(), Some("BUY_YES") | Some("BUY_NO"));
            if unresolved {
                let detail = format!(
                    "成交缺少订单身份/方向，无法 D1 投影 trade_id={} order_id={}",
                    canonical.trade_id, canonical.order_id
                );
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                return Err(SettlementError::UnresolvedFillIdentity(detail));
            }
            facts.push(FillFact {
                account_id: account_id.clone(),
                trade_id: canonical.trade_id.clone(),
                exchange_order_id: canonical.order_id.clone(),
                client_order_id,
                direction,
                token_id: canonical.token_id.clone(),
                side: canonical.side.clone(),
                limit_price: parse_canonical_f64(&canonical.limit_price, "limit_price")?,
                filled_price: parse_canonical_f64(&canonical.filled_price, "filled_price")?,
                size: parse_canonical_f64(&canonical.size, "size")?,
                fee: parse_canonical_f64(&canonical.fee, "fee")?,
                fee_rate_bps: canonical
                    .fee_rate_bps
                    .as_deref()
                    .map(|v| parse_canonical_f64(v, "fee_rate_bps").map(|x| x.round() as u64))
                    .transpose()?,
                filled_at: u64::try_from(canonical.filled_at)
                    .map_err(|_| SettlementError::InvalidInput("filled_at 非法".into()))?,
            });
        }

        let request = SettlementCommitRequest {
            account_id: &account_id,
            settlement_id: &sid,
            token_id,
            outcome,
            settlement_ts,
            pnl_delta: expected.total_pnl,
            condition_id,
            winning_asset_id,
            fills: &facts,
        };

        // 内存已结算：只做持久化身份复核，不重复内存提交 / report_pnl。
        if already_settled {
            return match repo.verify_already_applied(&request).await {
                Ok(_) => Ok(SettlementOutcome {
                    settled_count: expected.fills.len(),
                    pnl_delta: expected.total_pnl,
                    already_applied: true,
                }),
                Err(e) => {
                    let detail = format!("AlreadyApplied 复核失败（成交集合不可证明一致）: {e}");
                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                    self.halt_persisted(&detail).await;
                    Err(SettlementError::Conflict(detail))
                }
            };
        }

        match repo.commit_settlement(&request).await {
            Ok(CommitOutcome::Applied { .. }) => {
                let (settled, pnl_delta) =
                    self.commit_memory_or_halt(&expected, settlement_ts).await?;
                self.report_settlement_pnl(token_id, settlement_ts, settled, pnl_delta, now)
                    .await;
                Ok(SettlementOutcome {
                    settled_count: settled,
                    pnl_delta,
                    already_applied: false,
                })
            }
            Ok(CommitOutcome::AlreadyApplied { pnl_delta: db_pnl }) => {
                // DB 已 ACCOUNTED（例如 COMMIT 后崩溃）：补齐内存，但不重复 report_pnl。
                let (settled, _) = self.commit_memory_or_halt(&expected, settlement_ts).await?;
                Ok(SettlementOutcome {
                    settled_count: settled,
                    pnl_delta: db_pnl,
                    already_applied: true,
                })
            }
            Err(SettlementRepoError::Ambiguous(msg)) => {
                match repo.query_state(&account_id, &sid).await {
                    Ok(SettlementStatus::Accounted { pnl_delta: db_pnl }) => {
                        let (settled, _) =
                            self.commit_memory_or_halt(&expected, settlement_ts).await?;
                        Ok(SettlementOutcome {
                            settled_count: settled,
                            pnl_delta: db_pnl.parse().unwrap_or(expected.total_pnl),
                            already_applied: true,
                        })
                    }
                    Ok(SettlementStatus::Pending) | Ok(SettlementStatus::Retryable) => {
                        let detail = format!(
                            "COMMIT 结果不确定且持久状态为 PENDING/RETRYABLE（不得视为成功）: {msg}"
                        );
                        let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
                        self.halt_persisted(&detail).await;
                        Err(SettlementError::Persistence {
                            retryable: true,
                            detail,
                        })
                    }
                    Ok(SettlementStatus::Failed) => {
                        let detail = format!(
                            "COMMIT 结果不确定且持久结算已 FAILED（需人工处置，禁止自动重试）: {msg}"
                        );
                        self.halt_persisted(&detail).await;
                        Err(SettlementError::Persistence {
                            retryable: false,
                            detail,
                        })
                    }
                    Ok(SettlementStatus::Missing) => {
                        let detail = format!(
                            "COMMIT 结果不确定且未找到持久结算记录（事务未提交，可安全重试）: {msg}"
                        );
                        let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
                        self.halt_persisted(&detail).await;
                        Err(SettlementError::Persistence {
                            retryable: true,
                            detail,
                        })
                    }
                    Err(e) => {
                        let detail = format!("COMMIT 不确定且无法查询权威状态: {msg}; query: {e}");
                        self.halt_persisted(&detail).await;
                        Err(SettlementError::Uncertain(detail))
                    }
                }
            }
            Err(SettlementRepoError::Conflict { reason, .. }) => {
                let detail = format!("结算内容冲突 settlement_id={sid}: {reason}");
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                Err(SettlementError::Conflict(detail))
            }
            Err(SettlementRepoError::FillIdentity { trade_id, reason }) => {
                let detail = format!("成交身份不完整 trade_id={trade_id}: {reason}");
                self.halt_persisted(&detail).await;
                Err(SettlementError::UnresolvedFillIdentity(detail))
            }
            Err(e @ SettlementRepoError::Invalid(_)) => {
                Err(SettlementError::InvalidInput(e.to_string()))
            }
            Err(e) => {
                let retryable = matches!(
                    e,
                    SettlementRepoError::Unavailable(_) | SettlementRepoError::Db(_)
                );
                let detail = e.to_string();
                let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                Err(SettlementError::Persistence { retryable, detail })
            }
        }
    }

    // ========================================================================
    // NEX-003 Stage 2B-1：三态成交分流（MATCHED 占位 / CONFIRMED 转正 / FAILED 冲销）
    // ========================================================================

    /// 追加 FillFact 到成交 WAL（若挂载）；失败/冲突按 durable halt 模式处理并返回 false。
    async fn append_fill_wal_or_halt(&self, fact: &FillFact) -> bool {
        let Some(wal) = self.fill_wal.as_ref() else {
            return true;
        };
        match wal.append_fill(fact) {
            Ok(_) => true,
            Err(e @ WalAppendError::Conflict(_)) => {
                let detail = format!(
                    "WAL 成交身份冲突 trade_id={} order_id={}: {e}",
                    fact.trade_id, fact.exchange_order_id
                );
                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
                self.halt_persisted(&detail).await;
                false
            }
            Err(e) => {
                // R7-REV-003 / T-02：WAL 无法确认持久化时必须 durable Halt，
                // 不能只关内存闸门（重启后该笔成交将无任何痕迹）。
                let detail = format!("FillWal 耐久写入失败 trade_id={}: {e}", fact.trade_id);
                tracing::error!(
                    "on_market_trade: {detail}（FAIL-CLOSED 停新单，内存未入账） order_id={}",
                    fact.exchange_order_id
                );
                let durability = self.halt_persisted(&detail).await;
                if matches!(durability, HaltDurability::MemoryOnly(_)) {
                    tracing::error!(
                        "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                        durability
                    );
                    self.trigger_fatal(&fact.trade_id, &detail);
                }
                false
            }
        }
    }

    /// 追加 TradeLifecycleFact 到独立生命周期 WAL（若挂载）；失败/冲突按 durable halt 模式处理并返回 false。
    async fn append_lifecycle_wal_or_halt(
        &self,
        account_id: &str,
        trade_id: &str,
        order_id: &str,
        status: TradeStatus,
    ) -> bool {
        let Some(wal) = self.trade_lifecycle_wal.as_ref() else {
            return true;
        };
        let fact = TradeLifecycleFact::new(account_id, trade_id, status);
        match wal.append_event(&fact) {
            Ok(_) => true,
            Err(e @ WalAppendError::Conflict(_)) => {
                let detail = format!(
                    "生命周期 WAL 状态冲突 trade_id={trade_id} order_id={order_id} status={status}: {e}"
                );
                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
                let durability = self.halt_persisted(&detail).await;
                if matches!(durability, HaltDurability::MemoryOnly(_)) {
                    tracing::error!(
                        "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                        durability
                    );
                    self.trigger_fatal(trade_id, &detail);
                }
                false
            }
            Err(e) => {
                let detail = format!(
                    "生命周期 WAL 耐久写入失败 trade_id={trade_id} order_id={order_id} status={status}: {e}"
                );
                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED 停新单，内存未入账）");
                let durability = self.halt_persisted(&detail).await;
                if matches!(durability, HaltDurability::MemoryOnly(_)) {
                    tracing::error!(
                        "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                        durability
                    );
                    self.trigger_fatal(trade_id, &detail);
                }
                false
            }
        }
    }

    /// 成交账务/风控 fail-closed Halt（不吞错、不继续部分处理）。
    async fn halt_trade_fail_closed(&self, detail: &str) {
        tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
        self.halt_persisted(detail).await;
    }

    /// NEX-003 D4-A / D6-B：FAILED 账务冲销成功（Released / FirstSeen）后的
    /// 策略重评估告警 + durable 审计。
    ///
    /// - `Released` / `FirstSeen` 生效路径在 WAL → ledger → 风控回滚 → 单笔撤单/结算成功后调用；
    ///   `Duplicate` 不调用，避免重复告警/审计；
    /// - 告警：`tracing::warn!` 固定字段 + `alert = "strategy_reevaluate_pending_orders"`
    ///   （当前无独立 notify 通道，日志是唯一告警出口；策略侧需按该标记重评估 pending 订单）；
    /// - 审计：写 `system_events(component='fill_lifecycle', event_type='trade_failed_reversal',
    ///   severity='warning')`；未挂载 `SettlementRepo`（内存 mock/单测）降级为 warn，不阻塞；
    /// - 审计写库失败：error + durable Halt（MemoryOnly 时触发 fatal），不静默丢失。
    /// 返回 `false` 表示审计失败已 fail-closed，调用方不得返回 Applied。
    async fn emit_failed_reversal_alert_and_audit(
        &self,
        account_id: &str,
        trade: &TradeEvent,
        outcome: &str,
        action: &str,
        freed_size: f64,
        freed_notional: f64,
    ) -> bool {
        tracing::warn!(
            trade_id = %trade.trade_id,
            order_id = %trade.order_id,
            token_id = %trade.token_id,
            side = %trade.side,
            size = trade.size,
            outcome = outcome,
            alert = "strategy_reevaluate_pending_orders",
            "on_market_trade: FAILED 已生效，需重新评估该 token 的 pending 订单"
        );
        let audit = TradeFailedReversalAudit {
            account_id,
            trade_id: &trade.trade_id,
            order_id: &trade.order_id,
            token_id: &trade.token_id,
            side: &trade.side,
            size: trade.size,
            outcome,
            status: "failed",
            action,
            freed_size,
            freed_notional,
            source: "live",
        };
        let Some(repo) = self.settlement_repo.as_ref() else {
            tracing::warn!(
                trade_id = %trade.trade_id,
                order_id = %trade.order_id,
                outcome = outcome,
                "on_market_trade: FAILED 审计未持久化（未挂载 SettlementRepo，降级）"
            );
            return true;
        };
        if let Err(e) = repo.record_trade_failed_reversal(&audit).await {
            let detail = format!(
                "FAILED 审计写入失败 trade_id={} order_id={} outcome={outcome}: {e}",
                trade.trade_id, trade.order_id
            );
            tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
            let durability = self.halt_persisted(&detail).await;
            if matches!(durability, HaltDurability::MemoryOnly(_)) {
                tracing::error!(
                    "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                    durability
                );
                self.trigger_fatal(&trade.trade_id, &detail);
            }
            return false;
        }
        true
    }

    /// NEX-003 D6-B follow-up：FAILED `Duplicate` 重投时不发告警，但幂等补写缺失审计。
    ///
    /// 覆盖“WAL/ledger/风控/撤单已成功、审计行未落库即崩溃”或“审计失败后重投”的窗口：
    /// 审计行缺失 → 写 1 行 `source='duplicate_backfill'`；已存在 → no-op。
    /// 补写 DB 失败按既有 fail-closed 模式 Halt（MemoryOnly 时触发 fatal），返回 `false`。
    async fn backfill_failed_reversal_audit_on_duplicate(
        &self,
        account_id: &str,
        trade: &TradeEvent,
    ) -> bool {
        let Some(repo) = self.settlement_repo.as_ref() else {
            return true;
        };
        let audit = TradeFailedReversalBackfill {
            account_id,
            trade_id: &trade.trade_id,
            order_id: &trade.order_id,
            token_id: &trade.token_id,
            side: &trade.side,
            size: trade.size,
            outcome: "duplicate_backfill",
            status: "failed",
            action: "audit_missing_backfilled",
            source: "duplicate_backfill",
        };
        if let Err(e) = repo.backfill_trade_failed_reversal(&audit).await {
            let detail = format!(
                "FAILED 重复事件审计补写失败 trade_id={} order_id={}: {e}",
                trade.trade_id, trade.order_id
            );
            tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
            let durability = self.halt_persisted(&detail).await;
            if matches!(durability, HaltDurability::MemoryOnly(_)) {
                tracing::error!(
                    "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                    durability
                );
                self.trigger_fatal(&trade.trade_id, &detail);
            }
            return false;
        }
        true
    }

    /// P1-006 / NEX-003 Stage 2B-1：异步成交同步（对外 unit 接口，内部返回处理结果）。
    ///
    /// 按真实 `trade.status` 三态分流：
    /// - `MATCHED`：WAL（FillFact + lifecycle Matched）→ `FillLedger::record_matched`（pending 占位）
    ///   → `RiskEngine::on_trade_matched`（order-level 预留释放 + pending 占位）→
    ///   `risk_state.positions` signed 更新 + `OrderStore::apply_fill` 一次；
    /// - `CONFIRMED`：WAL（FillFact 幂等 + lifecycle Confirmed）→ `FillLedger::confirm`（pending→confirmed
    ///   或 first-seen）→ `RiskEngine::on_trade_confirmed`；仅 first-seen CONFIRMED 才更新
    ///   risk_state / OrderStore（pending 转正不重复累计）；
    /// - `FAILED`：WAL（lifecycle Failed；不新写 FillFact）→ `FillLedger::fail`（幂等冲销 pending 一次）
    ///   → `RiskEngine::on_trade_failed`；释放 pending 时按 signed 值回滚 risk_state，不恢复 order reserve、
    ///   不 apply_fill；不调用远端撤单（自动撤单在 Stage 2B-2）。
    ///
    /// 状态非法/未知/冲突、WAL 失败、预留不足等一律 fail-closed Halt 且不修改内存（WAL 先于内存）。
    /// 重复事件（账本/风控均为幂等 Duplicate 或 CONFIRMED 后迟到 MATCHED）幂等跳过，不触发 Halt。
    pub async fn on_market_trade(&self, trade: &TradeEvent) {
        let _ = self.process_market_trade(trade).await;
    }

    /// `on_market_trade` 内部实现（返回处置结果供 `apply_recovery` 精确判定）。
    async fn process_market_trade(&self, trade: &TradeEvent) -> TradeProcessOutcome {
        // 0. 入口解析真实 status：空/缺失/MINED/未知/小写 → fail-closed Halt，不改任何状态。
        let status = match parse_trade_status(&trade.status) {
            Ok(s) => s,
            Err(e) => {
                let detail = format!(
                    "成交事件 status 非法 trade_id={} order_id={} raw={:?}: {e}",
                    trade.trade_id, trade.order_id, trade.status
                );
                self.halt_trade_fail_closed(&detail).await;
                return TradeProcessOutcome::FailedClosed;
            }
        };

        let side = match trade.side.as_str() {
            "BUY" => Side::Buy,
            "SELL" => Side::Sell,
            _ => {
                tracing::warn!("忽略未知 side 的成交事件: {}", trade.side);
                return TradeProcessOutcome::FailedClosed;
            }
        };

        // P0-02：production 下未挂载 WAL 时不得处理任何成交（否则崩溃即丢事实）。
        if self.require_fill_wal && self.fill_wal.is_none() {
            let detail = "production 要求 FillWal 已挂载，但当前未挂载（拒绝成交处理）".to_string();
            tracing::error!("on_market_trade: {detail}");
            self.halt_persisted(&detail).await;
            return TradeProcessOutcome::FailedClosed;
        }
        // NEX-003 Stage 2B-1：若 require_fill_wal 或已挂载 FillWal，必须同时挂载生命周期 WAL；
        // 旧 mock 模式（fill_wal None 且 require_fill_wal=false）允许无 WAL，保持既有测试可用。
        if (self.require_fill_wal || self.fill_wal.is_some()) && self.trade_lifecycle_wal.is_none() {
            let detail =
                "已启用/挂载 FillWal，但 TradeLifecycleWal 未挂载（拒绝成交处理）".to_string();
            tracing::error!("on_market_trade: {detail}");
            self.halt_persisted(&detail).await;
            return TradeProcessOutcome::FailedClosed;
        }

        // FR-001：空 trade_id 无法建立成交身份 → fail-closed（禁止回退 order_id 或去重）。
        if trade.trade_id.trim().is_empty() {
            let detail = format!("成交事件缺少 trade_id（order_id={}）", trade.order_id);
            self.halt_trade_fail_closed(&detail).await;
            return TradeProcessOutcome::FailedClosed;
        }

        // A2 / P1-01：WAL 与 FillLedger 共用同一规范化成交事实。
        // `filled_at`：优先交易所时间；缺失时沿用已登记值（跨秒重复轮询不误判）。
        let filled_at = if trade.timestamp > 0 {
            trade.timestamp
        } else {
            self.fill_ledger
                .existing_filled_at(&trade.trade_id)
                .unwrap_or_else(now_secs)
        };
        let account_id = if self.wallet_address.trim().is_empty() {
            "default".to_string()
        } else {
            self.wallet_address.to_lowercase()
        };
        let existing_order = self.order_store.get_by_exchange_order_id(&trade.order_id);
        let client_order_id = existing_order.as_ref().map(|s| s.client_order_id.clone());
        // NEX-003 Stage 2B-1：order-level 预留 key = client_order_id（缺失回退 trade.order_id）。
        let reserve_key = client_order_id
            .clone()
            .unwrap_or_else(|| trade.order_id.clone());
        // MT-P3-02-01：方向只能来自下单时持久化的权威值；缺失保持 None（禁止默认值）。
        let direction = existing_order.as_ref().and_then(|s| s.direction.clone());
        // 限价优先取订单簿；未知时回退成交价（仅作滑点基准，不伪造订单限价）。
        let limit_price = existing_order
            .as_ref()
            .map(|s| s.limit_price)
            .filter(|&p| p > 0.0)
            .unwrap_or(trade.price);
        let fact = FillFact {
            account_id: account_id.clone(),
            trade_id: trade.trade_id.clone(),
            exchange_order_id: trade.order_id.clone(),
            client_order_id,
            direction,
            token_id: trade.token_id.clone(),
            side: trade.side.clone(),
            limit_price,
            filled_price: trade.price,
            size: trade.size,
            fee: 0.0,
            fee_rate_bps: None,
            filled_at,
        };
        let rec = FillRecord::from_fact(&fact);
        let notional = trade.price * trade.size;

        // B1 / P1-008 / NEX-003：在适配层解析订单身份与限价，算出**订单级**预留释放额。
        // 预留入池 = limit_price × quantity，故按 limit_price × 本笔增量释放；
        // 成交暴露仍按实际执行价（notional）。身份/限价未知 → None（保守持有预留），
        // 绝不静默按执行名义释放。SELL：无开仓预留，无需释放。
        let reserve_release = match existing_order.as_ref() {
            Some(st) if st.side == "BUY" => {
                if st.limit_price > 0.0 {
                    Some(trade.size * st.limit_price)
                } else {
                    tracing::warn!(
                        "on_market_trade: BUY 订单 limit_price 非正，保守持有预留待对账 order_id={} trade_id={}",
                        trade.order_id,
                        trade.trade_id
                    );
                    None
                }
            }
            Some(_) => None,
            None => {
                if matches!(side, Side::Buy) {
                    tracing::warn!(
                        "on_market_trade: 未找到订单身份，BUY 保守持有预留待对账 order_id={} trade_id={}",
                        trade.order_id,
                        trade.trade_id
                    );
                }
                None
            }
        };

        match status {
            TradeStatus::Matched => {
                // WAL 顺序：先 FillFact（若挂载）再 lifecycle Matched；任何失败 Halt 不碰内存。
                if !self.append_fill_wal_or_halt(&fact).await {
                    return TradeProcessOutcome::FailedClosed;
                }
                if !self
                    .append_lifecycle_wal_or_halt(
                        &account_id,
                        &trade.trade_id,
                        &trade.order_id,
                        TradeStatus::Matched,
                    )
                    .await
                {
                    return TradeProcessOutcome::FailedClosed;
                }

                match self.fill_ledger.record_matched(rec) {
                    Ok(RecordOutcome::Inserted) => {
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_matched(
                                &trade.trade_id,
                                &reserve_key,
                                &trade.token_id,
                                side,
                                trade.size,
                                notional,
                                reserve_release,
                            ) {
                                Ok(TradeRiskOutcome::Applied) => {}
                                Ok(other) => {
                                    let detail = format!(
                                        "MATCHED 风控结果不一致 trade_id={} order_id={}: ledger=Inserted risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "MATCHED 风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                            }
                        }
                        // 首次成功：signed risk_state 更新（Buy + / Sell -）与 OrderStore 增量一次。
                        {
                            let mut rs = self.risk_state.lock().await;
                            let entry = rs.positions.entry(trade.token_id.clone()).or_insert(0.0);
                            match side {
                                Side::Buy => *entry += trade.size,
                                Side::Sell => *entry -= trade.size,
                            }
                        }
                        if !self
                            .order_store
                            .apply_fill_by_exchange_order_id(&trade.order_id, trade.size)
                            .is_some()
                        {
                            tracing::warn!(
                                "on_market_trade: OrderStore apply_fill 未命中订单（不阻止账务）trade_id={} order_id={} size={}",
                                trade.trade_id,
                                trade.order_id,
                                trade.size
                            );
                        }
                        TradeProcessOutcome::Applied
                    }
                    Ok(RecordOutcome::Duplicate) => {
                        // 账本显示同态重复/已 confirmed：核对风控也必须幂等（或合法迟到忽略）。
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_matched(
                                &trade.trade_id,
                                &reserve_key,
                                &trade.token_id,
                                side,
                                trade.size,
                                notional,
                                reserve_release,
                            ) {
                                Ok(TradeRiskOutcome::Duplicate) => {
                                    tracing::debug!(
                                        "on_market_trade: MATCHED 重复 trade_id={} 已处理，跳过",
                                        trade.trade_id
                                    );
                                    TradeProcessOutcome::Duplicate
                                }
                                Ok(TradeRiskOutcome::LateMatchedIgnored) => {
                                    tracing::warn!(
                                        "on_market_trade: CONFIRMED 后迟到 MATCHED 已忽略 trade_id={}",
                                        trade.trade_id
                                    );
                                    TradeProcessOutcome::LateMatchedIgnored
                                }
                                Ok(other) => {
                                    let detail = format!(
                                        "MATCHED 重复事件风控结果不一致 trade_id={} order_id={}: ledger=Duplicate risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    TradeProcessOutcome::FailedClosed
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "MATCHED 重复事件风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    TradeProcessOutcome::FailedClosed
                                }
                            }
                        } else {
                            tracing::debug!(
                                "on_market_trade: MATCHED 重复 trade_id={} 已处理，跳过",
                                trade.trade_id
                            );
                            TradeProcessOutcome::Duplicate
                        }
                    }
                    Err(e) => {
                        let detail = format!(
                            "MATCHED 入账失败 trade_id={} order_id={}: {e}",
                            trade.trade_id, trade.order_id
                        );
                        self.halt_trade_fail_closed(&detail).await;
                        TradeProcessOutcome::FailedClosed
                    }
                }
            }
            TradeStatus::Confirmed => {
                if !self.append_fill_wal_or_halt(&fact).await {
                    return TradeProcessOutcome::FailedClosed;
                }
                if !self
                    .append_lifecycle_wal_or_halt(
                        &account_id,
                        &trade.trade_id,
                        &trade.order_id,
                        TradeStatus::Confirmed,
                    )
                    .await
                {
                    return TradeProcessOutcome::FailedClosed;
                }

                let was_pending = self.fill_ledger.has_pending(&trade.trade_id);
                match self.fill_ledger.confirm(rec) {
                    Ok(RecordOutcome::Inserted) => {
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_confirmed(
                                &trade.trade_id,
                                &reserve_key,
                                &trade.token_id,
                                side,
                                trade.size,
                                notional,
                                reserve_release,
                            ) {
                                Ok(TradeRiskOutcome::Applied) => {}
                                Ok(other) => {
                                    let detail = format!(
                                        "CONFIRMED 风控结果不一致 trade_id={} order_id={}: ledger=Inserted risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "CONFIRMED 风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                            }
                        }
                        // pending→confirmed（was_pending=true）已在 MATCHED 更新 risk_state/OrderStore，
                        // 此处不得重复累计；仅 first-seen CONFIRMED 首次更新。
                        if !was_pending {
                            {
                                let mut rs = self.risk_state.lock().await;
                                let entry =
                                    rs.positions.entry(trade.token_id.clone()).or_insert(0.0);
                                match side {
                                    Side::Buy => *entry += trade.size,
                                    Side::Sell => *entry -= trade.size,
                                }
                            }
                            if self
                                .order_store
                                .apply_fill_by_exchange_order_id(&trade.order_id, trade.size)
                                .is_none()
                            {
                                tracing::warn!(
                                    "on_market_trade: OrderStore apply_fill 未命中订单（不阻止账务）trade_id={} order_id={} size={}",
                                    trade.trade_id,
                                    trade.order_id,
                                    trade.size
                                );
                            }
                        }
                        TradeProcessOutcome::Applied
                    }
                    Ok(RecordOutcome::Duplicate) => {
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_confirmed(
                                &trade.trade_id,
                                &reserve_key,
                                &trade.token_id,
                                side,
                                trade.size,
                                notional,
                                reserve_release,
                            ) {
                                Ok(TradeRiskOutcome::Duplicate) => {
                                    tracing::debug!(
                                        "on_market_trade: CONFIRMED 重复 trade_id={} 已处理，跳过",
                                        trade.trade_id
                                    );
                                    TradeProcessOutcome::Duplicate
                                }
                                Ok(other) => {
                                    let detail = format!(
                                        "CONFIRMED 重复事件风控结果不一致 trade_id={} order_id={}: ledger=Duplicate risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    TradeProcessOutcome::FailedClosed
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "CONFIRMED 重复事件风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    TradeProcessOutcome::FailedClosed
                                }
                            }
                        } else {
                            tracing::debug!(
                                "on_market_trade: CONFIRMED 重复 trade_id={} 已处理，跳过",
                                trade.trade_id
                            );
                            TradeProcessOutcome::Duplicate
                        }
                    }
                    Err(e) => {
                        let detail = format!(
                            "CONFIRMED 入账失败 trade_id={} order_id={}: {e}",
                            trade.trade_id, trade.order_id
                        );
                        self.halt_trade_fail_closed(&detail).await;
                        TradeProcessOutcome::FailedClosed
                    }
                }
            }
            TradeStatus::Failed => {
                // FAILED 不新写 FillFact（若先前 MATCHED 已有 fact 保留）；WAL 先写 lifecycle Failed。
                if !self
                    .append_lifecycle_wal_or_halt(
                        &account_id,
                        &trade.trade_id,
                        &trade.order_id,
                        TradeStatus::Failed,
                    )
                    .await
                {
                    return TradeProcessOutcome::FailedClosed;
                }

                match self.fill_ledger.fail(&trade.trade_id) {
                    Ok(FailOutcome::Released(pending)) => {
                        if pending.token_id != trade.token_id {
                            let detail = format!(
                                "FAILED pending token 不一致 trade_id={} ledger_token={} event_token={}",
                                trade.trade_id, pending.token_id, trade.token_id
                            );
                            self.halt_trade_fail_closed(&detail).await;
                            return TradeProcessOutcome::FailedClosed;
                        }
                        if pending.side != "BUY" && pending.side != "SELL" {
                            let detail = format!(
                                "FAILED pending side 非法 trade_id={} side={:?}",
                                trade.trade_id, pending.side
                            );
                            self.halt_trade_fail_closed(&detail).await;
                            return TradeProcessOutcome::FailedClosed;
                        }
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_failed(&trade.trade_id, &trade.token_id) {
                                Ok(TradeRiskOutcome::Released(risk_pending)) => {
                                    let ledger_notional = pending.notional();
                                    let consistent = risk_pending.token_id == pending.token_id
                                        && risk_pending.side.as_str() == pending.side.as_str()
                                        && (risk_pending.qty - pending.size).abs() <= 1e-9
                                        && (risk_pending.filled_notional - ledger_notional).abs()
                                            <= 1e-9;
                                    if !consistent {
                                        let detail = format!(
                                            "FAILED 释放的 pending 不一致 trade_id={} ledger=(token={}, side={}, qty={}, notional={}) risk=(token={}, side={:?}, qty={}, notional={})",
                                            trade.trade_id,
                                            pending.token_id,
                                            pending.side,
                                            pending.size,
                                            ledger_notional,
                                            risk_pending.token_id,
                                            risk_pending.side,
                                            risk_pending.qty,
                                            risk_pending.filled_notional
                                        );
                                        self.halt_trade_fail_closed(&detail).await;
                                        return TradeProcessOutcome::FailedClosed;
                                    }
                                }
                                Ok(other) => {
                                    let detail = format!(
                                        "FAILED 风控结果不一致 trade_id={} order_id={}: ledger=Released risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "FAILED 风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                            }
                        }
                        // 按 pending signed 值精确反向回滚 risk_state（Buy 减回 / Sell 加回）；
                        // 不恢复已释放的 order reserve、不 apply_fill。
                        {
                            let mut rs = self.risk_state.lock().await;
                            let entry = rs.positions.entry(pending.token_id.clone()).or_insert(0.0);
                            if pending.side == "BUY" {
                                *entry -= pending.size;
                            } else {
                                *entry += pending.size;
                            }
                        }
                        // NEX-003 Stage 2B-2：账务冲销后对仍活动的本单执行远端单笔撤单；
                        // 远端失败 → Halt 并返回 FailedClosed（账务已持久化 FAILED 冲销不回滚）。
                        if !self
                            .cancel_active_order_for_failed_trade(&trade.order_id, &trade.trade_id)
                            .await
                        {
                            return TradeProcessOutcome::FailedClosed;
                        }
                        // NEX-003 D4-A / D6-B：全部生效后发策略重评估告警并写 durable 审计；
                        // 审计失败已 fail-closed Halt，不返回 Applied。
                        if !self
                            .emit_failed_reversal_alert_and_audit(
                                &account_id,
                                trade,
                                "released",
                                "pending_released_and_risk_reverted",
                                pending.size,
                                pending.notional(),
                            )
                            .await
                        {
                            return TradeProcessOutcome::FailedClosed;
                        }
                        TradeProcessOutcome::Applied
                    }
                    Ok(FailOutcome::FirstSeen) => {
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_failed(&trade.trade_id, &trade.token_id) {
                                Ok(TradeRiskOutcome::FailedNoop) => {}
                                Ok(other) => {
                                    let detail = format!(
                                        "FAILED(first-seen) 风控结果不一致 trade_id={} order_id={}: ledger=FirstSeen risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "FAILED(first-seen) 风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                            }
                        }
                        // first-seen FAILED：不改变 positions / OrderStore；仍对仍活动的本单执行单笔撤单。
                        if !self
                            .cancel_active_order_for_failed_trade(&trade.order_id, &trade.trade_id)
                            .await
                        {
                            return TradeProcessOutcome::FailedClosed;
                        }
                        // NEX-003 D4-A / D6-B：首见 FAILED 同样告警 + 审计（无账务冲销额）。
                        if !self
                            .emit_failed_reversal_alert_and_audit(
                                &account_id,
                                trade,
                                "first_seen",
                                "first_seen_marked_failed",
                                0.0,
                                0.0,
                            )
                            .await
                        {
                            return TradeProcessOutcome::FailedClosed;
                        }
                        TradeProcessOutcome::Applied
                    }
                    Ok(FailOutcome::Duplicate) => {
                        if let Some(re) = self.risk_engine.as_ref() {
                            match re.on_trade_failed(&trade.trade_id, &trade.token_id) {
                                Ok(TradeRiskOutcome::Duplicate) => {}
                                Ok(other) => {
                                    let detail = format!(
                                        "FAILED 重复事件风控结果不一致 trade_id={} order_id={}: ledger=Duplicate risk={other:?}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                                Err(e) => {
                                    let detail = format!(
                                        "FAILED 重复事件风控处理失败 trade_id={} order_id={}: {e}",
                                        trade.trade_id, trade.order_id
                                    );
                                    self.halt_trade_fail_closed(&detail).await;
                                    return TradeProcessOutcome::FailedClosed;
                                }
                            }
                        }
                        tracing::debug!(
                            "on_market_trade: FAILED 重复 trade_id={} 已处理，跳过告警/账务",
                            trade.trade_id
                        );
                        // NEX-003 D6-B follow-up：重投不重复告警，但若上次审计未落库则幂等补写；
                        // 补写失败 fail-closed（不返回 Duplicate）。
                        if !self
                            .backfill_failed_reversal_audit_on_duplicate(&account_id, trade)
                            .await
                        {
                            return TradeProcessOutcome::FailedClosed;
                        }
                        TradeProcessOutcome::Duplicate
                    }
                    Err(e) => {
                        let detail = format!(
                            "FAILED 入账失败 trade_id={} order_id={}: {e}",
                            trade.trade_id, trade.order_id
                        );
                        self.halt_trade_fail_closed(&detail).await;
                        TradeProcessOutcome::FailedClosed
                    }
                }
            }
        }
    }

    /// P0-007B：应用 StateSync 生成的恢复计划，修复本地状态。
    ///
    /// - `MarkOrderFilled` → 走 `on_market_trade`（补记 FillLedger + RiskEngine + OrderStore，
    ///   复用 trade_id 幂等去重，防重复记账）
    /// - `MarkOrderNonFilled` → 标记 cancelled（终态，清除 pending）
    /// - `RebuildPosition` → 以远端为权威重建 risk_state 与 RiskEngine 仓位
    ///
    /// 返回逐项结果（P2-07），不再只返回动作数量。
    pub async fn apply_recovery(&self, plan: &RecoveryPlan) -> RecoveryApplyReport {
        let mut report = RecoveryApplyReport::default();
        for action in &plan.actions {
            let outcome = match action {
                RecoveryAction::MarkOrderFilled {
                    order_id,
                    token_id,
                    side,
                    price,
                    size,
                    trade_id,
                    status,
                } => {
                    if trade_id.trim().is_empty() {
                        RecoveryItemOutcome::Skipped("missing trade_id".into())
                    } else {
                        // P0-02：准确区分 Duplicate / Conflict / Applied。
                        let account_id = if self.wallet_address.trim().is_empty() {
                            "default".to_string()
                        } else {
                            self.wallet_address.to_lowercase()
                        };
                        let existing = self.order_store.get_by_exchange_order_id(order_id);
                        let filled_at = self
                            .fill_ledger
                            .existing_filled_at(trade_id)
                            .unwrap_or_else(now_secs);
                        let fact = FillFact {
                            account_id,
                            trade_id: trade_id.clone(),
                            exchange_order_id: order_id.clone(),
                            client_order_id: existing.as_ref().map(|s| s.client_order_id.clone()),
                            direction: existing.as_ref().and_then(|s| s.direction.clone()),
                            token_id: token_id.clone(),
                            side: side.clone(),
                            limit_price: existing
                                .as_ref()
                                .map(|s| s.limit_price)
                                .filter(|p| *p > 0.0)
                                .unwrap_or(*price),
                            filled_price: *price,
                            size: *size,
                            fee: 0.0,
                            fee_rate_bps: None,
                            filled_at,
                        };
                        let rec = FillRecord::from_fact(&fact);
                        // NEX-003 Stage 2B-1：FAILED 不走 confirmed fill 预检（CONFIRMED→FAILED 必须由
                        // 三态状态机 fail-closed 拒绝，而非被当成 duplicate 跳过）；其余状态保留原预检。
                        let precheck = if matches!(status, TradeStatus::Failed) {
                            None
                        } else {
                            self.fill_ledger.known_trade_matches(&rec)
                        };
                        match precheck {
                            Some(true) => RecoveryItemOutcome::Skipped("duplicate trade_id".into()),
                            Some(false) => {
                                let detail =
                                    format!("恢复成交身份冲突 trade_id={trade_id}（同 id 异事实）");
                                tracing::error!("apply_recovery: {detail}（FAIL-CLOSED）");
                                self.halt_persisted(&detail).await;
                                RecoveryItemOutcome::Failed(detail)
                            }
                            None => {
                                let trade = TradeEvent {
                                    token_id: token_id.clone(),
                                    trade_id: trade_id.clone(),
                                    order_id: order_id.clone(),
                                    side: side.clone(),
                                    price: *price,
                                    size: *size,
                                    timestamp: 0,
                                    taker_order_id: order_id.clone(),
                                    maker_order_id: String::new(),
                                    trader_side: "TAKER".to_string(),
                                    owner: String::new(),
                                    // NEX-003 Stage 2A/2B-1：透传真实 trade.status 并走三态分流
                                    status: status.as_str().to_string(),
                                };
                                match self.process_market_trade(&trade).await {
                                    TradeProcessOutcome::Applied => RecoveryItemOutcome::Applied,
                                    TradeProcessOutcome::Duplicate
                                    | TradeProcessOutcome::LateMatchedIgnored => {
                                        RecoveryItemOutcome::Skipped("duplicate trade_id".into())
                                    }
                                    TradeProcessOutcome::FailedClosed => {
                                        RecoveryItemOutcome::Failed(
                                            "trade 未被 FillLedger 接收（Halt/错误）".into(),
                                        )
                                    }
                                }
                            }
                        }
                    }
                }
                RecoveryAction::MarkOrderNonFilled { order_id } => {
                    // P0-016 / G4：order_id 是交易所订单 ID；单写锁内原子取消（终态保护）。
                    if self
                        .order_store
                        .mark_cancelled_by_exchange_order_id(order_id)
                        .is_some()
                    {
                        RecoveryItemOutcome::Applied
                    } else {
                        RecoveryItemOutcome::Skipped("order not found or terminal".into())
                    }
                }
                RecoveryAction::RebuildPosition {
                    token_id,
                    qty,
                    notional,
                } => {
                    {
                        let mut rs = self.risk_state.lock().await;
                        if qty.abs() < 1e-9 && notional.abs() < 1e-9 {
                            rs.positions.remove(token_id);
                        } else {
                            rs.positions.insert(token_id.clone(), *qty);
                        }
                    }
                    if let Some(re) = self.risk_engine.as_ref() {
                        re.sync_position(token_id, *qty, *notional);
                    }
                    RecoveryItemOutcome::Applied
                }
            };
            report.push(outcome);
        }
        report
    }

    /// G1-003 / P0-RISK-003：获取当前 gas 价（gwei）供风控预检。
    ///
    /// - 未挂载 `FastExecutor` 或未配 `RpcPool`（mock / paper / 未接线）→ `Ok(0)`：不阻塞；
    ///   此类订单随后会因「FastExecutor 未初始化」被拒，不存在真实链上 Gas 风险。
    /// - 已挂载但 RPC 调用/解析失败 → `Err`：调用方 FAIL-CLOSED 拒绝下单（不低估 Gas 风险）。
    async fn gas_gwei_for_risk(&self) -> Result<u64, String> {
        let fe = match self.fast_executor.as_ref() {
            Some(fe) => fe,
            None => return Ok(0),
        };
        let pool = match fe.rpc_pool() {
            Some(p) => p,
            None => return Ok(0),
        };
        let result = pool
            .rpc_call("eth_gasPrice", serde_json::json!([]))
            .await
            .map_err(|e| format!("eth_gasPrice 调用失败: {e}"))?;
        let hex = result
            .as_str()
            .ok_or_else(|| format!("eth_gasPrice 返回非字符串: {result}"))?;
        parse_gas_price_hex_to_gwei(hex)
    }

    /// A1 / G4：取消成功后释放该单剩余预留并原子标记 `Cancelled`。
    ///
    /// A1 修正：**先原子转换到 `Cancelled`，仅当转换成功（活动态→Cancelled）才释放预留**。
    /// 旧实现先释放再转换：并发成交已使订单终结时 `mark_cancelled` 被终态保护拒绝，
    /// 但 reserve 已被释放 → 过度释放（over-release）。改以转换结果为准，天然幂等。
    fn settle_cancel(&self, client_order_id: &str) {
        if let Some(st) = self.order_store.mark_cancelled(client_order_id) {
            self.release_reserve_on_cancel(&st);
        }
    }

    /// A1：按交易所订单 ID 取消（先转换成功再释放预留）。
    fn settle_cancel_by_exchange(&self, exchange_order_id: &str) {
        if let Some(st) = self
            .order_store
            .mark_cancelled_by_exchange_order_id(exchange_order_id)
        {
            self.release_reserve_on_cancel(&st);
        }
    }

    /// A1 / NEX-003：取消成功（活动态→Cancelled）后释放该单剩余预留。
    ///
    /// 仅 BUY；`limit_price`/`remaining` 非正时**告警并跳过释放**（保守 fail-closed）。
    /// NEX-003 Stage 2B-1：按 `client_order_id` 释放**本单** order-level 预留；
    /// 缺失/超额只记录 error，绝不回退到池化 `release_reserve` 跨单偷扣。
    fn release_reserve_on_cancel(&self, st: &crate::fast::order_state::OrderState) {
        if st.side != "BUY" {
            return;
        }
        if st.limit_price > 0.0 && st.remaining_size > 0.0 {
            if let Some(re) = self.risk_engine.as_ref() {
                let notional = st.remaining_size * st.limit_price;
                if let Err(e) =
                    re.release_order_reserve(&st.client_order_id, &st.token_id, notional)
                {
                    tracing::error!(
                        "settle_cancel: order-level 预留释放失败（fail-closed，不跨单挪用）client_order_id={} token_id={} notional={}: {e}",
                        st.client_order_id,
                        st.token_id,
                        notional
                    );
                }
            }
        } else {
            tracing::warn!(
                "settle_cancel: BUY 订单 limit_price/remaining 非正，跳过预留释放（保守 fail-closed）client_order_id={} limit_price={} remaining={}",
                st.client_order_id,
                st.limit_price,
                st.remaining_size
            );
        }
    }

    /// NEX-003 Stage 2B-2：FAILED 后对仍活动的**本单**执行远端单笔撤单，远端成功后才本地 settle。
    ///
    /// - 通过 `OrderStore::get_by_exchange_order_id(trade.order_id)` 定位本单；不存在或
    ///   已终态（Filled/Cancelled/Rejected/Expired）→ 不发撤单请求、不 Halt、不释放预留；
    /// - 仅活动态（Received/Submitted/Live/PartialFilled）才调用单笔 `ClobClient::cancel_order`
    ///   （`DELETE /order` + `orderID`），绝不调用 `cancel_all` / `/cancel-all`；
    /// - 仅当远端返回 2xx 且响应 `success == true` 才调用 `settle_cancel_by_exchange`
    ///   （Cancelled + 释放本单剩余 order-level 预留，防重复释放）；`order_flow` 锁在 settle 前释放；
    /// - 远端失败（HTTP 错误/网络错误/`success == false`）→ durable Halt（`halt_persisted`，
    ///   `MemoryOnly` 时 `trigger_fatal`），不 mark_cancelled、不释放预留，返回 `false`。
    async fn cancel_active_order_for_failed_trade(
        &self,
        exchange_order_id: &str,
        trade_id: &str,
    ) -> bool {
        let Some(st) = self.order_store.get_by_exchange_order_id(exchange_order_id) else {
            tracing::warn!(
                "on_market_trade: FAILED 对应订单本地不存在，跳过撤单 exchange_order_id={} trade_id={}",
                exchange_order_id,
                trade_id
            );
            return true;
        };
        if st.status.is_terminal() {
            tracing::debug!(
                "on_market_trade: FAILED 对应订单已终态（{}），跳过撤单 exchange_order_id={} trade_id={}",
                st.status,
                exchange_order_id,
                trade_id
            );
            return true;
        }

        // 单笔远端撤单：显式检查响应 success 字段（2xx 且 success=true 才算远端成功）。
        // 先释放 order_flow 锁，再调用 settle_cancel_by_exchange（避免持锁做本地结算）。
        let remote_result = {
            let flow = self.order_flow.lock().await;
            flow.client()
                .cancel_order(&self.wallet_address, &self.password, exchange_order_id)
                .await
        };

        match remote_result {
            Ok(resp) if resp.success => {
                self.settle_cancel_by_exchange(exchange_order_id);
                tracing::info!(
                    "on_market_trade: FAILED 自动单笔撤单成功并本地 settle exchange_order_id={} trade_id={}",
                    exchange_order_id,
                    trade_id
                );
                true
            }
            Ok(resp) => {
                let detail = format!(
                    "FAILED 自动撤单被远端拒绝 trade_id={} exchange_order_id={} errorMsg={}",
                    trade_id, exchange_order_id, resp.errorMsg
                );
                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
                let durability = self.halt_persisted(&detail).await;
                if matches!(durability, HaltDurability::MemoryOnly(_)) {
                    tracing::error!(
                        "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                        durability
                    );
                    self.trigger_fatal(trade_id, &detail);
                }
                false
            }
            Err(e) => {
                let detail = format!(
                    "FAILED 自动撤单失败 trade_id={} exchange_order_id={}: {e}",
                    trade_id, exchange_order_id
                );
                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
                let durability = self.halt_persisted(&detail).await;
                if matches!(durability, HaltDurability::MemoryOnly(_)) {
                    tracing::error!(
                        "on_market_trade: durable Halt 未落库（{:?}）；进入进程级致命关闭流程（DEC-0007）",
                        durability
                    );
                    self.trigger_fatal(trade_id, &detail);
                }
                false
            }
        }
    }

    /// NEX-003 Stage 2B-1：place_order 失败分支按 order_id 精确释放本单预留（仅 Buy 会预留）。
    /// 失败仅记录 error，不回退到池化 `release_reserve` 跨单偷扣。
    fn release_place_order_reserve_on_failure(
        &self,
        re: &RiskEngine,
        order_id: &str,
        token_id: &str,
        side: Side,
        notional: f64,
        branch: &str,
    ) {
        if !matches!(side, Side::Buy) {
            return;
        }
        if let Err(e) = re.release_order_reserve(order_id, token_id, notional) {
            tracing::error!(
                "place_order[{branch}]: order-level 预留释放失败 order_id={order_id} token_id={token_id} notional={notional}: {e}（fail-closed，不跨单挪用）"
            );
        }
    }

    /// P1-031：重建远端仍 open 的 BUY 订单的预留额度。
    ///
    /// 对账恢复时 `sync_position` 会清空各市场的 reserved（幽灵预留），但远端
    /// 仍 open 的订单（本地下单、未成交、仍在挂单）对应的 pending 预留没有重建。
    /// 本方法遍历本地 pending 订单（`OrderStore` 持有正确的 token_id，规避
    /// open order `asset_id` 与 ERC-1155 token_id 的映射问题），按 exchange_order_id
    /// 匹配远端 open order 的 price，计算剩余 notional = remaining_size × price，
    /// 按 token 聚合后回填 RiskEngine.reserved。
    pub fn rebuild_open_order_reserves(&self, remote_open_orders: &[serde_json::Value]) {
        self.rebuild_open_order_reserves_filtered(remote_open_orders, None);
    }

    /// G4 / P1-RISK-007：只重建 `token_filter` 内 token 的预留。
    ///
    /// 后台对账在 `sync_position` 清空**这些** token 的 `reserved` 后调用本方法，
    /// 避免对未清空 token 重复累加（`rebuild_reserve` 是累加语义）。
    /// `token_filter == None` 表示全部 token（启动时 `reserved` 为 0，安全）。
    pub fn rebuild_open_order_reserves_filtered(
        &self,
        remote_open_orders: &[serde_json::Value],
        token_filter: Option<&std::collections::HashSet<String>>,
    ) {
        let re = match self.risk_engine.as_ref() {
            Some(re) => re,
            None => return,
        };

        // 远端 open order 的 price 索引（按 id）
        let price_by_id: HashMap<String, f64> = remote_open_orders
            .iter()
            .filter_map(|o| {
                let id = o.get("id")?.as_str()?.to_string();
                let price = match o.get("price") {
                    Some(serde_json::Value::String(s)) => s.parse::<f64>().ok()?,
                    Some(serde_json::Value::Number(n)) => n.as_f64()?,
                    _ => return None,
                };
                Some((id, price))
            })
            .collect();

        // 按 token 聚合 open BUY 订单的剩余 notional
        let mut reserve_by_token: HashMap<String, f64> = HashMap::new();
        for ex_id in self.order_store.pending_exchange_order_ids() {
            let Some(st) = self.order_store.get_by_exchange_order_id(&ex_id) else {
                continue;
            };
            if st.side != "BUY" || st.remaining_size <= 0.0 {
                continue;
            }
            if let Some(filter) = token_filter {
                if !filter.contains(&st.token_id) {
                    continue;
                }
            }
            let Some(price) = price_by_id.get(&ex_id) else {
                continue;
            };
            let notional = st.remaining_size * price;
            if notional > 0.0 {
                *reserve_by_token.entry(st.token_id.clone()).or_insert(0.0) += notional;
            }
        }

        for (token_id, notional) in reserve_by_token {
            re.rebuild_reserve(&token_id, notional);
        }
    }
}

/// P0-014：市场事件消费循环。把 poller 广播的 Trade 事件转发到
/// [`ExecutionServiceImpl::on_market_trade`]（成交 → RiskEngine/FillLedger/OrderStore）。
///
/// P1-034：`rx.recv()` 的两种 Err 语义不同，必须分别处理：
/// - `Lagged(n)`：消费者落后，**跳过了 n 条消息**（可能含成交），但 channel 仍可用 →
///   告警（成交丢失需 StateSync 对账兜底）后**继续消费**；旧实现用 `while let Ok(...)`
///   把 Lagged 当致命错误直接退出，导致成交链路静默永久停摆。
/// - `Closed`：所有 sender 已 drop，真正不可恢复 → 告警后退出。
///
/// 只处理 `MarketEvent::Trade`，其余变体（OrderBookUpdate / OrderStateChange /
/// Settlement）当前阶段静默忽略，不误跑 `on_market_trade`。
/// trade_id 幂等由下层 `on_market_trade`（`FillLedger::record`）单点负责，
/// 本层不重复做。
pub async fn consume_trade_events(
    service: Arc<ExecutionServiceImpl>,
    mut rx: broadcast::Receiver<MarketEvent>,
) {
    loop {
        // DEC-0007 / T-02：致命关闭已触发 → 不再接收新的成交/结算事件。
        if service.fatal_pending() {
            tracing::error!("FATAL 已触发：停止成交事件消费（DEC-0007）");
            return;
        }
        match rx.recv().await {
            Ok(MarketEvent::Trade(trade)) => {
                service.on_market_trade(&trade).await;
            }
            // M1 / P0-RISK-001：结算事件接入进程内受控闭环
            //（apply_settlement 内部 FAIL-CLOSED + 同 UTC 日校验 + 进程内幂等）
            Ok(MarketEvent::Settlement(evt)) => {
                match service
                    .apply_settlement_with_resolution(
                        &evt.token_id,
                        evt.outcome,
                        evt.settled_at,
                        evt.settlement_id.as_deref(),
                        evt.condition_id.as_deref(),
                        evt.winning_asset_id.as_deref(),
                    )
                    .await
                {
                    Ok(out) => tracing::info!(
                        "settlement 已处理 token={} settled={} pnl={:.4} already_applied={}",
                        evt.token_id,
                        out.settled_count,
                        out.pnl_delta,
                        out.already_applied
                    ),
                    Err(e) => tracing::error!(
                        "settlement 处理失败 token={} settlement_id={:?}: {e}",
                        evt.token_id,
                        evt.settlement_id
                    ),
                }
            }
            // 其他非 Trade 事件：当前阶段不处理
            Ok(_other) => {}
            // Lagged：channel 仍可用，但丢了事件（可能含成交）——告警后继续
            Err(broadcast::error::RecvError::Lagged(n)) => {
                tracing::error!(
                    "market events 消费者落后，丢弃 {} 条事件（可能含成交，依赖 StateSync 对账兜底）",
                    n
                );
                continue;
            }
            // Closed：sender 全部 drop，真正不可恢复——告警后退出
            Err(broadcast::error::RecvError::Closed) => {
                tracing::error!(
                    "market events 广播通道已关闭，成交消费循环退出（需重启/重订阅）"
                );
                return;
            }
        }
    }
}

#[tonic::async_trait]
impl pb::execution_service_server::ExecutionService for ExecutionServiceImpl {
    /// 下单: 接收 AggregatedOrder, 执行下单, 返回 OrderResult。
    async fn place_order(
        &self,
        request: Request<pb::AggregatedOrder>,
    ) -> Result<Response<pb::OrderResult>, Status> {
        let order = request.into_inner();
        self.trading_gate
            .ensure_ready()
            .map_err(Status::failed_precondition)?;

        // 方向转换（提前到幂等检查之前，供原子占位使用）
        let side = direction_to_side(order.direction)?;
        // MT-P3-02-01：权威方向（BUY_YES / BUY_NO）与 Side 分离保存；未知方向 fail-closed
        let db_direction =
            direction_to_db_direction(order.direction).map_err(Status::invalid_argument)?;

        // ★ P0-004 幂等：原子 claim_or_retry 占位，并发下只允许一个请求下单；
        // 可重试终态（Rejected/Expired/Cancelled）会被重置并重新下单。
        if !order.order_id.is_empty()
            && self
                .order_store
                .claim_or_retry(
                    order.order_id.clone(),
                    order.token_id.clone(),
                    side.as_str().to_string(),
                    order.quantity,
                )
                .is_none()
            {
                // 进行中或已成交：幂等去重，返回已有状态
                if let Some(existing) = self.order_store.get(&order.order_id) {
                    tracing::info!(
                        "order_id={} 幂等去重（进行中/已成交），返回已有状态 {}",
                        order.order_id,
                        existing.status
                    );
                    return Ok(Response::new(existing_order_result(&existing)));
                }
            }

        // MT-P3-02-01：在下单时持久化权威方向；写入失败一律 fail-closed 拒绝下单，
        // 绝不使用默认方向继续执行。
        if !order.order_id.is_empty() {
            if let Err(e) = self.order_store.set_direction(&order.order_id, db_direction) {
                tracing::error!(
                    "订单方向持久化失败，FAIL-CLOSED 拒绝下单 order_id={} direction={}: {e}",
                    order.order_id,
                    db_direction
                );
                self.order_store.mark_rejected(&order.order_id);
                return Ok(Response::new(pb::OrderResult {
                    order_id: order.order_id.clone(),
                    success: false,
                    exchange_order_id: String::new(),
                    error_message: format!("订单方向持久化失败，禁止下单: {e}"),
                    timestamp: Utc::now().to_rfc3339(),
                    filled_price: 0.0,
                    filled_size: 0.0,
                    status: pb::ExecutionStatus::Rejected as i32,
                    ..Default::default()
                }));
            }
        }

        // G4 / P1-RISK-006：记录下单价，供取消时按 remaining×price 释放预留。
        if !order.order_id.is_empty() {
            self.order_store
                .set_limit_price(&order.order_id, order.target_price);
        }

        // 只执行 OPEN 状态的指令
        if order.status != pb::OrderStatus::Open as i32 {
            self.order_store.mark_rejected(&order.order_id);
            return Ok(Response::new(pb::OrderResult {
                order_id: order.order_id.clone(),
                success: false,
                exchange_order_id: String::new(),
                error_message: format!("指令状态非 OPEN, 跳过: {:?}", order.status),
                timestamp: Utc::now().to_rfc3339(),
                filled_price: 0.0,
                filled_size: 0.0,
                status: pb::ExecutionStatus::Rejected as i32,
                ..Default::default()
            }));
        }

        // ★ 纸面交易模式：不真正下单，返回模拟成交
        if order.paper_trading {
            tracing::info!(
                "[PAPER] 纸面下单: order_id={}, token={}, price={}, qty={}, conf={:.2}",
                order.order_id,
                order.token_id,
                order.target_price,
                order.quantity,
                order.confidence,
            );
            let ex_id = format!("paper_{}", order.order_id);
            let side_str = match order.direction {
                x if x == pb::Direction::BuyYes as i32 => "BUY",
                x if x == pb::Direction::BuyNo as i32 => "BUY",
                _ => "BUY",
            };
            // 记录成交（纸面成交也纳入账簿）
            let mut rec = FillRecord::new(
                ex_id.clone(),
                order.token_id.clone(),
                side_str.to_string(),
                order.target_price,
                order.quantity,
            );
            // FR-001：纸面成交使用确定性身份（每单一次），避免空 trade_id 回退。
            rec.trade_id = format!("paper_{}", order.order_id);
            rec.mark_filled(order.target_price, 0.0);
            match self.fill_ledger.record(rec) {
                Ok(RecordOutcome::Inserted) | Ok(RecordOutcome::Duplicate) => {}
                Err(e) => {
                    let detail =
                        format!("[PAPER] 纸面成交入账失败 order_id={}: {e}", order.order_id);
                    tracing::error!("{detail}");
                    self.halt_persisted(&detail).await;
                    return Err(Status::failed_precondition(detail));
                }
            }

            return Ok(Response::new(pb::OrderResult {
                order_id: order.order_id.clone(),
                success: true,
                exchange_order_id: ex_id,
                error_message: String::new(),
                timestamp: Utc::now().to_rfc3339(),
                filled_price: order.target_price,
                filled_size: order.quantity,
                status: pb::ExecutionStatus::Filled as i32,
                filled_at: Utc::now().to_rfc3339(),
                settled_at: String::new(),
                slippage: 0.0,
                slippage_pct: 0.0,
                fee: 0.0,
                pnl: 0.0,
            }));
        }

        // 检查熔断
        {
            let rs = self.risk_state.lock().await;
            if rs.daily_circuit_breaker || rs.manual_halt {
                self.order_store.mark_rejected(&order.order_id);
                return Ok(Response::new(pb::OrderResult {
                    order_id: order.order_id.clone(),
                    success: false,
                    exchange_order_id: String::new(),
                    error_message: "交易已熔断, 无法下单".to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                    filled_price: 0.0,
                    filled_size: 0.0,
                    status: pb::ExecutionStatus::Rejected as i32,
                    ..Default::default()
                }));
            }
        }

        // ★ R2-P0-08：RiskEngine 必须存在，缺失时 FAIL-CLOSED
        let re = match self.risk_engine.as_ref() {
            Some(re) => re,
            None => {
                tracing::error!(
                    "RiskEngine 未初始化，拒绝实时订单: order_id={}, token={}",
                    order.order_id,
                    order.token_id
                );

                self.order_store.mark_rejected(&order.order_id);
                return Ok(Response::new(pb::OrderResult {
                    order_id: order.order_id.clone(),
                    success: false,
                    exchange_order_id: String::new(),
                    error_message: "RiskEngine 未初始化，禁止实时交易".to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                    filled_price: 0.0,
                    filled_size: 0.0,
                    status: pb::ExecutionStatus::Rejected as i32,
                    ..Default::default()
                }));
            }
        };

        let notional = order.quantity * order.target_price;

        // G1-003 / P0-RISK-003：取实时 gas 价供风控预检。有执行器但取价失败 → FAIL-CLOSED。
        let gas_gwei = match self.gas_gwei_for_risk().await {
            Ok(g) => g,
            Err(e) => {
                tracing::error!(
                    "Gas 费获取失败，FAIL-CLOSED 拒绝下单: order_id={}, {}",
                    order.order_id,
                    e
                );
                self.order_store.mark_rejected(&order.order_id);
                return Ok(Response::new(pb::OrderResult {
                    order_id: order.order_id.clone(),
                    success: false,
                    exchange_order_id: String::new(),
                    error_message: format!("Gas 费获取失败，禁止下单: {}", e),
                    timestamp: Utc::now().to_rfc3339(),
                    filled_price: 0.0,
                    filled_size: 0.0,
                    status: pb::ExecutionStatus::Rejected as i32,
                    ..Default::default()
                }));
            }
        };

        // ★ P0-008 / NEX-003：原子「检查 + order-level 预留」——并发下单不会同时通过仓位上限。
        // 预留归属 client_order_id（order.order_id），失败分支按该订单精确释放。
        if let Err(e) = re.check_and_reserve_order(
            &order.order_id,
            &order.token_id,
            side,
            notional,
            order.target_price,
            gas_gwei,
        ) {
            tracing::warn!("风控预检拦截: token={}, {}", order.token_id, e);

            self.order_store.mark_rejected(&order.order_id);
            return Ok(Response::new(pb::OrderResult {
                order_id: order.order_id.clone(),
                success: false,
                exchange_order_id: String::new(),
                error_message: format!("风控预检拦截: {}", e),
                timestamp: Utc::now().to_rfc3339(),
                filled_price: 0.0,
                filled_size: 0.0,
                status: pb::ExecutionStatus::Rejected as i32,
                ..Default::default()
            }));
        }

        // 亚秒级 fast path：若已挂载 FastExecutor，走热路径（缓存命中时本地 < 1ms）
        if let Some(fe) = &self.fast_executor {
            let params = crate::fast::executor::FastOrderParams {
                wallet_address: self.wallet_address.clone(),
                password: Some(self.password.clone()),
                token_id: order.token_id.clone(),
                price: order.target_price,
                size: order.quantity,
                side,
                tick_size: None,
                neg_risk: None,
                order_type: Some(OrderType::GTC),
                prefer_presign: false,
            };
            match fe.execute_fast(&params).await {
                Ok(result) => {
                    let success = result.response.success;
                    let exchange_order_id = result.response.orderID.clone();
                    let error_message = result.response.errorMsg.clone();
                    // 状态机：accepted ≠ filled（P0-03）
                    let execution_status = map_execution_status(&result.response.status, success);

                    // P1-033②：HTTP 200 但 success=false（交易所拒单）→ 释放预留 + 标记
                    // rejected，否则预留泄漏（订单不会被成交，on_market_trade 也不会冲抵）。
                    if !success {
                        self.release_place_order_reserve_on_failure(
                            re,
                            &order.order_id,
                            &order.token_id,
                            side,
                            notional,
                            "exchange-rejected",
                        );
                        self.order_store.mark_rejected(&order.order_id);
                        return Ok(Response::new(pb::OrderResult {
                            order_id: order.order_id.clone(),
                            success: false,
                            exchange_order_id,
                            error_message,
                            timestamp: Utc::now().to_rfc3339(),
                            filled_price: 0.0,
                            filled_size: 0.0,
                            status: pb::ExecutionStatus::Rejected as i32,
                            ..Default::default()
                        }));
                    }

                    // R2-P0-03/21：从 making/taking 按 side 推导真实 fill 与成交价
                    let filled_size = filled_size_from_status(
                        &result.response.status,
                        order.quantity,
                        side,
                        &result.response.makingAmount,
                        &result.response.takingAmount,
                    );
                    let filled_price = derive_price(
                        side,
                        &result.response.makingAmount,
                        &result.response.takingAmount,
                    )
                    .unwrap_or(order.target_price);
                    let (slippage, slippage_pct) =
                        compute_slippage(order.target_price, filled_price, filled_size);

                    // 记录订单状态（R2-P0-05 状态机）
                    if !order.order_id.is_empty() {
                        let mut st = self.order_store.get(&order.order_id).unwrap_or_else(|| {
                            self.order_store.create(
                                order.order_id.clone(),
                                order.token_id.clone(),
                                side.as_str().to_string(),
                                order.quantity,
                            )
                        });
                        if !exchange_order_id.is_empty() {
                            st.mark_submitted(exchange_order_id.clone());
                        }
                        if filled_size > 0.0 {
                            st.update_fill(filled_size);
                        } else if st.status == crate::fast::order_state::OrderStateStatus::Submitted
                        {
                            st.mark_live();
                        }
                        self.order_store.upsert(st);
                    }

                    // 方案 X（P0-015 收尾）：成交记账唯一走 on_market_trade（路径 B）。
                    // 下单路径只更新 OrderStore 状态，不再 on_fill / 记 FillLedger，
                    // 避免与轮询成交双路重复记账。仓位预留由 P0-008 check-and-reserve 解决。

                    return Ok(Response::new(pb::OrderResult {
                        order_id: order.order_id.clone(),
                        success,
                        exchange_order_id,
                        error_message,
                        timestamp: Utc::now().to_rfc3339(),
                        filled_price,
                        filled_size,
                        status: execution_status as i32,
                        filled_at: Utc::now().to_rfc3339(),
                        settled_at: String::new(),
                        slippage,
                        slippage_pct,
                        fee: 0.0,
                        pnl: 0.0,
                    }));
                }
                Err(e) => {
                    tracing::error!("fast path 下单失败: {}", e);

                    // P1-033③：网络超时/5xx 结果未知（订单可能已上链）——不立即释放预留、
                    // 不标记终态，保留 pending（Received 态）交由 StateSync 对账确认远端后再决定。
                    // 预留保持持有 = 保守方向（避免低估暴露）。
                    if e.is_unknown_outcome() {
                        tracing::warn!(
                            "下单结果未知（可能已成交），保留预留额度待 StateSync 确认: {}",
                            e
                        );
                        return Ok(Response::new(pb::OrderResult {
                            order_id: order.order_id.clone(),
                            success: false,
                            exchange_order_id: String::new(),
                            error_message: format!("下单结果未知，待对账确认: {}", e),
                            timestamp: Utc::now().to_rfc3339(),
                            filled_price: 0.0,
                            filled_size: 0.0,
                            status: pb::ExecutionStatus::Pending as i32,
                            ..Default::default()
                        }));
                    }

                    // 确定未成交（4xx 明确拒单 / 本地构建签名失败）：按 order_id 释放本单预留额度
                    self.release_place_order_reserve_on_failure(
                        re,
                        &order.order_id,
                        &order.token_id,
                        side,
                        notional,
                        "fast-path-error",
                    );
                    self.order_store.mark_rejected(&order.order_id);
                    return Ok(Response::new(pb::OrderResult {
                        order_id: order.order_id.clone(),
                        success: false,
                        exchange_order_id: String::new(),
                        error_message: format!("fast path 下单失败: {}", e),
                        timestamp: Utc::now().to_rfc3339(),
                        filled_price: 0.0,
                        filled_size: 0.0,
                        status: pb::ExecutionStatus::Rejected as i32,
                        ..Default::default()
                    }));
                }
            }
        }

        tracing::error!(
            "FastExecutor 未初始化，拒绝实时订单，禁止降级到普通 OrderFlow: order_id={}",
            order.order_id
        );

        // P0-008：FastExecutor 缺失，按 order_id 释放本单预留额度
        self.release_place_order_reserve_on_failure(
            re,
            &order.order_id,
            &order.token_id,
            side,
            notional,
            "fast-executor-missing",
        );
        self.order_store.mark_rejected(&order.order_id);
        return Ok(Response::new(pb::OrderResult {
            order_id: order.order_id.clone(),
            success: false,
            exchange_order_id: String::new(),
            error_message: "FastExecutor 未初始化，禁止进入普通交易路径".to_string(),
            timestamp: Utc::now().to_rfc3339(),
            filled_price: 0.0,
            filled_size: 0.0,
            status: pb::ExecutionStatus::Rejected as i32,
            ..Default::default()
        }));
    }

    /// 批量下单。
    async fn place_orders(
        &self,
        request: Request<pb::PlaceOrdersRequest>,
    ) -> Result<Response<pb::PlaceOrdersResponse>, Status> {
        let orders = request.into_inner().orders;
        let mut results = Vec::with_capacity(orders.len());

        for order in orders {
            let result = self.place_order(Request::new(order)).await?.into_inner();
            results.push(result);
        }

        Ok(Response::new(pb::PlaceOrdersResponse { results }))
    }

    /// 取消指定订单。
    async fn cancel_order(
        &self,
        request: Request<pb::CancelOrderRequest>,
    ) -> Result<Response<pb::CancelResult>, Status> {
        let req = request.into_inner();
        let flow = self.order_flow.lock().await;

        match flow
            .cancel_order(&self.wallet_address, &self.password, &req.order_id)
            .await
        {
            Ok(()) => {
                // A1：req.order_id 可能是 client_order_id 或 exchange_order_id；
                // 仅当活动态→Cancelled 转换成功时才释放预留（两条路径均覆盖）。
                if self.order_store.get(&req.order_id).is_some() {
                    self.settle_cancel(&req.order_id);
                } else {
                    self.settle_cancel_by_exchange(&req.order_id);
                }
                Ok(Response::new(pb::CancelResult {
                    success: true,
                    message: format!("已取消订单 {}", req.order_id),
                    cancelled_count: 1,
                }))
            }
            Err(e) => Ok(Response::new(pb::CancelResult {
                success: false,
                message: format!("取消失败: {}", e),
                cancelled_count: 0,
            })),
        }
    }

    /// 取消所有订单。
    async fn cancel_all(
        &self,
        _request: Request<pb::CancelAllRequest>,
    ) -> Result<Response<pb::CancelResult>, Status> {
        let flow = self.order_flow.lock().await;

        match flow.cancel_all(&self.wallet_address, &self.password).await {
            Ok(()) => {
                // G4 / P1-RISK-006：释放所有活动订单预留并标记取消。
                let active = self.order_store.active_orders();
                let count = active.len();
                for st in active {
                    self.settle_cancel(&st.client_order_id);
                }
                Ok(Response::new(pb::CancelResult {
                    success: true,
                    message: "已取消全部未成交订单，持仓保持不变".to_string(),
                    cancelled_count: count as i32,
                }))
            }
            Err(e) => Ok(Response::new(pb::CancelResult {
                success: false,
                message: format!("取消全部失败: {}", e),
                cancelled_count: 0,
            })),
        }
    }

    /// 查询当前风控状态。
    async fn get_risk_state(
        &self,
        _request: Request<pb::Empty>,
    ) -> Result<Response<pb::RiskState>, Status> {
        let rs = self.risk_state.lock().await;
        Ok(Response::new(rs.snapshot()))
    }

    /// 流式推送风控状态更新。
    type StreamRiskStateUpdatesStream = std::pin::Pin<
        Box<dyn tokio_stream::Stream<Item = Result<pb::RiskStateUpdate, Status>> + Send>,
    >;

    async fn stream_risk_state_updates(
        &self,
        _request: Request<pb::Empty>,
    ) -> Result<Response<Self::StreamRiskStateUpdatesStream>, Status> {
        let risk_state = self.risk_state.clone();

        let stream = async_stream::try_stream! {
            // 先推一次当前状态
            {
                let rs = risk_state.lock().await;
                yield pb::RiskStateUpdate {
                    risk_state: Some(rs.snapshot()),
                    update_reason: "initial".to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                };
            }

            // 心跳循环
            loop {
                tokio::time::sleep(tokio::time::Duration::from_secs(30)).await;
                let rs = risk_state.lock().await;
                yield pb::RiskStateUpdate {
                    risk_state: Some(rs.snapshot()),
                    update_reason: "heartbeat".to_string(),
                    timestamp: Utc::now().to_rfc3339(),
                };
            }
        };

        Ok(Response::new(Box::pin(stream)))
    }

    /// 健康检查。
    async fn health_check(
        &self,
        _request: Request<pb::Empty>,
    ) -> Result<Response<pb::HealthCheckResponse>, Status> {
        let uptime_secs = self.start_time.elapsed().as_secs();
        let hours = uptime_secs / 3600;
        let mins = (uptime_secs % 3600) / 60;
        let secs = uptime_secs % 60;

        Ok(Response::new(pb::HealthCheckResponse {
            healthy: true,
            version: "0.2.0".to_string(),
            uptime: format!("{}h {}m {}s", hours, mins, secs),
            wallet_loaded: self.wallet_loaded,
            api_creds_set: self.api_creds_set,
        }))
    }

    /// 查询成交记录列表（完整字段：下单/成交/结算时间 + 滑点 + 手续费 + 盈亏）。
    async fn get_fills(
        &self,
        _request: Request<pb::Empty>,
    ) -> Result<Response<pb::FillListResponse>, Status> {
        let fills = self.fill_ledger.list();
        let stats = self.fill_ledger.stats();

        let fill_msgs: Vec<pb::FillRecord> = fills
            .iter()
            .map(|r| pb::FillRecord {
                order_id: r.order_id.clone(),
                token_id: r.token_id.clone(),
                side: r.side.clone(),
                placed_at: format_unix(r.placed_at),
                filled_at: format_unix(r.filled_at),
                settled_at: r.settled_at.map(format_unix).unwrap_or_default(),
                limit_price: r.limit_price,
                filled_price: r.filled_price,
                size: r.size,
                fee: r.fee,
                slippage: r.slippage,
                slippage_pct: r.slippage_pct,
                pnl: r.pnl.unwrap_or(0.0),
                status: r.status.to_string(),
            })
            .collect();

        Ok(Response::new(pb::FillListResponse {
            fills: fill_msgs,
            total: stats.total as i32,
            total_fee: stats.total_fee,
            total_slippage: stats.total_slippage,
            total_pnl: stats.total_pnl,
        }))
    }

    /// 添加钱包（导入私钥）。
    ///
    /// R2-P0 安全修复：生产禁止通过 gRPC 传输私钥。私钥应在 Rust 端
    /// 本地 keystore 文件管理（server 启动时加载），Python 永不持有私钥。
    async fn add_wallet(
        &self,
        request: Request<pb::AddWalletRequest>,
    ) -> Result<Response<pb::WalletResult>, Status> {
        let _req = request.into_inner();
        tracing::warn!("AddWallet 通过 gRPC 传输私钥（安全红线），已拒绝");
        // 拒绝通过 RPC 导入私钥，强制使用本地 keystore
        return Ok(Response::new(pb::WalletResult {
            success: false,
            address: String::new(),
            message: "禁止通过 gRPC 导入私钥；请在 Rust 端本地 keystore 文件管理钱包".to_string(),
        }));
    }

    /// 删除钱包。
    async fn remove_wallet(
        &self,
        request: Request<pb::RemoveWalletRequest>,
    ) -> Result<Response<pb::WalletResult>, Status> {
        let req = request.into_inner();
        match self.wallet_manager.remove_wallet(&req.address) {
            Ok(()) => {
                let _ = self.wallet_manager.save();
                tracing::info!("已删除钱包: {}", req.address);
                Ok(Response::new(pb::WalletResult {
                    success: true,
                    address: req.address.clone(),
                    message: "钱包已删除".to_string(),
                }))
            }
            Err(e) => Ok(Response::new(pb::WalletResult {
                success: false,
                address: req.address,
                message: format!("删除钱包失败: {}", e),
            })),
        }
    }

    /// 列出所有钱包地址。
    async fn list_wallets(
        &self,
        _request: Request<pb::Empty>,
    ) -> Result<Response<pb::WalletListResponse>, Status> {
        let addresses = self.wallet_manager.list_addresses();
        Ok(Response::new(pb::WalletListResponse { addresses }))
    }
}

// ============================================================================
// 测试
// ============================================================================

/// G1-003：把 `eth_gasPrice` 的十六进制 Wei 解析为 gwei（向下取整，避免低估）。
fn parse_gas_price_hex_to_gwei(hex: &str) -> Result<u64, String> {
    let trimmed = hex.trim();
    let digits = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if digits.is_empty() {
        return Err(format!("gasPrice 空值: {hex}"));
    }
    let wei = u128::from_str_radix(digits, 16)
        .map_err(|e| format!("gasPrice 解析失败 ({hex}): {e}"))?;
    Ok((wei / 1_000_000_000) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    // RiskConfig 仅在测试中使用；放在测试模块内可避免 lib 构建下的 unused import 告警。
    use crate::fast::risk_engine::RiskConfig;
    // NEX-003 Stage 2A：RecoveryAction::MarkOrderFilled.status 测试构造使用。
    use crate::fast::trade_lifecycle::TradeStatus;

    #[test]
    fn test_map_execution_status_matched_is_filled() {
        assert_eq!(
            map_execution_status("matched", true),
            pb::ExecutionStatus::Filled
        );
        assert_eq!(
            map_execution_status("MATCHED", true),
            pb::ExecutionStatus::Filled
        );
    }

    #[test]
    fn test_map_execution_status_live_is_not_filled() {
        // P0-03 核心：accepted/live ≠ filled
        assert_eq!(
            map_execution_status("live", true),
            pb::ExecutionStatus::Live
        );
    }

    #[test]
    fn test_map_execution_status_delayed_pending() {
        assert_eq!(
            map_execution_status("delayed", true),
            pb::ExecutionStatus::Pending
        );
    }

    #[test]
    fn test_map_execution_status_rejected() {
        assert_eq!(
            map_execution_status("rejected", false),
            pb::ExecutionStatus::Rejected
        );
    }

    #[test]
    fn test_filled_size_matched_full() {
        // BUY: filled shares = takerAmount
        assert_eq!(
            filled_size_from_status("matched", 10.0, Side::Buy, "5.0", "10.0"),
            10.0
        );
    }

    #[test]
    fn test_filled_size_matched_partial() {
        // R2-P0-03：matched 不等于全额；BUY 请求 100，实际 takerAmount=37 → filled=37
        assert_eq!(
            filled_size_from_status("matched", 100.0, Side::Buy, "18.5", "37.0"),
            37.0
        );
    }

    #[test]
    fn test_filled_size_live_zero() {
        // P0-04 核心：live 订单不是 fill，filled_size 必须为 0
        assert_eq!(
            filled_size_from_status("live", 10.0, Side::Buy, "", ""),
            0.0
        );
        assert_eq!(
            filled_size_from_status("pending", 10.0, Side::Buy, "", ""),
            0.0
        );
        assert_eq!(filled_size_from_status("", 10.0, Side::Buy, "", ""), 0.0);
    }

    #[test]
    fn test_derive_price_by_side() {
        // R2-P0-21：BUY price = maker/taker；SELL price = taker/maker
        let buy = derive_price(Side::Buy, "5.0", "10.0").unwrap();
        assert!((buy - 0.5).abs() < 1e-9);
        let sell = derive_price(Side::Sell, "10.0", "5.0").unwrap();
        assert!((sell - 0.5).abs() < 1e-9);
    }

    #[test]
    fn test_direction_to_side_buy_no_is_buy() {
        // P0-02 核心：BUY_NO 也是 Side::Buy，绝不等同于 SELL YES
        let side = direction_to_side(pb::Direction::BuyNo as i32).unwrap();
        assert_eq!(side, Side::Buy);

        let side_yes = direction_to_side(pb::Direction::BuyYes as i32).unwrap();
        assert_eq!(side_yes, Side::Buy);
    }

    #[tokio::test]
    async fn test_on_market_trade_updates_fill_ledger_and_risk() {
        let mut service = ExecutionServiceImpl::new_mock();
        let risk_engine = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(risk_engine);

        let trade = TradeEvent {
            token_id: "token-1".to_string(),
            trade_id: "trade-1".to_string(),
            order_id: "order-1".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 10.0,
            timestamp: 0,
            taker_order_id: "order-1".to_string(),
            maker_order_id: "maker-1".to_string(),
            trader_side: "TAKER".to_string(),
            owner: "0xowner".to_string(),
            status: "MATCHED".to_string(),
        };

        service.on_market_trade(&trade).await;

        // NEX-003 Segment 2B-1：MATCHED 仅写 pending 占位，不进入 confirmed 账本
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().has_pending("trade-1"));
        assert_eq!(service.fill_ledger().list().len(), 0);

        // risk_state 仓位更新（MATCHED signed 占位：BUY +10）
        let rs = service.risk_state.lock().await;
        assert_eq!(rs.positions.get("token-1").copied().unwrap_or(0.0), 10.0);
    }

    /// P0-015：同一 trade_id 重复投递只记账一次。
    #[tokio::test]
    async fn test_on_market_trade_idempotent_by_trade_id() {
        let mut service = ExecutionServiceImpl::new_mock();
        let risk_engine = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(risk_engine);

        let trade = TradeEvent {
            token_id: "token-1".to_string(),
            trade_id: "trade-1".to_string(),
            order_id: "order-1".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 10.0,
            timestamp: 0,
            taker_order_id: "order-1".to_string(),
            maker_order_id: "maker-1".to_string(),
            trader_side: "TAKER".to_string(),
            owner: "0xowner".to_string(),
            status: "MATCHED".to_string(),
        };

        service.on_market_trade(&trade).await;
        service.on_market_trade(&trade).await; // 重复投递

        // NEX-003：MATCHED 重复投递只保留 1 条 pending 占位，不重复累加
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert_eq!(service.fill_ledger().list().len(), 0);
        // 仓位只 +10 一次（不重复累加）
        let rs = service.risk_state.lock().await;
        assert_eq!(rs.positions.get("token-1").copied().unwrap_or(0.0), 10.0);
    }

    /// P1-026：on_market_trade 多笔 partial fill 累加（apply_fill 增量，非绝对覆盖）。
    #[tokio::test]
    async fn test_on_market_trade_accumulates_partial_fills() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        // 造一个 100 shares 订单（client 键 + exchange 字段）
        service
            .order_store
            .create("client-pf".to_string(), "tok-pf".to_string(), "BUY".to_string(), 100.0);
        if let Some(mut st) = service.order_store.get("client-pf") {
            st.mark_submitted("exchange-pf".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }

        // 三笔 partial fill（不同 trade_id，同一订单）
        let t1 = TradeEvent {
            token_id: "tok-pf".to_string(),
            trade_id: "trade-pf-1".to_string(),
            order_id: "exchange-pf".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 30.0,
            timestamp: 0,
            taker_order_id: "exchange-pf".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: "MATCHED".to_string(),
        };
        let t2 = TradeEvent {
            token_id: "tok-pf".to_string(),
            trade_id: "trade-pf-2".to_string(),
            order_id: "exchange-pf".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 40.0,
            timestamp: 0,
            taker_order_id: "exchange-pf".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: "MATCHED".to_string(),
        };
        let t3 = TradeEvent {
            token_id: "tok-pf".to_string(),
            trade_id: "trade-pf-3".to_string(),
            order_id: "exchange-pf".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 30.0,
            timestamp: 0,
            taker_order_id: "exchange-pf".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: "MATCHED".to_string(),
        };

        service.on_market_trade(&t1).await;
        service.on_market_trade(&t2).await;
        service.on_market_trade(&t3).await;

        // OrderStore filled_size 累加：30 → 70 → 100（三笔不互相覆盖）
        let st = service.order_store.get("client-pf").unwrap();
        assert_eq!(st.filled_size, 100.0, "多笔 partial fill 应累加到满额");
        assert_eq!(st.remaining_size, 0.0);
        assert_eq!(st.status, OrderStateStatus::Filled);
    }

    /// 测试辅助：构造一条带指定 order_id 的 BUY 成交事件。
    fn mk_b1_trade(trade_id: &str, token_id: &str, exchange_order_id: &str, price: f64, size: f64) -> TradeEvent {
        TradeEvent {
            token_id: token_id.to_string(),
            trade_id: trade_id.to_string(),
            order_id: exchange_order_id.to_string(),
            side: "BUY".to_string(),
            price,
            size,
            timestamp: 0,
            taker_order_id: exchange_order_id.to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            // NEX-003 Stage 2B-1：B1 legacy 注记测试按 first-seen CONFIRMED 语义保持
            // “已确认 filled 暴露 + 预留按限价完整释放”的旧断言。
            status: "CONFIRMED".to_string(),
        }
    }

    /// B1 / P1-008：适配层按订单**限价**释放预留，成交暴露按**执行价**。
    /// 预算改善（exec 0.50 < limit 0.60）下预留必须完整释放。
    #[tokio::test]
    async fn test_b1_on_market_trade_releases_reserve_at_limit_price() {
        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        // 订单：BUY 100 @ limit 0.60 → 预留 60
        service.order_store.create(
            "client-b1".to_string(),
            "tok-b1".to_string(),
            "BUY".to_string(),
            100.0,
        );
        if let Some(mut st) = service.order_store.get("client-b1") {
            st.mark_submitted("ex-b1".to_string());
            service.order_store.upsert(st);
        }
        service.order_store.set_limit_price("client-b1", 0.60);
        re.check_and_reserve_order("client-b1", "tok-b1", Side::Buy, 60.0, 0.60, 50)
            .unwrap();
        assert_eq!(re.committed_total(), 60.0);

        // 成交事件：执行价 0.50，全成交
        let trade = mk_b1_trade("tr-b1", "tok-b1", "ex-b1", 0.50, 100.0);
        service.on_market_trade(&trade).await;

        // 预留按限价 0.60×100=60 释放 → reserved 0；filled 按执行价 0.50×100=50
        assert_eq!(re.snapshot().global_exposure, 50.0, "filled 按执行价");
        assert_eq!(re.committed_total(), 50.0, "预留按限价完整释放");

        // 重复投递同一 trade_id：幂等，不重复释放/记账
        service.on_market_trade(&trade).await;
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert_eq!(re.committed_total(), 50.0, "重复 trade 不二次释放");
    }

    /// B1：订单限价未知（limit_price=0）→ 保守持有预留，不按执行名义释放。
    #[tokio::test]
    async fn test_b1_on_market_trade_holds_reserve_when_limit_unknown() {
        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        service.order_store.create(
            "client-u".to_string(),
            "tok-u".to_string(),
            "BUY".to_string(),
            100.0,
        );
        if let Some(mut st) = service.order_store.get("client-u") {
            st.mark_submitted("ex-u".to_string());
            service.order_store.upsert(st);
        }
        // 未 set_limit_price → limit_price 仍为 0.0（未知）
        re.check_and_reserve_order("client-u", "tok-u", Side::Buy, 60.0, 0.5, 50)
            .unwrap();

        service
            .on_market_trade(&mk_b1_trade("tr-u", "tok-u", "ex-u", 0.50, 100.0))
            .await;

        assert_eq!(re.snapshot().global_exposure, 50.0);
        assert_eq!(
            re.committed_total(),
            110.0,
            "限价未知 → 预留保守持有（60 reserved + 50 filled）"
        );
    }

    /// B1：完全找不到订单身份 → BUY 保守持有预留。
    #[tokio::test]
    async fn test_b1_on_market_trade_unknown_identity_holds_reserve() {
        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        re.check_and_reserve("tok-g", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        // 事件引用的 exchange order id 与本地 OrderStore 无匹配
        service
            .on_market_trade(&mk_b1_trade("tr-g", "tok-g", "ex-ghost", 0.50, 100.0))
            .await;

        assert_eq!(re.snapshot().global_exposure, 50.0);
        assert_eq!(
            re.committed_total(),
            110.0,
            "身份未知 → 预留保守持有，待对账"
        );
    }

    /// P0-014：事件消费链 poller → MarketEvent::Trade → on_market_trade 接通。
    #[tokio::test]
    async fn test_consume_trade_events_wires_on_market_trade() {
        let (tx, _) = broadcast::channel(16);
        let rx = tx.subscribe();

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        let service = Arc::new(service);

        // spawn consumer
        let svc = service.clone();
        tokio::spawn(consume_trade_events(svc, rx));

        // 发送一笔成交事件
        let trade = TradeEvent {
            token_id: "token-1".to_string(),
            trade_id: "trade-wire".to_string(),
            order_id: "order-1".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size: 10.0,
            timestamp: 0,
            taker_order_id: "order-1".to_string(),
            maker_order_id: "maker-1".to_string(),
            trader_side: "TAKER".to_string(),
            owner: "0xowner".to_string(),
            status: "MATCHED".to_string(),
        };
        let _ = tx.send(MarketEvent::Trade(trade));
        drop(tx); // 关闭 sender，让消费循环退出

        // 给 consumer 时间处理
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;

        // 成交被记账（NEX-003：MATCHED 进入 pending 占位）
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert_eq!(service.fill_ledger().list().len(), 0);
        let rs = service.risk_state.lock().await;
        assert_eq!(rs.positions.get("token-1").copied().unwrap_or(0.0), 10.0);
    }

    /// 测试辅助：构造一条 TradeEvent。
    fn mk_trade(trade_id: &str, token_id: &str, size: f64) -> TradeEvent {
        TradeEvent {
            token_id: token_id.to_string(),
            trade_id: trade_id.to_string(),
            order_id: "order-x".to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size,
            timestamp: 0,
            taker_order_id: "order-x".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            // NEX-003 Stage 2B-1：消费链旧测试按 confirmed 语义断言 FillLedger.list()
            status: "CONFIRMED".to_string(),
        }
    }

    /// P1-034：`Lagged` 不是致命错误——consumer 必须告警后继续消费。
    ///
    /// 旧实现 `while let Ok(...)` 遇到 `Lagged` 直接退出循环，成交链路静默永久停摆。
    /// 本测试在制造 lag 之后仍投递一笔成交，断言它被正常记账。
    #[tokio::test]
    async fn test_consume_trade_events_lagged_not_fatal() {
        // 容量仅 2，连续发送超出容量 → rx 必然落后，首次 recv 返回 Lagged
        let (tx, _ka) = broadcast::channel(2);
        let rx = tx.subscribe();

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        let service = Arc::new(service);

        // 制造 lag：rx 尚未开始消费就灌超过容量的事件
        for i in 0..8 {
            let _ = tx.send(MarketEvent::Trade(mk_trade(
                &format!("warmup-{i}"),
                "tok-lag",
                1.0,
            )));
        }
        // lag 之后再投递一笔——只有 consumer 没被 Lagged 打死才会被消费
        let _ = tx.send(MarketEvent::Trade(mk_trade("after-lag", "tok-lag", 7.0)));

        let svc = service.clone();
        let handle = tokio::spawn(consume_trade_events(svc, rx));

        tokio::time::sleep(std::time::Duration::from_millis(200)).await;

        let fills = service.fill_ledger().list();
        assert!(
            fills.iter().any(|f| f.trade_id == "after-lag"),
            "Lagged 之后仍必须能消费后续成交（旧实现会静默退出，after-lag 丢失）"
        );
        // task 仍然存活（未被 Lagged 终止）
        assert!(
            !handle.is_finished(),
            "Lagged 不应终止消费 task（旧实现会退出）"
        );

        drop(tx);
        drop(_ka);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
    }

    /// P1-034：`Closed`（所有 sender drop）才真正退出消费循环。
    #[tokio::test]
    async fn test_consume_trade_events_closed_exits() {
        let (tx, _ka) = broadcast::channel(8);
        let rx = tx.subscribe();

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        let service = Arc::new(service);

        let svc = service.clone();
        let handle = tokio::spawn(consume_trade_events(svc, rx));

        let _ = tx.send(MarketEvent::Trade(mk_trade("before-close", "tok-c", 3.0)));
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        assert_eq!(service.fill_ledger().list().len(), 1);

        // 所有 sender drop → Closed → 循环退出
        drop(tx);
        drop(_ka);

        let joined = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
        assert!(
            joined.is_ok(),
            "sender 全部 drop（Closed）后 consumer task 应正常退出"
        );
    }

    /// P1-034：非 Trade 事件被静默忽略，不会误跑 on_market_trade（不产生记账）。
    #[tokio::test]
    async fn test_consume_trade_events_ignores_non_trade_events() {
        use crate::fast::market_events::{BookSnapshot, OrderStateEvent, SettlementEvent};

        let (tx, _ka) = broadcast::channel(16);
        let rx = tx.subscribe();

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        let service = Arc::new(service);

        let svc = service.clone();
        let handle = tokio::spawn(consume_trade_events(svc, rx));

        let _ = tx.send(MarketEvent::OrderBookUpdate(BookSnapshot {
            token_id: "tok-n".to_string(),
            bids: Vec::new(),
            asks: Vec::new(),
            timestamp: 0,
        }));
        let _ = tx.send(MarketEvent::OrderStateChange(OrderStateEvent {
            order_id: "order-n".to_string(),
            token_id: "tok-n".to_string(),
            status: "live".to_string(),
            filled_size: 5.0,
            remaining_size: 5.0,
            avg_price: Some(0.5),
        }));
        let _ = tx.send(MarketEvent::Settlement(SettlementEvent {
            token_id: "tok-n".to_string(),
            outcome: 1.0,
            settled_at: 0,
            uma_proposal: false,
            settlement_id: None,
            condition_id: None,
            winning_asset_id: None,
        }));

        tokio::time::sleep(std::time::Duration::from_millis(150)).await;

        assert_eq!(
            service.fill_ledger().list().len(),
            0,
            "OrderBookUpdate/OrderStateChange/Settlement 都不应触发成交记账"
        );
        let rs = service.risk_state.lock().await;
        assert!(
            !rs.positions.contains_key("tok-n"),
            "非 Trade 事件不应污染 RiskEngine/risk_state 仓位"
        );
        // task 仍存活（非 Trade 事件被安全吞掉，未退出）
        assert!(!handle.is_finished());

        drop(tx);
        drop(_ka);
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), handle).await;
    }

    /// P1-010：下单失败路径（RiskEngine 未初始化）会把 claim 占位标记为 Rejected，
    /// 之后同 order_id 可重试且不进入 pending 对账。
    #[tokio::test]
    async fn test_failed_place_order_marks_rejected() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        // 不挂载 risk_engine → 走「RiskEngine 未初始化」失败路径

        let req = pb::AggregatedOrder {
            order_id: "o-fail".to_string(),
            token_id: "t1".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };

        let resp = service.place_order(Request::new(req)).await.unwrap();
        let result = resp.into_inner();

        assert_eq!(result.status, pb::ExecutionStatus::Rejected as i32);
        // 占位已被标记 rejected（不再残留 Received）
        assert_eq!(
            service.order_store.get("o-fail").map(|s| s.status),
            Some(OrderStateStatus::Rejected)
        );
        // 且不再进入 pending（对账不误报）
        assert!(!service.order_store.pending_order_ids().contains("o-fail"));
    }

    /// P0-003：超仓订单在 place_order 中被 `check_and_reserve` 拦截，
    /// 不会进入 FastExecutor / 普通下单路径，也不会产生有效订单。
    ///
    /// 关键判别：`new_mock()` 的 `fast_executor` 为 None，若超仓拒单没有
    /// 在 FastExecutor 之前拦截，会落到「FastExecutor 未初始化」的拒绝分支。
    /// 断言 error_message 是「风控预检拦截」而非「FastExecutor 未初始化」，
    /// 即证明拒单发生在执行路径之前（不调 FastExecutor）。
    #[tokio::test]
    #[allow(deprecated)] // 测试用 post_check 构造存量仓位（M1 起 fill/settlement 路径禁用）
    async fn test_place_order_over_limit_rejected_before_executor() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);

        // 挂载一个「单市场上限极小」的风控引擎，并把仓位占满到上限
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100_000.0,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        engine.post_check("t1", Side::Buy, 100.0, 100.0, 0.0, 10_000.0);
        service.set_risk_engine(Arc::new(engine));

        // 下单：qty=50 @ 0.5 → notional=25，100+25=125 > 100 超仓
        let req = pb::AggregatedOrder {
            order_id: "o-over".to_string(),
            token_id: "t1".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 50.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };

        let resp = service.place_order(Request::new(req)).await.unwrap();
        let result = resp.into_inner();

        // 拒单
        assert_eq!(result.status, pb::ExecutionStatus::Rejected as i32);
        assert!(!result.success);
        // 是「风控预检拦截」而非「FastExecutor 未初始化」→ 未进入执行路径
        assert!(
            result.error_message.contains("风控预检拦截"),
            "应被风控拦截，实际错误: {}",
            result.error_message
        );
        // 不产生有效订单：占位被标记 rejected，且不在 pending
        assert_eq!(
            service.order_store.get("o-over").map(|s| s.status),
            Some(OrderStateStatus::Rejected)
        );
        assert!(!service.order_store.pending_order_ids().contains("o-over"));
    }

    /// P0-007B：apply_recovery 应用恢复计划（非成交订单标记终态 + 仓位重建 + 成交补记）。
    #[tokio::test]
    async fn test_apply_recovery_rebuild_and_nonfilled() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::RecoveryAction;
        use crate::fast::state_sync::RecoveryPlan;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        // 先制造一个 pending 订单（Live 状态）
        service
            .order_store
            .create("o-vanish".to_string(), "tok-1".to_string(), "BUY".to_string(), 10.0);
        if let Some(mut st) = service.order_store.get("o-vanish") {
            st.mark_submitted("ex-vanish".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        assert!(service
            .order_store
            .pending_exchange_order_ids()
            .contains("ex-vanish"));

        let plan = RecoveryPlan {
            actions: vec![
                // P0-016：MarkOrderNonFilled 的 order_id 是交易所订单 ID（ex-vanish），
                //    非 client_order_id（o-vanish），与 build_recovery_plan 生产路径一致
                RecoveryAction::MarkOrderNonFilled {
                    order_id: "ex-vanish".to_string(),
                },
                RecoveryAction::RebuildPosition {
                    token_id: "tok-1".to_string(),
                    qty: 25.0,
                    notional: 12.5,
                },
            ],
            unresolved_orders: Vec::new(),
        };

        let report = service.apply_recovery(&plan).await;
        assert_eq!(report.applied, 2);

        // 非成交订单 → cancelled，退出 pending
        assert_eq!(
            service.order_store.get("o-vanish").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert!(!service
            .order_store
            .pending_exchange_order_ids()
            .contains("ex-vanish"));

        // 仓位重建 → risk_state 与 RiskEngine 都更新
        let rs = service.risk_state.lock().await;
        assert_eq!(rs.positions.get("tok-1").copied().unwrap_or(0.0), 25.0);
        drop(rs);
        let re = service.risk_engine.as_ref().unwrap();
        assert_eq!(re.snapshot_positions().get("tok-1"), Some(&25.0));
        assert_eq!(re.snapshot().global_exposure, 12.5);
    }

    /// P1-031：rebuild_open_order_reserves 用 OrderStore 的 token_id + open order 的 price
    /// 重建远端仍 open 的 BUY 订单预留额度。
    #[tokio::test]
    async fn test_rebuild_open_order_reserves_rebuilds_reserve() {
        let mut service = ExecutionServiceImpl::new_mock();
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        };
        let engine = Arc::new(RiskEngine::new(cfg));
        service.set_risk_engine(engine.clone());

        // 本地 pending BUY 订单：requested 100，已成交 60，remaining 40
        let mut st = service
            .order_store
            .create("client-r".to_string(), "tok-r".to_string(), "BUY".to_string(), 100.0);
        st.mark_submitted("exchange-r".to_string());
        st.update_fill(60.0); // PartialFilled, remaining 40
        service.order_store.upsert(st);

        // 远端 open order JSON：id 匹配 exchange-r，price = 0.5
        let open_orders: Vec<serde_json::Value> = serde_json::from_value(serde_json::json!([
            {"id": "exchange-r", "price": "0.5", "side": "BUY", "original_size": "100", "size_matched": "60"}
        ]))
        .unwrap();

        service.rebuild_open_order_reserves(&open_orders);

        // 重建 reserved = remaining 40 × 0.5 = 20。
        // 再 reserve 85 → 20 + 85 = 105 > 100 → Err（暴露检查计入重建预留）
        assert!(engine
            .check_and_reserve("tok-r", Side::Buy, 85.0, 85.0, 50)
            .is_err());
        // 再 reserve 80 → 20 + 80 = 100 = 上限 → Ok
        assert!(engine
            .check_and_reserve("tok-r", Side::Buy, 80.0, 80.0, 50)
            .is_ok());
    }

    /// P1-031：rebuild_open_order_reserves 对 SELL 订单不重建（减少暴露无需预留）。
    #[tokio::test]
    async fn test_rebuild_open_order_reserves_skips_sell() {
        let mut service = ExecutionServiceImpl::new_mock();
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        };
        let engine = Arc::new(RiskEngine::new(cfg));
        service.set_risk_engine(engine.clone());

        // 本地 pending SELL 订单
        let mut st = service
            .order_store
            .create("client-s".to_string(), "tok-s".to_string(), "SELL".to_string(), 100.0);
        st.mark_submitted("exchange-s".to_string());
        st.mark_live();
        service.order_store.upsert(st);

        let open_orders: Vec<serde_json::Value> = serde_json::from_value(serde_json::json!([
            {"id": "exchange-s", "price": "0.5", "side": "SELL", "original_size": "100", "size_matched": "0"}
        ]))
        .unwrap();

        service.rebuild_open_order_reserves(&open_orders);

        // SELL 不重建预留 → 仍可满额 reserve 100
        assert!(engine
            .check_and_reserve("tok-s", Side::Buy, 100.0, 100.0, 50)
            .is_ok());
    }

    /// P0-007B：apply_recovery 对 MarkOrderFilled 走 on_market_trade（成交补记 + 幂等）。
    #[tokio::test]
    async fn test_apply_recovery_filled_records_fill() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::{RecoveryAction, RecoveryPlan};

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        // 先制造一个已提交的订单（client_order_id 键 + exchange_order_id 字段）
        service
            .order_store
            .create("client-fill".to_string(), "tok-1".to_string(), "BUY".to_string(), 10.0);
        if let Some(mut st) = service.order_store.get("client-fill") {
            st.mark_submitted("exchange-fill".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }

        let plan = RecoveryPlan {
            actions: vec![RecoveryAction::MarkOrderFilled {
                // P0-016：order_id 是交易所订单 ID（exchange-fill）
                order_id: "exchange-fill".to_string(),
                token_id: "tok-1".to_string(),
                side: "BUY".to_string(),
                price: 0.5,
                size: 10.0,
                trade_id: "trade-recover-1".to_string(),
                status: TradeStatus::Matched,
            }],
            unresolved_orders: Vec::new(),
        };

        let report = service.apply_recovery(&plan).await;
        assert_eq!(report.applied, 1);

        // NEX-003 Stage 2B-1：MATCHED 恢复动作进入 pending 占位，不进入 confirmed 账本
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().list().is_empty());
        // risk_state 仓位 +10（MATCHED signed 占位）
        let rs = service.risk_state.lock().await;
        assert_eq!(rs.positions.get("tok-1").copied().unwrap_or(0.0), 10.0);
        drop(rs);
        // P0-016：OrderStore 通过 exchange_order_id 反查成功，成交后状态 → Filled
        assert_eq!(
            service.order_store.get("client-fill").map(|s| s.status),
            Some(OrderStateStatus::Filled)
        );
    }

    /// P1-035：apply_recovery 对空/空白 trade_id 的 MarkOrderFilled 必须 fail-closed，
    /// 不产生任何记账副作用（FillLedger / RiskEngine 仓位 / OrderStore 均不变）。
    #[tokio::test]
    async fn test_apply_recovery_rejects_empty_trade_id() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::{RecoveryAction, RecoveryPlan};

        for bad_id in ["", "   "] {
            let mut service = ExecutionServiceImpl::new_mock();
            service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

            service
                .order_store
                .create("client-fill".to_string(), "tok-1".to_string(), "BUY".to_string(), 10.0);
            if let Some(mut st) = service.order_store.get("client-fill") {
                st.mark_submitted("exchange-fill".to_string());
                st.mark_live();
                service.order_store.upsert(st);
            }

            let plan = RecoveryPlan {
                actions: vec![RecoveryAction::MarkOrderFilled {
                    order_id: "exchange-fill".to_string(),
                    token_id: "tok-1".to_string(),
                    side: "BUY".to_string(),
                    price: 0.5,
                    size: 10.0,
                    trade_id: bad_id.to_string(),
                    status: TradeStatus::Matched,
                }],
                unresolved_orders: Vec::new(),
            };

            let report = service.apply_recovery(&plan).await;
            assert_eq!(report.skipped, 1, "空 trade_id 必须跳过并记录");
            assert_eq!(report.failed, 0);

            assert!(
                service.fill_ledger().list().is_empty(),
                "trade_id={:?} 不应写入 FillLedger",
                bad_id
            );
            let rs = service.risk_state.lock().await;
            assert!(
                !rs.positions.contains_key("tok-1"),
                "trade_id={:?} 不应更新仓位",
                bad_id
            );
            drop(rs);
            assert_ne!(
                service.order_store.get("client-fill").map(|s| s.status),
                Some(OrderStateStatus::Filled),
                "trade_id={:?} 不应把订单标记为 Filled",
                bad_id
            );
        }
    }

    /// P0-02：恢复动作必须准确区分 conflict（Failed + Halt）与 duplicate（Skipped）。
    #[tokio::test]
    async fn test_recovery_report_distinguishes_conflict() {
        use crate::fast::state_sync::{RecoveryAction, RecoveryPlan};
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.order_store.create(
            "client-rc".to_string(),
            "tok-rc".to_string(),
            "BUY".to_string(),
            10.0,
        );
        if let Some(mut st) = service.order_store.get("client-rc") {
            st.mark_submitted("exchange-rc".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }

        let mut rec = FillRecord::new(
            "exchange-rc".to_string(),
            "tok-rc".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.trade_id = "tr-rc".to_string();
        rec.client_order_id = Some("client-rc".to_string());
        rec.direction = Some("BUY_YES".to_string());
        rec.mark_filled(0.5, 0.0);
        service.fill_ledger().record(rec).unwrap();

        let plan = RecoveryPlan {
            actions: vec![RecoveryAction::MarkOrderFilled {
                order_id: "exchange-rc".to_string(),
                token_id: "tok-rc".to_string(),
                side: "BUY".to_string(),
                price: 0.9,
                size: 10.0,
                trade_id: "tr-rc".to_string(),
                status: TradeStatus::Matched,
            }],
            unresolved_orders: Vec::new(),
        };

        let report = service.apply_recovery(&plan).await;
        assert_eq!(report.failed, 1, "同 trade_id 异事实必须 Failed");
        assert_eq!(report.applied, 0);
        assert_eq!(report.skipped, 0);
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);

        let fills = service.fill_ledger().list();
        assert_eq!(fills.len(), 1);
        assert!(
            (fills[0].filled_price - 0.5).abs() < 1e-12,
            "不得覆盖原成交"
        );
    }

    /// G1-003：eth_gasPrice 十六进制 Wei → gwei 解析（向下取整）。
    #[test]
    fn test_parse_gas_price_hex_to_gwei() {
        assert_eq!(
            parse_gas_price_hex_to_gwei(&format!("0x{:x}", 1_000_000_000u128)).unwrap(),
            1
        );
        assert_eq!(
            parse_gas_price_hex_to_gwei(&format!("0x{:x}", 1_000_000_000_000u128)).unwrap(),
            1000
        );
        assert_eq!(
            parse_gas_price_hex_to_gwei(&format!("0x{:x}", 1_500_000_000u128)).unwrap(),
            1,
            "不足 1 gwei 的部分应向下取整"
        );
        assert_eq!(parse_gas_price_hex_to_gwei("0x0").unwrap(), 0);
    }

    /// G1-003：非法 gasPrice 必须报错，不能静默当 0。
    #[test]
    fn test_parse_gas_price_invalid_returns_err() {
        assert!(parse_gas_price_hex_to_gwei("").is_err());
        assert!(parse_gas_price_hex_to_gwei("0x").is_err());
        assert!(parse_gas_price_hex_to_gwei("zzz").is_err());
    }

    /// G1-003 / P0-RISK-003：Gas 超上限必须被风控拒绝（阈值逻辑不变，仅验证接线所依赖的门）。
    #[test]
    fn test_gas_protection_rejects_high_gwei() {
        let cfg = RiskConfig {
            max_gas_gwei: 500,
            ..Default::default()
        };
        let engine = RiskEngine::new(cfg);
        assert!(
            engine
                .check_and_reserve("t-gas", Side::Buy, 10.0, 10.0, 501)
                .is_err(),
            "gas 501 gwei 超上限应拒单"
        );
        assert!(
            engine
                .check_and_reserve("t-gas", Side::Buy, 10.0, 10.0, 500)
                .is_ok(),
            "gas 500 gwei 等于上限应放行"
        );
    }

    /// G1-003：已挂载执行器但 gas 取价失败（RPC 不可达）→ FAIL-CLOSED 拒绝下单。
    #[tokio::test]
    async fn test_place_order_fails_closed_when_gas_fetch_fails() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::rpc_pool::RpcPool;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mgr = Arc::new(WalletManager::new("gas_test_ks.json"));
        let fe = FastExecutor::new(mgr, crate::clob::client::ClobConfig::default())
            .unwrap()
            .with_rpc_pool(Arc::new(RpcPool::new(&["http://127.0.0.1:1"])));

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.set_fast_executor(Arc::new(fe));

        let req = pb::AggregatedOrder {
            order_id: "o-gas".to_string(),
            token_id: "t1".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };

        let result = service
            .place_order(Request::new(req))
            .await
            .unwrap()
            .into_inner();

        assert!(!result.success);
        assert!(
            result.error_message.contains("Gas 费获取失败"),
            "应因 gas 取价失败被拒，实际: {}",
            result.error_message
        );
        assert_eq!(
            service.order_store.get("o-gas").map(|s| s.status),
            Some(OrderStateStatus::Rejected)
        );
    }

    /// G4 / P1-RISK-006：取消订单释放该单剩余预留并标记 Cancelled。
    #[tokio::test]
    async fn test_cancel_order_releases_reserve() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        };
        let engine = Arc::new(RiskEngine::new(cfg));
        service.set_risk_engine(engine.clone());

        // BUY 挂单：requested 100、未成交、限价 0.5 → 预留 50
        service.order_store.create(
            "c1".to_string(),
            "tok-c".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        if let Some(mut st) = service.order_store.get("c1") {
            st.mark_submitted("ex-c".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c1", "tok-c", Side::Buy, 50.0, 0.5, 0)
            .unwrap();
        // 预留占满：再要 60 → 拒
        assert!(engine
            .check_and_reserve("tok-c", Side::Buy, 60.0, 60.0, 0)
            .is_err());

        service.settle_cancel("c1");
        assert!(engine.order_reserve("c1").is_none(), "取消应释放本单 order-level 预留");

        // 预留已释放：发布 100 应可满额通过（未释放则 50+100>100 被拒）
        assert!(
            engine
                .check_and_reserve("tok-c", Side::Buy, 100.0, 100.0, 0)
                .is_ok(),
            "取消后预留必须已释放"
        );
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
    }

    /// G4 / P1-RISK-006：cancel_all 场景对全部活动订单释放预留。
    #[tokio::test]
    async fn test_cancel_all_releases_reserves() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 1000.0,
            ..Default::default()
        };
        let engine = Arc::new(RiskEngine::new(cfg));
        service.set_risk_engine(engine.clone());

        service.order_store.create(
            "c1".to_string(),
            "tok-1".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        service.order_store.create(
            "c2".to_string(),
            "tok-2".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c2", 0.5);
        engine
            .check_and_reserve_order("c1", "tok-1", Side::Buy, 50.0, 0.5, 0)
            .unwrap();
        engine
            .check_and_reserve_order("c2", "tok-2", Side::Buy, 50.0, 0.5, 0)
            .unwrap();

        for st in service.order_store.active_orders() {
            service.settle_cancel(&st.client_order_id);
        }

        assert!(service.order_store.active_orders().is_empty());
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        // 预留已全部释放：两 token 均可再满额
        assert!(engine
            .check_and_reserve("tok-1", Side::Buy, 100.0, 100.0, 0)
            .is_ok());
        assert!(engine
            .check_and_reserve("tok-2", Side::Buy, 100.0, 100.0, 0)
            .is_ok());
    }

    /// A1：终态订单不得被 `settle_cancel` 再次释放预留（先转换成功再释放）。
    ///
    /// 旧实现先释放后转换：终态订单仍会释放预留（over-release）。
    #[tokio::test]
    async fn test_settle_cancel_terminal_order_not_released() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let engine = Arc::new(RiskEngine::new(RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        }));
        service.set_risk_engine(engine.clone());

        service.order_store.create(
            "c1".to_string(), "tok-c".to_string(), "BUY".to_string(), 100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        if let Some(mut st) = service.order_store.get("c1") {
            st.mark_submitted("ex-c".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c1", "tok-c", Side::Buy, 50.0, 0.5, 0)
            .unwrap();
        // 预留 50 已占用：再要 60 应被拒（50+60>100）
        assert!(engine.check_and_reserve("tok-c", Side::Buy, 60.0, 60.0, 0).is_err());

        // 模拟订单已被并发/外部置为终态 Cancelled（预留未释放）
        service.order_store.mark_cancelled("c1");
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );

        // 再次 settle_cancel：终态 → 不得释放预留
        service.settle_cancel("c1");
        assert!(
            engine.check_and_reserve("tok-c", Side::Buy, 60.0, 60.0, 0).is_err(),
            "终态订单不得被 settle_cancel 释放预留（防 over-release）"
        );
    }

    /// A1：`settle_cancel` 幂等——首次成功转换并释放，再次调用不再释放。
    #[tokio::test]
    async fn test_settle_cancel_idempotent() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let engine = Arc::new(RiskEngine::new(RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        }));
        service.set_risk_engine(engine.clone());

        service.order_store.create(
            "c1".to_string(), "tok-c".to_string(), "BUY".to_string(), 100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        if let Some(mut st) = service.order_store.get("c1") {
            st.mark_submitted("ex-c".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c1", "tok-c", Side::Buy, 50.0, 0.5, 0)
            .unwrap();

        service.settle_cancel("c1");
        // 已释放：可满额预留 100
        assert!(engine.check_and_reserve("tok-c", Side::Buy, 100.0, 100.0, 0).is_ok());
        service.settle_cancel("c1"); // 二次：终态 → no-op（不得再释放/负释放）
        assert!(engine.check_and_reserve("tok-c", Side::Buy, 1.0, 1.0, 0).is_err());
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
    }

    /// A1：按 exchange_order_id 取消同样先转换成功再释放预留。
    #[tokio::test]
    async fn test_settle_cancel_by_exchange_releases_reserve() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let engine = Arc::new(RiskEngine::new(RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        }));
        service.set_risk_engine(engine.clone());

        service.order_store.create(
            "c1".to_string(), "tok-c".to_string(), "BUY".to_string(), 100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        if let Some(mut st) = service.order_store.get("c1") {
            st.mark_submitted("ex-c".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c1", "tok-c", Side::Buy, 50.0, 0.5, 0)
            .unwrap();

        service.settle_cancel_by_exchange("ex-c");
        assert!(engine.check_and_reserve("tok-c", Side::Buy, 100.0, 100.0, 0).is_ok());
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        // 不存在的 exchange id → no-op（不 panic、不释放）
        service.settle_cancel_by_exchange("no-such-id");
    }

    /// A1：`limit_price<=0` 时明确告警且**不释放**（保守 fail-closed），不影响他人预留。
    #[tokio::test]
    async fn test_settle_cancel_missing_limit_price_does_not_release_others() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let engine = Arc::new(RiskEngine::new(RiskConfig {
            max_position_per_market: 1000.0,
            max_global_exposure: 1000.0,
            ..Default::default()
        }));
        service.set_risk_engine(engine.clone());

        // c2：正常订单，预留 50（同 token）
        service.order_store.create(
            "c2".to_string(), "tok-x".to_string(), "BUY".to_string(), 100.0,
        );
        service.order_store.set_limit_price("c2", 0.5);
        if let Some(mut st) = service.order_store.get("c2") {
            st.mark_submitted("ex-2".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c2", "tok-x", Side::Buy, 50.0, 0.5, 0)
            .unwrap();

        // c1：缺 limit_price（0），同 token
        service.order_store.create(
            "c1".to_string(), "tok-x".to_string(), "BUY".to_string(), 100.0,
        );

        service.settle_cancel("c1");
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        // 未释放任何预留（c2 的 50 仍占用）：50+960>1000 → 应被拒
        assert!(engine.check_and_reserve("tok-x", Side::Buy, 960.0, 960.0, 0).is_err());
    }

    /// A1：已 Filled 订单不能被 cancel 释放（终态保护）。
    #[tokio::test]
    async fn test_settle_cancel_filled_order_not_released() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let engine = Arc::new(RiskEngine::new(RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        }));
        service.set_risk_engine(engine.clone());

        service.order_store.create(
            "c1".to_string(), "tok-c".to_string(), "BUY".to_string(), 100.0,
        );
        service.order_store.set_limit_price("c1", 0.5);
        if let Some(mut st) = service.order_store.get("c1") {
            st.mark_submitted("ex-c".to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        engine
            .check_and_reserve_order("c1", "tok-c", Side::Buy, 50.0, 0.5, 0)
            .unwrap();
        // 全量成交 → Filled
        service
            .order_store
            .apply_fill_by_exchange_order_id("ex-c", 100.0);

        service.settle_cancel("c1");
        assert_eq!(
            service.order_store.get("c1").map(|s| s.status),
            Some(OrderStateStatus::Filled)
        );
        // Filled 终态 → 不得释放：预留仍占用，再要 60 被拒
        assert!(engine.check_and_reserve("tok-c", Side::Buy, 60.0, 60.0, 0).is_err());
    }

    // ------------------------------------------------------------------
    // B2 / P1-009 — in-doubt 订单解析（冻结设计 Required Tests）
    // ------------------------------------------------------------------

    /// B2：gate_after_reconcile 决策表（A2 + B2，fail-closed，可单测）。
    #[test]
    fn test_b2_gate_after_reconcile_decision_table() {
        use crate::fast::trading_gate::TradingGateState;

        // 正常：全部同步 + 预留 OK + 无 unresolved → 双 true（允许进入 READY）
        assert_eq!(gate_after_reconcile(true, true, true, 0), (true, true));
        // positions 不同步 → 透传
        assert_eq!(gate_after_reconcile(false, true, true, 0), (false, true));
        // A2：预留重建失败 → 强制 (false, false)
        assert_eq!(gate_after_reconcile(true, true, false, 0), (false, false));
        assert_eq!(gate_after_reconcile(true, true, false, 3), (false, false));
        // B2：unresolved>0（in-doubt 未唯一命中 / 消失订单无法分类）→ 订单不进同步
        assert_eq!(gate_after_reconcile(true, true, true, 1), (true, false));
        assert_eq!(gate_after_reconcile(false, true, true, 1), (false, false));
        // 闸门层验证：unresolved → 不得 READY（停新单）
        let gate = TradingGate::new();
        let (p, o) = gate_after_reconcile(true, true, true, 2);
        gate.reconcile_complete(p, o);
        assert_ne!(gate.state(), TradingGateState::Ready);
        // 干净时才允许 READY
        let gate2 = TradingGate::new();
        let (p2, o2) = gate_after_reconcile(true, true, true, 0);
        gate2.reconcile_complete(p2, o2);
        assert_eq!(gate2.state(), TradingGateState::Ready);
    }

    /// B2：唯一 fingerprint 命中 → Received→Submitted 绑定，进入按 ID 对账集合，预留不变。
    #[tokio::test]
    async fn test_b2_unique_remote_match_progresses_to_submitted() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::resolve_in_doubt_orders;

        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        // in-doubt 订单：Received、无 exchange_order_id；预留 60（100 × 0.60）已持有
        service.order_store.create(
            "c-b2".to_string(),
            "tok-b2".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c-b2", 0.60);
        if let Some(mut st) = service.order_store.get("c-b2") {
            st.created_at = 1748779200;
            service.order_store.upsert(st);
        }
        re.check_and_reserve("tok-b2", Side::Buy, 60.0, 100.0, 50)
            .unwrap();
        assert_eq!(re.committed_total(), 60.0);

        let in_doubt = service.snapshot_in_doubt_orders();
        assert_eq!(in_doubt.len(), 1);
        // P1-009 根因：in-doubt 不在按 exchange id 的对账集合
        assert!(service.snapshot_pending_exchange_order_ids().is_empty());

        let remote = vec![serde_json::json!({
            "id": "ex-b2",
            "asset_id": "tok-b2",
            "side": "BUY",
            "price": "0.60000000",
            "original_size": "100"
        })];
        let known = service.snapshot_pending_exchange_order_ids();
        let resolution = resolve_in_doubt_orders(&in_doubt, &remote, &known);
        assert_eq!(resolution.bindings.len(), 1);
        assert_eq!(resolution.bindings[0].exchange_order_id, "ex-b2");
        assert!(!resolution.has_unresolved());
        assert_eq!(service.apply_in_doubt_resolution(&resolution), 1);

        // Received → Submitted + exchange id，此后走正常 ID 对账
        let st = service.order_store.get("c-b2").unwrap();
        assert_eq!(st.status, OrderStateStatus::Submitted);
        assert_eq!(st.exchange_order_id.as_deref(), Some("ex-b2"));
        assert!(service
            .snapshot_pending_exchange_order_ids()
            .contains("ex-b2"));
        assert!(service.snapshot_in_doubt_orders().is_empty());
        // 绑定不改变预留（无释放、无累加）
        assert_eq!(re.committed_total(), 60.0);
    }

    /// B2：fingerprint 命中 ≥2 → ambiguous → unresolved，绝不自动绑定，闸门不 READY。
    #[tokio::test]
    async fn test_b2_ambiguous_fingerprint_stays_unresolved() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::resolve_in_doubt_orders;
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        service.order_store.create(
            "c-amb".to_string(),
            "tok-amb".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c-amb", 0.60);
        re.check_and_reserve("tok-amb", Side::Buy, 60.0, 100.0, 50)
            .unwrap();

        let mk = |id: &str| {
            serde_json::json!({
                "id": id, "asset_id": "tok-amb", "side": "BUY",
                "price": "0.6", "original_size": "100"
            })
        };
        let in_doubt = service.snapshot_in_doubt_orders();
        let remote = vec![mk("ex-a"), mk("ex-b")];
        let known = service.snapshot_pending_exchange_order_ids();
        let resolution = resolve_in_doubt_orders(&in_doubt, &remote, &known);

        assert!(resolution.bindings.is_empty());
        assert_eq!(resolution.ambiguous, vec!["c-amb".to_string()]);
        assert!(resolution.has_unresolved());
        assert_eq!(
            service.apply_in_doubt_resolution(&resolution),
            0,
            "ambiguous 不得绑定"
        );

        // 仍 in-doubt：Received、无 exchange id
        let st = service.order_store.get("c-amb").unwrap();
        assert_eq!(st.status, OrderStateStatus::Received);
        assert!(st.exchange_order_id.is_none());
        // 预留保守持有
        assert_eq!(re.committed_total(), 60.0);
        // 闸门不 READY
        let (p, o) = gate_after_reconcile(true, true, true, resolution.unresolved.len());
        let gate = TradingGate::new();
        gate.reconcile_complete(p, o);
        assert_ne!(gate.state(), TradingGateState::Ready);
    }

    /// B2：无唯一命中 → unresolved 保守持有预留；TTL 到期不构成释放授权
    ///（实现中不存在任何按时间释放预留的路径），闸门保持非 READY。
    #[tokio::test]
    async fn test_b2_unmatched_keeps_reserve_no_ttl_release() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::resolve_in_doubt_orders;
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        service.order_store.create(
            "c-ttl".to_string(),
            "tok-ttl".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c-ttl", 0.60);
        if let Some(mut st) = service.order_store.get("c-ttl") {
            // 远古时间：即使 TTL 已远超任何时限也不释放
            st.created_at = 1748779200;
            service.order_store.upsert(st);
        }
        re.check_and_reserve("tok-ttl", Side::Buy, 60.0, 100.0, 50)
            .unwrap();

        let in_doubt = service.snapshot_in_doubt_orders();
        let known = service.snapshot_pending_exchange_order_ids();
        let resolution = resolve_in_doubt_orders(&in_doubt, &[], &known);
        assert!(resolution.bindings.is_empty());
        assert_eq!(resolution.unresolved, vec!["c-ttl".to_string()]);
        assert_eq!(service.apply_in_doubt_resolution(&resolution), 0);

        // 预留仍持有：无 TTL 释放路径，unresolved 不动预留
        assert_eq!(re.committed_total(), 60.0);
        assert_eq!(
            service.order_store.get("c-ttl").map(|s| s.status),
            Some(OrderStateStatus::Received)
        );

        // 闸门：unresolved → 非 READY（停新单，等待人工/后续对账分类）
        let (p, o) = gate_after_reconcile(true, true, true, resolution.unresolved.len());
        assert!(p && !o);
        let gate = TradingGate::new();
        gate.reconcile_complete(p, o);
        assert_ne!(gate.state(), TradingGateState::Ready);
    }

    /// B2：解析结果重放（重连/重复对账后再应用）为 no-op：
    /// 不翻转状态、不重复绑定、不改变预留。
    #[tokio::test]
    async fn test_b2_resolve_replay_is_noop() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::state_sync::resolve_in_doubt_orders;

        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        service.order_store.create(
            "c-replay".to_string(),
            "tok-r".to_string(),
            "BUY".to_string(),
            100.0,
        );
        service.order_store.set_limit_price("c-replay", 0.60);
        if let Some(mut st) = service.order_store.get("c-replay") {
            st.created_at = 1748779200;
            service.order_store.upsert(st);
        }
        re.check_and_reserve("tok-r", Side::Buy, 60.0, 100.0, 50)
            .unwrap();

        let remote = vec![serde_json::json!({
            "id": "ex-r",
            "asset_id": "tok-r",
            "side": "BUY",
            "price": "0.6",
            "original_size": "100",
            "created_at": 1748779200u64
        })];

        // 第一次解析：绑定成功
        let in_doubt = service.snapshot_in_doubt_orders();
        let known = service.snapshot_pending_exchange_order_ids();
        let resolution = resolve_in_doubt_orders(&in_doubt, &remote, &known);
        assert_eq!(service.apply_in_doubt_resolution(&resolution), 1);

        // 重放同一解析结果 → no-op（已绑定，bind 返回 None）
        assert_eq!(service.apply_in_doubt_resolution(&resolution), 0);

        // 后续快照：已无 in-doubt → 再解析也是 no-op
        let in_doubt2 = service.snapshot_in_doubt_orders();
        assert!(in_doubt2.is_empty());
        let known2 = service.snapshot_pending_exchange_order_ids();
        let resolution2 = resolve_in_doubt_orders(&in_doubt2, &remote, &known2);
        assert!(resolution2.bindings.is_empty());
        assert!(!resolution2.has_unresolved());
        assert_eq!(service.apply_in_doubt_resolution(&resolution2), 0);

        // 状态 / 预留稳定
        let st = service.order_store.get("c-replay").unwrap();
        assert_eq!(st.status, OrderStateStatus::Submitted);
        assert_eq!(st.exchange_order_id.as_deref(), Some("ex-r"));
        assert_eq!(re.committed_total(), 60.0);
    }

    /// B2 Required Test（显式 DEFERRED，DCR-001 方案 A）：
    /// durable-restart（进程重启后恢复 in-doubt 订单与预留）不可编写——
    /// OrderStore/RiskEngine 为内存态，durable persistence 明确不实现（需新 DCR + Human 批准）。
    #[test]
    #[ignore = "DEFERRED per DCR-001 方案 A（durable persistence 未实现）"]
    fn test_b2_durable_restart_recovery_deferred() {
        panic!("DEFERRED: durable persistence 未实现，需新 DCR + Human 批准后补写");
    }

    // ========================================================================
    // M1 / P0-RISK-001：结算 → 日亏熔断进程内受控闭环
    // ========================================================================

    /// M1 测试①：当日结算熔断闭环——亏损结算突破 Halt 后 place_order 被拒，投影同步。
    #[tokio::test]
    async fn test_m1_same_day_settlement_halts_new_orders() {
        use crate::fast::fill_records::{now_secs, FillRecord};
        use crate::fast::risk_engine::BreachLevel;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0, // 极低阈值：一亏即熔断
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        // 亏损 fill：BUY 10 @ 0.5，结算 outcome=0.0 → pnl = 10*(0-0.5) = -5.0
        let mut rec = FillRecord::new(
            "o-m1".to_string(),
            "t-m1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let out = service
            .apply_settlement("t-m1", 0.0, now_secs())
            .await
            .unwrap();
        let settled = out.settled_count;
        let pnl = out.pnl_delta;
        assert_eq!(settled, 1);
        assert!(
            (pnl + 5.0).abs() < 1e-9,
            "权威 pnl_delta 应为 -5.0，实际 {}",
            pnl
        );

        // 引擎熔断级别 + 投影同步
        let engine = service.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_breach_level(), BreachLevel::Halted);
        assert!((engine.daily_pnl() + 5.0).abs() < 1e-9);
        {
            let rs = service.risk_state.lock().await;
            assert!(
                rs.daily_circuit_breaker,
                "RiskState 投影 daily_circuit_breaker 应同步为 true"
            );
            assert!((rs.daily_pnl + 5.0).abs() < 1e-9);
        }

        // place_order 必须被拒（熔断），且拒绝发生在执行路径之前
        let req = pb::AggregatedOrder {
            order_id: "o-m1-new".to_string(),
            token_id: "t-m1".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        let result = service
            .place_order(Request::new(req))
            .await
            .unwrap()
            .into_inner();
        assert!(!result.success);
        assert!(
            result.error_message.contains("熔断"),
            "应因日亏熔断被拒，实际: {}",
            result.error_message
        );
    }

    /// M1 测试②（关键）：跨日迟到结算隔离——fill 记录昨日权威时间戳，
    /// 但今日 DailyLossLimit 不被扣减、不误触今日熔断。
    #[tokio::test]
    async fn test_m1_late_settlement_isolated_from_today() {
        use crate::fast::fill_records::{now_secs, FillRecord, FillStatus};
        use crate::fast::risk_engine::BreachLevel;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0,
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        let mut rec = FillRecord::new(
            "o-late".to_string(),
            "t-late".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let yesterday = now_secs() - 86400;
        let out = service
            .apply_settlement("t-late", 0.0, yesterday)
            .await
            .unwrap();
        let settled = out.settled_count;
        let pnl = out.pnl_delta;
        assert_eq!(settled, 1, "fill 应正常结算（记账层）");
        assert!((pnl + 5.0).abs() < 1e-9);

        // fill 记录权威昨日时间戳（非 now_secs()）
        let f = service
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-late")
            .unwrap();
        assert_eq!(f.status, FillStatus::Settled);
        assert_eq!(
            f.settled_at,
            Some(yesterday),
            "settled_at 必须为传入的权威 settlement_ts"
        );

        // 今日日亏未被扣减、未误触熔断
        let engine = service.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_pnl(), 0.0);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
        {
            let rs = service.risk_state.lock().await;
            assert!(!rs.daily_circuit_breaker);
            assert_eq!(rs.daily_pnl, 0.0);
        }
    }

    /// M1 测试③：进程内幂等——同一 token 重复结算返回 (0, 0.0)，日亏不重复累加。
    #[tokio::test]
    async fn test_m1_apply_settlement_idempotent() {
        use crate::fast::fill_records::{now_secs, FillRecord};

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let mut rec = FillRecord::new(
            "o-idem".to_string(),
            "t-idem".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let today = now_secs();
        let first = service
            .apply_settlement("t-idem", 1.0, today)
            .await
            .unwrap();
        assert_eq!(first.settled_count, 1);
        assert!((first.pnl_delta - 5.0).abs() < 1e-9);

        let second = service
            .apply_settlement("t-idem", 1.0, today)
            .await
            .unwrap();
        assert_eq!(second, SettlementOutcome::noop(), "重复结算必须幂等 no-op");

        let engine = service.risk_engine.as_ref().unwrap();
        assert!(
            (engine.daily_pnl() - 5.0).abs() < 1e-9,
            "日亏不得重复累加，实际 {}",
            engine.daily_pnl()
        );
    }

    /// M1 测试④：非法边界 FAIL-CLOSED 拦截（outcome 越界 / NaN / ts=0 / 未来），
    /// 且不污染 FillLedger 与风控状态。
    #[tokio::test]
    async fn test_m1_apply_settlement_rejects_illegal_inputs() {
        use crate::fast::fill_records::{now_secs, FillRecord, FillStatus};
        use crate::fast::risk_engine::BreachLevel;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let mut rec = FillRecord::new(
            "o-bad".to_string(),
            "t-bad".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let today = now_secs();
        for (outcome, ts) in [
            (f64::NAN, today),          // NaN
            (f64::INFINITY, today),     // +Inf
            (f64::NEG_INFINITY, today), // -Inf
            (-0.1, today),              // outcome < 0
            (1.5, today),               // outcome > 1
            (0.5, 0),                   // settlement_ts == 0
            (0.5, today + 7200),        // 超过 now + 3600s 容差
        ] {
            let r = service.apply_settlement("t-bad", outcome, ts).await;
            assert!(
                matches!(r, Err(SettlementError::InvalidInput(_))),
                "非法输入必须 FAIL-CLOSED 返回 InvalidInput: outcome={} ts={}",
                outcome,
                ts
            );

            // 每种非法输入后都确认未产生部分账本/PnL变更或日亏熔断。
            let fill = service.fill_ledger().get("o-bad").unwrap();
            assert_eq!(fill.status, FillStatus::Filled);
            assert!(fill.pnl.is_none());
            let engine = service.risk_engine.as_ref().unwrap();
            assert_eq!(engine.daily_pnl(), 0.0);
            assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
        }

        // 风控状态未被污染
        let engine = service.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_pnl(), 0.0);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
        {
            let rs = service.risk_state.lock().await;
            assert!(!rs.daily_circuit_breaker);
            assert_eq!(rs.daily_pnl, 0.0);
        }
        // fill 未被结算
        let f = service.fill_ledger().list().into_iter().next().unwrap();
        assert_eq!(f.status, FillStatus::Filled);
        assert!(f.pnl.is_none());
    }

    /// M1 测试⑤（辅助）：Settlement 事件经 consume_trade_events 转发到 apply_settlement。
    #[tokio::test]
    async fn test_m1_consume_settlement_event_wired() {
        use crate::fast::fill_records::FillRecord;
        use crate::fast::market_events::SettlementEvent;
        use crate::fast::risk_engine::BreachLevel;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0,
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        let mut rec = FillRecord::new(
            "o-evt".to_string(),
            "t-evt".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let (tx, rx) = broadcast::channel(8);
        let svc = Arc::new(service.clone());
        tx.send(MarketEvent::Settlement(SettlementEvent {
            token_id: "t-evt".to_string(),
            outcome: 0.0,
            settled_at: crate::fast::fill_records::now_secs(),
            uma_proposal: false,
            settlement_id: None,
            condition_id: None,
            winning_asset_id: None,
        }))
        .unwrap();
        drop(tx);

        consume_trade_events(svc, rx).await;

        let svc_ref = service.risk_engine.as_ref().unwrap();
        assert_eq!(svc_ref.daily_breach_level(), BreachLevel::Halted);
        assert!((svc_ref.daily_pnl() + 5.0).abs() < 1e-9);
    }

    // ========================================================================
    // utc_day_of / classify_settlement_day：时间戳转换与结算日三态判定
    // ========================================================================

    /// utc_day_of 正常转换（Unix 纪元 0 = 1970-01-01 UTC）。
    #[test]
    fn test_utc_day_of_normal() {
        assert_eq!(utc_day_of(0), Some("1970-01-01".to_string()));
        assert_eq!(utc_day_of(1), Some("1970-01-01".to_string()));
        assert_eq!(utc_day_of(86400), Some("1970-01-02".to_string()));
    }

    /// utc_day_of UTC 午夜边界：1767225600 = 2026-01-01T00:00:00Z。
    #[test]
    fn test_utc_day_of_midnight_boundary() {
        const MIDNIGHT_2026: u64 = 1_767_225_600;
        assert_eq!(
            utc_day_of(MIDNIGHT_2026 - 1),
            Some("2025-12-31".to_string())
        );
        assert_eq!(utc_day_of(MIDNIGHT_2026), Some("2026-01-01".to_string()));
        assert_eq!(
            utc_day_of(MIDNIGHT_2026 + 86399),
            Some("2026-01-01".to_string())
        );
        assert_eq!(
            utc_day_of(MIDNIGHT_2026 + 86400),
            Some("2026-01-02".to_string())
        );
    }

    /// 超范围输入：不得 panic、不得用空串/默认值掩盖失败，返回 None。
    #[test]
    fn test_utc_day_of_out_of_range() {
        // i64::MAX 秒 ≈ 2.9e11 年，超出 chrono 支持范围 → None
        assert_eq!(utc_day_of(i64::MAX as u64), None);
        // u64 > i64::MAX：i64::try_from 失败 → None（旧 `as i64` 会环绕为 i64::MIN）
        assert_eq!(utc_day_of(i64::MAX as u64 + 1), None);
        assert_eq!(utc_day_of(u64::MAX), None);
    }

    /// classify_settlement_day 三态：Ok(true)=同日 / Ok(false)=历史跨日 / Err=转换失败或未来日。
    #[test]
    fn test_classify_settlement_day_three_way() {
        const MIDNIGHT_2026: u64 = 1_767_225_600;
        // 同日
        assert_eq!(
            classify_settlement_day(MIDNIGHT_2026, MIDNIGHT_2026 + 3600),
            Ok(true)
        );
        // 历史跨日（settlement_ts 属更早 UTC 日）
        assert_eq!(
            classify_settlement_day(MIDNIGHT_2026 - 1, MIDNIGHT_2026),
            Ok(false)
        );
        // 未来日异常（入口容差内跨 UTC 午夜：now=23:50、ts=次日 00:00:10）→ Err，
        // 绝不落入 Ok(false)（防被误标为历史迟到）
        assert!(
            classify_settlement_day(MIDNIGHT_2026 + 10, MIDNIGHT_2026 - 600).is_err(),
            "未来日必须为 Err，不得被当成历史跨日"
        );
        // 转换失败必须为 Err，绝不落入 Ok(false)（防被当成跨日静默放行）
        assert!(classify_settlement_day(100, i64::MAX as u64).is_err());
        assert!(classify_settlement_day(i64::MAX as u64, 100).is_err());
        assert!(classify_settlement_day(u64::MAX, 100).is_err());
    }

    /// 日期转换失败路径（端到端）：结算事实入账不丢弃；TradingGate halt 闩锁；
    /// place_order 真实拒单；普通后台对账 `reconcile_complete(true, true)` 不得恢复交易。
    #[tokio::test]
    async fn test_m1_day_conversion_failure_degrades_gate_not_cross_day() {
        use crate::fast::fill_records::{FillRecord, FillStatus};
        use crate::fast::risk_engine::BreachLevel;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0,
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        let mut rec = FillRecord::new(
            "o-conv".to_string(),
            "t-conv".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        // 注入 now = i64::MAX → utc_day_of(now) 转换失败；
        // settlement_ts=100 通过入口校验（非 0、非未来）。
        let out = service
            .apply_settlement_at("t-conv", 0.0, 100, i64::MAX as u64, None, None, None)
            .await
            .unwrap();
        let settled = out.settled_count;
        let pnl = out.pnl_delta;
        assert_eq!(settled, 1, "结算事实必须入账，不因风控失败丢弃");
        assert!((pnl + 5.0).abs() < 1e-9);

        // fill 已按权威 ts 结算
        let f = service
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-conv")
            .unwrap();
        assert_eq!(f.status, FillStatus::Settled);
        assert_eq!(f.settled_at, Some(100));

        // FAIL-CLOSED：TradingGate = Halted（闩锁），而非可被对账恢复的 Reconciling
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);

        // 真实拒单证据：place_order 必须返回 failed_precondition（而非仅检查字段）
        let req = pb::AggregatedOrder {
            order_id: "o-conv-new".to_string(),
            token_id: "t-conv".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        match service.place_order(Request::new(req)).await {
            Err(status) => assert_eq!(
                status.code(),
                tonic::Code::FailedPrecondition,
                "闸门非 Ready 时应以 failed_precondition 拒单，实际: {status}"
            ),
            Ok(_) => panic!("TradingGate=Halted 时 place_order 必须被拒绝"),
        }

        // 普通后台对账成功不得恢复交易（halt 闩锁优先，PnL 尚未追回）
        service.trading_gate.reconcile_complete(true, true);
        assert_eq!(
            service.trading_gate.state(),
            TradingGateState::Halted,
            "普通对账成功不得在 PnL 未追回时恢复 Halted 闸门"
        );
        let req2 = pb::AggregatedOrder {
            order_id: "o-conv-new2".to_string(),
            token_id: "t-conv".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        assert!(
            service.place_order(Request::new(req2)).await.is_err(),
            "对账后仍应拒单：PnL 未追回不得恢复交易"
        );

        // 今日日亏未被累加（未误当正常结算，也未因「跨日」放行——闸门已 halt 兜底）
        let engine = service.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_pnl(), 0.0);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
    }

    /// 未来日异常路径（端到端）：入口容差内跨 UTC 午夜的轻微未来时间戳
    /// 不被误标为历史迟到；结算事实入账；halt 闩锁 + place_order 真实拒单。
    #[tokio::test]
    async fn test_m1_future_day_within_tolerance_not_treated_as_late() {
        use crate::fast::fill_records::{FillRecord, FillStatus};
        use crate::fast::risk_engine::BreachLevel;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        const MIDNIGHT_2026: u64 = 1_767_225_600; // 2026-01-01 00:00:00 UTC

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0,
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        let mut rec = FillRecord::new(
            "o-fut".to_string(),
            "t-fut".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        // now = 2026-01-01 23:50:00；settlement_ts = 2026-01-02 00:00:10
        // （now+610s ≤ now+3600 容差 → 通过入口；但属未来 UTC 日 → Err，非历史迟到）
        let now = MIDNIGHT_2026 - 600;
        let future_ts = MIDNIGHT_2026 + 10;
        let out = service
            .apply_settlement_at("t-fut", 0.0, future_ts, now, None, None, None)
            .await
            .unwrap();
        let settled = out.settled_count;
        let pnl = out.pnl_delta;
        assert_eq!(settled, 1, "结算事实必须入账（记账层不因异常日丢弃）");
        assert!((pnl + 5.0).abs() < 1e-9);

        let f = service
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-fut")
            .unwrap();
        assert_eq!(f.status, FillStatus::Settled);
        assert_eq!(f.settled_at, Some(future_ts), "settled_at 保持权威时间戳");

        // halt 闩锁 + place_order 真实拒单
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        let req = pb::AggregatedOrder {
            order_id: "o-fut-new".to_string(),
            token_id: "t-fut".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        assert!(
            service.place_order(Request::new(req)).await.is_err(),
            "未来日异常 → halt 后 place_order 必须被拒"
        );

        // 今日日亏未被累加（未来日 PnL 不得进入今日熔断）
        let engine = service.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_pnl(), 0.0);
        assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
    }

    // ========================================================================
    // Phase 1 / P0-RISK-004：唯一结算入口（生产链路内存闭环）
    // ========================================================================

    /// Phase 1（关键）：**内存消费链路**闭环——
    /// `MarketEventPoller::mark_settled(调用方提供 settled_at) → 广播 →
    /// consume_trade_events → apply_settlement（唯一入口）→ FillLedger 结算 +
    /// RiskEngine::report_pnl + 投影 → TradingGate Halt 实际拒单`。
    /// 本测试**不覆盖**真实外部权威结算源接入、PostgreSQL 持久化事务、COMMIT 后崩溃恢复
    /// 或跨重启幂等；它也不验证传入时间戳的来源是否权威。
    #[tokio::test]
    async fn test_phase1_mark_settled_end_to_end_unique_entry() {
        use crate::fast::fill_records::{now_secs, FillRecord, FillStatus};
        use crate::fast::market_events::MarketEventPoller;
        use crate::fast::risk_engine::BreachLevel;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig {
            daily_loss_halt: 1.0, // 极低阈值：一亏即熔断
            daily_loss_limit: 0.5,
            daily_loss_warn: 0.1,
            ..Default::default()
        })));

        // 亏损 fill：BUY 10 @ 0.5，结算 outcome=0.0 → pnl = 10*(0-0.5) = -5.0
        let mut rec = FillRecord::new(
            "o-p1".to_string(),
            "t-p1".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        // 生产者（Poller，纯事件）与唯一消费者接线
        let poller = MarketEventPoller::new("https://example.com");
        let rx = poller.subscribe();
        let svc = Arc::new(service);

        // 测试调用方提供本次内存测试使用的 settled_at；不验证生产来源是否权威。
        let supplied_settled_at = now_secs();
        assert!(poller
            .mark_settled("t-p1", 0.0, supplied_settled_at)
            .is_ok());
        drop(poller); // 关闭广播发送端 → 消费者处理完缓冲事件后退出

        consume_trade_events(svc.clone(), rx).await;

        // FillLedger 结算事实 + 原样记录的测试输入 settled_at。
        let f = svc
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-p1")
            .unwrap();
        assert_eq!(
            f.status,
            FillStatus::Settled,
            "事件必须经唯一入口落到 FillLedger"
        );
        assert_eq!(f.settled_at, Some(supplied_settled_at));
        assert!((f.pnl.unwrap() + 5.0).abs() < 1e-9);

        // RiskEngine 投影
        let engine = svc.risk_engine.as_ref().unwrap();
        assert_eq!(engine.daily_breach_level(), BreachLevel::Halted);
        assert!((engine.daily_pnl() + 5.0).abs() < 1e-9);

        // Halt 实际拒单（日亏熔断路径：place_order 返回 Ok{success=false}，error 含「熔断」）
        let req = pb::AggregatedOrder {
            order_id: "o-p1-new".to_string(),
            token_id: "t-p1".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        let result = svc
            .place_order(Request::new(req))
            .await
            .unwrap()
            .into_inner();
        assert!(!result.success, "结算触发熔断后 place_order 必须被拒");
        assert!(
            result.error_message.contains("熔断"),
            "应因日亏熔断被拒，实际: {}",
            result.error_message
        );
    }

    /// Phase 1：重复结算事件经消费路径**不重复产生 PnL**（进程内幂等）。
    #[tokio::test]
    async fn test_phase1_duplicate_settlement_event_no_double_pnl() {
        use crate::fast::fill_records::{now_secs, FillRecord};
        use crate::fast::market_events::SettlementEvent;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let mut rec = FillRecord::new(
            "o-dup".to_string(),
            "t-dup".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let (tx, rx) = broadcast::channel(8);
        let svc = Arc::new(service);
        let ts = now_secs();
        let mk = || SettlementEvent {
            token_id: "t-dup".to_string(),
            outcome: 1.0,
            settled_at: ts,
            uma_proposal: false,
            settlement_id: None,
            condition_id: None,
            winning_asset_id: None,
        };
        tx.send(MarketEvent::Settlement(mk())).unwrap();
        tx.send(MarketEvent::Settlement(mk())).unwrap(); // 重复事件
        drop(tx);

        consume_trade_events(svc.clone(), rx).await;

        let engine = svc.risk_engine.as_ref().unwrap();
        assert!(
            (engine.daily_pnl() - 5.0).abs() < 1e-9,
            "重复结算事件不得重复累加，实际 {}",
            engine.daily_pnl()
        );
        let f = svc
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-dup")
            .unwrap();
        assert!((f.pnl.unwrap() - 5.0).abs() < 1e-9);
    }

    /// Phase 1：非法结算事件（NaN / settled_at=0）经消费路径 FAIL-CLOSED，
    /// **不产生部分账本状态变更**，也不误触 Halt。
    #[tokio::test]
    async fn test_phase1_illegal_settlement_event_no_partial_state() {
        use crate::fast::fill_records::{FillRecord, FillStatus};
        use crate::fast::market_events::SettlementEvent;
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let mut rec = FillRecord::new(
            "o-bad2".to_string(),
            "t-bad2".to_string(),
            "BUY".to_string(),
            0.5,
            10.0,
        );
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let (tx, rx) = broadcast::channel(8);
        let svc = Arc::new(service);
        for (outcome, ts) in [(f64::NAN, 1_700_000_000u64), (0.5, 0u64)] {
            tx.send(MarketEvent::Settlement(SettlementEvent {
                token_id: "t-bad2".to_string(),
                outcome,
                settled_at: ts,
                uma_proposal: false,
                settlement_id: None,
                condition_id: None,
                winning_asset_id: None,
            }))
            .unwrap();
        }
        drop(tx);

        consume_trade_events(svc.clone(), rx).await;

        let f = svc
            .fill_ledger()
            .list()
            .into_iter()
            .find(|r| r.order_id == "o-bad2")
            .unwrap();
        assert_eq!(f.status, FillStatus::Filled, "非法事件不得产生部分账本变更");
        assert!(f.pnl.is_none());
        assert_eq!(svc.risk_engine.as_ref().unwrap().daily_pnl(), 0.0);
        assert_eq!(
            svc.trading_gate.state(),
            TradingGateState::Ready,
            "非法事件不应误触 halt"
        );
    }

    // ========================================================================
    // Phase 3 第二阶段（MT-P3-01）：Fill WAL 先写后改内存 + 冷启动无 pending 恢复
    // ========================================================================

    #[tokio::test]
    async fn test_stage2_fill_wal_ordering_and_restart_replay() {
        use crate::fast::fill_wal::{replay_and_validate, FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let wal_path = dir.path().join("stage2_fills.wal");
        let wal = Arc::new(FillWal::open(&wal_path).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.set_fill_wal(wal.clone());

        let trade = TradeEvent {
            token_id: "tok-wal".to_string(),
            trade_id: "tr-wal-1".to_string(),
            order_id: "ex-ord-1".to_string(),
            side: "BUY".to_string(),
            price: 0.40,
            size: 25.0,
            timestamp: 1_700_000_200,
            taker_order_id: "ex-ord-1".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: "MATCHED".to_string(),
        };

        // 1) 注入单次 fsync 失败 → 不得污染内存 FillLedger、不得消耗幂等位，且触发 Halt
        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
        service.on_market_trade(&trade).await;
        assert!(
            service.fill_ledger().list().is_empty(),
            "fsync 失败时不得将成交写入内存 FillLedger"
        );
        assert!(!service.fill_ledger().has_trade("tr-wal-1"));
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);

        // 2) 重试同一笔成交（此时 fsync 恢复正常）→ 先落盘 WAL 再写入内存 FillLedger（MATCHED→pending）
        service.on_market_trade(&trade).await;
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().has_pending("tr-wal-1"));
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert!(!service.fill_ledger().has_trade("tr-wal-1"));

        // 2b) CONFIRMED 转正 → confirmed 账本出现 1 条，FillFact WAL 仍只有 1 条
        let mut confirmed = trade.clone();
        confirmed.status = "CONFIRMED".to_string();
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert!(service.fill_ledger().has_trade("tr-wal-1"));
        let lifecycle_rep = crate::fast::fill_wal::replay_lifecycle_wal(
            dir.path().join("stage2_fills.lifecycle.wal"),
        )
        .unwrap();
        assert_eq!(lifecycle_rep.total_records, 2);
        assert_eq!(
            lifecycle_rep
                .records
                .iter()
                .map(|r| r.status)
                .collect::<Vec<_>>(),
            vec![
                crate::fast::trade_lifecycle::TradeStatus::Matched,
                crate::fast::trade_lifecycle::TradeStatus::Confirmed,
            ]
        );

        // 3) 模拟进程冷启动（全新 FillLedger、无本地 pending orders）：从 WAL 独立恢复逐笔 Fill
        let rep = replay_and_validate(&wal_path).unwrap();
        assert_eq!(rep.facts.len(), 1);
        let recovered_ledger = FillLedger::new();
        let applied = recovered_ledger.rebuild_from_wal_facts(&rep.facts).unwrap();
        assert_eq!(applied, 1);
        // 二次重放幂等
        assert_eq!(
            recovered_ledger.rebuild_from_wal_facts(&rep.facts).unwrap(),
            0
        );

        let preview = recovered_ledger.preview_settlement("tok-wal", 1.0).unwrap();
        assert_eq!(preview.fills.len(), 1);
        assert!((preview.total_pnl - 15.0).abs() < 1e-9);
    }

    /// R7-REV-003 / T-02：WAL append/fsync 失败必须落 durable Halt，
    /// 不能只关内存闸门（否则进程重启后该笔失败事实无任何痕迹）。
    ///
    /// 需要真实 PostgreSQL（`TRADING_DATABASE_URL`）；无 DSN 时该用例不执行。
    #[tokio::test]
    async fn test_wal_failure_persists_durable_halt() {
        use crate::fast::fill_wal::{FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let Some(repo) = repo_for_tests() else {
            // 按 R7 审计规则：PG 测试静默 SKIP 视为失败，不允许"无声通过"。
            panic!(
                "T-02 需要真实 PostgreSQL：TRADING_DATABASE_URL 未设置或不可达\
                 （本机 PG 二进制缺失时无法执行）"
            );
        };
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-r7-wal-fail";
        let client = repo.pool().get().await.unwrap();
        let account_sql: &(dyn tokio_postgres::types::ToSql + Sync) = &account;
        client
            .execute(
                "DELETE FROM settlement_gate_state WHERE account_id = $1",
                &[account_sql],
            )
            .await
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let wal = Arc::new(FillWal::open(dir.path().join("r7_fail.wal")).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_fill_wal(wal.clone());

        let trade = TradeEvent {
            token_id: "tok-r7-wal-fail".to_string(),
            trade_id: "tr-r7-wal-fail".to_string(),
            order_id: "ex-r7-wal-fail".to_string(),
            side: "BUY".to_string(),
            price: 0.40,
            size: 10.0,
            timestamp: 1_700_000_300,
            taker_order_id: "ex-r7-wal-fail".to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: "MATCHED".to_string(),
        };

        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
        service.on_market_trade(&trade).await;

        assert!(
            service.fill_ledger().list().is_empty(),
            "WAL 失败时不得把成交写入内存"
        );
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);

        let state = repo
            .load_gate_state(account)
            .await
            .unwrap()
            .expect("WAL 失败必须写入 settlement_gate_state");
        assert!(state.halted, "重启后必须能恢复 Halt");
        let reason = state.reason;
        assert!(
            reason.contains("FillWal 耐久写入失败"),
            "Halt 原因应可追溯: {reason}"
        );

        // 清理，避免影响其他用例
        client
            .execute(
                "DELETE FROM settlement_gate_state WHERE account_id = $1",
                &[account_sql],
            )
            .await
            .unwrap();
    }

    /// DEC-0007 测试 #1：WAL **append** 失败（磁盘满）且 durable Halt 成功 →
    /// 持久化 Halt 落库，禁新单，内存不入账。
    #[tokio::test]
    async fn test_wal_append_failure_persists_durable_halt() {
        use crate::fast::fill_wal::{FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let Some(repo) = repo_for_tests() else {
            panic!("T-02 需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-r7-wal-append-fail";
        let client = repo.pool().get().await.unwrap();
        let account_sql: &(dyn tokio_postgres::types::ToSql + Sync) = &account;
        client
            .execute(
                "DELETE FROM settlement_gate_state WHERE account_id = $1",
                &[account_sql],
            )
            .await
            .unwrap();

        let dir = tempfile::tempdir().unwrap();
        let wal = Arc::new(FillWal::open(dir.path().join("r7_append_fail.wal")).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_fill_wal(wal.clone());

        wal.set_sync_policy(SyncPolicy::FailDiskFullOnce);
        service
            .on_market_trade(&trade_event(
                "tok-r7-append-fail",
                "tr-r7-append-fail",
                "ex-r7-append-fail",
                10.0,
            ))
            .await;

        assert!(service.fill_ledger().list().is_empty());
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(
            !service.fatal_pending(),
            "durable Halt 成功时不应进入致命关闭"
        );

        let state = repo
            .load_gate_state(account)
            .await
            .unwrap()
            .expect("append 失败必须写入 settlement_gate_state");
        assert!(state.halted);

        client
            .execute(
                "DELETE FROM settlement_gate_state WHERE account_id = $1",
                &[account_sql],
            )
            .await
            .unwrap();
    }

    /// DEC-0007 测试 #2：WAL append 失败且 Halt 只能 MemoryOnly（无 repo）→
    /// 必须触发进程级致命信号（由生命周期层退出），不得继续可交易。
    #[tokio::test]
    async fn test_wal_append_failure_without_repo_triggers_fatal() {
        use crate::fast::fill_wal::{FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let wal = Arc::new(FillWal::open(dir.path().join("r7_fatal_append.wal")).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_fill_wal(wal.clone());

        wal.set_sync_policy(SyncPolicy::FailDiskFullOnce);
        service
            .on_market_trade(&trade_event(
                "tok-fatal-append",
                "tr-fatal-append",
                "ex-fatal-append",
                10.0,
            ))
            .await;

        assert!(service.fill_ledger().list().is_empty());
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fatal_pending(), "MemoryOnly 必须触发 fatal");
        let event = service.fatal_shutdown().snapshot().expect("fatal 事件");
        assert_eq!(event.trade_id, "tr-fatal-append");
        assert!(
            event.reason.contains("FillWal 耐久写入失败"),
            "reason 应可追溯: {}",
            event.reason
        );
    }

    /// DEC-0007 测试 #3：WAL **fsync** 失败且 Halt 只能 MemoryOnly →
    /// 同样必须触发进程级致命信号，且 WAL 回滚不留半截记录。
    #[tokio::test]
    async fn test_wal_fsync_failure_without_repo_triggers_fatal() {
        use crate::fast::fill_wal::{FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r7_fatal_fsync.wal");
        let wal = Arc::new(FillWal::open(&path).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_fill_wal(wal.clone());

        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
        service
            .on_market_trade(&trade_event(
                "tok-fatal-fsync",
                "tr-fatal-fsync",
                "ex-fatal-fsync",
                10.0,
            ))
            .await;

        assert!(service.fill_ledger().list().is_empty());
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fatal_pending());
        let event = service.fatal_shutdown().snapshot().expect("fatal 事件");
        assert_eq!(event.trade_id, "tr-fatal-fsync");

        let replay = crate::fast::fill_wal::replay_and_validate(&path).unwrap();
        assert!(replay.facts.is_empty(), "fsync 失败必须回滚，不留半截事实");
    }

    // ========================================================================
    // MT-P3-03：apply_settlement 错误传播 / D1 闭环 / 持久 Halt
    // ========================================================================
    use crate::fast::settlement_repo::{SettlementRepo, SettlementStatus};

    fn repo_for_tests() -> Option<Arc<SettlementRepo>> {
        // T-21 / RUST-SKIP-001：缺失 PG 时 panic，不返回 None 静默跳过。
        let dsn = crate::fast::pg_test_support::dsn()
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let mut repo = SettlementRepo::from_conn_str(&dsn, 4).expect("构建 PG 连接池失败");
        repo.set_force_request_settlement_id(true);
        Some(Arc::new(repo))
    }

    /// 测试专用：为缺少 `trade_id` 的成交补齐确定性身份后入账。
    /// 生产路径**禁止**此回退（`FillLedger::record` 会拒绝空 `trade_id`）。
    fn record_test_fill(service: &ExecutionServiceImpl, mut rec: FillRecord) {
        if rec.trade_id.trim().is_empty() {
            rec.trade_id = format!("tr-{}", rec.order_id);
        }
        service.fill_ledger().record(rec).expect("测试成交入账失败");
    }

    struct SeededFill {
        exchange: String,
    }

    fn seed_d1_fill(service: &ExecutionServiceImpl) -> SeededFill {
        use std::sync::atomic::{AtomicU64, Ordering};
        // 每进程唯一：exchange_order_id 在交易所范围内全局唯一，
        // 不能在多个测试账户间复用（DEC-0011 三列键后每个账户独立成单）。
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let client = format!("cli-svc-{n}");
        let exchange = format!("ex-svc-{n}");
        let trade = format!("tr-svc-{n}");

        let mut st =
            service
                .order_store
                .create(client.clone(), "tok-svc".into(), "BUY".into(), 10.0);
        st.mark_submitted(exchange.clone());
        service.order_store.upsert(st);
        service
            .order_store
            .set_direction(&client, "BUY_YES")
            .unwrap();

        let mut rec = FillRecord::new(exchange.clone(), "tok-svc".into(), "BUY".into(), 0.5, 10.0);
        rec.trade_id = trade;
        rec.mark_filled(0.5, 0.0);
        record_test_fill(service, rec);
        SeededFill { exchange }
    }

    #[tokio::test]
    async fn test_mt_p3_03_invalid_input_returns_err_without_halt() {
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);

        let err = service
            .apply_settlement("t-bad", f64::NAN, now_secs())
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementError::InvalidInput(_)), "{err}");
        assert_eq!(
            service.trading_gate.state(),
            TradingGateState::Ready,
            "非法输入不应触发 Halt"
        );

        let err = service.apply_settlement("t-bad", 0.5, 0).await.unwrap_err();
        assert!(matches!(err, SettlementError::InvalidInput(_)));
    }

    #[tokio::test]
    async fn test_mt_p3_03_legacy_in_memory_path_still_works() {
        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let mut rec = FillRecord::new("o-legacy".into(), "t-legacy".into(), "BUY".into(), 0.5, 2.0);
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let out = service
            .apply_settlement("t-legacy", 1.0, now_secs())
            .await
            .unwrap();
        assert_eq!(out.settled_count, 1);
        assert!((out.pnl_delta - 1.0).abs() < 1e-9);
        assert!(!out.already_applied);
    }

    #[tokio::test]
    async fn test_mt_p3_03_missing_identity_fails_closed_and_persists_halt() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-svc-missing-id".into();
        service.set_settlement_repo(repo.clone());
        service.trading_gate.set_state(TradingGateState::Ready);
        let _ = seed_d1_fill(&service);

        let err = service
            .apply_settlement("tok-svc", 1.0, now_secs())
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementError::IdentityUnavailable(_)),
            "{err}"
        );
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);

        let st = repo.load_gate_state("acct-svc-missing-id").await.unwrap();
        assert!(st.expect("gate state").halted, "Halt 必须持久化");
    }

    #[tokio::test]
    async fn test_mt_p3_03_unresolved_direction_fails_closed() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-svc-nodir".into();
        service.set_settlement_repo(repo.clone());
        service.trading_gate.set_state(TradingGateState::Ready);

        // 只有 fill，没有订单方向
        let mut rec = FillRecord::new(
            "ex-nodir".into(),
            "tok-nodir".into(),
            "BUY".into(),
            0.5,
            1.0,
        );
        rec.trade_id = "tr-nodir".into();
        rec.mark_filled(0.5, 0.0);
        record_test_fill(&service, rec);

        let err = service
            .apply_settlement_with_id("tok-nodir", 1.0, now_secs(), Some("stl-svc-nodir"))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementError::UnresolvedFillIdentity(_)),
            "{err}"
        );
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(
            repo.query_state("acct-svc-nodir", "stl-svc-nodir")
                .await
                .unwrap(),
            SettlementStatus::Missing,
            "身份不完整不得写入 PG"
        );
    }

    #[tokio::test]
    async fn test_mt_p3_03_pg_happy_path_and_idempotent_replay() {
        use crate::fast::fill_records::FillStatus;
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-svc-happy".into();
        service.set_settlement_repo(repo.clone());
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.trading_gate.set_state(TradingGateState::Ready);
        let seeded = seed_d1_fill(&service);

        let ts = now_secs();
        let out = service
            .apply_settlement_with_id("tok-svc", 0.0, ts, Some("stl-svc-happy"))
            .await
            .unwrap();
        assert_eq!(out.settled_count, 1);
        assert!((out.pnl_delta + 5.0).abs() < 1e-9);
        assert!(!out.already_applied);

        let f = service.fill_ledger().get(&seeded.exchange).unwrap();
        assert_eq!(f.status, FillStatus::Settled, "COMMIT 后内存才提交");

        assert_eq!(
            repo.query_state("acct-svc-happy", "stl-svc-happy")
                .await
                .unwrap(),
            SettlementStatus::Accounted {
                pnl_delta: "-5.000000".into()
            }
        );

        // 重放同一结算：幂等，不重复 PnL
        let again = service
            .apply_settlement_with_id("tok-svc", 0.0, ts, Some("stl-svc-happy"))
            .await
            .unwrap();
        assert!(again.already_applied, "重放必须 already_applied");
        let engine = service.risk_engine.as_ref().unwrap();
        assert!(
            (engine.daily_pnl() + 5.0).abs() < 1e-9,
            "重放不得重复累计日 PnL，实际 {}",
            engine.daily_pnl()
        );
        assert_eq!(
            service.trading_gate.state(),
            TradingGateState::Ready,
            "正常结算不应误触 Halt"
        );
    }

    #[tokio::test]
    async fn test_mt_p3_03_pg_unavailable_propagates_and_halts() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = Arc::new(
            SettlementRepo::from_conn_str(
                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
                1,
            )
            .unwrap(),
        );
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-svc-down".into();
        service.set_settlement_repo(repo);
        service.trading_gate.set_state(TradingGateState::Ready);
        let _ = seed_d1_fill(&service);

        let err = service
            .apply_settlement_with_id("tok-svc", 0.0, now_secs(), Some("stl-svc-down"))
            .await
            .unwrap_err();
        match err {
            SettlementError::Persistence { retryable, .. } => assert!(retryable),
            other => panic!("应返回可重试持久化错误，实际: {other}"),
        }
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
    }

    // ========================================================================
    // MT-P3 Batch 1：FR-001/003/004 与 SVC-01/02
    // ========================================================================

    fn trade_event(token: &str, trade_id: &str, order: &str, size: f64) -> TradeEvent {
        TradeEvent {
            token_id: token.to_string(),
            trade_id: trade_id.to_string(),
            order_id: order.to_string(),
            side: "BUY".to_string(),
            price: 0.5,
            size,
            timestamp: 0,
            taker_order_id: order.to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            // NEX-003 Stage 2B-1：MT-P3 Batch 1 / WAL 旧测试按 confirmed 语义保持断言
            status: "CONFIRMED".to_string(),
        }
    }

    #[tokio::test]
    async fn test_batch1_empty_trade_id_fails_closed_without_recording() {
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);

        service
            .on_market_trade(&trade_event("tok-empty", "   ", "ord-empty", 1.0))
            .await;

        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(service.fill_ledger().len(), 0, "空 trade_id 不得入账");
        assert!(service.fill_ledger().get("ord-empty").is_none());
    }

    #[tokio::test]
    async fn test_batch1_duplicate_trade_is_idempotent_for_ledger_and_order() {
        let service = ExecutionServiceImpl::new_mock();
        let trade = trade_event("tok-dup-svc", "tr-dup-svc", "ord-dup-svc", 5.0);

        service.on_market_trade(&trade).await;
        service.on_market_trade(&trade).await;

        assert_eq!(service.fill_ledger().len(), 1);
        let agg = service.fill_ledger().get("ord-dup-svc").unwrap();
        assert_eq!(agg.fill_count, 1, "重复成交不得重复累计订单");
        assert!((agg.total_size - 5.0).abs() < 1e-9);
    }

    #[tokio::test]
    async fn test_batch1_conflicting_trade_id_halts_without_overwrite() {
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);

        service
            .on_market_trade(&trade_event(
                "tok-conf-svc",
                "tr-conf-svc",
                "ord-conf-svc",
                5.0,
            ))
            .await;

        let mut changed = trade_event("tok-conf-svc", "tr-conf-svc", "ord-conf-svc", 5.0);
        changed.price = 0.9;
        service.on_market_trade(&changed).await;

        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        let agg = service.fill_ledger().get("ord-conf-svc").unwrap();
        assert_eq!(agg.fill_count, 1);
        assert!(
            (agg.avg_filled_price - 0.5).abs() < 1e-12,
            "冲突不得覆盖原成交"
        );
    }

    #[tokio::test]
    async fn test_batch1_memory_commit_failure_halts_and_returns_error() {
        use crate::fast::fill_records::FillStatus;
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let seeded = seed_d1_fill(&service);

        let preview = service
            .fill_ledger()
            .preview_settlement("tok-svc", 1.0)
            .unwrap();
        // Preview 之后新增一笔成交 → 内存提交必须拒绝（FR-002/FR-008）。
        record_test_fill(
            &service,
            FillRecord::new("ex-late".into(), "tok-svc".into(), "BUY".into(), 0.5, 1.0),
        );

        let err = service
            .commit_memory_or_halt(&preview, 1_700_000_000)
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementError::LedgerCommit(_)), "{err}");
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(
            service.fill_ledger().get(&seeded.exchange).unwrap().status,
            FillStatus::Filled,
            "内存提交失败不得部分修改状态"
        );
    }

    #[tokio::test]
    async fn test_batch1_pending_without_pending_fills_is_not_success_noop() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-svc-pending-nofill";
        let sid = "stl-pending-nofill";
        let ts: u64 = 1_700_004_000;
        let ts_dt = Utc.timestamp_opt(ts as i64, 0).single().unwrap();
        // 0006：identity 列 NOT NULL；与 service 测试夹具的 cid 生成保持一致。
        let cid = crate::fast::fill_wal::sha256_hex(sid.as_bytes());
        let client = repo.pool().get().await.unwrap();
        client
            .execute(
                "INSERT INTO settlements (
                     account_id, settlement_id, platform, token_id, outcome,
                     settlement_ts, status, received_at,
                     condition_id, winning_asset_id, id_algo_version
                 )
                 VALUES ($1, $2, 'polymarket', 'tok-pending-nofill',
                         $3::text::numeric, $4, 'PENDING', $4, $5, '1', 1)",
                &[&account, &sid, &"1.0".to_string(), &ts_dt, &cid],
            )
            .await
            .unwrap();

        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.trading_gate.set_state(TradingGateState::Ready);

        let err = service
            .apply_settlement_with_id("tok-pending-nofill", 1.0, ts, Some(sid))
            .await
            .unwrap_err();
        match err {
            SettlementError::Persistence { retryable, .. } => assert!(retryable),
            other => panic!("PENDING 不得视为成功 noop，实际: {other}"),
        }
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
    }

    /// P1-06：交易所时间缺失时，重复轮询（跨秒）必须复用首次 `filled_at`，
    /// 不得因本机时间变化误判为 Conflict。
    #[tokio::test]
    async fn test_batch_a_duplicate_without_exchange_time_reuses_filled_at() {
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let trade = trade_event("tok-stable", "tr-stable", "ord-stable", 3.0);
        assert_eq!(trade.timestamp, 0);

        service.on_market_trade(&trade).await;
        let first = service
            .fill_ledger()
            .existing_filled_at("tr-stable")
            .expect("首笔必须入账");

        // 跨秒后再次收到同一成交（模拟重复轮询）。
        std::thread::sleep(std::time::Duration::from_millis(1100));
        service.on_market_trade(&trade).await;

        assert_eq!(service.trading_gate.state(), TradingGateState::Ready);
        assert_eq!(service.fill_ledger().len(), 1);
        assert_eq!(
            service.fill_ledger().existing_filled_at("tr-stable"),
            Some(first),
            "重复轮询不得改写 filled_at"
        );
    }

    // ========================================================================
    // MT-P3 Batch B：WAL 必需性 / Halt 持久化结果
    // ========================================================================

    #[tokio::test]
    async fn test_batch_b_production_requires_fill_wal() {
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_require_fill_wal(true);
        service.trading_gate.set_state(TradingGateState::Ready);

        service
            .on_market_trade(&trade_event("tok-nowal", "tr-nowal", "ord-nowal", 1.0))
            .await;

        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(service.fill_ledger().len(), 0, "无 WAL 不得入账");
    }

    #[tokio::test]
    async fn test_batch_b_halt_persisted_reports_memory_only_without_repo() {
        use crate::fast::trading_gate::TradingGateState;

        let service = ExecutionServiceImpl::new_mock();
        let durability = service.halt_persisted("unit halt").await;

        assert!(matches!(durability, HaltDurability::MemoryOnly(_)));
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
    }

    #[tokio::test]
    async fn test_batch_b_halt_persisted_memory_only_on_db_failure() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = Arc::new(
            SettlementRepo::from_conn_str(
                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
                1,
            )
            .unwrap(),
        );
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-halt-down".into();
        service.set_settlement_repo(repo);

        let durability = service.halt_persisted("db down").await;
        match durability {
            HaltDurability::MemoryOnly(err) => assert!(!err.is_empty()),
            other => panic!("DB 不可达必须 MemoryOnly，实际 {other:?}"),
        }
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
    }

    #[tokio::test]
    async fn test_batch_b_halt_persisted_durable_with_repo() {
        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-svc-halt-durable";
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());

        let durability = service.halt_persisted("durable halt test").await;
        assert_eq!(durability, HaltDurability::MemoryAndDurable);
        let state = repo.load_gate_state(account).await.unwrap().unwrap();
        assert!(state.halted);
        assert_eq!(state.reason, "durable halt test");
    }

    #[tokio::test]
    async fn test_batch_b_service_uses_mounted_wal() {
        use crate::fast::fill_wal::replay_and_validate;

        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("p3-svc-wal-{}-{nanos}.wal", std::process::id()));
        let wal = Arc::new(FillWal::open(&path).unwrap());

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_require_fill_wal(true);
        service.set_fill_wal(wal);

        service
            .on_market_trade(&trade_event("tok-wal-ok", "tr-wal-ok", "ord-wal-ok", 2.0))
            .await;

        assert_eq!(service.fill_ledger().len(), 1);
        let rep = replay_and_validate(&path).unwrap();
        assert_eq!(rep.facts.len(), 1, "成交必须已 fsync 到 WAL");
        assert_eq!(rep.facts[0].trade_id, "tr-wal-ok");

        drop(service);
        let _ = std::fs::remove_file(&path);
    }

    /// P0-01：DB 已 ACCOUNTED 但内存没有任何成交事实时，不得返回成功。
    #[tokio::test]
    async fn test_r6_accounted_without_memory_facts_fails_closed() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-r6-empty";
        let sid = "stl-r6-empty";
        let ts = now_secs();

        // 先正常结算一笔，建立 ACCOUNTED + pnl_records 关联。
        let mut seeder = ExecutionServiceImpl::new_mock();
        seeder.wallet_address = account.into();
        seeder.set_settlement_repo(repo.clone());
        seeder.trading_gate.set_state(TradingGateState::Ready);
        let _ = seed_d1_fill(&seeder);
        seeder
            .apply_settlement_with_id("tok-svc", 0.0, ts, Some(sid))
            .await
            .unwrap();

        // 新 service：内存无成交事实；不得仅凭 ACCOUNTED 返回 success。
        let mut fresh = ExecutionServiceImpl::new_mock();
        fresh.wallet_address = account.into();
        fresh.set_settlement_repo(repo.clone());
        fresh.trading_gate.set_state(TradingGateState::Ready);
        let err = fresh
            .apply_settlement_with_id("tok-svc", 0.0, ts, Some(sid))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementError::Conflict(_)), "{err}");
        assert_eq!(fresh.trading_gate.state(), TradingGateState::Halted);
    }

    // ========================================================================
    // NEX-003 Stage 2B-1：service 三态分流 / lifecycle WAL / order-level 预留
    // ========================================================================

    fn lifecycle_trade(
        trade_id: &str,
        order_id: &str,
        token_id: &str,
        side: &str,
        price: f64,
        size: f64,
        status: &str,
    ) -> TradeEvent {
        TradeEvent {
            token_id: token_id.to_string(),
            trade_id: trade_id.to_string(),
            order_id: order_id.to_string(),
            side: side.to_string(),
            price,
            size,
            timestamp: 1_700_000_500,
            taker_order_id: order_id.to_string(),
            maker_order_id: String::new(),
            trader_side: "TAKER".to_string(),
            owner: String::new(),
            status: status.to_string(),
        }
    }

    /// 构造一个已挂单的 BUY 订单并按新路径登记 order-level 预留（limit price × size）。
    fn prepare_live_buy_order(
        service: &mut ExecutionServiceImpl,
        re: &Arc<RiskEngine>,
        client_id: &str,
        exchange_id: &str,
        token_id: &str,
        size: f64,
        price: f64,
    ) {
        service.order_store.create(
            client_id.to_string(),
            token_id.to_string(),
            "BUY".to_string(),
            size,
        );
        service.order_store.set_limit_price(client_id, price);
        if let Some(mut st) = service.order_store.get(client_id) {
            st.mark_submitted(exchange_id.to_string());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order(client_id, token_id, Side::Buy, size * price, price, 50)
            .unwrap();
    }

    #[tokio::test]
    async fn test_on_market_trade_matched_then_confirmed_promotes_once() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        prepare_live_buy_order(&mut service, &re, "client-lc", "ex-lc", "tok-lc", 10.0, 0.5);
        assert_eq!(re.order_reserved("client-lc"), Some(5.0));
        assert_eq!(re.committed_total(), 5.0);

        let matched = lifecycle_trade("tr-lc", "ex-lc", "tok-lc", "BUY", 0.5, 10.0, "MATCHED");
        service.on_market_trade(&matched).await;

        // MATCHED：pending 占位 + risk pending + order reserve 按限价精确释放 5
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().has_pending("tr-lc"));
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert!(!service.fill_ledger().has_trade("tr-lc"));
        assert!(re.pending_trade("tr-lc").is_some());
        assert_eq!(re.pending_trade_count(), 1);
        assert_eq!(re.order_reserved("client-lc"), None);
        assert_eq!(re.market_position("tok-lc"), Some((0.0, 0.0)));
        assert_eq!(re.market_pending_position("tok-lc"), Some((10.0, 5.0)));
        assert_eq!(re.committed_total(), 5.0, "reserved 0 + pending 5");
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-lc")
                .copied()
                .unwrap_or(0.0),
            10.0
        );
        let st = service.order_store.get("client-lc").unwrap();
        assert_eq!(st.filled_size, 10.0);
        assert_eq!(st.status, OrderStateStatus::Filled);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 重复 MATCHED：幂等，不重复累计
        service.on_market_trade(&matched).await;
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert_eq!(re.pending_trade_count(), 1);
        assert_eq!(re.committed_total(), 5.0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-lc")
                .copied()
                .unwrap_or(0.0),
            10.0
        );
        assert_eq!(service.order_store.get("client-lc").unwrap().filled_size, 10.0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // CONFIRMED：pending→confirmed 转正；不再次释放预留、不重复累计 risk_state/OrderStore
        let confirmed = lifecycle_trade("tr-lc", "ex-lc", "tok-lc", "BUY", 0.5, 10.0, "CONFIRMED");
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert!(service.fill_ledger().has_trade("tr-lc"));
        assert!(re.pending_trade("tr-lc").is_none());
        assert_eq!(re.pending_trade_count(), 0);
        assert_eq!(re.market_position("tok-lc"), Some((10.0, 5.0)));
        assert_eq!(re.market_pending_position("tok-lc"), Some((0.0, 0.0)));
        assert_eq!(re.order_reserved("client-lc"), None, "confirm 不再次释放预留");
        assert_eq!(re.committed_total(), 5.0, "pending→confirmed committed 守恒");
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-lc")
                .copied()
                .unwrap_or(0.0),
            10.0,
            "risk_state 不重复累加"
        );
        let st = service.order_store.get("client-lc").unwrap();
        assert_eq!(st.filled_size, 10.0, "OrderStore 不重复累计");
        assert_eq!(st.status, OrderStateStatus::Filled);
        // PnL/结算仅包含 confirmed 账本
        let preview = service.fill_ledger().preview_settlement("tok-lc", 1.0).unwrap();
        assert_eq!(preview.fills.len(), 1);
        assert!((preview.total_pnl - 5.0).abs() < 1e-9);

        // 重复 CONFIRMED：幂等
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert_eq!(re.committed_total(), 5.0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-lc")
                .copied()
                .unwrap_or(0.0),
            10.0
        );
        assert_eq!(service.order_store.get("client-lc").unwrap().filled_size, 10.0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // CONFIRMED 后迟到 MATCHED：幂等忽略，不 Halt、不回退状态
        service.on_market_trade(&matched).await;
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert_eq!(re.market_position("tok-lc"), Some((10.0, 5.0)));
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-lc")
                .copied()
                .unwrap_or(0.0),
            10.0
        );
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // CONFIRMED → FAILED 矛盾跃迁：fail-closed Halt 且 confirmed 状态不变
        let failed = lifecycle_trade("tr-lc", "ex-lc", "tok-lc", "BUY", 0.5, 10.0, "FAILED");
        service.on_market_trade(&failed).await;
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert!(service.fill_ledger().has_trade("tr-lc"));
        assert!(!service.fill_ledger().has_failed("tr-lc"));
        assert_eq!(re.market_position("tok-lc"), Some((10.0, 5.0)));
        assert_eq!(re.committed_total(), 5.0);
    }

    #[tokio::test]
    async fn test_on_market_trade_matched_then_failed_reverts_once_without_restoring_reserve() {
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        prepare_live_buy_order(&mut service, &re, "client-mf", "ex-mf", "tok-mf", 10.0, 0.5);
        assert_eq!(re.order_reserved("client-mf"), Some(5.0));

        let matched = lifecycle_trade("tr-mf", "ex-mf", "tok-mf", "BUY", 0.5, 10.0, "MATCHED");
        service.on_market_trade(&matched).await;
        assert_eq!(re.order_reserved("client-mf"), None);
        assert_eq!(re.committed_total(), 5.0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-mf")
                .copied()
                .unwrap_or(0.0),
            10.0
        );

        let failed = lifecycle_trade("tr-mf", "ex-mf", "tok-mf", "BUY", 0.5, 10.0, "FAILED");
        service.on_market_trade(&failed).await;

        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert!(service.fill_ledger().has_failed("tr-mf"));
        assert!(!service.fill_ledger().has_trade("tr-mf"));
        assert!(re.pending_trade("tr-mf").is_none());
        assert_eq!(re.pending_trade_count(), 0);
        assert_eq!(re.market_position("tok-mf"), Some((0.0, 0.0)));
        assert_eq!(re.market_pending_position("tok-mf"), Some((0.0, 0.0)));
        assert_eq!(re.committed_total(), 0.0);
        assert_eq!(
            re.order_reserved("client-mf"),
            None,
            "FAILED 不恢复已释放的 order reserve"
        );
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-mf")
                .copied()
                .unwrap_or(0.0),
            0.0,
            "MATCHED signed 占位被回滚"
        );
        assert_eq!(
            service.order_store.get("client-mf").unwrap().filled_size,
            10.0,
            "FAILED 不重复 apply_fill"
        );
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 重复 FAILED：幂等，不再次回滚/释放，不 Halt
        service.on_market_trade(&failed).await;
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(re.committed_total(), 0.0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-mf")
                .copied()
                .unwrap_or(0.0),
            0.0
        );
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // FAILED 后 CONFIRMED 被拒绝（Halt）且状态不变
        let confirmed = lifecycle_trade("tr-mf", "ex-mf", "tok-mf", "BUY", 0.5, 10.0, "CONFIRMED");
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fill_ledger().has_failed("tr-mf"));
        assert!(!service.fill_ledger().has_trade("tr-mf"));
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert_eq!(re.market_position("tok-mf"), Some((0.0, 0.0)));
    }

    #[tokio::test]
    async fn test_on_market_trade_first_seen_confirmed_and_failed_statuses() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        prepare_live_buy_order(&mut service, &re, "client-fc", "ex-fc", "tok-fc", 4.0, 0.5);

        // 首见 CONFIRMED：直接 confirmed 入账，order reserve 精确释放，不产生 pending
        let confirmed = lifecycle_trade("tr-fc", "ex-fc", "tok-fc", "BUY", 0.5, 4.0, "CONFIRMED");
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert!(service.fill_ledger().has_trade("tr-fc"));
        assert_eq!(re.order_reserved("client-fc"), None);
        assert_eq!(re.market_position("tok-fc"), Some((4.0, 2.0)));
        assert_eq!(re.committed_total(), 2.0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-fc")
                .copied()
                .unwrap_or(0.0),
            4.0
        );
        assert_eq!(
            service.order_store.get("client-fc").unwrap().status,
            OrderStateStatus::Filled
        );
        assert_eq!(service.order_store.get("client-fc").unwrap().filled_size, 4.0);

        // 重复 CONFIRMED 幂等
        service.on_market_trade(&confirmed).await;
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert_eq!(re.committed_total(), 2.0);
        assert_eq!(service.order_store.get("client-fc").unwrap().filled_size, 4.0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 首见 FAILED：仅登记 failed，不改 positions/confirmed
        let failed = lifecycle_trade("tr-ff", "ex-ff", "tok-ff", "BUY", 0.5, 3.0, "FAILED");
        service.on_market_trade(&failed).await;
        assert!(service.fill_ledger().has_failed("tr-ff"));
        assert!(!service.fill_ledger().has_pending("tr-ff"));
        assert!(!service.fill_ledger().has_trade("tr-ff"));
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-ff")
                .copied()
                .unwrap_or(0.0),
            0.0
        );
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 重复 FAILED 幂等
        service.on_market_trade(&failed).await;
        assert!(service.fill_ledger().has_failed("tr-ff"));
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // FAILED 后 CONFIRMED → Halt 不改状态
        let resurrect = lifecycle_trade("tr-ff", "ex-ff", "tok-ff", "BUY", 0.5, 3.0, "CONFIRMED");
        service.on_market_trade(&resurrect).await;
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fill_ledger().has_failed("tr-ff"));
        assert!(!service.fill_ledger().has_trade("tr-ff"));
        assert_eq!(service.fill_ledger().list().len(), 1);
    }

    #[tokio::test]
    async fn test_on_market_trade_invalid_status_fails_closed_without_state_change() {
        use crate::fast::trading_gate::TradingGateState;

        for bad in ["", "   ", "MINED", "matched", "Confirmed", "UNKNOWN"] {
            let service = ExecutionServiceImpl::new_mock();
            service.trading_gate.set_state(TradingGateState::Ready);
            let trade = lifecycle_trade("tr-bad", "ex-bad", "tok-bad", "BUY", 0.5, 1.0, bad);
            service.on_market_trade(&trade).await;

            assert_eq!(
                service.trading_gate.state(),
                TradingGateState::Halted,
                "status={bad:?}"
            );
            assert_eq!(service.fill_ledger().pending_len(), 0, "status={bad:?}");
            assert_eq!(service.fill_ledger().list().len(), 0, "status={bad:?}");
            assert!(!service.fill_ledger().has_trade("tr-bad"));
            assert!(!service.fill_ledger().has_pending("tr-bad"));
            assert!(!service.fill_ledger().has_failed("tr-bad"));
            assert!(
                service.risk_state.lock().await.positions.is_empty(),
                "status={bad:?}"
            );
            assert!(service
                .order_store
                .get_by_exchange_order_id("ex-bad")
                .is_none());
        }
    }

    #[tokio::test]
    async fn test_on_market_trade_requires_lifecycle_wal_when_fill_wal_mounted() {
        use crate::fast::fill_wal::FillWal;
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let wal_path = dir.path().join("req_lc.wal");
        let wal = Arc::new(FillWal::open(&wal_path).unwrap());
        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        service.set_fill_wal(wal);
        // 模拟 sidecar 打开失败/缺失：已挂载 FillWal 但 lifecycle WAL 为 None
        service.trade_lifecycle_wal = None;

        let trade = lifecycle_trade("tr-nolc", "ex-nolc", "tok-nolc", "BUY", 0.5, 2.0, "CONFIRMED");
        service.on_market_trade(&trade).await;

        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 0);
        let rep = crate::fast::fill_wal::replay_and_validate(&wal_path).unwrap();
        assert!(rep.facts.is_empty(), "lifecycle WAL 缺失时不得先写 FillFact/内存");
    }

    #[tokio::test]
    async fn test_on_market_trade_lifecycle_wal_failure_halts_without_memory_or_retries() {
        use crate::fast::fill_wal::{replay_and_validate, replay_lifecycle_wal, FillWal, SyncPolicy};
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let fill_path = dir.path().join("lc_fail.wal");
        let wal = Arc::new(FillWal::open(&fill_path).unwrap());
        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        service.set_fill_wal(wal);

        let lifecycle_path = dir.path().join("lc_fail.lifecycle.wal");
        let lw = service
            .trade_lifecycle_wal()
            .expect("set_fill_wal 应自动打开 sidecar")
            .clone();
        lw.set_sync_policy(SyncPolicy::FailFsyncOnce);

        let trade = lifecycle_trade("tr-lcw", "ex-lcw", "tok-lcw", "BUY", 0.5, 2.0, "MATCHED");
        service.on_market_trade(&trade).await;

        // lifecycle WAL fsync 失败 → Halt + fatal（无 repo → MemoryOnly）；内存不更新
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fatal_pending());
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert!(re.pending_trade("tr-lcw").is_none());
        assert!(service.risk_state.lock().await.positions.is_empty());
        assert_eq!(
            replay_lifecycle_wal(&lifecycle_path).unwrap().total_records,
            0
        );

        // 重试（FailFsyncOnce 已恢复 Os）：FillWal 同事实幂等、lifecycle 成功，内存一次性入账
        service.on_market_trade(&trade).await;
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(re.pending_trade("tr-lcw").is_some());
        assert_eq!(replay_and_validate(&fill_path).unwrap().facts.len(), 1);
        let lc_rep = replay_lifecycle_wal(&lifecycle_path).unwrap();
        assert_eq!(lc_rep.total_records, 1);
        assert_eq!(
            lc_rep.records[0].status,
            crate::fast::trade_lifecycle::TradeStatus::Matched
        );
    }

    #[tokio::test]
    async fn test_on_market_trade_wal_persists_lifecycle_matched_confirmed_failed() {
        use crate::fast::fill_wal::{replay_and_validate, replay_lifecycle_wal, FillWal};
        use crate::fast::trade_lifecycle::TradeStatus;

        let dir = tempfile::tempdir().unwrap();
        let fill_path = dir.path().join("wal_lc.wal");
        let wal = Arc::new(FillWal::open(&fill_path).unwrap());
        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.set_fill_wal(wal);
        let lifecycle_path = dir.path().join("wal_lc.lifecycle.wal");

        let matched = lifecycle_trade("tr-w1", "ex-w1", "tok-w1", "BUY", 0.4, 5.0, "MATCHED");
        service.on_market_trade(&matched).await;
        let matched2 = lifecycle_trade("tr-w2", "ex-w2", "tok-w2", "BUY", 0.4, 3.0, "MATCHED");
        service.on_market_trade(&matched2).await;
        let failed_event = lifecycle_trade("tr-w2", "ex-w2", "tok-w2", "BUY", 0.4, 3.0, "FAILED");
        service.on_market_trade(&failed_event).await;

        // FillFact WAL 只包含 MATCHED 事实（FAILED 不新写 fact）
        let fill_rep = replay_and_validate(&fill_path).unwrap();
        assert_eq!(fill_rep.facts.len(), 2);
        assert!(fill_rep.facts.iter().any(|f| f.trade_id == "tr-w1"));
        assert!(fill_rep.facts.iter().any(|f| f.trade_id == "tr-w2"));

        // 生命周期 WAL：tr-w1 Matched; tr-w2 Matched -> Failed
        let lc_rep = replay_lifecycle_wal(&lifecycle_path).unwrap();
        let observed: Vec<(&str, TradeStatus)> = lc_rep
            .records
            .iter()
            .map(|r| (r.trade_id.as_str(), r.status))
            .collect();
        assert_eq!(
            observed,
            vec![
                ("tr-w1", TradeStatus::Matched),
                ("tr-w2", TradeStatus::Matched),
                ("tr-w2", TradeStatus::Failed),
            ]
        );
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().has_pending("tr-w1"));
        assert!(service.fill_ledger().has_failed("tr-w2"));
        assert_eq!(service.fill_ledger().list().len(), 0);
    }

    #[tokio::test]
    async fn test_cancel_order_releases_only_own_order_level_reserve() {
        use crate::fast::order_state::OrderStateStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        let cfg = RiskConfig {
            max_position_per_market: 100.0,
            max_global_exposure: 100.0,
            ..Default::default()
        };
        let re = Arc::new(RiskEngine::new(cfg));
        service.set_risk_engine(re.clone());

        // cA: 60 × 0.5 = 30; cB: 100 × 0.5 = 50; 同 token 合计 80
        service
            .order_store
            .create("cA".into(), "tok-o".into(), "BUY".into(), 60.0);
        service.order_store.set_limit_price("cA", 0.5);
        if let Some(mut st) = service.order_store.get("cA") {
            st.mark_submitted("ex-A".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        service
            .order_store
            .create("cB".into(), "tok-o".into(), "BUY".into(), 100.0);
        service.order_store.set_limit_price("cB", 0.5);
        if let Some(mut st) = service.order_store.get("cB") {
            st.mark_submitted("ex-B".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("cA", "tok-o", Side::Buy, 30.0, 0.5, 0)
            .unwrap();
        re.check_and_reserve_order("cB", "tok-o", Side::Buy, 50.0, 0.5, 0)
            .unwrap();
        assert_eq!(re.committed_total(), 80.0);

        service.settle_cancel("cA");

        assert_eq!(
            service.order_store.get("cA").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert_eq!(re.order_reserved("cA"), None);
        assert_eq!(
            re.order_reserved("cB"),
            Some(50.0),
            "取消 cA 不得挪用/释放 cB 预留"
        );
        assert_eq!(re.committed_total(), 50.0);
        // 50 剩余 + 60 新单 = 110 > 100 → 拒（证明只释放了 30，而非池化误扣）
        assert!(re
            .check_and_reserve_order("cC", "tok-o", Side::Buy, 60.0, 1.0, 0)
            .is_err());
        assert_eq!(re.order_reserved("cC"), None);
        assert_eq!(re.order_reserved("cB"), Some(50.0));
        // 50 剩余 + 50 新单 = 100 → 允许
        assert!(re
            .check_and_reserve_order("cC", "tok-o", Side::Buy, 50.0, 1.0, 0)
            .is_ok());
        assert_eq!(re.order_reserved("cC"), Some(50.0));
    }

    #[tokio::test]
    async fn test_place_order_failure_releases_order_level_reserve() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use pb::execution_service_server::ExecutionService;

        let mut service = ExecutionServiceImpl::new_mock();
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        // 不挂载 FastExecutor：通过风控预留后落入「FastExecutor 未初始化」失败分支

        let req = pb::AggregatedOrder {
            order_id: "o-place-release".to_string(),
            token_id: "tok-pr".to_string(),
            direction: pb::Direction::BuyYes as i32,
            quantity: 10.0,
            status: pb::OrderStatus::Open as i32,
            target_price: 0.5,
            paper_trading: false,
            ..Default::default()
        };
        let result = service
            .place_order(Request::new(req))
            .await
            .unwrap()
            .into_inner();
        assert!(!result.success);
        assert!(
            result.error_message.contains("FastExecutor 未初始化"),
            "{}",
            result.error_message
        );
        assert_eq!(
            re.order_reserved("o-place-release"),
            None,
            "失败分支必须按 order_id 释放本单预留"
        );
        assert_eq!(re.committed_total(), 0.0);
        assert_eq!(
            service.order_store.get("o-place-release").map(|s| s.status),
            Some(OrderStateStatus::Rejected)
        );
    }

    #[tokio::test]
    async fn test_apply_recovery_confirmed_and_failed_real_status() {
        use crate::fast::state_sync::{RecoveryAction, RecoveryPlan};
        use crate::fast::trade_lifecycle::TradeStatus;

        let mut service = ExecutionServiceImpl::new_mock();
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));

        let plan = RecoveryPlan {
            actions: vec![
                RecoveryAction::MarkOrderFilled {
                    order_id: "ex-rcv".into(),
                    token_id: "tok-rcv".into(),
                    side: "BUY".into(),
                    price: 0.5,
                    size: 10.0,
                    trade_id: "tr-rcv".into(),
                    status: TradeStatus::Confirmed,
                },
                // 同一 CONFIRMED 重复动作 → Skipped("duplicate trade_id")
                RecoveryAction::MarkOrderFilled {
                    order_id: "ex-rcv".into(),
                    token_id: "tok-rcv".into(),
                    side: "BUY".into(),
                    price: 0.5,
                    size: 10.0,
                    trade_id: "tr-rcv".into(),
                    status: TradeStatus::Confirmed,
                },
                // first-seen FAILED → Applied（登记 failed，不进入 confirmed）
                RecoveryAction::MarkOrderFilled {
                    order_id: "ex-rf".into(),
                    token_id: "tok-rf".into(),
                    side: "BUY".into(),
                    price: 0.5,
                    size: 3.0,
                    trade_id: "tr-rf".into(),
                    status: TradeStatus::Failed,
                },
            ],
            unresolved_orders: Vec::new(),
        };

        let report = service.apply_recovery(&plan).await;
        assert_eq!(report.applied, 2);
        assert_eq!(report.skipped, 1);
        assert_eq!(report.failed, 0);
        assert!(service.fill_ledger().has_trade("tr-rcv"));
        assert_eq!(service.fill_ledger().list().len(), 1);
        assert!(service.fill_ledger().has_failed("tr-rf"));
        assert!(!service.fill_ledger().has_pending("tr-rf"));
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-rcv")
                .copied()
                .unwrap_or(0.0),
            10.0
        );
        assert_eq!(
            service
                .risk_state
                .lock()
                .await
                .positions
                .get("tok-rf")
                .copied()
                .unwrap_or(0.0),
            0.0
        );
    }

    // ========================================================================
    // NEX-003 Stage 2B-2：FAILED 自动单笔撤单 + 远端成功后本地 settle
    // ========================================================================

    /// 构造挂载本地 wiremock CLOB、已加载钱包 + API creds 的 mock service（仅本地网络）。
    async fn service_with_cancel_wiremock(
        server_uri: &str,
    ) -> (ExecutionServiceImpl, Arc<RiskEngine>, tempfile::TempDir) {
        use crate::fast::trading_gate::TradingGateState;

        let dir = tempfile::tempdir().unwrap();
        let ks_path = dir.path().join("cancel_test_ks.json");
        let wallet_mgr = Arc::new(WalletManager::new(&ks_path));
        let pk = "bd8024c85d743569c738586185ca743b40af25c0144f8bf1cc7c719bd987a56b";
        let password = "cancel-test-pass";
        let address = wallet_mgr.import_private_key(pk, password).unwrap();
        let mut flow = OrderFlow::new(
            wallet_mgr,
            ClobConfig {
                host: server_uri.to_string(),
                ..Default::default()
            },
        );
        flow.set_api_creds(crate::types::clob_types::ApiKeyCreds {
            key: "k".into(),
            secret: "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=".into(),
            passphrase: "p".into(),
        });
        let mut service = ExecutionServiceImpl::new_mock();
        service.order_flow = Arc::new(Mutex::new(flow));
        service.wallet_address = address;
        service.password = password.to_string();
        service.wallet_loaded = true;
        service.api_creds_set = true;
        service.trading_gate.set_state(TradingGateState::Ready);
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());
        (service, re, dir)
    }

    #[tokio::test]
    async fn test_failed_cancels_active_order_only_after_remote_success() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/order"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"success": true})),
            )
            .mount(&server)
            .await;

        let (mut service, re, _ks_dir) = service_with_cancel_wiremock(&server.uri()).await;

        // 本单 A：requested 20 @0.5 → order reserve 10；另一对照单 B：10 @0.5 → reserve 5。
        service
            .order_store
            .create("client-A".into(), "tok-a".into(), "BUY".into(), 20.0);
        service.order_store.set_limit_price("client-A", 0.5);
        if let Some(mut st) = service.order_store.get("client-A") {
            st.mark_submitted("ex-A".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-A", "tok-a", Side::Buy, 10.0, 0.5, 50)
            .unwrap();

        service
            .order_store
            .create("client-B".into(), "tok-b".into(), "BUY".into(), 10.0);
        service.order_store.set_limit_price("client-B", 0.5);
        if let Some(mut st) = service.order_store.get("client-B") {
            st.mark_submitted("ex-B".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-B", "tok-b", Side::Buy, 5.0, 0.5, 50)
            .unwrap();
        assert_eq!(re.committed_total(), 15.0);

        // tr-A 只部分成交 5（order 仍活动 PartialFilled；reserve 10 → 7.5，pending 2.5）
        let matched = lifecycle_trade("tr-A", "ex-A", "tok-a", "BUY", 0.5, 5.0, "MATCHED");
        service.on_market_trade(&matched).await;
        assert_eq!(service.order_store.get("client-A").unwrap().status, OrderStateStatus::PartialFilled);
        assert_eq!(re.order_reserved("client-A"), Some(7.5));
        assert_eq!(re.order_reserved("client-B"), Some(5.0));
        assert_eq!(re.committed_total(), 15.0);

        let failed = lifecycle_trade("tr-A", "ex-A", "tok-a", "BUY", 0.5, 5.0, "FAILED");
        service.on_market_trade(&failed).await;

        // 账务冲销：pending 释放、failed 登记
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_eq!(service.fill_ledger().list().len(), 0);
        assert!(service.fill_ledger().has_failed("tr-A"));
        assert_eq!(re.pending_trade_count(), 0);

        // 仅本单 A 被远端取消并本地 settle（Cancelled + 释放本单剩余 7.5）；B 与其余额不变
        assert_eq!(
            service.order_store.get("client-A").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert_eq!(
            service.order_store.get("client-B").map(|s| s.status),
            Some(OrderStateStatus::Live)
        );
        assert_eq!(re.order_reserved("client-A"), None);
        assert_eq!(re.order_reserved("client-B"), Some(5.0));
        assert_eq!(re.committed_total(), 5.0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 仅单笔 DELETE /order 且 body.orderID=ex-A；没有任何 /cancel-all
        let reqs = server.received_requests().await.unwrap();
        assert_eq!(reqs.len(), 1, "应恰好发出 1 次单笔撤单请求");
        assert_eq!(reqs[0].method.as_str(), "DELETE");
        assert_eq!(reqs[0].url.path(), "/order");
        let body: serde_json::Value = serde_json::from_slice(&reqs[0].body).unwrap();
        assert_eq!(body["orderID"], "ex-A");
        assert!(
            reqs.iter().all(|r| r.url.path() != "/cancel-all"),
            "FAILED 自动撤单不得调用 cancel-all"
        );
    }

    #[tokio::test]
    async fn test_failed_cancel_remote_failure_halts_without_local_cancel() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/order"))
            .respond_with(ResponseTemplate::new(500).set_body_string("upstream cancel failure"))
            .mount(&server)
            .await;

        let (mut service, re, _ks_dir) = service_with_cancel_wiremock(&server.uri()).await;

        service
            .order_store
            .create("client-F".into(), "tok-f".into(), "BUY".into(), 20.0);
        service.order_store.set_limit_price("client-F", 0.5);
        if let Some(mut st) = service.order_store.get("client-F") {
            st.mark_submitted("ex-F".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-F", "tok-f", Side::Buy, 10.0, 0.5, 50)
            .unwrap();

        let matched = lifecycle_trade("tr-F", "ex-F", "tok-f", "BUY", 0.5, 5.0, "MATCHED");
        service.on_market_trade(&matched).await;
        assert_eq!(re.order_reserved("client-F"), Some(7.5));

        let failed = lifecycle_trade("tr-F", "ex-F", "tok-f", "BUY", 0.5, 5.0, "FAILED");
        service.on_market_trade(&failed).await;

        // 远端撤单失败 → Halt + fatal（无 repo → MemoryOnly）；本地订单/预留不得变更
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(
            service.trading_gate.ensure_ready().is_err(),
            "Halt 后必须禁止新单"
        );
        assert!(service.fatal_pending(), "MemoryOnly Halt 必须触发 fatal");
        let st = service.order_store.get("client-F").unwrap();
        assert_eq!(st.status, OrderStateStatus::PartialFilled, "不得本地 Cancelled");
        assert_eq!(st.filled_size, 5.0);
        assert_eq!(re.order_reserved("client-F"), Some(7.5), "不得释放本单预留");
        assert_eq!(re.committed_total(), 7.5);
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert!(service.fill_ledger().has_failed("tr-F"));
        assert_eq!(service.fill_ledger().list().len(), 0);

        let reqs = server.received_requests().await.unwrap();
        assert_eq!(reqs.len(), 1);
        assert_eq!(reqs[0].method.as_str(), "DELETE");
        assert_eq!(reqs[0].url.path(), "/order");
        assert!(reqs.iter().all(|r| r.url.path() != "/cancel-all"));
    }

    #[tokio::test]
    async fn test_failed_duplicate_does_not_cancel_twice() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        Mock::given(method("DELETE"))
            .and(path("/order"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"success": true})),
            )
            .mount(&server)
            .await;

        let (mut service, re, _ks_dir) = service_with_cancel_wiremock(&server.uri()).await;

        service
            .order_store
            .create("client-D".into(), "tok-d".into(), "BUY".into(), 20.0);
        service.order_store.set_limit_price("client-D", 0.5);
        if let Some(mut st) = service.order_store.get("client-D") {
            st.mark_submitted("ex-D".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-D", "tok-d", Side::Buy, 10.0, 0.5, 50)
            .unwrap();

        let matched = lifecycle_trade("tr-D", "ex-D", "tok-d", "BUY", 0.5, 5.0, "MATCHED");
        service.on_market_trade(&matched).await;
        let failed = lifecycle_trade("tr-D", "ex-D", "tok-d", "BUY", 0.5, 5.0, "FAILED");
        service.on_market_trade(&failed).await;
        assert_eq!(
            service.order_store.get("client-D").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert_eq!(re.order_reserved("client-D"), None);
        assert_eq!(re.committed_total(), 0.0);

        // 重复 FAILED：ledger/risk 均 Duplicate，不重复撤单、不 Halt
        service.on_market_trade(&failed).await;
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(
            service.order_store.get("client-D").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert_eq!(re.order_reserved("client-D"), None);
        assert_eq!(re.committed_total(), 0.0);
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert!(service.fill_ledger().has_failed("tr-D"));

        let reqs = server.received_requests().await.unwrap();
        assert_eq!(reqs.len(), 1, "重复 FAILED 不得二次撤单");
        assert_eq!(reqs[0].url.path(), "/order");
        assert!(reqs.iter().all(|r| r.url.path() != "/cancel-all"));
    }

    #[tokio::test]
    async fn test_failed_on_terminal_or_missing_order_does_not_cancel() {
        use crate::fast::order_state::OrderStateStatus;
        use crate::fast::trading_gate::TradingGateState;
        use wiremock::matchers::{method, path};
        use wiremock::{Mock, MockServer, ResponseTemplate};

        let server = MockServer::start().await;
        // 若错误地发出任何撤单请求，此 mock 会记录到 received_requests 并导致断言失败。
        Mock::given(method("DELETE"))
            .and(path("/order"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(serde_json::json!({"success": true})),
            )
            .mount(&server)
            .await;

        let (mut service, re, _ks_dir) = service_with_cancel_wiremock(&server.uri()).await;

        // 1) 订单本地不存在：跳过撤单、不 Halt；账务首见 FAILED 正常登记
        let missing = lifecycle_trade("tr-miss", "ex-miss", "tok-miss", "BUY", 0.5, 2.0, "FAILED");
        service.on_market_trade(&missing).await;
        assert!(service.fill_ledger().has_failed("tr-miss"));
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 2) 订单已 Filled 终态：跳过撤单、不 Halt、不本地 settle/释放预留
        service
            .order_store
            .create("client-FILLED".into(), "tok-filled".into(), "BUY".into(), 5.0);
        service.order_store.set_limit_price("client-FILLED", 0.5);
        if let Some(mut st) = service.order_store.get("client-FILLED") {
            st.mark_submitted("ex-filled".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-FILLED", "tok-filled", Side::Buy, 2.5, 0.5, 50)
            .unwrap();
        service
            .order_store
            .apply_fill_by_exchange_order_id("ex-filled", 5.0);
        assert_eq!(
            service.order_store.get("client-FILLED").map(|s| s.status),
            Some(OrderStateStatus::Filled)
        );
        let failed_filled = lifecycle_trade(
            "tr-filled",
            "ex-filled",
            "tok-filled",
            "BUY",
            0.5,
            5.0,
            "FAILED",
        );
        service.on_market_trade(&failed_filled).await;
        assert!(service.fill_ledger().has_failed("tr-filled"));
        assert_eq!(
            service.order_store.get("client-FILLED").map(|s| s.status),
            Some(OrderStateStatus::Filled),
            "终态 Filled 订单不得被取消"
        );
        assert_eq!(re.order_reserved("client-FILLED"), Some(2.5));
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);

        // 3) 订单已 Cancelled 终态：跳过撤单、不 Halt、不重复释放预留
        service
            .order_store
            .create("client-CXL".into(), "tok-cxl".into(), "BUY".into(), 10.0);
        service.order_store.set_limit_price("client-CXL", 0.5);
        if let Some(mut st) = service.order_store.get("client-CXL") {
            st.mark_submitted("ex-cxl".into());
            st.mark_live();
            service.order_store.upsert(st);
        }
        re.check_and_reserve_order("client-CXL", "tok-cxl", Side::Buy, 5.0, 0.5, 50)
            .unwrap();
        service.order_store.mark_cancelled("client-CXL");
        let failed_cxl = lifecycle_trade("tr-cxl", "ex-cxl", "tok-cxl", "BUY", 0.5, 3.0, "FAILED");
        service.on_market_trade(&failed_cxl).await;
        assert!(service.fill_ledger().has_failed("tr-cxl"));
        assert_eq!(
            service.order_store.get("client-CXL").map(|s| s.status),
            Some(OrderStateStatus::Cancelled)
        );
        assert_eq!(
            re.order_reserved("client-CXL"),
            Some(5.0),
            "终态 Cancelled 订单不得被重复 settle/释放预留"
        );
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(re.committed_total(), 2.5 + 5.0);

        let reqs = server.received_requests().await.unwrap();
        assert!(
            reqs.is_empty(),
            "订单不存在或已终态时不得发出任何撤单请求，实际 {:?}",
            reqs.iter().map(|r| r.url.path()).collect::<Vec<_>>()
        );
    }

    // ========================================================================
    // NEX-003 Stage 2C-3：启动恢复 pending risk from lifecycle ledger
    // ========================================================================

    #[tokio::test]
    async fn test_restore_pending_risk_from_ledger_after_restart() {
        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        // 直接向 FillLedger 造 pending（模拟 restart 后 lifecycle WAL 已重建 ledger pending、risk 为空）
        let mut buy = FillRecord::new(
            "ord-buy-restore".into(),
            "tok-buy-restore".into(),
            "BUY".into(),
            0.5,
            10.0,
        );
        buy.trade_id = "tr-buy-restore".into();
        buy.mark_filled(0.5, 0.0);
        assert_eq!(
            service.fill_ledger().record_matched(buy),
            Ok(RecordOutcome::Inserted)
        );

        let mut sell = FillRecord::new(
            "ord-sell-restore".into(),
            "tok-sell-restore".into(),
            "SELL".into(),
            0.5,
            4.0,
        );
        sell.trade_id = "tr-sell-restore".into();
        sell.mark_filled(0.5, 0.0);
        assert_eq!(
            service.fill_ledger().record_matched(sell),
            Ok(RecordOutcome::Inserted)
        );

        assert_eq!(service.fill_ledger().pending_len(), 2);
        assert!(service.fill_ledger().list().is_empty());
        assert_eq!(re.pending_trade_count(), 0);

        let restored = service.restore_pending_risk_from_ledger().await.unwrap();
        assert_eq!(restored, 2, "两个 pending 均应首次恢复到 RiskEngine");
        assert!(re.pending_trade("tr-buy-restore").is_some());
        assert!(re.pending_trade("tr-sell-restore").is_some());
        assert_eq!(re.pending_trade_count(), 2);
        // BUY +5.0, SELL -2.0 → signed 净额 3.0
        assert!(
            (re.pending_exposure_total() - 3.0).abs() < 1e-9,
            "exposure={}",
            re.pending_exposure_total()
        );
        assert_eq!(re.committed_total(), 3.0);
        {
            let rs = service.risk_state.lock().await;
            assert_eq!(
                rs.positions
                    .get("tok-buy-restore")
                    .copied()
                    .unwrap_or(0.0),
                10.0
            );
            assert_eq!(
                rs.positions
                    .get("tok-sell-restore")
                    .copied()
                    .unwrap_or(0.0),
                -4.0
            );
        }
        // pending 不进入 confirmed 账本/PnL
        assert_eq!(service.fill_ledger().pending_len(), 2);
        assert!(service.fill_ledger().list().is_empty());
        assert!(service
            .fill_ledger()
            .preview_settlement("tok-buy-restore", 1.0)
            .unwrap()
            .fills
            .is_empty());

        // 重复调用幂等：全部 Duplicate，不重复累加 risk_state/pending
        let restored_again = service.restore_pending_risk_from_ledger().await.unwrap();
        assert_eq!(restored_again, 0);
        assert_eq!(re.pending_trade_count(), 2);
        assert!((re.pending_exposure_total() - 3.0).abs() < 1e-9);
        {
            let rs = service.risk_state.lock().await;
            assert_eq!(
                rs.positions
                    .get("tok-buy-restore")
                    .copied()
                    .unwrap_or(0.0),
                10.0
            );
            assert_eq!(
                rs.positions
                    .get("tok-sell-restore")
                    .copied()
                    .unwrap_or(0.0),
                -4.0
            );
        }
        assert_eq!(service.fill_ledger().pending_len(), 2);
        assert!(service.fill_ledger().list().is_empty());
    }

    #[tokio::test]
    async fn test_restore_pending_risk_without_risk_engine_returns_zero() {
        let service = ExecutionServiceImpl::new_mock();
        let mut rec = FillRecord::new(
            "ord-no-re".into(),
            "tok-no-re".into(),
            "BUY".into(),
            0.5,
            3.0,
        );
        rec.trade_id = "tr-no-re".into();
        rec.mark_filled(0.5, 0.0);
        assert_eq!(
            service.fill_ledger().record_matched(rec),
            Ok(RecordOutcome::Inserted)
        );
        assert_eq!(service.fill_ledger().pending_len(), 1);
        // risk_engine=None → Ok(0)，不 panic、不改 ledger
        assert_eq!(service.restore_pending_risk_from_ledger().await, Ok(0));
        assert_eq!(service.fill_ledger().pending_len(), 1);
        assert!(service.fill_ledger().list().is_empty());
    }

    #[tokio::test]
    async fn test_restore_pending_risk_fails_closed_on_risk_mismatch() {
        let mut service = ExecutionServiceImpl::new_mock();
        let re = Arc::new(RiskEngine::new(RiskConfig::default()));
        service.set_risk_engine(re.clone());

        let mut rec = FillRecord::new(
            "ord-mis".into(),
            "tok-mis".into(),
            "BUY".into(),
            0.5,
            10.0,
        );
        rec.trade_id = "tr-mis".into();
        rec.mark_filled(0.5, 0.0);
        assert_eq!(
            service.fill_ledger().record_matched(rec),
            Ok(RecordOutcome::Inserted)
        );

        // 预先在 RiskEngine 放入同 trade_id 但不同事实的 pending → restore 必须 fail-closed
        assert_eq!(
            re.on_trade_matched("tr-mis", "ord-mis", "tok-mis", Side::Buy, 10.0, 4.0, None),
            Ok(TradeRiskOutcome::Applied)
        );
        let err = service
            .restore_pending_risk_from_ledger()
            .await
            .unwrap_err();
        assert!(err.contains("tr-mis") && err.contains("ord-mis"), "{err}");
        // 未把冲突项写入 risk_state
        assert!(service.risk_state.lock().await.positions.is_empty());
    }

    // ========================================================================
    // NEX-003 D4-A / D6-B：FAILED 策略重评估告警 + durable 审计（system_events）
    // ========================================================================

    async fn failed_audit_rows(
        repo: &SettlementRepo,
        trade_id: &str,
    ) -> Vec<tokio_postgres::Row> {
        let client = repo.pool().get().await.unwrap();
        client
            .query(
                "SELECT component, event_type, severity, payload::text AS payload
                   FROM system_events
                  WHERE component = 'fill_lifecycle'
                    AND event_type = 'trade_failed_reversal'
                    AND payload->>'trade_id' = $1
                  ORDER BY system_event_id",
                &[&trade_id],
            )
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn test_failed_released_writes_audit_once_and_duplicate_does_not() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-nex003-audit-released";
        let trade_id = "tr-nex003-audit-released";
        let order_id = "ex-nex003-audit-released";
        let token = "tok-nex003-audit-released";
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.trading_gate.set_state(TradingGateState::Ready);

        let matched = lifecycle_trade(trade_id, order_id, token, "BUY", 0.5, 10.0, "MATCHED");
        service.on_market_trade(&matched).await;
        assert_eq!(service.fill_ledger().pending_len(), 1);

        let failed = lifecycle_trade(trade_id, order_id, token, "BUY", 0.5, 10.0, "FAILED");
        service.on_market_trade(&failed).await;
        assert!(service.fill_ledger().has_failed(trade_id));
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(!service.fatal_pending());

        let rows = failed_audit_rows(&repo, trade_id).await;
        assert_eq!(rows.len(), 1, "Released FAILED 必须写且只写 1 行审计");
        let row = &rows[0];
        assert_eq!(row.get::<_, String>("component"), "fill_lifecycle");
        assert_eq!(row.get::<_, String>("event_type"), "trade_failed_reversal");
        assert_eq!(row.get::<_, String>("severity"), "warning");
        let payload: serde_json::Value =
            serde_json::from_str(&row.get::<_, String>("payload")).unwrap();
        assert_eq!(payload["account_id"].as_str(), Some(account));
        assert_eq!(payload["trade_id"].as_str(), Some(trade_id));
        assert_eq!(payload["order_id"].as_str(), Some(order_id));
        assert_eq!(payload["token_id"].as_str(), Some(token));
        assert_eq!(payload["side"].as_str(), Some("BUY"));
        assert_eq!(payload["size"].as_f64(), Some(10.0));
        assert_eq!(payload["outcome"].as_str(), Some("released"));
        assert_eq!(payload["status"].as_str(), Some("failed"));
        assert_eq!(
            payload["action"].as_str(),
            Some("pending_released_and_risk_reverted")
        );
        assert_eq!(payload["freed_size"].as_f64(), Some(10.0));
        assert!((payload["freed_notional"].as_f64().unwrap() - 5.0).abs() < 1e-9);

        // 重复 FAILED：幂等 Duplicate，不重复写审计、不 Halt
        service.on_market_trade(&failed).await;
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert!(service.fill_ledger().has_failed(trade_id));
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(
            failed_audit_rows(&repo, trade_id).await.len(),
            1,
            "重复 FAILED 不得重复写审计"
        );
    }

    #[tokio::test]
    async fn test_failed_first_seen_writes_audit_once_and_duplicate_does_not() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-nex003-audit-first-seen";
        let trade_id = "tr-nex003-audit-first-seen";
        let order_id = "ex-nex003-audit-first-seen";
        let token = "tok-nex003-audit-first-seen";
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.trading_gate.set_state(TradingGateState::Ready);

        let failed = lifecycle_trade(trade_id, order_id, token, "SELL", 0.5, 3.0, "FAILED");
        service.on_market_trade(&failed).await;
        assert!(service.fill_ledger().has_failed(trade_id));
        assert_eq!(service.fill_ledger().pending_len(), 0);
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(!service.fatal_pending());

        let rows = failed_audit_rows(&repo, trade_id).await;
        assert_eq!(rows.len(), 1, "FirstSeen FAILED 必须写且只写 1 行审计");
        let row = &rows[0];
        assert_eq!(row.get::<_, String>("component"), "fill_lifecycle");
        assert_eq!(row.get::<_, String>("event_type"), "trade_failed_reversal");
        assert_eq!(row.get::<_, String>("severity"), "warning");
        let payload: serde_json::Value =
            serde_json::from_str(&row.get::<_, String>("payload")).unwrap();
        assert_eq!(payload["account_id"].as_str(), Some(account));
        assert_eq!(payload["trade_id"].as_str(), Some(trade_id));
        assert_eq!(payload["order_id"].as_str(), Some(order_id));
        assert_eq!(payload["token_id"].as_str(), Some(token));
        assert_eq!(payload["side"].as_str(), Some("SELL"));
        assert_eq!(payload["size"].as_f64(), Some(3.0));
        assert_eq!(payload["outcome"].as_str(), Some("first_seen"));
        assert_eq!(payload["status"].as_str(), Some("failed"));
        assert_eq!(payload["action"].as_str(), Some("first_seen_marked_failed"));
        assert_eq!(payload["freed_size"].as_f64(), Some(0.0));
        assert_eq!(payload["freed_notional"].as_f64(), Some(0.0));

        // 重复 FAILED：幂等 Duplicate，不重复写审计、不 Halt
        service.on_market_trade(&failed).await;
        assert!(service.fill_ledger().has_failed(trade_id));
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert_eq!(
            failed_audit_rows(&repo, trade_id).await.len(),
            1,
            "重复 FAILED 不得重复写审计"
        );
    }

    #[tokio::test]
    async fn test_failed_audit_write_failure_halts_and_triggers_fatal() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = Arc::new(
            SettlementRepo::from_conn_str(
                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
                1,
            )
            .unwrap(),
        );
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-nex003-audit-down".into();
        service.set_settlement_repo(repo);
        service.trading_gate.set_state(TradingGateState::Ready);

        let failed = lifecycle_trade(
            "tr-nex003-audit-down",
            "ex-nex003-audit-down",
            "tok-nex003-audit-down",
            "BUY",
            0.5,
            2.0,
            "FAILED",
        );
        service.on_market_trade(&failed).await;

        // 账务已按 WAL/ledger 首见 FAILED 生效，但审计写库失败必须 fail-closed：
        // 内存 Halt + durable Halt 失败（DB 不可达）→ 触发进程级 fatal，审计丢失不静默。
        assert!(service.fill_ledger().has_failed("tr-nex003-audit-down"));
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fatal_pending());
        let event = service.fatal_shutdown().snapshot().expect("fatal 事件");
        assert_eq!(event.trade_id, "tr-nex003-audit-down");
        assert!(
            event.reason.contains("FAILED 审计写入失败"),
            "fatal reason 应可追溯审计失败: {}",
            event.reason
        );
    }

    /// NEX-003 D6-B follow-up：审计行因崩溃/失败缺失后，重复 FAILED 重投不重复告警，
    /// 但幂等补写恰好 1 行（`source='duplicate_backfill'`）；再次重投不重复写。
    #[tokio::test]
    async fn test_failed_duplicate_after_audit_removed_backfills_exactly_one_row() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = repo_for_tests().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;

        let account = "acct-nex003-audit-heal";
        let trade_id = "tr-nex003-audit-heal";
        let order_id = "ex-nex003-audit-heal";
        let token = "tok-nex003-audit-heal";
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = account.into();
        service.set_settlement_repo(repo.clone());
        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
        service.trading_gate.set_state(TradingGateState::Ready);

        let matched = lifecycle_trade(trade_id, order_id, token, "BUY", 0.5, 4.0, "MATCHED");
        service.on_market_trade(&matched).await;
        let failed = lifecycle_trade(trade_id, order_id, token, "BUY", 0.5, 4.0, "FAILED");
        service.on_market_trade(&failed).await;
        let rows = failed_audit_rows(&repo, trade_id).await;
        assert_eq!(rows.len(), 1);
        let payload: serde_json::Value =
            serde_json::from_str(&rows[0].get::<_, String>("payload")).unwrap();
        assert_eq!(payload["source"].as_str(), Some("live"));

        // 模拟“ledger/risk/cancel 成功但审计未落库即崩溃”
        let client = repo.pool().get().await.unwrap();
        client
            .execute(
                "DELETE FROM system_events
                  WHERE component = 'fill_lifecycle'
                    AND event_type = 'trade_failed_reversal'
                    AND payload->>'account_id' = $1
                    AND payload->>'trade_id' = $2",
                &[&account, &trade_id],
            )
            .await
            .unwrap();
        assert!(failed_audit_rows(&repo, trade_id).await.is_empty());

        // 重投命中 Duplicate：不 Halt，幂等补写 1 行（不重复告警）
        service.on_market_trade(&failed).await;
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(!service.fatal_pending());
        assert!(service.fill_ledger().has_failed(trade_id));
        let rows = failed_audit_rows(&repo, trade_id).await;
        assert_eq!(rows.len(), 1, "缺失审计必须恢复且恰好 1 行");
        let payload: serde_json::Value =
            serde_json::from_str(&rows[0].get::<_, String>("payload")).unwrap();
        assert_eq!(payload["account_id"].as_str(), Some(account));
        assert_eq!(payload["trade_id"].as_str(), Some(trade_id));
        assert_eq!(payload["order_id"].as_str(), Some(order_id));
        assert_eq!(payload["token_id"].as_str(), Some(token));
        assert_eq!(payload["side"].as_str(), Some("BUY"));
        assert_eq!(payload["size"].as_f64(), Some(4.0));
        assert_eq!(payload["status"].as_str(), Some("failed"));
        assert_eq!(payload["outcome"].as_str(), Some("duplicate_backfill"));
        assert_eq!(payload["action"].as_str(), Some("audit_missing_backfilled"));
        assert_eq!(payload["source"].as_str(), Some("duplicate_backfill"));
        assert!(payload["freed_size"].is_null());
        assert!(payload["freed_notional"].is_null());

        // 第三次重投：审计行已存在 → no-op，仍只有 1 行且不 Halt
        service.on_market_trade(&failed).await;
        assert_ne!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(!service.fatal_pending());
        assert_eq!(failed_audit_rows(&repo, trade_id).await.len(), 1);
    }

    /// NEX-003 D6-B follow-up：重复 FAILED 补写审计失败同样 fail-closed（Halt + fatal）。
    #[tokio::test]
    async fn test_failed_duplicate_backfill_write_failure_halts_and_triggers_fatal() {
        use crate::fast::trading_gate::TradingGateState;

        let repo = Arc::new(
            SettlementRepo::from_conn_str(
                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
                1,
            )
            .unwrap(),
        );
        let trade_id = "tr-nex003-audit-heal-down";
        let mut service = ExecutionServiceImpl::new_mock();
        service.wallet_address = "acct-nex003-audit-heal-down".into();
        service.set_settlement_repo(repo);
        service.trading_gate.set_state(TradingGateState::Ready);
        // 模拟 ledger 已首见 FAILED 但审计未落库（无风险引擎 → Duplicate 分支直接走补写）
        assert!(matches!(
            service.fill_ledger().fail(trade_id),
            Ok(crate::fast::fill_records::FailOutcome::FirstSeen)
        ));

        let failed = lifecycle_trade(
            trade_id,
            "ex-nex003-audit-heal-down",
            "tok-nex003-audit-heal-down",
            "BUY",
            0.5,
            2.0,
            "FAILED",
        );
        service.on_market_trade(&failed).await;
        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
        assert!(service.fatal_pending());
        let event = service.fatal_shutdown().snapshot().expect("fatal 事件");
        assert_eq!(event.trade_id, trade_id);
        assert!(
            event.reason.contains("FAILED 重复事件审计补写失败"),
            "fatal reason 应可追溯补写失败: {}",
            event.reason
        );
    }
}
