//! 生产启动门禁（MT-P3 Batch 1 / SRV-001、SRV-002）
//!
//! 目标：**production 不得带病进入 READY**。
//!
//! - 显式部署环境（`TRADING_ENV`），不以 `TRADING_DATABASE_URL` 是否存在隐式推断；
//! - production 下 DB 缺失、仓储不可用、持久化 Halt 不可读、任一恢复步骤
//!   失败或未实现，均返回 [`StartupError`]，调用方**不得**继续进入 READY；
//! - paper / test 保留内存模式，但 production 绝不静默退化。
//!
//! 本模块负责启动恢复的**决策与验证**（T-22 / MT-P3-04）：fill projection、
//! runtime PnL、未完成 settlement 三项均执行真实检查，发现不一致即 fail-closed。
//! recovery 只验证并报告，不自动修复账务；未实现/无法验证的步骤以
//! [`StepStatus::Failed`] 显式登记，绝不静默放行。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;
use std::path::Path;
use std::sync::Arc;

use chrono::Utc;

use crate::fast::fill_identity::{
    quantize, FEE_RATE_SCALE, FEE_SCALE, PRICE_SCALE, SIZE_SCALE,
};
use crate::fast::fill_projection::{
    FillProjectionRepo, ProjectedFill, ProjectionError, ProjectionReport,
};
use crate::fast::fill_wal::{
    reconcile_token_completeness, FillFact, FillWal, IngestCompleteness, LifecycleWalReplayReport,
    TradeLifecycleFact, WalReplayReport,
};
use crate::fast::settlement_repo::SettlementRepo;
use crate::fast::state_sync::RemoteTrade;
use crate::fast::trade_lifecycle::TradeStatus;

/// NEX-003：pending（MATCHED 未确认）trade 默认最大允许滞留秒数（超过则启动恢复 fail-closed Halt）。
pub const DEFAULT_PENDING_MAX_AGE_SECS: u64 = 300;

/// production READY 前必须具备的恢复步骤（不得缺失/重复/未知）。
pub const REQUIRED_STEPS: [&str; 5] = [
    "fill_wal_replay",
    "fill_projection_recovery",
    "runtime_pnl_recovery",
    "settlement_recovery",
    "state_sync",
];

/// 部署环境。默认 [`DeploymentEnv::Production`]（fail-closed）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeploymentEnv {
    Production,
    Paper,
    Test,
}

impl DeploymentEnv {
    /// 解析 `TRADING_ENV`：`production|prod`、`paper`、`test`；
    /// 未设置 → `Production`；其它值 → 错误（不得猜测）。
    pub fn parse(raw: Option<&str>) -> Result<Self, StartupError> {
        match raw.map(str::trim).filter(|s| !s.is_empty()) {
            None => Ok(Self::Production),
            Some(v) if v.eq_ignore_ascii_case("production") || v.eq_ignore_ascii_case("prod") => {
                Ok(Self::Production)
            }
            Some(v) if v.eq_ignore_ascii_case("paper") => Ok(Self::Paper),
            Some(v) if v.eq_ignore_ascii_case("test") => Ok(Self::Test),
            Some(other) => Err(StartupError::InvalidEnvironment(other.to_string())),
        }
    }

    pub fn is_production(self) -> bool {
        matches!(self, Self::Production)
    }
}

/// 单个启动/恢复步骤的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StepStatus {
    Ok,
    Failed(String),
    /// 步骤尚未实现或未接线（**不等于**通过）。
    Unavailable(String),
}

impl StepStatus {
    fn blocker(&self, name: &'static str) -> Option<String> {
        match self {
            Self::Ok => None,
            Self::Failed(e) => Some(format!("{name}: failed: {e}")),
            Self::Unavailable(e) => Some(format!("{name}: unavailable: {e}")),
        }
    }
}

/// 启动恢复步骤（名称用于审计/日志）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecoveryStep {
    pub name: &'static str,
    pub status: StepStatus,
}

impl RecoveryStep {
    pub fn ok(name: &'static str) -> Self {
        Self {
            name,
            status: StepStatus::Ok,
        }
    }

    pub fn failed(name: &'static str, reason: impl Into<String>) -> Self {
        Self {
            name,
            status: StepStatus::Failed(reason.into()),
        }
    }

    pub fn unavailable(name: &'static str, reason: impl Into<String>) -> Self {
        Self {
            name,
            status: StepStatus::Unavailable(reason.into()),
        }
    }
}

/// 启动门禁错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupError {
    InvalidEnvironment(String),
    MissingDatabaseUrl,
    RepositoryUnavailable(String),
    GateStateUnreadable(String),
    WalUnavailable(String),
    InvalidSteps { reason: String },
    RecoveryIncomplete { blockers: Vec<String> },
}

impl fmt::Display for StartupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidEnvironment(v) => write!(
                f,
                "TRADING_ENV 非法: {v}（仅允许 production/paper/test；不得猜测）"
            ),
            Self::MissingDatabaseUrl => write!(
                f,
                "production 缺少 TRADING_DATABASE_URL：禁止静默退化为内存结算"
            ),
            Self::RepositoryUnavailable(e) => {
                write!(f, "production 结算仓储不可用（禁止进入 READY）: {e}")
            }
            Self::GateStateUnreadable(e) => write!(
                f,
                "production 无法读取持久化 Halt 状态（禁止进入 READY）: {e}"
            ),
            Self::WalUnavailable(e) => {
                write!(f, "production FillWal 不可用（禁止进入 READY）: {e}")
            }
            Self::InvalidSteps { reason } => {
                write!(f, "启动恢复步骤配置非法（禁止进入 READY）: {reason}")
            }
            Self::RecoveryIncomplete { blockers } => {
                write!(f, "production 启动恢复未完成（禁止进入 READY）: ")?;
                write!(f, "{}", blockers.join(" | "))
            }
        }
    }
}

impl std::error::Error for StartupError {}

/// 早期门禁输入（只检查恢复所需基础设施）。
#[derive(Debug, Clone)]
pub struct EarlyStartupInputs {
    pub env: DeploymentEnv,
    pub db_url_configured: bool,
    pub repository_ready: bool,
    pub gate_state_readable: bool,
}

/// Early Gate（P1-05）：只验证恢复所需基础设施；**不要求**恢复步骤已完成。
///
/// 通过 Early Gate **不代表**允许 READY；Recovery Gate 仍必须通过。
pub fn evaluate_early_startup(input: &EarlyStartupInputs) -> Result<(), StartupError> {
    if !input.env.is_production() {
        return Ok(());
    }
    if !input.db_url_configured {
        return Err(StartupError::MissingDatabaseUrl);
    }
    if !input.repository_ready {
        return Err(StartupError::RepositoryUnavailable(
            "SettlementRepo 初始化失败".into(),
        ));
    }
    if !input.gate_state_readable {
        return Err(StartupError::GateStateUnreadable(
            "settlement_gate_state 不可读（连接/schema/Halt 记录）".into(),
        ));
    }
    Ok(())
}

/// 门禁输入（Recovery Gate）。
#[derive(Debug, Clone)]
pub struct StartupInputs {
    pub env: DeploymentEnv,
    pub db_url_configured: bool,
    pub repository_ready: bool,
    pub gate_state_readable: bool,
    /// 持久化 Halt 是否处于激活状态（激活时禁止 READY）。
    pub halted: bool,
    pub steps: Vec<RecoveryStep>,
}

/// 决策：production 必须全部满足；paper/test 不做强制。
pub fn evaluate_startup(input: &StartupInputs) -> Result<(), StartupError> {
    if !input.env.is_production() {
        return Ok(());
    }
    if !input.db_url_configured {
        return Err(StartupError::MissingDatabaseUrl);
    }
    if !input.repository_ready {
        return Err(StartupError::RepositoryUnavailable(
            "SettlementRepo 初始化失败".into(),
        ));
    }
    if !input.gate_state_readable {
        return Err(StartupError::GateStateUnreadable(
            "settlement_gate_state 不可读（连接/schema/Halt 记录）".into(),
        ));
    }
    // P1-05：必需步骤内置；缺失视为 Unavailable，重复/未知直接拒绝。
    let mut blockers = validate_step_set(&input.steps)?;
    if input.halted {
        blockers.push("halt_active: 持久化 Halt 仍处于激活状态（禁止 READY）".into());
    }
    for step in &input.steps {
        if let Some(b) = step.status.blocker(step.name) {
            blockers.push(b);
        }
    }
    if blockers.is_empty() {
        Ok(())
    } else {
        Err(StartupError::RecoveryIncomplete { blockers })
    }
}

fn validate_step_set(steps: &[RecoveryStep]) -> Result<Vec<String>, StartupError> {
    let unknown: Vec<&str> = steps
        .iter()
        .map(|s| s.name)
        .filter(|name| !REQUIRED_STEPS.contains(name))
        .collect();
    if !unknown.is_empty() {
        return Err(StartupError::InvalidSteps {
            reason: format!("未知步骤: {}", unknown.join(", ")),
        });
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for step in steps {
        *counts.entry(step.name).or_insert(0) += 1;
    }
    let duplicated: Vec<&str> = counts
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(name, _)| *name)
        .collect();
    if !duplicated.is_empty() {
        return Err(StartupError::InvalidSteps {
            reason: format!("重复步骤: {}", duplicated.join(", ")),
        });
    }
    let mut blockers = Vec::new();
    for required in REQUIRED_STEPS {
        if !counts.contains_key(required) {
            blockers.push(format!("{required}: unavailable: 必需步骤缺失"));
        }
    }
    Ok(blockers)
}

/// 当前仓库真实具备的恢复能力清单。
///
/// - `fill_wal_replay` / `fill_projection_recovery` / `runtime_pnl_recovery` /
///   `settlement_recovery` 由启动恢复装配的真实结果驱动（T-22 / MT-P3-04）；
/// - `state_sync_ok` 由启动对账结果驱动；
/// - 任一步 `Failed` 都会成为 production blocker（fail-closed）。
pub fn recovery_steps(
    state_sync_ok: bool,
    state_sync_detail: &str,
    wal_replay: StepStatus,
    fill_projection: StepStatus,
    runtime_pnl: StepStatus,
    settlement: StepStatus,
) -> Vec<RecoveryStep> {
    vec![
        RecoveryStep {
            name: "fill_wal_replay",
            status: wal_replay,
        },
        RecoveryStep {
            name: "fill_projection_recovery",
            status: fill_projection,
        },
        RecoveryStep {
            name: "runtime_pnl_recovery",
            status: runtime_pnl,
        },
        RecoveryStep {
            name: "settlement_recovery",
            status: settlement,
        },
        if state_sync_ok {
            RecoveryStep::ok("state_sync")
        } else {
            RecoveryStep::failed("state_sync", state_sync_detail)
        },
    ]
}

/// FillWal 启动装配结果（P0-02）。
pub struct WalBootstrap {
    pub wal: Arc<FillWal>,
    pub report: WalReplayReport,
}

/// 交易所成交查询结果（T-21：注入而非硬编码）。
#[derive(Debug, Clone)]
pub struct ExchangeTrades {
    pub trades: Vec<RemoteTrade>,
    pub history_complete: bool,
}

/// 交易所成交查询注入点。
///
/// 生产实现后续接 L2 API（B5 凭据到位后）；测试用 mock。
/// 查询失败/权限不足必须返回 `Err`，由 completeness 判为 `Unknown` 并 fail-closed。
pub trait ExchangeTradesProvider {
    fn fetch_trades(&self, account_id: &str, token_id: &str) -> Result<ExchangeTrades, String>;
}

/// 生产默认实现：B5 未配置 → Unknown → fail-closed。
pub struct UnavailableExchangeTradesProvider;

impl ExchangeTradesProvider for UnavailableExchangeTradesProvider {
    fn fetch_trades(&self, _account_id: &str, _token_id: &str) -> Result<ExchangeTrades, String> {
        Err("B5 L2 凭据未配置：无法查询交易所成交".into())
    }
}

/// 按 WAL facts 的 `(account_id, token_id)` 分组对账结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletenessReport {
    pub groups: usize,
    pub complete: usize,
    pub failures: Vec<String>,
}

impl CompletenessReport {
    pub fn status(&self) -> StepStatus {
        if self.failures.is_empty() {
            StepStatus::Ok
        } else {
            StepStatus::Failed(format!(
                "completeness reconciliation 失败（groups={}, complete={}, failures={}）: {}",
                self.groups,
                self.complete,
                self.failures.len(),
                self.failures.join(" | ")
            ))
        }
    }
}

/// 对 WAL facts 中出现的每个 `(account_id, token_id)` 调用交易所对账。
///
/// 空 WAL → `groups=0, complete=0, failures=[]`（视为 Ok）。
pub fn reconcile_wal_completeness(
    report: &WalReplayReport,
    provider: &dyn ExchangeTradesProvider,
) -> CompletenessReport {
    let mut groups: BTreeMap<(String, String), ()> = BTreeMap::new();
    for fact in &report.facts {
        groups.insert((fact.account_id.clone(), fact.token_id.clone()), ());
    }

    let mut complete = 0usize;
    let mut failures = Vec::new();
    for (account_id, token_id) in groups.keys() {
        let outcome = match provider.fetch_trades(account_id, token_id) {
            Ok(exchange) => reconcile_token_completeness(
                account_id,
                token_id,
                report,
                Ok(&exchange.trades),
                exchange.history_complete,
            ),
            Err(err) => reconcile_token_completeness(
                account_id,
                token_id,
                report,
                Err(err.as_str()),
                false,
            ),
        };
        match outcome {
            IngestCompleteness::Complete { .. } => complete += 1,
            IngestCompleteness::Gap { reason } | IngestCompleteness::Unknown { reason } => {
                failures.push(reason)
            }
        }
    }

    CompletenessReport {
        groups: groups.len(),
        complete,
        failures,
    }
}

/// T-22：启动恢复三项的输入（PG 仓库 + WAL 报告 + 账户）。
pub struct StartupRecoveryInput<'a> {
    pub wal_report: Option<&'a WalReplayReport>,
    pub projection_repo: Option<&'a FillProjectionRepo>,
    pub settlement_repo: Option<&'a SettlementRepo>,
    pub account_id: &'a str,
}

/// T-22：启动恢复三项结论。`daily_pnl` 仅在 runtime PnL 查询成功时存在。
#[derive(Debug, Clone, PartialEq)]
pub struct StartupRecoveryResult {
    pub fill_projection: StepStatus,
    pub runtime_pnl: StepStatus,
    pub settlement: StepStatus,
    pub daily_pnl: Option<f64>,
}

/// T-22：执行三项启动恢复（旧 legacy 入口，等价于 `run_startup_recovery_with_lifecycle(input, None, None, None)`）。
pub async fn run_startup_recovery(input: &StartupRecoveryInput<'_>) -> StartupRecoveryResult {
    run_startup_recovery_with_lifecycle(input, None, None, None).await
}

/// NEX-003 Stage 2C-2：带生命周期 WAL 的启动恢复（验证并报告；任何不一致 fail-closed）。
///
/// - `lifecycle` 为 `None` 或其 `records` 为空 → fill 投影恢复走旧 legacy 路径（行为不变）；
/// - 否则 fill_projection 走 [`recover_fill_projection_with_lifecycle`]（pending 超龄检查 +
///   lifecycle 对账 + `project_with_lifecycle` 投影 + post 验证）；
/// - runtime_pnl / settlement 与旧入口完全一致；
/// - `now_secs == None` 时使用当前 UTC Unix 秒。
pub async fn run_startup_recovery_with_lifecycle(
    input: &StartupRecoveryInput<'_>,
    lifecycle: Option<&LifecycleWalReplayReport>,
    pending_max_age_secs: Option<u64>,
    now_secs: Option<u64>,
) -> StartupRecoveryResult {
    let now_secs = now_secs.unwrap_or_else(current_unix_secs);
    let fill_projection = match (input.projection_repo, input.wal_report) {
        (Some(repo), Some(report)) => {
            recover_fill_projection_with_lifecycle(
                repo,
                report,
                lifecycle,
                input.account_id,
                pending_max_age_secs,
                now_secs,
            )
            .await
            .0
        }
        _ => StepStatus::Failed(
            "未配置 PostgreSQL/FillWal，无法验证 fill 投影恢复（fail-closed）".into(),
        ),
    };

    let (runtime_pnl, daily_pnl) = match input.settlement_repo {
        Some(repo) => recover_runtime_pnl(repo, input.account_id).await,
        None => (
            StepStatus::Failed(
                "未配置 PostgreSQL，无法验证 runtime PnL 恢复（fail-closed）".into(),
            ),
            None,
        ),
    };

    let settlement = match input.settlement_repo {
        Some(repo) => recover_settlement(repo, input.account_id).await,
        None => StepStatus::Failed(
            "未配置 PostgreSQL，无法扫描未完成 settlement（fail-closed）".into(),
        ),
    };

    StartupRecoveryResult {
        fill_projection,
        runtime_pnl,
        settlement,
        daily_pnl,
    }
}

/// 当前 UTC Unix 秒（仅用于 pending 超龄默认时钟；测试可注入 `now_secs`）。
fn current_unix_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// T-22-01：按 `(account_id, token_id)` 水位幂等补投影，并在成功后推进水位。
///
/// WAL↔PG 双向完整性对账结果（T-22 扩展）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FillReconciliation {
    pub groups: usize,
    pub wal_facts: usize,
    pub pg_fills: usize,
    /// WAL 有、PG 无（可告警后由投影补齐）。
    pub missing_in_pg: Vec<String>,
    /// PG 有、WAL 无（不得自动删除，必须 Halt）。
    pub extra_in_pg: Vec<String>,
    /// 同一 (token_id, trade_id) 的关键字段不一致（不得覆盖，必须 Halt）。
    pub field_mismatches: Vec<String>,
}

impl FillReconciliation {
    /// 硬失败：PG 多行或字段不一致；缺失只是告警，随后由幂等投影补齐。
    pub fn has_hard_failure(&self) -> bool {
        !self.extra_in_pg.is_empty() || !self.field_mismatches.is_empty()
    }

    pub fn summary(&self) -> String {
        format!(
            "groups={}, wal_facts={}, pg_fills={}, missing_in_pg={:?}, extra_in_pg={:?}, field_mismatches={:?}",
            self.groups,
            self.wal_facts,
            self.pg_fills,
            self.missing_in_pg,
            self.extra_in_pg,
            self.field_mismatches
        )
    }
}

/// 对指定账户做 WAL↔PG 双向核对（覆盖 **12 个**字段：9 原字段 + `limit_price` + `filled_at` + `fee_rate_bps`）。
///
/// - WAL 有、PG 无 → `missing_in_pg`（告警，不静默；启动恢复随后投影补齐）
/// - PG 有、WAL 无 → `extra_in_pg`（硬失败，不得删除）
/// - 同身份关键字段不一致 → `field_mismatches`（硬失败，不得覆盖）
///
/// P2-1 / P2-2 补充字段理由：
/// - `filled_at` 错位会导致成交归错 UTC 日，直接影响 `§8.1` 日亏 `$20` 口径与日切 PnL；
/// - `limit_price` 不符则事后无法审计是否按限价成交；
/// - `fee_rate_bps` 列由 `0003` 补入、投影已写入，纳入比对以确保费率基数可审计。
///
/// `fee_rate_bps` 标度与 `None` / `NULL` 四象限规则：
/// - `FEE_SCALE`（=6）对应 `fills.fee`（`NUMERIC(20,6)`），`FEE_RATE_SCALE`（=4）对应
///   `fills.fee_rate_bps`（`NUMERIC(10,4)`），两者单位同为 bps，仅小数标度不同，**无换算系数**。
/// - `(None, None)` 通过（合法未提供）；`(Some(v), Some(pg_v))` 且 `quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps") == pg_v` 通过；
///   `(Some(_), None)` / `(None, Some(_))` / 值不等 → 记 `fee_rate_bps` 不符。
///
/// `filled_at` 精度与容差选择：
/// - 禁止直接字符串比较；统一到 **UTC 秒级精度**（`i64` epoch seconds，PG 侧由
///   `FLOOR(EXTRACT(EPOCH FROM f.filled_at))::bigint` 截断到秒，同秒内的亚秒微秒偏移在容差内不误报，
///   跨秒 `>= 1s` 偏移必报 `filled_at` 不符）。
/// - 选择精确到秒的理由：WAL 耐久模型 `FillFact.filled_at` 定义为 `u64`（UTC Unix 秒），
///   投影写入 PG `TIMESTAMPTZ` 时亦以 `Utc.timestamp_opt(fact.filled_at as i64, 0)` 秒级写入，
///   且 `§8.1` UTC 日切边界（`00:00:00Z`）为整秒边界，秒级截断既与 WAL 权威源无损对齐、不会改变
///   UTC 归属日，又能避免 PG `TIMESTAMPTZ` 亚秒/微秒表示差异在同秒内误触发启动 Halt。
pub async fn reconcile_fill_completeness(
    repo: &FillProjectionRepo,
    report: &WalReplayReport,
    account_id: &str,
) -> Result<FillReconciliation, ProjectionError> {
    let wal: Vec<&FillFact> = report
        .facts
        .iter()
        .filter(|f| f.account_id == account_id)
        .collect();
    let pg: Vec<ProjectedFill> = repo.load_account_fills(account_id).await?;

    let mut wal_map: BTreeMap<(String, String), &FillFact> = BTreeMap::new();
    let mut pg_map: BTreeMap<(String, String), &ProjectedFill> = BTreeMap::new();
    let mut groups: BTreeSet<String> = BTreeSet::new();
    for fact in &wal {
        wal_map.insert(
            (fact.token_id.clone(), fact.trade_id.clone()),
            fact,
        );
        groups.insert(fact.token_id.clone());
    }
    for row in &pg {
        pg_map.insert((row.token_id.clone(), row.trade_id.clone()), row);
        groups.insert(row.token_id.clone());
    }

    let mut missing_in_pg = Vec::new();
    let mut extra_in_pg = Vec::new();
    let mut field_mismatches = Vec::new();

    for (token_id, trade_id) in wal_map.keys() {
        if !pg_map.contains_key(&(token_id.clone(), trade_id.clone())) {
            missing_in_pg.push(format!("{token_id}/{trade_id}"));
        }
    }
    for (token_id, trade_id) in pg_map.keys() {
        if !wal_map.contains_key(&(token_id.clone(), trade_id.clone())) {
            extra_in_pg.push(format!("{token_id}/{trade_id}"));
        }
    }
    for (key, fact) in &wal_map {
        let Some(row) = pg_map.get(key) else {
            continue;
        };
        let fields = fill_fact_row_mismatches(fact, row);
        if !fields.is_empty() {
            field_mismatches.push(format!(
                "{}/{}: {}",
                key.0,
                key.1,
                fields.join(",")
            ));
        }
    }

    Ok(FillReconciliation {
        groups: groups.len(),
        wal_facts: wal.len(),
        pg_fills: pg.len(),
        missing_in_pg,
        extra_in_pg,
        field_mismatches,
    })
}

/// 对单笔 WAL `FillFact` 与 PG `ProjectedFill` 做 12 字段关键字段比对
/// （9 原字段 + `limit_price` + `filled_at` + `fee_rate_bps`）。
///
/// 旧 `reconcile_fill_completeness` 与 NEX-003 生命周期对账共用，避免口径漂移。
/// 返回不一致字段名列表（顺序固定）。
fn fill_fact_row_mismatches(fact: &FillFact, row: &ProjectedFill) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if fact.side != row.side {
        fields.push("side");
    }
    if fact.direction.as_deref().unwrap_or("") != row.direction {
        fields.push("direction");
    }
    if fact.token_id != row.token_id {
        fields.push("token_id");
    }
    if fact.client_order_id.as_deref().unwrap_or("") != row.client_order_id {
        fields.push("client_order_id");
    }
    if fact.exchange_order_id != row.exchange_order_id {
        fields.push("exchange_order_id");
    }
    // P2-1：limit_price 走 quantize(PRICE_SCALE) 比对；PG 为 NULL 而 WAL 有值 → 记不符，不得跳过。
    match (
        quantize(fact.limit_price, PRICE_SCALE, "limit_price"),
        row.limit_price.as_deref(),
    ) {
        (Ok(v), Some(pg_v)) if v == pg_v => {}
        _ => fields.push("limit_price"),
    }
    match quantize(fact.filled_price, PRICE_SCALE, "filled_price") {
        Ok(v) if v == row.filled_price => {}
        _ => fields.push("filled_price"),
    }
    match quantize(fact.size, SIZE_SCALE, "size") {
        Ok(v) if v == row.size => {}
        _ => fields.push("size"),
    }
    match quantize(fact.fee, FEE_SCALE, "fee") {
        Ok(v) if v == row.fee => {}
        _ => fields.push("fee"),
    }
    // P2-2：fee_rate_bps 比较使用 fill_identity::FEE_RATE_SCALE（=4，对应 NUMERIC(10,4)）；
    // FEE_SCALE（=6）对应 fills.fee（NUMERIC(20,6)），FEE_RATE_SCALE（=4）对应 fills.fee_rate_bps（NUMERIC(10,4)），
    // 两者单位同为 bps，仅小数标度不同，无换算系数。
    // 四象限：(None, None) 通过；(Some(v), Some(pg_v)) 且量化后相等通过；(Some, None) / (None, Some) / 值不等 → 不符。
    match (fact.fee_rate_bps, row.fee_rate_bps.as_deref()) {
        (None, None) => {}
        (Some(v), Some(pg_v)) => {
            match quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps") {
                Ok(q) if q == pg_v => {}
                _ => fields.push("fee_rate_bps"),
            }
        }
        (Some(_), None) | (None, Some(_)) => fields.push("fee_rate_bps"),
    }
    // P2-1：filled_at 禁止字符串比较，统一到 UTC 秒级精度（i64 epoch 秒）比对。
    match i64::try_from(fact.filled_at) {
        Ok(wal_secs) if wal_secs == row.filled_at => {}
        _ => fields.push("filled_at"),
    }
    fields
}

/// NEX-003 Stage 2C-2：含生命周期状态的 WAL/lifecycle ↔ PG 双向核对。
///
/// - `lifecycle` 为 `None` 或其 `records` 为空 → 委托旧 [`reconcile_fill_completeness`]（legacy 兼容）；
/// - 否则按 `lifecycle.latest_statuses`（过滤 account_id）与 WAL facts（account_id）逐 key 核对：
///   * legacy facts（无 lifecycle 记录）→ 仍按旧 12 字段比对 PG fills，不要求 PG lifecycle 行；
///     若 PG lifecycle 行存在且非 confirmed → `field_mismatches`；
///   * lifecycle `Matched`/`Failed` → 要求 PG `fill_lifecycle.status` 一致（缺失→`missing_in_pg`；
///     不一致→`field_mismatches`）；PG fills 存在该 trade → `field_mismatches`（非 confirmed 不得有真实 fill）；
///   * lifecycle `Confirmed` → 要求 PG lifecycle confirmed（缺失→missing）且 PG fills 12 字段全部一致
///     （缺失→missing；不一致→field_mismatches）；
///   * lifecycle 中无对应 WAL fact：仅允许最终 `Failed`（first-seen FAILED，缺失 PG lifecycle 行→missing）；
///     最终 `Matched`/`Confirmed` 缺 fact → `field_mismatches`（fail-closed 硬失败）；
///   * PG 有但 WAL/lifecycle 都没有的 fills / fill_lifecycle 行 → `extra_in_pg`（不得删除）。
///
/// 硬失败由 [`FillReconciliation::has_hard_failure`] 判定；`missing_in_pg` 仅告警，随后由
/// `project_with_lifecycle` 幂等补齐。
pub async fn reconcile_fill_completeness_with_lifecycle(
    repo: &FillProjectionRepo,
    report: &WalReplayReport,
    lifecycle: Option<&LifecycleWalReplayReport>,
    account_id: &str,
) -> Result<FillReconciliation, ProjectionError> {
    let Some(lifecycle) = lifecycle.filter(|lc| !lc.records.is_empty()) else {
        return reconcile_fill_completeness(repo, report, account_id).await;
    };

    let wal: Vec<&FillFact> = report
        .facts
        .iter()
        .filter(|f| f.account_id == account_id)
        .collect();
    let pg: Vec<ProjectedFill> = repo.load_account_fills(account_id).await?;
    let pg_lifecycle: HashMap<String, TradeStatus> =
        repo.load_account_lifecycle(account_id).await?;
    let lc_wal: BTreeMap<String, TradeStatus> = lifecycle
        .latest_statuses
        .iter()
        .filter(|((acct, _), _)| acct.as_str() == account_id)
        .map(|((_, trade_id), status)| (trade_id.clone(), *status))
        .collect();

    let mut wal_by_trade: BTreeMap<String, &FillFact> = BTreeMap::new();
    let mut pg_fill_by_trade: BTreeMap<String, &ProjectedFill> = BTreeMap::new();
    let mut groups: BTreeSet<String> = BTreeSet::new();
    for fact in &wal {
        wal_by_trade.insert(fact.trade_id.clone(), *fact);
        groups.insert(fact.token_id.clone());
    }
    for row in &pg {
        pg_fill_by_trade.insert(row.trade_id.clone(), row);
        groups.insert(row.token_id.clone());
    }

    let mut missing_in_pg = Vec::new();
    let mut extra_in_pg = Vec::new();
    let mut field_mismatches = Vec::new();

    // 1) WAL facts（按 lifecycle 最终状态或 legacy confirmed）
    for (trade_id, fact) in &wal_by_trade {
        let lc_status = lc_wal.get(trade_id).copied();
        let effective = lc_status.unwrap_or(TradeStatus::Confirmed);
        match effective {
            TradeStatus::Confirmed => {
                match pg_lifecycle.get(trade_id).copied() {
                    None => {
                        // 有 lifecycle 记录才要求 PG lifecycle 行；legacy facts 不要求。
                        if lc_status.is_some() {
                            missing_in_pg.push(format!("lifecycle:{trade_id}"));
                        }
                    }
                    Some(TradeStatus::Confirmed) => {}
                    Some(other) => field_mismatches.push(format!(
                        "trade_id={trade_id}: lifecycle PG={} WAL={}",
                        other.as_str(),
                        TradeStatus::Confirmed.as_str()
                    )),
                }
                match pg_fill_by_trade.get(trade_id) {
                    None => missing_in_pg.push(format!("{}/{}", fact.token_id, trade_id)),
                    Some(row) => {
                        let fields = fill_fact_row_mismatches(fact, row);
                        if !fields.is_empty() {
                            field_mismatches.push(format!(
                                "{}/{}: {}",
                                fact.token_id,
                                trade_id,
                                fields.join(",")
                            ));
                        }
                    }
                }
            }
            TradeStatus::Matched | TradeStatus::Failed => {
                match pg_lifecycle.get(trade_id).copied() {
                    None => missing_in_pg.push(format!("lifecycle:{trade_id}")),
                    Some(pg_status) if pg_status == effective => {}
                    Some(pg_status) => field_mismatches.push(format!(
                        "trade_id={trade_id}: lifecycle PG={} WAL={}",
                        pg_status.as_str(),
                        effective.as_str()
                    )),
                }
                if pg_fill_by_trade.contains_key(trade_id) {
                    field_mismatches.push(format!(
                        "{}/{}: 非 confirmed lifecycle={} 但 PG fills 存在",
                        fact.token_id,
                        trade_id,
                        effective.as_str()
                    ));
                }
            }
        }
    }

    // 2) lifecycle WAL 中无对应 WAL fact 的 key
    for (trade_id, status) in &lc_wal {
        if wal_by_trade.contains_key(trade_id) {
            continue;
        }
        match status {
            TradeStatus::Failed => {
                match pg_lifecycle.get(trade_id).copied() {
                    None => missing_in_pg.push(format!("lifecycle:{trade_id}")),
                    Some(TradeStatus::Failed) => {}
                    Some(other) => field_mismatches.push(format!(
                        "trade_id={trade_id}: lifecycle PG={} WAL={}",
                        other.as_str(),
                        TradeStatus::Failed.as_str()
                    )),
                }
                if pg_fill_by_trade.contains_key(trade_id) {
                    field_mismatches.push(format!(
                        "trade_id={trade_id}: lifecycle=failed 无 fact 但 PG fills 存在"
                    ));
                }
            }
            TradeStatus::Matched | TradeStatus::Confirmed => {
                field_mismatches.push(format!(
                    "trade_id={trade_id}: lifecycle={} 缺少对应 WAL FillFact（fail-closed）",
                    status.as_str()
                ));
            }
        }
    }

    // 3) PG 有但 WAL/lifecycle 都没有的行 → extra_in_pg（不得删除）
    for (trade_id, row) in &pg_fill_by_trade {
        if !wal_by_trade.contains_key(trade_id) && !lc_wal.contains_key(trade_id) {
            extra_in_pg.push(format!("{}/{}", row.token_id, trade_id));
        }
    }
    for trade_id in pg_lifecycle.keys() {
        if !wal_by_trade.contains_key(trade_id) && !lc_wal.contains_key(trade_id) {
            extra_in_pg.push(format!("lifecycle:{trade_id}"));
        }
    }

    Ok(FillReconciliation {
        groups: groups.len(),
        wal_facts: wal.len(),
        pg_fills: pg.len(),
        missing_in_pg,
        extra_in_pg,
        field_mismatches,
    })
}

/// 检查 pending（最终 lifecycle=Matched 且有 WAL FillFact）trade 是否超龄。
///
/// - 仅 `max_age_secs = Some(max)` 时检查；`age = now.saturating_sub(fact.filled_at)`；
/// - `age > max` → `Err(详细原因)`（fail-closed，不投影/不自动转正/不冲销）；
/// - 未超龄 / 非 Matched / 无 fact 的 lifecycle Matched（缺失事实由对账/投影 fail-closed）→ `Ok(())`。
fn check_pending_trade_age(
    report: &WalReplayReport,
    lifecycle: &LifecycleWalReplayReport,
    account_id: &str,
    max_age_secs: Option<u64>,
    now_secs: u64,
) -> Result<(), String> {
    let Some(max_age) = max_age_secs else {
        return Ok(());
    };
    for fact in &report.facts {
        if fact.account_id != account_id {
            continue;
        }
        let key = (fact.account_id.clone(), fact.trade_id.clone());
        let status = lifecycle
            .latest_statuses
            .get(&key)
            .copied()
            .unwrap_or(TradeStatus::Confirmed);
        if status == TradeStatus::Matched {
            let age = now_secs.saturating_sub(fact.filled_at);
            if age > max_age {
                return Err(format!(
                    "pending trade 超龄 trade_id={} age={}s > max={}s（fail-closed：不自动转正/不冲销）",
                    fact.trade_id, age, max_age
                ));
            }
        }
    }
    Ok(())
}

/// `FillFact` 不携带 source seq，无法精确切片“超出水位”的单条事实；因此当 WAL
/// 水位高于已投影水位时，对该组做全量幂等 `project()`（复杂度 O(账户事实数)）：
/// 已存在 fill 只校验不覆盖，仅新增缺失事实，重复启动 `inserted=0`。
pub async fn recover_fill_projection(
    repo: &FillProjectionRepo,
    report: &WalReplayReport,
    account_id: &str,
) -> (StepStatus, ProjectionReport) {
    let mut stats = ProjectionReport::default();
    let pre = match reconcile_fill_completeness(repo, report, account_id).await {
        Ok(r) => r,
        Err(e) => {
            return (
                StepStatus::Failed(format!("WAL↔PG 完整性检查失败（fail-closed）: {e}")),
                stats,
            )
        }
    };
    if pre.has_hard_failure() {
        return (
            StepStatus::Failed(format!(
                "WAL↔PG 完整性检查失败（fail-closed）: {}",
                pre.summary()
            )),
            stats,
        );
    }
    if !pre.missing_in_pg.is_empty() {
        // 任务要求：WAL 有、PG 无必须“检出 + 告警”，不得静默通过；
        // 告警后由下方幂等 project 补齐，post-check 再验证补齐结果。
        tracing::warn!(
            "fill completeness: WAL 有 {} 笔 PG 无（告警后投影补齐）: {:?}",
            pre.missing_in_pg.len(),
            pre.missing_in_pg
        );
    }
    if report.facts.is_empty() {
        // 空 WAL + 空 PG 才是干净；PG 有行时 pre.has_hard_failure 已拦截。
        return (StepStatus::Ok, stats);
    }
    if report.watermarks.is_empty() {
        return (
            StepStatus::Failed(
                "WAL 报告缺少 (account_id, token_id) 水位，无法判断投影进度".into(),
            ),
            stats,
        );
    }

    let mut keys: Vec<(String, String)> = report.watermarks.keys().cloned().collect();
    keys.sort();

    let mut advanced = 0usize;
    let mut skipped = 0usize;
    for (account_id, token_id) in keys {
        let Some(wm) = report
            .watermarks
            .get(&(account_id.clone(), token_id.clone()))
        else {
            continue;
        };
        let wal_seq = match i64::try_from(wm.last_seq) {
            Ok(v) => v,
            Err(_) => {
                return (
                    StepStatus::Failed(format!(
                        "WAL source seq 超出 i64: account={account_id} token={token_id} seq={}",
                        wm.last_seq
                    )),
                    stats,
                )
            }
        };
        let stored = match repo.load_ingest_watermark(&account_id, &token_id).await {
            Ok(v) => v.unwrap_or(0),
            Err(e) => {
                return (
                    StepStatus::Failed(format!("读取投影水位失败（fail-closed）: {e}")),
                    stats,
                )
            }
        };
        if stored >= wal_seq {
            skipped += 1;
            continue;
        }

        let facts: Vec<_> = report
            .facts
            .iter()
            .filter(|f| f.account_id == account_id && f.token_id == token_id)
            .cloned()
            .collect();
        if facts.is_empty() {
            return (
                StepStatus::Failed(format!(
                    "WAL 水位存在但无对应 facts（account={account_id} token={token_id} seq={}）",
                    wm.last_seq
                )),
                stats,
            );
        }

        match repo.project(&facts).await {
            Ok(r) => {
                stats.inserted += r.inserted;
                stats.idempotent += r.idempotent;
                stats.orders_touched += r.orders_touched;
            }
            Err(e) => {
                return (
                    StepStatus::Failed(format!(
                        "WAL 投影失败（fail-closed，不自动修复）account={account_id} token={token_id}: {e}"
                    )),
                    stats,
                )
            }
        }

        if let Err(e) = repo
            .advance_ingest_watermark(&account_id, &token_id, wm.last_seq, &wm.last_trade_id)
            .await
        {
            return (
                StepStatus::Failed(format!("推进投影水位失败（fail-closed）: {e}")),
                stats,
            );
        }
        advanced += 1;
    }

    let post = match reconcile_fill_completeness(repo, report, account_id).await {
        Ok(r) => r,
        Err(e) => {
            return (
                StepStatus::Failed(format!("WAL↔PG 完整性复查失败（fail-closed）: {e}")),
                stats,
            )
        }
    };
    if post.has_hard_failure() || !post.missing_in_pg.is_empty() {
        return (
            StepStatus::Failed(format!(
                "WAL↔PG 完整性复查未闭合（fail-closed）: {}",
                post.summary()
            )),
            stats,
        );
    }

    tracing::info!(
        "fill_projection_recovery: groups={}, advanced={}, skipped={}, inserted={}, idempotent={}",
        report.watermarks.len(),
        advanced,
        skipped,
        stats.inserted,
        stats.idempotent
    );
    (StepStatus::Ok, stats)
}

/// NEX-003 Stage 2C-2：含生命周期 WAL 的 fill 投影恢复。
///
/// - `lifecycle` 为 `None` 或 `records` 为空 → 委托旧 [`recover_fill_projection`]（legacy 兼容）；
/// - 否则：
///   1. **pending 超龄检查（投影前 fail-closed）**：最终 lifecycle=`Matched` 的 fact，
///      `age = now - filled_at`；`age > max`（`Some(max)`）→ `StepStatus::Failed`，不投影/不自动转正/不冲销；
///   2. pre 对账用 [`reconcile_fill_completeness_with_lifecycle`]：硬失败 → Failed；missing → warn 后补齐；
///   3. 总是调用 `repo.project_with_lifecycle(&account_facts, &account_lifecycle)`（Confirm/Failed
///      可能只新增 lifecycle 记录而不改变 FillWal seq，不能依赖旧 fill 水位跳过）；
///   4. 若 report 带该账户 per-token 水位则推进 `fill_ingest_state`（保持既有水位语义）；
///   5. post 对账用 [`reconcile_fill_completeness_with_lifecycle`]；硬失败或 missing 非空 → Failed。
pub async fn recover_fill_projection_with_lifecycle(
    repo: &FillProjectionRepo,
    report: &WalReplayReport,
    lifecycle: Option<&LifecycleWalReplayReport>,
    account_id: &str,
    pending_max_age_secs: Option<u64>,
    now_secs: u64,
) -> (StepStatus, ProjectionReport) {
    let Some(lifecycle) = lifecycle.filter(|lc| !lc.records.is_empty()) else {
        return recover_fill_projection(repo, report, account_id).await;
    };
    let mut stats = ProjectionReport::default();

    // 1) pending 超龄检查（在投影前 fail-closed）
    if let Err(detail) =
        check_pending_trade_age(report, lifecycle, account_id, pending_max_age_secs, now_secs)
    {
        tracing::error!("fill_projection_recovery(lifecycle): {detail}（FAIL-CLOSED）");
        return (StepStatus::Failed(detail), stats);
    }

    // 2) pre reconcile（含 lifecycle/status）
    let pre = match reconcile_fill_completeness_with_lifecycle(
        repo,
        report,
        Some(lifecycle),
        account_id,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StepStatus::Failed(format!(
                    "WAL↔PG 生命周期完整性检查失败（fail-closed）: {e}"
                )),
                stats,
            )
        }
    };
    if pre.has_hard_failure() {
        return (
            StepStatus::Failed(format!(
                "WAL↔PG 生命周期完整性检查失败（fail-closed）: {}",
                pre.summary()
            )),
            stats,
        );
    }
    if !pre.missing_in_pg.is_empty() {
        tracing::warn!(
            "fill completeness(lifecycle): WAL/lifecycle 有 {} 项 PG 无（告警后投影补齐）: {:?}",
            pre.missing_in_pg.len(),
            pre.missing_in_pg
        );
    }

    // 3) 投影：总是执行（lifecycle Confirm/Failed 可能不改变 FillWal facts/seq）
    let account_facts: Vec<FillFact> = report
        .facts
        .iter()
        .filter(|f| f.account_id == account_id)
        .cloned()
        .collect();
    let account_lifecycle: Vec<TradeLifecycleFact> = lifecycle
        .records
        .iter()
        .filter(|r| r.account_id == account_id)
        .cloned()
        .collect();
    match repo
        .project_with_lifecycle(&account_facts, &account_lifecycle)
        .await
    {
        Ok(r) => {
            stats.inserted += r.inserted;
            stats.idempotent += r.idempotent;
            stats.orders_touched += r.orders_touched;
        }
        Err(e) => {
            return (
                StepStatus::Failed(format!(
                    "WAL 生命周期投影失败（fail-closed，不自动修复）account={account_id}: {e}"
                )),
                stats,
            )
        }
    }

    // 4) 推进该账户 per-token 水位（report 携带水位时；保持既有 fill_ingest_state 语义）
    let mut wm_keys: Vec<(String, String)> = report
        .watermarks
        .keys()
        .filter(|(acct, _)| acct == account_id)
        .cloned()
        .collect();
    wm_keys.sort();
    for (acct, token) in wm_keys {
        let Some(wm) = report.watermarks.get(&(acct.clone(), token.clone())) else {
            continue;
        };
        if let Err(e) = repo
            .advance_ingest_watermark(&acct, &token, wm.last_seq, &wm.last_trade_id)
            .await
        {
            return (
                StepStatus::Failed(format!("推进投影水位失败（fail-closed）: {e}")),
                stats,
            );
        }
    }

    // 5) post reconcile
    let post = match reconcile_fill_completeness_with_lifecycle(
        repo,
        report,
        Some(lifecycle),
        account_id,
    )
    .await
    {
        Ok(r) => r,
        Err(e) => {
            return (
                StepStatus::Failed(format!(
                    "WAL↔PG 生命周期完整性复查失败（fail-closed）: {e}"
                )),
                stats,
            )
        }
    };
    if post.has_hard_failure() || !post.missing_in_pg.is_empty() {
        return (
            StepStatus::Failed(format!(
                "WAL↔PG 生命周期完整性复查未闭合（fail-closed）: {}",
                post.summary()
            )),
            stats,
        );
    }

    tracing::info!(
        "fill_projection_recovery(lifecycle): account={}, wal_facts={}, pg_fills={}, inserted={}, idempotent={}",
        account_id,
        account_facts.len(),
        post.pg_fills,
        stats.inserted,
        stats.idempotent
    );
    (StepStatus::Ok, stats)
}

/// T-22-02：从 `accounting_effects` 重建 UTC 当日 PnL。
///
/// 同时校验 `settlements.status='ACCOUNTED'` 必须有对应 effect；缺失 → fail-closed，
/// 绝不补建。`daily_pnl` 即使一致性失败也会返回已知汇总，供调用方记录/喂入。
pub async fn recover_runtime_pnl(
    repo: &SettlementRepo,
    account_id: &str,
) -> (StepStatus, Option<f64>) {
    let (missing_total, missing_sample) =
        match repo.accounted_settlements_missing_effects(account_id).await {
            Ok(v) => v,
            Err(e) => {
                return (
                    StepStatus::Failed(format!(
                        "ACCOUNTED 结算一致性检查失败（fail-closed）: {e}"
                    )),
                    None,
                )
            }
        };
    let utc_day = Utc::now().format("%Y-%m-%d").to_string();
    let total = match repo.daily_pnl_utc(account_id, &utc_day).await {
        Ok(v) => v,
        Err(e) => {
            return (
                StepStatus::Failed(format!("runtime PnL 重建失败（fail-closed）: {e}")),
                None,
            )
        }
    };

    if missing_total > 0 {
        return (
            StepStatus::Failed(format!(
                "账务不确定：{missing_total} 笔 ACCOUNTED settlement 缺 accounting_effects（禁止自动补建），样本: {}",
                missing_sample.join(", ")
            )),
            Some(total),
        );
    }

    tracing::info!(
        "runtime_pnl_recovery: account={account_id}, utc_day={utc_day}, daily_pnl={total:.6}"
    );
    (StepStatus::Ok, Some(total))
}

/// T-22-03：只扫描并报告到期未完成 settlement；启动路径不发起任何重试。
pub async fn recover_settlement(repo: &SettlementRepo, account_id: &str) -> StepStatus {
    match repo.due_unfinished_settlements(account_id).await {
        Ok((0, _)) => StepStatus::Ok,
        Ok((total, sample)) => StepStatus::Failed(format!(
            "存在 {total} 笔到期未完成 settlement（PENDING/RETRYABLE；启动路径不自动重试），样本: {}",
            sample.join(", ")
        )),
        Err(e) => StepStatus::Failed(format!(
            "未完成 settlement 扫描失败（fail-closed）: {e}"
        )),
    }
}

/// 打开 WAL → 全量 replay + 校验 → 返回可挂载实例。
///
/// 失败必须由调用方阻止 READY；不得以空 WAL 或内存模式替代。
pub fn open_and_replay_fill_wal(path: impl AsRef<Path>) -> Result<WalBootstrap, StartupError> {
    let path = path.as_ref();
    let wal = FillWal::open(path).map_err(|e| {
        StartupError::WalUnavailable(format!("打开/校验失败 {}: {e}", path.display()))
    })?;
    let report = wal.replay_all().map_err(|e| {
        StartupError::WalUnavailable(format!("replay 失败 {}: {e}", path.display()))
    })?;
    Ok(WalBootstrap {
        wal: Arc::new(wal),
        report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fast::fill_wal::{FillFact, TokenIngestWatermark};
    use crate::fast::pg_test_support::ensure_schema;
    use crate::fast::risk_engine::{RiskConfig, RiskEngine};

    fn steps_ok() -> Vec<RecoveryStep> {
        vec![
            RecoveryStep::ok("fill_wal_replay"),
            RecoveryStep::ok("fill_projection_recovery"),
            RecoveryStep::ok("runtime_pnl_recovery"),
            RecoveryStep::ok("settlement_recovery"),
            RecoveryStep::ok("state_sync"),
        ]
    }

    fn prod_input() -> StartupInputs {
        StartupInputs {
            env: DeploymentEnv::Production,
            db_url_configured: true,
            repository_ready: true,
            gate_state_readable: true,
            halted: false,
            steps: steps_ok(),
        }
    }

    fn early_ok() -> EarlyStartupInputs {
        EarlyStartupInputs {
            env: DeploymentEnv::Production,
            db_url_configured: true,
            repository_ready: true,
            gate_state_readable: true,
        }
    }

    #[test]
    fn default_env_is_production() {
        assert_eq!(
            DeploymentEnv::parse(None).unwrap(),
            DeploymentEnv::Production
        );
        assert_eq!(
            DeploymentEnv::parse(Some("  ")).unwrap(),
            DeploymentEnv::Production
        );
        assert!(DeploymentEnv::parse(None).unwrap().is_production());
    }

    #[test]
    fn invalid_env_is_rejected() {
        assert!(matches!(
            DeploymentEnv::parse(Some("prod-ish")),
            Err(StartupError::InvalidEnvironment(_))
        ));
    }

    #[test]
    fn production_all_steps_ok_passes() {
        assert_eq!(evaluate_startup(&prod_input()), Ok(()));
    }

    #[test]
    fn production_without_db_blocks() {
        let mut i = prod_input();
        i.db_url_configured = false;
        assert_eq!(evaluate_startup(&i), Err(StartupError::MissingDatabaseUrl));
    }

    #[test]
    fn production_repo_unavailable_blocks() {
        let mut i = prod_input();
        i.repository_ready = false;
        assert!(matches!(
            evaluate_startup(&i),
            Err(StartupError::RepositoryUnavailable(_))
        ));
    }

    #[test]
    fn production_gate_state_unreadable_blocks() {
        let mut i = prod_input();
        i.gate_state_readable = false;
        assert!(matches!(
            evaluate_startup(&i),
            Err(StartupError::GateStateUnreadable(_))
        ));
    }

    // ── P1-05：Early Gate 与 Recovery Gate 分离 ──────────────────────────

    #[test]
    fn early_gate_passes_without_recovery_steps() {
        // Early Gate 不接收 steps；基础设施正常即通过（不代表 READY）。
        assert_eq!(evaluate_early_startup(&early_ok()), Ok(()));

        // Recovery Gate 仍然拒绝：步骤缺失 / 恢复未执行。
        let mut recovery = prod_input();
        recovery.steps.clear();
        assert!(matches!(
            evaluate_startup(&recovery),
            Err(StartupError::RecoveryIncomplete { .. })
        ));
    }

    #[test]
    fn early_gate_rejects_missing_infrastructure() {
        let mut no_db = early_ok();
        no_db.db_url_configured = false;
        assert_eq!(
            evaluate_early_startup(&no_db),
            Err(StartupError::MissingDatabaseUrl)
        );

        let mut no_repo = early_ok();
        no_repo.repository_ready = false;
        assert!(matches!(
            evaluate_early_startup(&no_repo),
            Err(StartupError::RepositoryUnavailable(_))
        ));

        let mut no_gate = early_ok();
        no_gate.gate_state_readable = false;
        assert!(matches!(
            evaluate_early_startup(&no_gate),
            Err(StartupError::GateStateUnreadable(_))
        ));
    }

    #[test]
    fn early_gate_does_not_apply_to_paper_or_test() {
        for env in [DeploymentEnv::Paper, DeploymentEnv::Test] {
            let i = EarlyStartupInputs {
                env,
                db_url_configured: false,
                repository_ready: false,
                gate_state_readable: false,
            };
            assert_eq!(evaluate_early_startup(&i), Ok(()));
        }
    }

    #[test]
    fn active_persisted_halt_blocks_recovery_gate() {
        let mut i = prod_input();
        i.halted = true;
        match evaluate_startup(&i) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(
                    blockers.iter().any(|b| b.contains("halt_active")),
                    "blockers={blockers:?}"
                );
            }
            other => panic!("持久化 Halt 必须阻止 READY，实际 {other:?}"),
        }
    }

    #[test]
    fn production_failed_step_blocks_with_name() {
        let mut i = prod_input();
        i.steps[0] = RecoveryStep::failed("fill_wal_replay", "checksum mismatch");
        match evaluate_startup(&i) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers[0].contains("fill_wal_replay: failed"));
                assert!(blockers[0].contains("checksum mismatch"));
            }
            other => panic!("expected RecoveryIncomplete, got {other:?}"),
        }
    }

    #[test]
    fn production_unavailable_step_blocks() {
        let mut i = prod_input();
        i.steps[3] = RecoveryStep::unavailable("settlement_recovery", "not implemented");
        match evaluate_startup(&i) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers[0].contains("settlement_recovery: unavailable"));
            }
            other => panic!("expected RecoveryIncomplete, got {other:?}"),
        }
    }

    #[test]
    fn recovery_steps_are_wired_and_fail_closed() {
        // T-22：三项 recovery 已接线；全 Ok 时 production 不应再因 Unavailable 被拒。
        let ok_steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            StepStatus::Ok,
            StepStatus::Ok,
            StepStatus::Ok,
        );
        assert!(
            ok_steps
                .iter()
                .all(|s| !matches!(s.status, StepStatus::Unavailable(_))),
            "T-22 后 recovery_steps 不得再产生 Unavailable: {ok_steps:?}"
        );
        let ok = StartupInputs {
            env: DeploymentEnv::Production,
            db_url_configured: true,
            repository_ready: true,
            gate_state_readable: true,
            halted: false,
            steps: ok_steps,
        };
        assert_eq!(evaluate_startup(&ok), Ok(()));

        // 三项任一 Failed → production 必须拒绝 READY。
        let failed_steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            StepStatus::Failed("projection conflict".into()),
            StepStatus::Failed("accounted missing effect".into()),
            StepStatus::Failed("pending settlement".into()),
        );
        let blocked = StartupInputs {
            steps: failed_steps,
            ..ok
        };
        match evaluate_startup(&blocked) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("fill_projection_recovery: failed")));
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("runtime_pnl_recovery: failed")));
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("settlement_recovery: failed")));
            }
            other => panic!("production 必须 fail-closed，实际 {other:?}"),
        }
    }

    #[test]
    fn required_steps_must_be_complete() {
        // 空 steps → 全部缺失，production 拒绝
        let mut i = prod_input();
        i.steps.clear();
        match evaluate_startup(&i) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert_eq!(blockers.len(), REQUIRED_STEPS.len());
                assert!(blockers.iter().all(|b| b.contains("必需步骤缺失")));
            }
            other => panic!("空 steps 必须拒绝，实际 {other:?}"),
        }

        // 缺少任意必需步骤 → 拒绝
        for name in REQUIRED_STEPS {
            let mut missing = prod_input();
            missing.steps.retain(|s| s.name != name);
            assert!(evaluate_startup(&missing).is_err(), "缺少 {name} 必须拒绝");
        }
    }

    #[test]
    fn duplicate_or_unknown_steps_are_rejected() {
        let mut dup = prod_input();
        dup.steps.push(RecoveryStep::ok("fill_wal_replay"));
        assert!(matches!(
            evaluate_startup(&dup),
            Err(StartupError::InvalidSteps { .. })
        ));

        let mut unknown = prod_input();
        unknown.steps.push(RecoveryStep::ok("made_up_step"));
        assert!(matches!(
            evaluate_startup(&unknown),
            Err(StartupError::InvalidSteps { .. })
        ));
    }

    #[test]
    fn paper_and_test_are_not_forced() {
        for env in [DeploymentEnv::Paper, DeploymentEnv::Test] {
            let i = StartupInputs {
                env,
                db_url_configured: false,
                repository_ready: false,
                gate_state_readable: false,
                halted: false,
                steps: recovery_steps(
                    false,
                    "not in sync",
                    StepStatus::Ok,
                    StepStatus::Ok,
                    StepStatus::Ok,
                    StepStatus::Ok,
                ),
            };
            assert_eq!(evaluate_startup(&i), Ok(()), "{env:?} 不应被生产门禁阻断");
        }
    }

    // ── P0-02：WAL 装配 ──────────────────────────────────────────────────

    fn tmp_wal_path(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("p3-wal-{tag}-{}-{nanos}.wal", std::process::id()))
    }

    fn wal_fact(trade_id: &str) -> crate::fast::fill_wal::FillFact {
        crate::fast::fill_wal::FillFact {
            account_id: "acct".into(),
            trade_id: trade_id.into(),
            exchange_order_id: format!("ex-{trade_id}"),
            client_order_id: Some("cli".into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok".into(),
            side: "BUY".into(),
            limit_price: 0.5,
            filled_price: 0.5,
            size: 1.0,
            fee: 0.0,
            fee_rate_bps: None,
            filled_at: 1_700_000_000,
        }
    }

    fn remote_trade(trade_id: &str) -> RemoteTrade {
        RemoteTrade {
            id: trade_id.into(),
            taker_order_id: format!("ex-{trade_id}"),
            maker_order_id: String::new(),
            side: "BUY".into(),
            price: serde_json::json!("0.5"),
            size: serde_json::json!("1.0"),
            asset_id: "tok".into(),
            // NEX-003 Stage 2A：RemoteTrade 新增 status 字段（测试构造最小适配）。
            status: "MATCHED".into(),
        }
    }

    struct MockProvider {
        result: Result<Vec<RemoteTrade>, String>,
    }

    impl ExchangeTradesProvider for MockProvider {
        fn fetch_trades(
            &self,
            _account_id: &str,
            _token_id: &str,
        ) -> Result<ExchangeTrades, String> {
            match &self.result {
                Ok(trades) => Ok(ExchangeTrades {
                    trades: trades.clone(),
                    history_complete: true,
                }),
                Err(err) => Err(err.clone()),
            }
        }
    }

    #[test]
    fn completeness_complete_gap_and_unknown() {
        let path = tmp_wal_path("completeness");
        {
            let wal = FillWal::open(&path).unwrap();
            wal.append_fill(&wal_fact("tr-1")).unwrap();
        }
        let report = open_and_replay_fill_wal(&path).unwrap().report;

        let complete = reconcile_wal_completeness(
            &report,
            &MockProvider {
                result: Ok(vec![remote_trade("tr-1")]),
            },
        );
        assert_eq!(complete.groups, 1);
        assert_eq!(complete.complete, 1);
        assert_eq!(complete.status(), StepStatus::Ok);

        let gap = reconcile_wal_completeness(
            &report,
            &MockProvider {
                result: Ok(vec![remote_trade("tr-1"), remote_trade("tr-missing")]),
            },
        );
        assert_eq!(gap.complete, 0);
        assert!(matches!(gap.status(), StepStatus::Failed(_)));
        assert!(
            gap.failures.iter().any(|r| r.contains("tr-missing")),
            "{:?}",
            gap.failures
        );

        let unknown = reconcile_wal_completeness(
            &report,
            &MockProvider {
                result: Err("401 unauthorized".into()),
            },
        );
        assert!(matches!(unknown.status(), StepStatus::Failed(_)));
        assert!(
            unknown.failures.iter().any(|r| r.contains("401")),
            "{:?}",
            unknown.failures
        );

        let empty = reconcile_wal_completeness(
            &WalReplayReport::default(),
            &MockProvider {
                result: Ok(vec![]),
            },
        );
        assert_eq!(empty.groups, 0);
        assert_eq!(empty.status(), StepStatus::Ok);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wal_bootstrap_replays_existing_facts() {
        let path = tmp_wal_path("replay");
        {
            let wal = FillWal::open(&path).unwrap();
            wal.append_fill(&wal_fact("tr-1")).unwrap();
            wal.append_fill(&wal_fact("tr-2")).unwrap();
        }
        let boot = open_and_replay_fill_wal(&path).expect("replay 应成功");
        assert_eq!(boot.report.facts.len(), 2);
        assert_eq!(boot.wal.path(), path.as_path());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wal_bootstrap_rejects_corrupt_file() {
        let path = tmp_wal_path("corrupt");
        std::fs::write(&path, b"this-is-not-a-wal-record\n").unwrap();
        let err = match open_and_replay_fill_wal(&path) {
            Ok(_) => panic!("损坏 WAL 必须拒绝"),
            Err(e) => e,
        };
        assert!(matches!(err, StartupError::WalUnavailable(_)), "{err}");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wal_bootstrap_rejects_corrupt_archive() {
        let path = tmp_wal_path("archive");
        {
            let wal = FillWal::open(&path).unwrap();
            wal.append_fill(&wal_fact("tr-archive")).unwrap();
        }
        let archive = crate::fast::fill_wal::archive_path(&path, 1);
        std::fs::write(&archive, b"corrupt-archive\n").unwrap();

        match open_and_replay_fill_wal(&path) {
            Ok(_) => panic!("任一存档损坏必须整体失败（不得部分成功）"),
            Err(e) => assert!(matches!(e, StartupError::WalUnavailable(_)), "{e}"),
        }
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&archive);
    }

    #[test]
    fn wal_bootstrap_creates_missing_parent_dir() {
        let dir = std::env::temp_dir().join(format!(
            "p3-wal-dir-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let path = dir.join("nested").join("fills.wal");
        let boot = open_and_replay_fill_wal(&path).expect("应自动创建目录");
        assert!(boot.report.facts.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn t21_pg_projection_matches_wal_facts_and_conflicts() {
        use crate::fast::fill_projection::{FillProjectionRepo, ProjectionError};
        use crate::fast::fill_records::FillLedger;
        use crate::fast::pg_test_support::ensure_schema;
        use crate::fast::settlement_repo::SettlementRepo;

        // T-21 硬要求：PG 测试不得静默 skip；无 env 直接失败。
        let dsn = std::env::var("TRADING_DATABASE_URL")
            .expect("PG 环境缺失：TRADING_DATABASE_URL 未设置（T-21 禁止静默 skip）");
        let settlement = SettlementRepo::from_conn_str(&dsn, 4).expect("build settlement pool");
        ensure_schema(settlement.pool()).await;
        let repo = FillProjectionRepo::from_conn_str(&dsn, 4).expect("build projection repo");

        let fact = wal_fact("tr-pg-1");
        let ledger = FillLedger::new();
        ledger
            .rebuild_from_wal_facts(&[fact.clone()])
            .expect("rebuild ledger from WAL");
        ledger
            .verify_matches_wal(&[fact.clone()])
            .expect("WAL facts 与 Ledger 集合一致");

        let report = repo.project(&[fact.clone()]).await.expect("project WAL facts");
        assert_eq!(report.inserted, 1, "首次投影应插入 1 笔");

        let mut conflict = fact;
        conflict.filled_price = 0.7;
        conflict.limit_price = 0.7;
        let err = repo
            .project(&[conflict])
            .await
            .expect_err("同 trade_id 不同价格必须 Conflict");
        assert!(
            matches!(err, ProjectionError::ConflictingFill { .. }),
            "expected ConflictingFill, got {err:?}"
        );
    }

    // ========================================================================
    // T-22 / MT-P3-04：启动恢复三项（fill_projection / runtime_pnl / settlement）
    // ========================================================================

    async fn t22_setup() -> (SettlementRepo, FillProjectionRepo) {
        let dsn = crate::fast::pg_test_support::dsn()
            .expect("PG 环境缺失：TRADING_DATABASE_URL 未设置");
        let settlement = SettlementRepo::from_conn_str(&dsn, 4).expect("build settlement pool");
        ensure_schema(settlement.pool()).await;
        let projection =
            FillProjectionRepo::from_conn_str(&dsn, 4).expect("build projection pool");
        (settlement, projection)
    }

    fn t22_fact(account: &str, token: &str, trade_id: &str, price: f64) -> FillFact {
        FillFact {
            account_id: account.into(),
            trade_id: trade_id.into(),
            exchange_order_id: format!("ex-{trade_id}"),
            client_order_id: Some(format!("cli-{trade_id}")),
            direction: Some("BUY_YES".into()),
            token_id: token.into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size: 10.0,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_000,
        }
    }

    fn t22_wal_report(facts: Vec<FillFact>, last_seq: u64) -> WalReplayReport {
        let mut report = WalReplayReport::default();
        let mut watermarks: std::collections::HashMap<(String, String), TokenIngestWatermark> =
            std::collections::HashMap::new();
        for f in &facts {
            let entry = watermarks
                .entry((f.account_id.clone(), f.token_id.clone()))
                .or_insert_with(|| TokenIngestWatermark {
                    account_id: f.account_id.clone(),
                    token_id: f.token_id.clone(),
                    last_seq,
                    last_trade_id: f.trade_id.clone(),
                    last_filled_at: f.filled_at,
                    unique_trades: 0,
                });
            entry.unique_trades += 1;
            entry.last_trade_id = f.trade_id.clone();
        }
        report.facts = facts;
        report.watermarks = watermarks;
        report
    }

    fn t22_gate(steps: Vec<RecoveryStep>) -> StartupInputs {
        StartupInputs {
            env: DeploymentEnv::Production,
            db_url_configured: true,
            repository_ready: true,
            gate_state_readable: true,
            halted: false,
            steps,
        }
    }

    /// 场景 1：三项 recovery 全绿 → production 可进入 READY 判定。
    #[tokio::test]
    async fn t22_all_recovery_green_allows_ready() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-green";
        let wal = WalReplayReport::default();
        let input = StartupRecoveryInput {
            wal_report: Some(&wal),
            projection_repo: Some(&projection),
            settlement_repo: Some(&settlement),
            account_id: account,
        };
        let r = run_startup_recovery(&input).await;
        assert_eq!(r.fill_projection, StepStatus::Ok, "{:?}", r.fill_projection);
        assert_eq!(r.runtime_pnl, StepStatus::Ok, "{:?}", r.runtime_pnl);
        assert_eq!(r.settlement, StepStatus::Ok, "{:?}", r.settlement);
        assert_eq!(r.daily_pnl, Some(0.0));

        let steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            r.fill_projection,
            r.runtime_pnl,
            r.settlement,
        );
        assert_eq!(evaluate_startup(&t22_gate(steps)), Ok(()));
    }

    /// 场景 2：WAL 有未投影 facts → 投影执行 + 水位推进 + 重启幂等。
    #[tokio::test]
    async fn t22_unprojected_wal_facts_are_projected_and_watermark_advanced() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22-proj";
        let token = "tok-t22-proj";
        let fact = t22_fact(account, token, "tr-t22-proj-1", 0.5);
        let report = t22_wal_report(vec![fact.clone()], 42);

        let (status, stats) = recover_fill_projection(&projection, &report, account).await;
        assert_eq!(status, StepStatus::Ok, "{status:?}");
        assert_eq!(stats.inserted, 1, "首次恢复应补投影 1 笔");
        assert_eq!(
            projection
                .load_ingest_watermark(account, token)
                .await
                .unwrap(),
            Some(42),
            "投影成功后必须推进水位"
        );

        // 重启幂等：同一事实再次恢复只做幂等校验，不重复插入；水位单调前进。
        let report2 = t22_wal_report(vec![fact], 43);
        let (status2, stats2) = recover_fill_projection(&projection, &report2, account).await;
        assert_eq!(status2, StepStatus::Ok, "{status2:?}");
        assert_eq!(stats2.inserted, 0);
        assert_eq!(stats2.idempotent, 1);
        assert_eq!(
            projection
                .load_ingest_watermark(account, token)
                .await
                .unwrap(),
            Some(43)
        );
    }

    /// 场景 3：投影冲突（ProjectionError）→ production Halt / 拒绝 READY。
    #[tokio::test]
    async fn t22_projection_conflict_fails_closed() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22-conflict";
        let token = "tok-t22-conflict";
        projection
            .project(&[t22_fact(account, token, "tr-t22-conflict-1", 0.5)])
            .await
            .expect("seed projection");

        let report = t22_wal_report(vec![t22_fact(account, token, "tr-t22-conflict-1", 0.7)], 7);
        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        match &status {
            StepStatus::Failed(e) => assert!(
                e.contains("完整性检查失败") || e.contains("投影失败"),
                "{e}"
            ),
            other => panic!("投影冲突必须 fail-closed，实际 {other:?}"),
        }

        let steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            status,
            StepStatus::Ok,
            StepStatus::Ok,
        );
        match evaluate_startup(&t22_gate(steps)) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("fill_projection_recovery: failed")));
            }
            other => panic!("投影冲突必须阻止 READY，实际 {other:?}"),
        }
    }

    /// T-22 扩展：WAL↔PG 双向完整性（缺失告警 / 多余+字段不符硬失败）。
    #[tokio::test]
    async fn t22_fill_completeness_detects_missing_extra_and_mismatch() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-completeness";
        let token = "tok-t22-completeness";
        let f1 = t22_fact(account, token, "tr-t22-c-1", 0.5);
        let report = t22_wal_report(vec![f1.clone()], 1);

        // WAL 有、PG 无 → 缺失，但不是硬失败（告警后投影补齐）。
        let pre = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert_eq!(pre.missing_in_pg, vec![format!("{token}/tr-t22-c-1")]);
        assert!(!pre.has_hard_failure());

        projection.project(&[f1.clone()]).await.unwrap();
        let clean = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(clean.missing_in_pg.is_empty());
        assert!(clean.extra_in_pg.is_empty());
        assert!(clean.field_mismatches.is_empty());

        // PG 有、WAL 无 → 多余，硬失败；不得自动删除。
        let extra = t22_fact(account, token, "tr-t22-c-2", 0.6);
        projection.project(&[extra]).await.unwrap();
        let with_extra = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert_eq!(with_extra.extra_in_pg, vec![format!("{token}/tr-t22-c-2")]);
        assert!(with_extra.has_hard_failure());

        // 笔数一致但金额不符 → 字段硬失败；保留 PG 原值，不覆盖。
        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "UPDATE fills SET filled_price = 0.9
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-c-1"],
            )
            .await
            .unwrap();
        let with_mismatch = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(with_mismatch
            .field_mismatches
            .iter()
            .any(|m| m.contains("tr-t22-c-1") && m.contains("filled_price")));
        assert!(with_mismatch.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
        assert_eq!(
            projection.load_account_fills(account).await.unwrap().len(),
            2,
            "硬失败时不得删除 PG 多余行"
        );
    }

    /// P2-1 用例 1：`filled_at` 偏移 1 秒 → `field_mismatches` 含 `filled_at`，状态 `Failed`，PG 原值不被覆盖。
    #[tokio::test]
    async fn t22_fill_completeness_detects_filled_at_mismatch_1s() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-filled-at-mismatch";
        let token = "tok-t22-filled-at-mismatch";
        let f1 = t22_fact(account, token, "tr-t22-fa-1s", 0.5);
        let report = t22_wal_report(vec![f1.clone()], 1);
        projection.project(&[f1]).await.unwrap();

        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "UPDATE fills SET filled_at = filled_at + INTERVAL '1 second'
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-fa-1s"],
            )
            .await
            .unwrap();

        let rec = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec.field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-fa-1s") && m.contains("filled_at")),
            "mismatches={:?}",
            rec.field_mismatches
        );
        assert!(rec.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
        let rows = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].filled_at, 1_700_000_001,
            "PG 原值（+1s）必须保留，不得被覆盖"
        );
    }

    /// P2-1 用例 2：`limit_price` 不符（含改值与 NULL）→ `field_mismatches` 含 `limit_price`，状态 `Failed`，PG 原值不被覆盖。
    #[tokio::test]
    async fn t22_fill_completeness_detects_limit_price_mismatch_and_null() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-limit-price-mismatch";
        let token = "tok-t22-limit-price-mismatch";
        let f1 = t22_fact(account, token, "tr-t22-lp-1", 0.5);
        let report = t22_wal_report(vec![f1.clone()], 1);
        projection.project(&[f1]).await.unwrap();

        let client = settlement.pool().get().await.unwrap();
        // (a) 改值 0.75
        client
            .execute(
                "UPDATE fills SET limit_price = 0.75
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-lp-1"],
            )
            .await
            .unwrap();

        let rec = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec.field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-lp-1") && m.contains("limit_price")),
            "mismatches={:?}",
            rec.field_mismatches
        );
        assert!(rec.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
        let rows = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].limit_price.as_deref(),
            Some("0.750000"),
            "PG 原值不得被覆盖"
        );

        // (b) PG 为 NULL 而 WAL 有值 → 同样必须记不符，不得当作未设置跳过
        client
            .execute(
                "UPDATE fills SET limit_price = NULL
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-lp-1"],
            )
            .await
            .unwrap();
        let rec_null = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec_null
                .field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-lp-1") && m.contains("limit_price")),
            "NULL limit_price 必须检出: {:?}",
            rec_null.field_mismatches
        );
        let (status_null, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status_null, StepStatus::Failed(_)), "{status_null:?}");
        let rows_null = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows_null[0].limit_price, None, "PG NULL 原值不得被覆盖");
    }

    /// P2-1 用例 3（边界）：`filled_at` 在容差内（同秒内相邻精度位 +500000 微秒）→ 不得误报，恢复正常通过。
    #[tokio::test]
    async fn t22_fill_completeness_tolerates_subsecond_filled_at_within_same_second() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-filled-at-subsec";
        let token = "tok-t22-filled-at-subsec";
        let f1 = t22_fact(account, token, "tr-t22-fa-subsec", 0.5);
        let report = t22_wal_report(vec![f1.clone()], 1);
        projection.project(&[f1]).await.unwrap();

        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "UPDATE fills SET filled_at = filled_at + INTERVAL '999999 microseconds'
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-fa-subsec"],
            )
            .await
            .unwrap();

        let rec = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec.field_mismatches.is_empty(),
            "同秒内微秒级偏移在秒级容差内不得误报: {:?}",
            rec.field_mismatches
        );
        assert!(!rec.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert_eq!(status, StepStatus::Ok, "{status:?}");
    }

    /// P2-2 用例 1：`fee_rate_bps` 值不符（含值不等、Some vs NULL、None vs Some）→ `field_mismatches` 含 `fee_rate_bps`，状态 `Failed`，PG 原值不被覆盖。
    #[tokio::test]
    async fn t22_fill_completeness_detects_fee_rate_bps_mismatch() {
        let (settlement, projection) = t22_setup().await;
        let account = "acct-t22-fee-rate-mismatch";
        let token = "tok-t22-fee-rate-mismatch";
        let mut f1 = t22_fact(account, token, "tr-t22-fr-1", 0.5);
        f1.fee_rate_bps = Some(10);
        let report = t22_wal_report(vec![f1.clone()], 1);
        projection.project(&[f1.clone()]).await.unwrap();

        let client = settlement.pool().get().await.unwrap();
        // (a) 值不等：WAL Some(10) vs PG 25.0000
        client
            .execute(
                "UPDATE fills SET fee_rate_bps = 25
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-fr-1"],
            )
            .await
            .unwrap();

        let rec = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec.field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-fr-1") && m.contains("fee_rate_bps")),
            "mismatches={:?}",
            rec.field_mismatches
        );
        assert!(rec.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
        let rows = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].fee_rate_bps.as_deref(),
            Some("25.0000"),
            "PG 原值不得被覆盖"
        );

        // (b) Some(10) vs PG NULL → 不符
        client
            .execute(
                "UPDATE fills SET fee_rate_bps = NULL
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-fr-1"],
            )
            .await
            .unwrap();
        let rec_null = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec_null
                .field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-fr-1") && m.contains("fee_rate_bps")),
            "Some vs NULL 必须检出: {:?}",
            rec_null.field_mismatches
        );
        let (status_null, _) = recover_fill_projection(&projection, &report, account).await;
        assert!(matches!(status_null, StepStatus::Failed(_)), "{status_null:?}");
        let rows_null = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows_null[0].fee_rate_bps, None, "PG NULL 原值不得被覆盖");

        // (c) WAL None vs PG Some(25.0000) → 不符
        client
            .execute(
                "UPDATE fills SET fee_rate_bps = 25
                  WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t22-fr-1"],
            )
            .await
            .unwrap();
        let mut f_none = f1;
        f_none.fee_rate_bps = None;
        let report_none = t22_wal_report(vec![f_none], 1);
        let rec_none_some = reconcile_fill_completeness(&projection, &report_none, account)
            .await
            .unwrap();
        assert!(
            rec_none_some
                .field_mismatches
                .iter()
                .any(|m| m.contains("tr-t22-fr-1") && m.contains("fee_rate_bps")),
            "None vs Some 必须检出: {:?}",
            rec_none_some.field_mismatches
        );
    }

    /// P2-2 用例 2：`fee_rate_bps` 为 `None` / PG `NULL` 对称 → 不误报，状态 `Ok`。
    #[tokio::test]
    async fn t22_fill_completeness_accepts_symmetric_none_null_fee_rate_bps() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22-fee-rate-none";
        let token = "tok-t22-fee-rate-none";
        let mut f1 = t22_fact(account, token, "tr-t22-fr-none", 0.5);
        f1.fee_rate_bps = None;
        let report = t22_wal_report(vec![f1.clone()], 1);
        projection.project(&[f1]).await.unwrap();

        let rows = projection.load_account_fills(account).await.unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].fee_rate_bps, None);

        let rec = reconcile_fill_completeness(&projection, &report, account)
            .await
            .unwrap();
        assert!(
            rec.field_mismatches.is_empty(),
            "None/NULL 对称不得误报: {:?}",
            rec.field_mismatches
        );
        assert!(!rec.has_hard_failure());

        let (status, _) = recover_fill_projection(&projection, &report, account).await;
        assert_eq!(status, StepStatus::Ok, "{status:?}");
    }

    /// 场景 4：accounting_effects 与当日一致 → PnL 恢复值正确喂入 DailyLossLimit。
    #[tokio::test]
    async fn t22_runtime_pnl_restored_and_fed_to_risk_engine() {
        let (settlement, _projection) = t22_setup().await;
        let account = "acct-t22-pnl";
        let token = "tok-t22-pnl";
        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "INSERT INTO settlements (
                     settlement_id, platform, account_id, token_id, outcome,
                     settlement_ts, pnl_delta, status, condition_id,
                     winning_asset_id, id_algo_version
                 ) VALUES (
                     'stl-t22-pnl', 'polymarket', $1, $2, 1.0,
                     now(), '-25'::numeric, 'ACCOUNTED', 'cid-t22-pnl', $2, 1
                 )",
                &[&account, &token],
            )
            .await
            .unwrap();
        client
            .execute(
                "INSERT INTO accounting_effects (
                     settlement_id, account_id, token_id, outcome, pnl_delta, settlement_ts
                 ) VALUES ('stl-t22-pnl', $1, $2, 1.0, '-25'::numeric, now())",
                &[&account, &token],
            )
            .await
            .unwrap();

        let (status, pnl) = recover_runtime_pnl(&settlement, account).await;
        assert_eq!(status, StepStatus::Ok, "{status:?}");
        let restored = pnl.expect("daily pnl");
        assert!((restored + 25.0).abs() < 1e-9, "restored={restored}");

        let risk = RiskEngine::new(RiskConfig::default());
        let _ = risk.report_pnl(restored);
        assert!(
            (risk.daily_pnl() + 25.0).abs() < 1e-9,
            "daily_pnl={}",
            risk.daily_pnl()
        );
    }

    /// 场景 5：settlements ACCOUNTED 缺 effect → Halt，且禁止自动补建。
    #[tokio::test]
    async fn t22_accounted_missing_effect_halts_without_backfill() {
        let (settlement, _projection) = t22_setup().await;
        let account = "acct-t22-missing-effect";
        let token = "tok-t22-missing-effect";
        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "INSERT INTO settlements (
                     settlement_id, platform, account_id, token_id, outcome,
                     settlement_ts, pnl_delta, status, condition_id,
                     winning_asset_id, id_algo_version
                 ) VALUES (
                     'stl-t22-missing', 'polymarket', $1, $2, 1.0,
                     now(), '5'::numeric, 'ACCOUNTED', 'cid-t22-missing', $2, 1
                 )",
                &[&account, &token],
            )
            .await
            .unwrap();

        let (status, _pnl) = recover_runtime_pnl(&settlement, account).await;
        match &status {
            StepStatus::Failed(e) => assert!(e.contains("缺 accounting_effects"), "{e}"),
            other => panic!("ACCOUNTED 缺 effect 必须 fail-closed，实际 {other:?}"),
        }

        let n: i64 = client
            .query_one(
                "SELECT count(*) FROM accounting_effects WHERE account_id = $1",
                &[&account],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0, "禁止自动补建 accounting_effects");

        let steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            StepStatus::Ok,
            status,
            StepStatus::Ok,
        );
        match evaluate_startup(&t22_gate(steps)) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("runtime_pnl_recovery: failed")));
            }
            other => panic!("账务不确定必须阻止 READY，实际 {other:?}"),
        }
    }

    /// 场景 6：存在到期 PENDING/RETRYABLE → step failed + 拒绝 READY，且不发起重试。
    #[tokio::test]
    async fn t22_pending_settlement_blocks_and_does_not_retry() {
        let (settlement, _projection) = t22_setup().await;
        let account = "acct-t22-pending";
        let token = "tok-t22-pending";
        let client = settlement.pool().get().await.unwrap();
        client
            .execute(
                "INSERT INTO settlements (
                     settlement_id, platform, account_id, token_id, settlement_ts,
                     status, condition_id, winning_asset_id, id_algo_version,
                     next_attempt_at
                 ) VALUES (
                     'stl-t22-pending', 'polymarket', $1, $2, now(),
                     'PENDING', 'cid-t22-pending', $2, 1, now() - interval '1 minute'
                 )",
                &[&account, &token],
            )
            .await
            .unwrap();

        let status = recover_settlement(&settlement, account).await;
        match &status {
            StepStatus::Failed(e) => assert!(e.contains("到期未完成 settlement"), "{e}"),
            other => panic!("未完成 settlement 必须阻止 READY，实际 {other:?}"),
        }

        let row = client
            .query_one(
                "SELECT status, attempt_count FROM settlements
                  WHERE account_id = $1 AND settlement_id = 'stl-t22-pending'",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, String>("status"), "PENDING");
        assert_eq!(
            row.get::<_, i32>("attempt_count"),
            0,
            "启动扫描不得发起 settlement 重试"
        );

        let steps = recovery_steps(
            true,
            "",
            StepStatus::Ok,
            StepStatus::Ok,
            StepStatus::Ok,
            status,
        );
        match evaluate_startup(&t22_gate(steps)) {
            Err(StartupError::RecoveryIncomplete { blockers }) => {
                assert!(blockers
                    .iter()
                    .any(|b| b.contains("settlement_recovery: failed")));
            }
            other => panic!("未完成 settlement 必须阻止 READY，实际 {other:?}"),
        }
    }

    /// T-22-R1：PENDING + `next_attempt_at IS NULL`（生产初建态）必须被启动扫描报告，
    /// 且扫描不自动重试。
    #[tokio::test]
    async fn t22_r1_null_next_attempt_settlement_is_reported() {
        let (settlement, _projection) = t22_setup().await;
        let account = "acct-t22-r1-null-next";
        let token = "tok-t22-r1-null-next";
        let client = settlement.pool().get().await.unwrap();
        // 不赋值 next_attempt_at -> NULL，模拟 commit_settlement 初建 PENDING 行。
        client
            .execute(
                "INSERT INTO settlements (
                     settlement_id, platform, account_id, token_id, settlement_ts,
                     status, condition_id, winning_asset_id, id_algo_version
                 ) VALUES (
                     'stl-t22-r1-null', 'polymarket', $1, $2, now(),
                     'PENDING', 'cid-t22-r1-null', $2, 1
                 )",
                &[&account, &token],
            )
            .await
            .unwrap();

        let (total, sample) = settlement
            .due_unfinished_settlements(account)
            .await
            .expect("scan unfinished settlements");
        assert!(
            total >= 1,
            "PENDING + NULL next_attempt_at 必须被扫描报告: total={total}"
        );
        assert!(
            sample.iter().any(|s| s.contains("stl-t22-r1-null")),
            "样本必须包含 NULL next_attempt_at 行: {sample:?}"
        );

        // 红线复验：启动扫描不得自动重试。
        let row = client
            .query_one(
                "SELECT status, attempt_count FROM settlements
                  WHERE account_id = $1 AND settlement_id = 'stl-t22-r1-null'",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, String>("status"), "PENDING");
        assert_eq!(
            row.get::<_, i32>("attempt_count"),
            0,
            "启动扫描不得发起 settlement 重试"
        );

        // 启动恢复步骤必须 fail-closed。
        let status = recover_settlement(&settlement, account).await;
        match &status {
            StepStatus::Failed(e) => assert!(e.contains("未完成 settlement"), "{e}"),
            other => panic!("PENDING + NULL 必须阻止 READY，实际 {other:?}"),
        }
    }

    // ========================================================================
    // NEX-003 Stage 2C-2：生命周期对账 / pending 超龄 / 生命周期投影恢复
    // ========================================================================

    fn lifecycle_report(entries: &[(&str, &str, TradeStatus)]) -> LifecycleWalReplayReport {
        let mut report = LifecycleWalReplayReport::default();
        for (account, trade_id, status) in entries {
            report
                .latest_statuses
                .insert((account.to_string(), trade_id.to_string()), *status);
            report
                .records
                .push(crate::fast::fill_wal::TradeLifecycleFact::new(
                    *account, *trade_id, *status,
                ));
        }
        report.total_records = report.records.len();
        report
    }

    #[test]
    fn test_pending_trade_age_check_expired_and_within_limit() {
        let account = "acct-age-pure";
        let mut old_pending = t22_fact(account, "tok-age", "tr-age-old", 0.5);
        old_pending.filled_at = 1_000;
        let mut new_pending = t22_fact(account, "tok-age", "tr-age-new", 0.5);
        new_pending.filled_at = 990;
        let mut confirmed = t22_fact(account, "tok-age", "tr-age-conf", 0.5);
        confirmed.filled_at = 100;
        let mut report = WalReplayReport::default();
        report.facts = vec![old_pending, new_pending, confirmed];
        let lifecycle = lifecycle_report(&[
            (account, "tr-age-old", TradeStatus::Matched),
            (account, "tr-age-new", TradeStatus::Matched),
            (account, "tr-age-conf", TradeStatus::Confirmed),
        ]);

        // age: old=10, new=20, max=100 → 未超龄
        assert!(check_pending_trade_age(
            &report,
            &lifecycle,
            account,
            Some(100),
            1_010
        )
        .is_ok());

        // now=1_300 → old age=300 > 100（new=310 也超龄；按 facts 顺序先报 old）
        let err = check_pending_trade_age(&report, &lifecycle, account, Some(100), 1_300)
            .unwrap_err();
        assert!(err.contains("超龄"), "{err}");
        assert!(err.contains("trade_id=tr-age-old"), "{err}");

        // now 很大但 max_age=None → 不检查
        assert!(check_pending_trade_age(&report, &lifecycle, account, None, 9_999_999).is_ok());

        // 其他账户不受影响
        assert!(check_pending_trade_age(&report, &lifecycle, "other-account", Some(1), 9_999).is_ok());
    }

    #[tokio::test]
    async fn test_recover_fill_projection_with_lifecycle_expired_pending_fails_before_db() {
        // 端口 1 不可达；若超龄检查在投影前 fail-closed，则不会尝试连接 PG。
        let repo = FillProjectionRepo::from_conn_str(
            "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
            1,
        )
        .unwrap();
        let account = "acct-age-db";
        let mut fact = t22_fact(account, "tok-age-db", "tr-age-db", 0.5);
        fact.filled_at = 1_000;
        let mut report = WalReplayReport::default();
        report.facts = vec![fact];
        let lifecycle = lifecycle_report(&[(account, "tr-age-db", TradeStatus::Matched)]);

        let (status, stats) = recover_fill_projection_with_lifecycle(
            &repo,
            &report,
            Some(&lifecycle),
            account,
            Some(300),
            1_301,
        )
        .await;
        match &status {
            StepStatus::Failed(e) => {
                assert!(e.contains("pending trade 超龄"), "{e}");
                assert!(e.contains("tr-age-db"), "{e}");
            }
            other => panic!("超龄 pending 必须 fail-closed，实际 {other:?}"),
        }
        assert_eq!(stats, ProjectionReport::default());
    }

    #[tokio::test]
    async fn test_run_startup_recovery_legacy_wrapper_unchanged() {
        let input = StartupRecoveryInput {
            wal_report: None,
            projection_repo: None,
            settlement_repo: None,
            account_id: "acct-legacy-wrapper",
        };
        let legacy = run_startup_recovery(&input).await;
        assert!(matches!(legacy.fill_projection, StepStatus::Failed(_)));
        assert!(matches!(legacy.runtime_pnl, StepStatus::Failed(_)));
        assert!(matches!(legacy.settlement, StepStatus::Failed(_)));
        assert_eq!(legacy.daily_pnl, None);

        let empty_lifecycle = LifecycleWalReplayReport::default();
        let new_wrapped = run_startup_recovery_with_lifecycle(
            &input,
            Some(&empty_lifecycle),
            Some(DEFAULT_PENDING_MAX_AGE_SECS),
            Some(1_700_000_000),
        )
        .await;
        assert_eq!(new_wrapped.fill_projection, legacy.fill_projection);
        assert_eq!(new_wrapped.runtime_pnl, legacy.runtime_pnl);
        assert_eq!(new_wrapped.settlement, legacy.settlement);
        assert_eq!(new_wrapped.daily_pnl, legacy.daily_pnl);
    }

    #[tokio::test]
    async fn t22c2_lifecycle_projection_recovery_matched_confirmed_failed() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22c2-flow";
        let token = "tok-t22c2-flow";
        let f_m = t22_fact(account, token, "tr-t22c2-m", 0.5);
        let f_c = t22_fact(account, token, "tr-t22c2-c", 0.5);
        let f_f = t22_fact(account, token, "tr-t22c2-f", 0.5);
        let report = t22_wal_report(vec![f_m, f_c, f_f], 10);
        let lifecycle = lifecycle_report(&[
            (account, "tr-t22c2-m", TradeStatus::Matched),
            (account, "tr-t22c2-c", TradeStatus::Confirmed),
            (account, "tr-t22c2-f", TradeStatus::Failed),
            (account, "tr-t22c2-first-fail", TradeStatus::Failed),
        ]);

        let (status, stats) = recover_fill_projection_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle),
            account,
            Some(DEFAULT_PENDING_MAX_AGE_SECS),
            1_700_000_100,
        )
        .await;
        assert_eq!(status, StepStatus::Ok, "{status:?}");
        assert_eq!(stats.inserted, 1, "仅 confirmed trade 插入 fills");
        assert_eq!(stats.orders_touched, 1);

        let loaded = projection.load_account_lifecycle(account).await.unwrap();
        assert_eq!(loaded.get("tr-t22c2-m"), Some(&TradeStatus::Matched));
        assert_eq!(loaded.get("tr-t22c2-c"), Some(&TradeStatus::Confirmed));
        assert_eq!(loaded.get("tr-t22c2-f"), Some(&TradeStatus::Failed));
        assert_eq!(
            loaded.get("tr-t22c2-first-fail"),
            Some(&TradeStatus::Failed)
        );
        let pg_fills = projection.load_account_fills(account).await.unwrap();
        assert_eq!(pg_fills.len(), 1);
        assert_eq!(pg_fills[0].trade_id, "tr-t22c2-c");

        let rec = reconcile_fill_completeness_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle),
            account,
        )
        .await
        .unwrap();
        assert!(!rec.has_hard_failure(), "{}", rec.summary());
        assert!(rec.missing_in_pg.is_empty(), "{}", rec.summary());

        // 重复恢复幂等
        let (status2, stats2) = recover_fill_projection_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle),
            account,
            Some(DEFAULT_PENDING_MAX_AGE_SECS),
            1_700_000_100,
        )
        .await;
        assert_eq!(status2, StepStatus::Ok, "{status2:?}");
        assert_eq!(stats2.inserted, 0);
        assert_eq!(stats2.idempotent, 1);
    }

    #[tokio::test]
    async fn t22c2_lifecycle_pending_over_age_halts_without_projection() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22c2-age";
        let fact = t22_fact(account, "tok-t22c2-age", "tr-t22c2-age", 0.5); // filled_at=1_700_000_000
        let report = t22_wal_report(vec![fact], 1);
        let lifecycle = lifecycle_report(&[(account, "tr-t22c2-age", TradeStatus::Matched)]);

        let (status, stats) = recover_fill_projection_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle),
            account,
            Some(300),
            1_700_000_400, // age = 400 > 300
        )
        .await;
        match &status {
            StepStatus::Failed(e) => {
                assert!(e.contains("超龄"), "{e}");
                assert!(e.contains("tr-t22c2-age"), "{e}");
            }
            other => panic!("pending 超龄必须 fail-closed，实际 {other:?}"),
        }
        assert_eq!(stats, ProjectionReport::default());
        assert!(projection
            .load_account_lifecycle(account)
            .await
            .unwrap()
            .is_empty());
        assert!(projection.load_account_fills(account).await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn t22c2_lifecycle_status_mismatch_fails_closed() {
        let (_settlement, projection) = t22_setup().await;
        let account = "acct-t22c2-mismatch";
        let token = "tok-t22c2-mismatch";
        let fact = t22_fact(account, token, "tr-t22c2-mis", 0.5);
        let report = t22_wal_report(vec![fact], 1);

        // 先以 confirmed WAL/lifecycle 投影
        let lifecycle_conf = lifecycle_report(&[(account, "tr-t22c2-mis", TradeStatus::Confirmed)]);
        let (st, _) = recover_fill_projection_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle_conf),
            account,
            Some(DEFAULT_PENDING_MAX_AGE_SECS),
            1_700_000_100,
        )
        .await;
        assert_eq!(st, StepStatus::Ok, "{st:?}");

        // WAL/lifecycle 改为 failed，但 PG 仍为 confirmed+fill → 硬失败（不得降级/覆盖）
        let lifecycle_failed = lifecycle_report(&[(account, "tr-t22c2-mis", TradeStatus::Failed)]);
        let rec = reconcile_fill_completeness_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle_failed),
            account,
        )
        .await
        .unwrap();
        assert!(rec.has_hard_failure(), "{}", rec.summary());
        assert!(
            rec.field_mismatches
                .iter()
                .any(|m| m.contains("lifecycle PG=CONFIRMED WAL=FAILED")),
            "{}",
            rec.summary()
        );

        let (st2, _) = recover_fill_projection_with_lifecycle(
            &projection,
            &report,
            Some(&lifecycle_failed),
            account,
            Some(DEFAULT_PENDING_MAX_AGE_SECS),
            1_700_000_100,
        )
        .await;
        match &st2 {
            StepStatus::Failed(e) => {
                assert!(e.contains("完整性") || e.contains("生命周期"), "{e}")
            }
            other => panic!("lifecycle 状态不一致必须 fail-closed，实际 {other:?}"),
        }
        // 原 confirmed 投影未被覆盖
        let loaded = projection.load_account_lifecycle(account).await.unwrap();
        assert_eq!(loaded.get("tr-t22c2-mis"), Some(&TradeStatus::Confirmed));
        assert_eq!(projection.load_account_fills(account).await.unwrap().len(), 1);
    }
}
