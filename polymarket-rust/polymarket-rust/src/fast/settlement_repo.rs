//! SettlementAccountingRepo — Settlement D1 事务（MT-P3-03）
//!
//! 契约（Round 06 / MT-P3-03）：
//! 1. **原子性**：`settlements`、`accounting_effects`、`fills` 在同一事务提交；
//!    任一步失败整笔回滚，不把部分成功当结算成功。
//! 2. **幂等身份**：`(account_id, settlement_id)`；完全相同的重复请求返回
//!    `AlreadyApplied`（不产生第二笔 effect）；内容冲突返回 `Conflict`（不覆盖）。
//! 3. **durable boundary**：`COMMIT`；仅 COMMIT 成功后调用方才能改内存账本。
//! 4. **COMMIT 歧义**：可注入“已提交但返回错误”的模拟；调用方必须用
//!    [`SettlementRepo::query_state`] 判定，不得直接重记账。
//! 5. **不新增 Settlement spool**：重试队列复用 `settlements(PENDING/RETRYABLE)`。

use chrono::{DateTime, TimeZone, Utc};
use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod, Transaction};
use tokio_postgres::NoTls;

use crate::fast::fill_identity::{
    digest_hint, fill_set_digest, quantize, CanonicalFill, FEE_SCALE, OUTCOME_SCALE, PNL_SCALE,
    PRICE_SCALE, SIZE_SCALE,
};
use crate::fast::fill_records::compute_pnl;
use crate::fast::fill_wal::{sha256_hex, FillFact, LifecycleWalReplayReport};
use crate::fast::settlement_identity::{
    derive_settlement_id, normalize_condition_id, normalize_winning_asset_id,
};
use crate::fast::trade_lifecycle::TradeStatus;

pub const PLATFORM: &str = "polymarket";

#[derive(Debug, Clone, PartialEq)]
pub struct SettlementCommitRequest<'a> {
    pub account_id: &'a str,
    pub settlement_id: &'a str,
    pub token_id: &'a str,
    pub outcome: f64,
    pub settlement_ts: u64,
    pub pnl_delta: f64,
    /// DEC-0012 v4：逻辑结算身份。None = 过渡期旧调用（生产 0006 接线后必须提供）。
    pub condition_id: Option<&'a str>,
    pub winning_asset_id: Option<&'a str>,
    /// 待结算的逐笔成交（必须携带 `client_order_id` + `direction`）。
    pub fills: &'a [FillFact],
}

#[derive(Debug, Clone, PartialEq)]
pub enum CommitOutcome {
    /// 本次真正写入 effect 并更新 settlement / fills。
    Applied {
        effect_id: String,
        fills_updated: usize,
    },
    /// 该结算已存在且内容一致；未重复写入。
    AlreadyApplied { pnl_delta: f64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementStatus {
    Missing,
    Pending,
    Retryable,
    Accounted { pnl_delta: String },
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateState {
    pub halted: bool,
    pub reason: String,
    pub source: String,
    pub halted_at: Option<String>,
    pub cleared_by: String,
}

/// `clear_halt` 的结果（含清除前状态，供审计）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearHaltResult {
    pub cleared: bool,
    pub previous_reason: String,
    pub previous_source: String,
}

/// NEX-003 D6-B：FAILED 冲销审计载荷（写入 `system_events`）。
///
/// `action` / `status` 用于审计回放：`status` 固定为生命周期终态 `failed`，
/// `action` 区分实际动作（如 `pending_released_and_risk_reverted`）。
#[derive(Debug, Clone, PartialEq)]
pub struct TradeFailedReversalAudit<'a> {
    pub account_id: &'a str,
    pub trade_id: &'a str,
    pub order_id: &'a str,
    pub token_id: &'a str,
    pub side: &'a str,
    pub size: f64,
    pub outcome: &'a str,
    pub status: &'a str,
    pub action: &'a str,
    pub freed_size: f64,
    pub freed_notional: f64,
    /// 来源标记：`live`（实时路径）/ `duplicate_backfill`（重复 FAILED 补写）/ `replay`（启动回放）。
    pub source: &'a str,
}

/// NEX-003 D6-B follow-up：重复 FAILED 重投发现审计行缺失时的幂等补写载荷。
///
/// 事件本身携带完整成交字段，但原始冲销额（`freed_size` / `freed_notional`）已不可知，
/// 补写时写 JSON `null`（不伪造 0）；`source='duplicate_backfill'` 明确区分。
#[derive(Debug, Clone, PartialEq)]
pub struct TradeFailedReversalBackfill<'a> {
    pub account_id: &'a str,
    pub trade_id: &'a str,
    pub order_id: &'a str,
    pub token_id: &'a str,
    pub side: &'a str,
    pub size: f64,
    pub outcome: &'a str,
    pub status: &'a str,
    pub action: &'a str,
    pub source: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettlementRepoError {
    Unavailable(String),
    Db(String),
    Invalid(String),
    /// 同一 `(account_id, settlement_id)` 已存在但内容不一致。
    Conflict {
        settlement_id: String,
        reason: String,
    },
    /// 目标 settlement 不存在（UPDATE 影响 0 行）。
    NotFound {
        settlement_id: String,
    },
    /// 成交缺少 PG 投影所需的订单身份/方向。
    FillIdentity {
        trade_id: String,
        reason: String,
    },
    /// COMMIT 结果不确定（例如已提交但客户端收到错误）。
    Ambiguous(String),
}

impl std::fmt::Display for SettlementRepoError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SettlementRepoError::Unavailable(s) => write!(f, "PostgreSQL 不可达: {s}"),
            SettlementRepoError::Db(s) => write!(f, "PostgreSQL 执行失败: {s}"),
            SettlementRepoError::Invalid(s) => write!(f, "结算请求非法: {s}"),
            SettlementRepoError::Conflict {
                settlement_id,
                reason,
            } => write!(f, "结算身份冲突 settlement_id={settlement_id}: {reason}"),
            SettlementRepoError::NotFound { settlement_id } => {
                write!(f, "结算记录不存在 settlement_id={settlement_id}")
            }
            SettlementRepoError::FillIdentity { trade_id, reason } => {
                write!(f, "成交缺少投影身份 trade_id={trade_id}: {reason}")
            }
            SettlementRepoError::Ambiguous(s) => write!(f, "COMMIT 结果不确定: {s}"),
        }
    }
}

/// 测试用 COMMIT 故障注入。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitPolicy {
    /// 生产默认：真实 COMMIT。
    Os,
    /// 测试：真实 COMMIT 成功后返回 `Ambiguous`（模拟“已提交但客户端未知”）。
    AmbiguousOnce,
}

pub struct SettlementRepo {
    pool: Pool,
    policy: std::sync::Mutex<CommitPolicy>,
    /// 测试夹具：沿用请求中的 settlement_id（不派生），以便既有测试断言。
    /// 生产构建不包含该字段（默认派生身份）。
    #[cfg(test)]
    force_request_settlement_id: bool,
}

impl SettlementRepo {
    pub fn from_conn_str(conn_str: &str, max_size: usize) -> Result<Self, String> {
        let cfg: tokio_postgres::Config = conn_str
            .parse()
            .map_err(|e| format!("解析 PostgreSQL 连接串失败: {e}"))?;
        Self::from_config(cfg, max_size)
    }

    /// 由已解析的 Config 构建（测试可用 `options("-c search_path=…")`，
    /// 同时兼容 URL 与 libpq 关键字两种 DSN 格式）。
    pub(crate) fn from_config(
        mut cfg: tokio_postgres::Config,
        max_size: usize,
    ) -> Result<Self, String> {
        cfg.connect_timeout(std::time::Duration::from_secs(5));
        let mgr = Manager::from_config(
            cfg,
            NoTls,
            ManagerConfig {
                recycling_method: RecyclingMethod::Fast,
            },
        );
        let pool = Pool::builder(mgr)
            .max_size(max_size.max(1))
            .build()
            .map_err(|e| format!("构建 PostgreSQL 连接池失败: {e}"))?;
        Ok(Self {
            pool,
            policy: std::sync::Mutex::new(CommitPolicy::Os),
            #[cfg(test)]
            force_request_settlement_id: false,
        })
    }

    pub fn set_commit_policy(&self, policy: CommitPolicy) {
        *self.policy.lock().unwrap() = policy;
    }

    /// 测试夹具：沿用请求 sid（不派生）。
    #[cfg(test)]
    pub fn set_force_request_settlement_id(&mut self, force: bool) {
        self.force_request_settlement_id = force;
    }

    /// 连接池引用（供测试初始化 schema）。
    pub fn pool(&self) -> &Pool {
        &self.pool
    }

    /// 测试夹具：为派生身份预置 condition 终态（仅 cfg(test)）。
    #[cfg(test)]
    pub async fn seed_test_finality(
        &self,
        condition_id: &str,
        winning_asset_id: &str,
    ) -> Result<(), SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        client
            .execute(
                "INSERT INTO condition_resolutions
                     (chain_id, protocol, condition_id, winning_asset_id,
                      finality_source, finalized_at, raw_evidence)
                 VALUES (137, 'polymarket-clob', $1, $2, 'test', now(), '{}'::jsonb)
                 ON CONFLICT DO NOTHING",
                &[&condition_id, &winning_asset_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("seed finality 失败: {e}")))?;
        Ok(())
    }

    /// 测试夹具：预置终态后走派生身份路径。
    #[cfg(test)]
    pub async fn commit_settlement_seeded(
        &self,
        req: &SettlementCommitRequest<'_>,
    ) -> Result<CommitOutcome, SettlementRepoError> {
        let cid = req
            .condition_id
            .ok_or_else(|| SettlementRepoError::Invalid("测试请求缺少 condition_id".into()))?;
        let wid = req
            .winning_asset_id
            .ok_or_else(|| SettlementRepoError::Invalid("测试请求缺少 winning_asset_id".into()))?;
        self.seed_test_finality(cid, wid).await?;
        self.commit_settlement(req).await
    }

    /// 结算 D1：同一事务写 `settlements` + `accounting_effects` + `fills`。
    pub async fn commit_settlement(
        &self,
        req: &SettlementCommitRequest<'_>,
    ) -> Result<CommitOutcome, SettlementRepoError> {
        validate_request(req)?;

        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;

        let ts = to_ts(req.settlement_ts)?;
        let outcome = num_outcome(req.outcome)?;
        let pnl = num_pnl(req.pnl_delta)?;

        // DEC-0012 v4 / T-11：提供 condition/winner 时走派生身份路径
        // （condition 终态校验 → sik 锁 → get-or-create）；未提供则为过渡期旧路径。
        let identity_precreated =
            matches!((req.condition_id, req.winning_asset_id), (Some(_), Some(_)));
        #[cfg(test)]
        let forced_sid = if self.force_request_settlement_id {
            Some(req.settlement_id)
        } else {
            None
        };
        #[cfg(not(test))]
        let forced_sid: Option<&str> = None;
        let resolved_sid = match (req.condition_id, req.winning_asset_id) {
            (Some(cid), Some(wid)) => {
                resolve_identity_in_tx(
                    &tx,
                    req.account_id,
                    cid,
                    wid,
                    req.token_id,
                    &outcome,
                    ts,
                    forced_sid,
                )
                .await?
                .settlement_id
            }
            _ => req.settlement_id.to_string(),
        };
        // 后续所有查询/写入使用解析出的身份（shadow request）。
        let shadow = SettlementCommitRequest {
            settlement_id: &resolved_sid,
            condition_id: None,
            winning_asset_id: None,
            ..*req
        };
        let req = &shadow;
        // 结算身份（effect 主键派生）；用于 AlreadyApplied 的关联校验与首次写入。
        let effect_id = effect_identity(req)?;

        // R7-REV-001 / T-01：同一 `(account_id, token_id)` 的结算必须串行化。
        // 锁键采用长度前缀编码（`len:account:token`），即使字段含 `:`/`|`
        // 也不会产生歧义；全仓仅本函数写 `accounting_effects`，锁协议单点。
        let lock_key = format!(
            "{}:{}:{}",
            req.account_id.len(),
            req.account_id,
            req.token_id
        );
        tx.execute(
            "SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))",
            &[&lock_key],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("结算 advisory lock 获取失败: {e}")))?;

        // P0-01：同一 token 只允许一个 ACCOUNTED settlement_id；否则拒绝，
        // 避免用不同 settlement_id 重复结算同一市场。
        // 三层防御：本守卫（语义） + advisory lock（并发） + 唯一索引（最终）。
        let other = tx
            .query_opt(
                "SELECT settlement_id FROM accounting_effects
                  WHERE account_id = $1 AND token_id = $2
                    AND settlement_id <> $3
                  LIMIT 1",
                &[&req.account_id, &req.token_id, &req.settlement_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("token 结算身份检查失败: {e}")))?;
        if let Some(row) = other {
            let other_sid: String = row.get(0);
            return Err(SettlementRepoError::Conflict {
                settlement_id: req.settlement_id.to_string(),
                reason: format!(
                    "token 已由其他 settlement_id 结算: {other_sid}（禁止同 token 多结算身份）"
                ),
            });
        }

        // 1) 确保 settlement 行存在（PENDING）；已有则保持原状态。
        //    派生身份路径已由 resolver 在同一事务插入（含 NOT NULL 身份列），
        //    不能再走旧式 INSERT（NULL 身份列会先触发 NOT NULL）。
        if !identity_precreated {
            tx.execute(
                "INSERT INTO settlements (
                     account_id, settlement_id, platform, token_id, outcome,
                     settlement_ts, status, received_at
                 )
                 VALUES ($1, $2, $3, $4, $5::text::numeric, $6, 'PENDING', $6)
                 ON CONFLICT (account_id, settlement_id) DO NOTHING",
                &[
                    &req.account_id,
                    &req.settlement_id,
                    &PLATFORM,
                    &req.token_id,
                    &outcome,
                    &ts,
                ],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("settlements upsert 失败: {e}")))?;
        }

        // 2) 冲突检查：已存在的 effect 是否与本次 canonical 内容完全一致。
        let existing = tx
            .query_opt(
                "SELECT
                     (token_id = $3)                          AS token_eq,
                     (outcome = $4::text::numeric)            AS outcome_eq,
                     (settlement_ts = $5)                     AS ts_eq,
                     (pnl_delta = $6::text::numeric)          AS pnl_eq,
                     pnl_delta::text                          AS pnl_text
                 FROM accounting_effects
                 WHERE account_id = $1 AND settlement_id = $2",
                &[
                    &req.account_id,
                    &req.settlement_id,
                    &req.token_id,
                    &outcome,
                    &ts,
                    &pnl,
                ],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("effect 冲突检查失败: {e}")))?;

        if let Some(row) = existing {
            let checks = [
                ("token_id", row.get::<_, bool>("token_eq")),
                ("outcome", row.get::<_, bool>("outcome_eq")),
                ("settlement_ts", row.get::<_, bool>("ts_eq")),
                ("pnl_delta", row.get::<_, bool>("pnl_eq")),
            ];
            let mismatched: Vec<&str> = checks
                .iter()
                .filter(|(_, ok)| !ok)
                .map(|(name, _)| *name)
                .collect();
            if !mismatched.is_empty() {
                return Err(SettlementRepoError::Conflict {
                    settlement_id: req.settlement_id.to_string(),
                    reason: format!(
                        "与既有 accounting_effects 不一致: {}",
                        mismatched.join(", ")
                    ),
                });
            }
            // 内容一致后，仍必须验证「持久化成交集合」与「settlement 行关联」；
            // 仅凭 canonical fields / 总 PnL 不能认定同一结算（P0-01 / P1-08）。
            validate_already_applied(&*tx, req, &effect_id).await?;

            // 确保 settlement 已标记 ACCOUNTED（崩溃恢复场景）。
            tx.execute(
                "UPDATE settlements
                    SET status = 'ACCOUNTED', pnl_delta = $3::text::numeric,
                        processed_at = COALESCE(processed_at, now()), updated_at = now()
                  WHERE account_id = $1 AND settlement_id = $2
                    AND status <> 'ACCOUNTED'",
                &[&req.account_id, &req.settlement_id, &pnl],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("settlement 幂等更新失败: {e}")))?;

            commit(tx, &self.policy).await?;
            return Ok(CommitOutcome::AlreadyApplied {
                pnl_delta: row
                    .get::<_, String>("pnl_text")
                    .parse()
                    .unwrap_or(req.pnl_delta),
            });
        }

        // 3) 写入 effect。R7-REV-001：唯一索引 `uq_accounting_effects_account_token`
        // 是最终防线；违例必须映射为 Conflict（不得向上抛裸 PG 错误）。
        if let Err(e) = tx
            .execute(
                "INSERT INTO accounting_effects (
                     account_id, settlement_id, token_id, outcome,
                     pnl_delta, settlement_ts
                 )
                 VALUES ($1, $2, $3, $4::text::numeric, $5::text::numeric, $6)",
                &[
                    &req.account_id,
                    &req.settlement_id,
                    &req.token_id,
                    &outcome,
                    &pnl,
                    &ts,
                ],
            )
            .await
        {
            if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
                return Err(SettlementRepoError::Conflict {
                    settlement_id: req.settlement_id.to_string(),
                    reason: "token 已由其他 settlement_id 结算（唯一约束兜底）".into(),
                });
            }
            return Err(SettlementRepoError::Db(format!(
                "accounting_effects 写入失败: {e}"
            )));
        }

        // 4) settlement → ACCOUNTED（同一事务）。
        let updated = tx
            .execute(
                "UPDATE settlements
                    SET status = 'ACCOUNTED', pnl_delta = $3::text::numeric,
                        accounting_effect_id = $4, processed_at = $5,
                        attempt_count = attempt_count + 1,
                        last_error = '', next_attempt_at = NULL, updated_at = now()
                  WHERE account_id = $1 AND settlement_id = $2
                    AND status <> 'ACCOUNTED'",
                &[&req.account_id, &req.settlement_id, &pnl, &effect_id, &ts],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("settlement 更新失败: {e}")))?;
        if updated != 1 {
            return Err(SettlementRepoError::Db(
                "settlement 未从非 ACCOUNTED 状态更新（可能已并发结算）".into(),
            ));
        }

        // 5) fills 结算投影 + settlement↔fill 审计关联（同一事务）。
        //
        // Schema v3.1 的 `fills` 没有 `settlement_id` 列；`pnl_records` 是现有
        // 唯一带 `(settlement_id, fill_id)` 的持久化关联表（仅审计用途，不参与
        // daily PnL 聚合）。在同一 D1 事务内写 `realized_fill` 审计行，作为
        // `AlreadyApplied` 验证成交集合归属的**原子证据**。
        let mut fills_updated = 0usize;
        for fact in req.fills {
            let (fill_id, order_id) = ensure_fill_settled(&tx, req.account_id, fact, &ts).await?;
            let amount = compute_pnl(
                &fact.side,
                fact.size,
                fact.filled_price,
                req.outcome,
                fact.fee,
            )
            .map_err(|e| SettlementRepoError::Invalid(e.to_string()))?;
            let amount_text = num_pnl(amount)?;
            tx.execute(
                "INSERT INTO pnl_records (
                     platform, account_id, pnl_type, amount, fill_id, order_id,
                     settlement_id, token_id, accounting_day
                 )
                 VALUES ($1, $2, 'realized_fill', $3::text::numeric, $4, $5, $6, $7,
                         ($8::timestamptz AT TIME ZONE 'UTC')::date)
                 ON CONFLICT DO NOTHING",
                &[
                    &PLATFORM,
                    &req.account_id,
                    &amount_text,
                    &fill_id,
                    &order_id,
                    &req.settlement_id,
                    &req.token_id,
                    &ts,
                ],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("pnl_records 审计写入失败: {e}")))?;

            let linked: i64 = tx
                .query_one(
                    "SELECT count(*) FROM pnl_records
                      WHERE platform = $1 AND account_id = $2
                        AND pnl_type = 'realized_fill'
                        AND fill_id = $3 AND settlement_id = $4",
                    &[&PLATFORM, &req.account_id, &fill_id, &req.settlement_id],
                )
                .await
                .map_err(|e| SettlementRepoError::Db(format!("审计关联校验失败: {e}")))?
                .get(0);
            if linked != 1 {
                return Err(SettlementRepoError::Conflict {
                    settlement_id: req.settlement_id.to_string(),
                    reason: format!(
                        "fill_id={fill_id} 已关联其他 settlement_id 或审计关联写入失败"
                    ),
                });
            }
            fills_updated += 1;
        }

        commit(tx, &self.policy).await?;
        Ok(CommitOutcome::Applied {
            effect_id,
            fills_updated,
        })
    }

    /// 查询持久化权威状态（COMMIT 歧义恢复用）。
    pub async fn query_state(
        &self,
        account_id: &str,
        settlement_id: &str,
    ) -> Result<SettlementStatus, SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let row = client
            .query_opt(
                "SELECT status, COALESCE(pnl_delta, 0)::text AS pnl_text
                   FROM settlements WHERE account_id = $1 AND settlement_id = $2",
                &[&account_id, &settlement_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(e.to_string()))?;
        let Some(row) = row else {
            return Ok(SettlementStatus::Missing);
        };
        let status: String = row.get("status");
        Ok(match status.as_str() {
            "ACCOUNTED" => SettlementStatus::Accounted {
                pnl_delta: row.get("pnl_text"),
            },
            "PENDING" => SettlementStatus::Pending,
            "RETRYABLE" => SettlementStatus::Retryable,
            "FAILED" => SettlementStatus::Failed,
            other => {
                return Err(SettlementRepoError::Db(format!(
                    "未知 settlement status: {other}"
                )))
            }
        })
    }

    /// 只读验证“本次请求是否与已持久化结算完全一致”（不写任何状态）。
    ///
    /// 用于内存成交已被结算（Preview 为空）时确认 `AlreadyApplied`；调用方不得
    /// 在未验证的情况下仅凭 `ACCOUNTED` 返回成功。
    pub async fn verify_already_applied(
        &self,
        req: &SettlementCommitRequest<'_>,
    ) -> Result<CommitOutcome, SettlementRepoError> {
        validate_request(req)?;
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let effect_id = effect_identity(req)?;
        let exists = client
            .query_opt(
                "SELECT 1 FROM accounting_effects
                  WHERE account_id = $1 AND settlement_id = $2",
                &[&req.account_id, &req.settlement_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("effect 存在性检查失败: {e}")))?;
        if exists.is_none() {
            return Err(SettlementRepoError::NotFound {
                settlement_id: req.settlement_id.to_string(),
            });
        }
        validate_already_applied(&**client, req, &effect_id).await?;
        Ok(CommitOutcome::AlreadyApplied {
            pnl_delta: req.pnl_delta,
        })
    }

    /// 标记可重试（持久化重试队列，复用 `settlements`）。
    pub async fn mark_retryable(
        &self,
        account_id: &str,
        settlement_id: &str,
        error: &str,
        next_attempt_ts: Option<u64>,
    ) -> Result<(), SettlementRepoError> {
        let next = match next_attempt_ts {
            Some(ts) => Some(to_ts(ts)?),
            None => None,
        };
        // P1-03：先区分终态/缺失；ACCOUNTED 为不可逆终态，标记重试应为幂等 no-op。
        match self.query_state(account_id, settlement_id).await? {
            SettlementStatus::Missing => {
                return Err(SettlementRepoError::NotFound {
                    settlement_id: settlement_id.to_string(),
                })
            }
            SettlementStatus::Accounted { .. } => return Ok(()),
            _ => {}
        }
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let n = client
            .execute(
                "UPDATE settlements
                    SET status = 'RETRYABLE', attempt_count = attempt_count + 1,
                        last_error = $3, next_attempt_at = $4, updated_at = now()
                  WHERE account_id = $1 AND settlement_id = $2
                    AND status <> 'ACCOUNTED'",
                &[&account_id, &settlement_id, &error, &next],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("mark_retryable 失败: {e}")))?;
        if n == 0 {
            return Err(SettlementRepoError::NotFound {
                settlement_id: settlement_id.to_string(),
            });
        }
        Ok(())
    }

    /// 标记死信：`FAILED` + `system_events(critical)`（同一事务）。
    pub async fn mark_failed(
        &self,
        account_id: &str,
        settlement_id: &str,
        error: &str,
    ) -> Result<(), SettlementRepoError> {
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        // P1-08：已有 accounting_effect 的结算不得标为 FAILED（账务事实不可被死信覆盖）。
        let has_effect = tx
            .query_opt(
                "SELECT 1 FROM accounting_effects
                  WHERE account_id = $1 AND settlement_id = $2",
                &[&account_id, &settlement_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("mark_failed effect 检查失败: {e}")))?
            .is_some();
        if has_effect {
            return Err(SettlementRepoError::Conflict {
                settlement_id: settlement_id.to_string(),
                reason: "已存在 accounting_effect，禁止标记 FAILED".into(),
            });
        }
        let n = tx
            .execute(
                "UPDATE settlements
                    SET status = 'FAILED', last_error = $3, updated_at = now()
                  WHERE account_id = $1 AND settlement_id = $2
                    AND status <> 'ACCOUNTED'",
                &[&account_id, &settlement_id, &error],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("mark_failed 失败: {e}")))?;
        if n == 0 {
            return Err(SettlementRepoError::NotFound {
                settlement_id: settlement_id.to_string(),
            });
        }
        tx.execute(
            "INSERT INTO system_events (component, event_type, severity, payload)
             VALUES ('settlement', 'dead_letter', 'critical',
                     jsonb_build_object(
                         'account_id', $1::text,
                         'settlement_id', $2::text,
                         'error', $3::text
                     ))",
            &[&account_id, &settlement_id, &error],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("system_events 写入失败: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| SettlementRepoError::Db(format!("mark_failed COMMIT 失败: {e}")))?;
        Ok(())
    }

    /// NEX-003 D4-A / D6-B：FAILED 冲销的 durable 审计（`system_events`）。
    ///
    /// `outcome` 取值：`released`（冲销 pending）/ `first_seen`（首见 FAILED 无 pending）。
    /// 只在账本/风控/撤单全部成功后由 service 调用（`source='live'`）。
    /// 幂等：按生命周期身份 `(account_id, trade_id)` 存在性检查，已存在时不写第二行。
    pub async fn record_trade_failed_reversal(
        &self,
        audit: &TradeFailedReversalAudit<'_>,
    ) -> Result<(), SettlementRepoError> {
        let _ = self
            .insert_trade_failed_reversal_if_missing(
                audit.account_id,
                audit.trade_id,
                Some(audit.order_id),
                Some(audit.token_id),
                Some(audit.side),
                Some(audit.size),
                Some(audit.outcome),
                audit.status,
                Some(audit.action),
                Some(audit.freed_size),
                Some(audit.freed_notional),
                audit.source,
            )
            .await?;
        Ok(())
    }

    /// NEX-003 D6-B follow-up：重复 FAILED 重投时补写缺失审计（`source='duplicate_backfill'`）。
    ///
    /// 返回 `Ok(true)` 表示本次补写了 1 行，`Ok(false)` 表示审计行已存在（幂等 no-op）。
    pub async fn backfill_trade_failed_reversal(
        &self,
        audit: &TradeFailedReversalBackfill<'_>,
    ) -> Result<bool, SettlementRepoError> {
        self.insert_trade_failed_reversal_if_missing(
            audit.account_id,
            audit.trade_id,
            Some(audit.order_id),
            Some(audit.token_id),
            Some(audit.side),
            Some(audit.size),
            Some(audit.outcome),
            audit.status,
            Some(audit.action),
            None,
            None,
            audit.source,
        )
        .await
    }

    /// NEX-003 D6-B follow-up：启动时从 lifecycle WAL 的 FAILED 终态回放补齐缺失审计。
    ///
    /// 仅写 lifecycle fact 实际提供的字段（`account_id` / `trade_id` / `status='failed'`）
    /// 与 `source='replay'`；`order_id` 等未知字段写 JSON `null`（不伪造值）。
    /// 返回本次新补写的行数；重复调用幂等（已存在行不重复写）。DB 失败返回 `Err`，
    /// 调用方必须 Halt / fail-closed，不得静默继续。
    pub async fn backfill_failed_reversal_audits_from_lifecycle(
        &self,
        lifecycle: &LifecycleWalReplayReport,
    ) -> Result<usize, SettlementRepoError> {
        let mut failed: Vec<(&str, &str)> = lifecycle
            .latest_statuses
            .iter()
            .filter(|(_, status)| **status == TradeStatus::Failed)
            .map(|((account_id, trade_id), _)| (account_id.as_str(), trade_id.as_str()))
            .collect();
        failed.sort_unstable();
        let mut inserted = 0usize;
        for (account_id, trade_id) in failed {
            if self
                .insert_trade_failed_reversal_if_missing(
                    account_id,
                    trade_id,
                    None,
                    None,
                    None,
                    None,
                    None,
                    "failed",
                    None,
                    None,
                    None,
                    "replay",
                )
                .await?
            {
                inserted += 1;
            }
        }
        Ok(inserted)
    }

    /// 幂等写入单行 FAILED 审计。
    ///
    /// 通过事务级 advisory lock（按 `account_id + trade_id` 串行化）+ `WHERE NOT EXISTS`
    /// 保证并发/重复/回放均不会产生第二行；`None` 字段写 JSON `null`（不伪造值）。
    #[allow(clippy::too_many_arguments)]
    async fn insert_trade_failed_reversal_if_missing(
        &self,
        account_id: &str,
        trade_id: &str,
        order_id: Option<&str>,
        token_id: Option<&str>,
        side: Option<&str>,
        size: Option<f64>,
        outcome: Option<&str>,
        status: &str,
        action: Option<&str>,
        freed_size: Option<f64>,
        freed_notional: Option<f64>,
        source: &str,
    ) -> Result<bool, SettlementRepoError> {
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let lock_key = format!("fill_lifecycle:trade_failed_reversal:{account_id}:{trade_id}");
        tx.execute(
            "SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))",
            &[&lock_key],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("trade_failed_reversal 审计锁失败: {e}")))?;
        let inserted = tx
            .execute(
                "INSERT INTO system_events (component, event_type, severity, payload)
                 SELECT 'fill_lifecycle', 'trade_failed_reversal', 'warning',
                        jsonb_build_object(
                            'account_id', $1::text,
                            'trade_id', $2::text,
                            'order_id', $3::text,
                            'token_id', $4::text,
                            'side', $5::text,
                            'size', $6::float8,
                            'outcome', $7::text,
                            'status', $8::text,
                            'action', $9::text,
                            'freed_size', $10::float8,
                            'freed_notional', $11::float8,
                            'source', $12::text
                        )
                  WHERE NOT EXISTS (
                      SELECT 1 FROM system_events
                       WHERE component = 'fill_lifecycle'
                         AND event_type = 'trade_failed_reversal'
                         AND payload->>'account_id' = $1::text
                         AND payload->>'trade_id' = $2::text
                  )",
                &[
                    &account_id,
                    &trade_id,
                    &order_id,
                    &token_id,
                    &side,
                    &size,
                    &outcome,
                    &status,
                    &action,
                    &freed_size,
                    &freed_notional,
                    &source,
                ],
            )
            .await
            .map_err(|e| {
                SettlementRepoError::Db(format!("trade_failed_reversal 审计写入失败: {e}"))
            })?;
        tx.commit().await.map_err(|e| {
            SettlementRepoError::Db(format!("trade_failed_reversal 审计 COMMIT 失败: {e}"))
        })?;
        Ok(inserted > 0)
    }

    /// 从 `accounting_effects` 汇总指定 UTC 日的权威 PnL（禁止使用 `pnl_records`）。
    pub async fn daily_pnl_utc(
        &self,
        account_id: &str,
        utc_day: &str,
    ) -> Result<f64, SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let row = client
            .query_one(
                "SELECT COALESCE(SUM(pnl_delta), 0)::text AS total
                   FROM accounting_effects
                  WHERE account_id = $1
                    AND (settlement_ts AT TIME ZONE 'UTC')::date = $2::text::date",
                &[&account_id, &utc_day],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("daily_pnl 查询失败: {e}")))?;
        let total: String = row.get("total");
        total
            .parse::<f64>()
            .map_err(|e| SettlementRepoError::Db(format!("daily_pnl 解析失败: {e}")))
    }

    /// T-22-02：ACCOUNTED 结算缺失 `accounting_effects` 的只读审计查询。
    ///
    /// 返回 `(总数, 样本 settlement_id)`；调用方必须 fail-closed，禁止补建 effect。
    pub async fn accounted_settlements_missing_effects(
        &self,
        account_id: &str,
    ) -> Result<(i64, Vec<String>), SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let rows = client
            .query(
                "SELECT s.settlement_id, COUNT(*) OVER() AS total
                   FROM settlements s
                   LEFT JOIN accounting_effects e
                     ON e.account_id = s.account_id
                    AND e.settlement_id = s.settlement_id
                  WHERE s.account_id = $1
                    AND s.status = 'ACCOUNTED'
                    AND e.settlement_id IS NULL
                  ORDER BY s.settlement_id
                  LIMIT 20",
                &[&account_id],
            )
            .await
            .map_err(|e| {
                SettlementRepoError::Db(format!("ACCOUNTED effect 审计查询失败: {e}"))
            })?;
        if rows.is_empty() {
            return Ok((0, Vec::new()));
        }
        let total: i64 = rows[0].get("total");
        let sample = rows
            .iter()
            .map(|r| r.get::<_, String>("settlement_id"))
            .collect();
        Ok((total, sample))
    }

    /// T-22-03：扫描到期的未完成 settlement（只读；启动路径不发起重试）。
    ///
    /// 返回 `(总数, 样本 "settlement_id(status)")`。
    pub async fn due_unfinished_settlements(
        &self,
        account_id: &str,
    ) -> Result<(i64, Vec<String>), SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let rows = client
            .query(
                "SELECT settlement_id, status, COUNT(*) OVER() AS total
                   FROM settlements
                  WHERE account_id = $1
                    AND status IN ('PENDING', 'RETRYABLE')
                    AND (next_attempt_at IS NULL OR next_attempt_at <= now())
                  ORDER BY next_attempt_at, settlement_id
                  LIMIT 20",
                &[&account_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("未完成 settlement 扫描失败: {e}")))?;
        if rows.is_empty() {
            return Ok((0, Vec::new()));
        }
        let total: i64 = rows[0].get("total");
        let sample = rows
            .iter()
            .map(|r| {
                let sid: String = r.get("settlement_id");
                let status: String = r.get("status");
                format!("{sid}({status})")
            })
            .collect();
        Ok((total, sample))
    }

    /// 持久化 Halt 闩锁。
    pub async fn persist_halt(
        &self,
        account_id: &str,
        reason: &str,
        source: &str,
    ) -> Result<(), SettlementRepoError> {
        if reason.trim().is_empty() || source.trim().is_empty() {
            return Err(SettlementRepoError::Invalid(
                "persist_halt 需要非空 reason 与 source".into(),
            ));
        }
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        client
            .execute(
                "INSERT INTO settlement_gate_state
                     (account_id, halted, reason, source, halted_at)
                 VALUES ($1, true, $2, $3, now())
                 ON CONFLICT (account_id) DO UPDATE
                    SET halted = true, reason = EXCLUDED.reason,
                        source = EXCLUDED.source, halted_at = now(),
                        cleared_at = NULL, cleared_by = '', updated_at = now()",
                &[&account_id, &reason, &source],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("persist_halt 失败: {e}")))?;
        Ok(())
    }

    pub async fn load_gate_state(
        &self,
        account_id: &str,
    ) -> Result<Option<GateState>, SettlementRepoError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let row = client
            .query_opt(
                "SELECT halted, reason, source, halted_at::text AS halted_at, cleared_by
                   FROM settlement_gate_state WHERE account_id = $1",
                &[&account_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("load_gate_state 失败: {e}")))?;
        Ok(row.map(|r| GateState {
            halted: r.get("halted"),
            reason: r.get("reason"),
            source: r.get("source"),
            halted_at: r.get("halted_at"),
            cleared_by: r.get("cleared_by"),
        }))
    }

    /// 受控清除 Halt：必须提供操作者、恢复依据，并显式确认根因已修复。
    ///
    /// 清除与审计（`system_events.halt_cleared`）在同一事务内完成；未 Halt 时
    /// 返回 `cleared=false` 并保留原状态（不伪造“已清除”）。
    pub async fn clear_halt(
        &self,
        account_id: &str,
        actor: &str,
        reason: &str,
        recovery_confirmed: bool,
    ) -> Result<ClearHaltResult, SettlementRepoError> {
        if actor.trim().is_empty() {
            return Err(SettlementRepoError::Invalid(
                "clear_halt 需要明确的操作者（审计要求）".into(),
            ));
        }
        if reason.trim().is_empty() {
            return Err(SettlementRepoError::Invalid(
                "clear_halt 需要恢复依据/修复说明（审计要求）".into(),
            ));
        }
        if !recovery_confirmed {
            return Err(SettlementRepoError::Invalid(
                "clear_halt 必须先确认根因已修复（recovery_confirmed=true）".into(),
            ));
        }
        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;

        let row = tx
            .query_opt(
                "SELECT halted, reason, source
                   FROM settlement_gate_state
                  WHERE account_id = $1
                  FOR UPDATE",
                &[&account_id],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("clear_halt 读取失败: {e}")))?;
        let Some(row) = row else {
            return Err(SettlementRepoError::NotFound {
                settlement_id: account_id.to_string(),
            });
        };
        let halted: bool = row.get("halted");
        let previous_reason: String = row.get("reason");
        let previous_source: String = row.get("source");
        if !halted {
            tx.commit()
                .await
                .map_err(|e| SettlementRepoError::Db(format!("clear_halt COMMIT 失败: {e}")))?;
            return Ok(ClearHaltResult {
                cleared: false,
                previous_reason,
                previous_source,
            });
        }

        let n = tx
            .execute(
                "UPDATE settlement_gate_state
                    SET halted = false, cleared_at = now(), cleared_by = $2,
                        reason = '', updated_at = now()
                  WHERE account_id = $1 AND halted = true",
                &[&account_id, &actor],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("clear_halt 失败: {e}")))?;
        if n != 1 {
            return Err(SettlementRepoError::Db(
                "clear_halt 未命中预期行（并发状态变化）".into(),
            ));
        }
        tx.execute(
            "INSERT INTO system_events (component, event_type, severity, payload)
             VALUES ('settlement', 'halt_cleared', 'warning',
                     jsonb_build_object(
                         'account_id', $1::text,
                         'actor', $2::text,
                         'reason', $3::text,
                         'previous_reason', $4::text,
                         'previous_source', $5::text
                     ))",
            &[
                &account_id,
                &actor,
                &reason,
                &previous_reason,
                &previous_source,
            ],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("halt 审计写入失败: {e}")))?;
        tx.commit()
            .await
            .map_err(|e| SettlementRepoError::Db(format!("clear_halt COMMIT 失败: {e}")))?;

        Ok(ClearHaltResult {
            cleared: true,
            previous_reason,
            previous_source,
        })
    }
}

fn validate_identity_charset(field: &str, value: &str) -> Result<(), SettlementRepoError> {
    if value.chars().any(|c| c == '|' || c.is_control()) {
        return Err(SettlementRepoError::Invalid(format!(
            "{field} 含非法字符（`|` 或控制字符），无法参与无歧义身份编码"
        )));
    }
    Ok(())
}

fn validate_request(req: &SettlementCommitRequest<'_>) -> Result<(), SettlementRepoError> {
    if req.account_id.trim().is_empty() {
        return Err(SettlementRepoError::Invalid("account_id 为空".into()));
    }
    if req.settlement_id.trim().is_empty() {
        return Err(SettlementRepoError::Invalid("settlement_id 为空".into()));
    }
    if req.token_id.trim().is_empty() {
        return Err(SettlementRepoError::Invalid("token_id 为空".into()));
    }
    // R7-REV-005 / T-06：`effect_identity` 用 `|` 拼接，禁止字段自带分隔符/控制字符，
    // 否则不同身份可能拼出同一 raw 串（`("a|b","c")` vs `("a","b|c")`）。
    validate_identity_charset("account_id", req.account_id)?;
    validate_identity_charset("settlement_id", req.settlement_id)?;
    validate_identity_charset("token_id", req.token_id)?;
    if !req.outcome.is_finite() || !(0.0..=1.0).contains(&req.outcome) {
        return Err(SettlementRepoError::Invalid(format!(
            "outcome 非法: {}",
            req.outcome
        )));
    }
    if req.settlement_ts == 0 {
        return Err(SettlementRepoError::Invalid("settlement_ts 为 0".into()));
    }
    if !req.pnl_delta.is_finite() {
        return Err(SettlementRepoError::Invalid("pnl_delta 非有限".into()));
    }
    for fact in req.fills {
        if fact.account_id != req.account_id {
            return Err(SettlementRepoError::Invalid(format!(
                "成交账户不一致 trade_id={}",
                fact.trade_id
            )));
        }
        if fact.token_id != req.token_id {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 token 不一致 trade_id={}",
                fact.trade_id
            )));
        }
        if !matches!(fact.side.as_str(), "BUY" | "SELL") {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 side 非法 trade_id={} side={}",
                fact.trade_id, fact.side
            )));
        }
        if !fact.limit_price.is_finite() || fact.limit_price <= 0.0 {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 limit_price 非法 trade_id={} value={}",
                fact.trade_id, fact.limit_price
            )));
        }
        if !fact.filled_price.is_finite() || !(0.0..=1.0).contains(&fact.filled_price) {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 filled_price 非法 trade_id={} value={}",
                fact.trade_id, fact.filled_price
            )));
        }
        if !fact.size.is_finite() || fact.size <= 0.0 {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 size 非法 trade_id={} value={}",
                fact.trade_id, fact.size
            )));
        }
        if !fact.fee.is_finite() || fact.fee < 0.0 {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 fee 非法 trade_id={} value={}",
                fact.trade_id, fact.fee
            )));
        }
        if fact.filled_at == 0 {
            return Err(SettlementRepoError::Invalid(format!(
                "成交 filled_at 为 0 trade_id={}",
                fact.trade_id
            )));
        }
        if fact
            .client_order_id
            .as_deref()
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            return Err(SettlementRepoError::FillIdentity {
                trade_id: fact.trade_id.clone(),
                reason: "缺少 client_order_id".into(),
            });
        }
        if !matches!(fact.direction.as_deref(), Some("BUY_YES") | Some("BUY_NO")) {
            return Err(SettlementRepoError::FillIdentity {
                trade_id: fact.trade_id.clone(),
                reason: "缺少权威方向 BUY_YES/BUY_NO".into(),
            });
        }
    }
    Ok(())
}

/// `AlreadyApplied` 的完整身份校验（P0-01 / P1-08）：
/// 1. `settlements` 行存在、`ACCOUNTED`、`accounting_effect_id` 与本次派生一致；
/// 2. settlement 行的 token / outcome / ts / pnl 与 effect 一致；
/// 3. **数据库已持久化的成交集合**（按 token + settled_at 关联）与本次 `req.fills`
///    的规范化摘要完全一致。
///
/// 说明：`fills` 表没有 `settlement_id` 外键（Schema v3.1 冻结），因此用
/// `(account_id, token_id, status='settled', settled_at = settlement_ts)` 关联。
/// 二元市场每个 token 只结算一次，该关联在当前模型内唯一。
async fn validate_already_applied<C: tokio_postgres::GenericClient + Sync>(
    client: &C,
    req: &SettlementCommitRequest<'_>,
    expected_effect_id: &str,
) -> Result<(), SettlementRepoError> {
    let conflict = |reason: String| SettlementRepoError::Conflict {
        settlement_id: req.settlement_id.to_string(),
        reason,
    };

    // 1) settlement 行与 effect 关联。
    let row = client
        .query_opt(
            "SELECT status,
                    COALESCE(accounting_effect_id, '')      AS effect_id,
                    token_id,
                    outcome::text                            AS outcome_text,
                    EXTRACT(EPOCH FROM settlement_ts)::bigint AS ts_epoch,
                    COALESCE(pnl_delta, 0)::text             AS pnl_text
               FROM settlements
              WHERE account_id = $1 AND settlement_id = $2",
            &[&req.account_id, &req.settlement_id],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("settlement 行校验失败: {e}")))?;
    let Some(row) = row else {
        return Err(conflict(
            "accounting_effects 存在但 settlements 行缺失（关联损坏）".into(),
        ));
    };
    let status: String = row.get("status");
    if status != "ACCOUNTED" {
        return Err(conflict(format!(
            "accounting_effects 存在但 settlement status={status}（期望 ACCOUNTED）"
        )));
    }
    let effect_id: String = row.get("effect_id");
    if effect_id != expected_effect_id {
        return Err(conflict(format!(
            "settlement.accounting_effect_id 与派生 effect 不一致: db={effect_id} expected={expected_effect_id}"
        )));
    }
    let token_id: String = row.get("token_id");
    if token_id != req.token_id {
        return Err(conflict(format!(
            "settlement.token_id 不一致: db={token_id} req={}",
            req.token_id
        )));
    }
    let outcome_text: String = row.get("outcome_text");
    if num_outcome_text(&outcome_text)? != num_outcome(req.outcome)? {
        return Err(conflict(format!(
            "settlement.outcome 不一致: db={outcome_text} req={}",
            req.outcome
        )));
    }
    let ts_epoch: i64 = row.get("ts_epoch");
    let req_ts = i64::try_from(req.settlement_ts)
        .map_err(|_| SettlementRepoError::Invalid("settlement_ts 超出 i64".into()))?;
    if ts_epoch != req_ts {
        return Err(conflict(format!(
            "settlement.settlement_ts 不一致: db={ts_epoch} req={}",
            req.settlement_ts
        )));
    }
    let pnl_text: String = row.get("pnl_text");
    if num_pnl_text(&pnl_text)? != num_pnl(req.pnl_delta)? {
        return Err(conflict(format!(
            "settlement.pnl_delta 与本次请求不一致: db={pnl_text} req={}",
            req.pnl_delta
        )));
    }

    // 2) 数据库已持久化的成交集合（`pnl_records` 审计关联）。
    let rows = client
        .query(
            "SELECT f.trade_id,
                    f.exchange_order_id,
                    f.client_order_id,
                    o.direction,
                    f.token_id,
                    f.side,
                    COALESCE(f.limit_price::text, '0') AS limit_price,
                    f.filled_price::text          AS filled_price,
                    f.size::text                  AS size,
                    f.fee::text                   AS fee,
                    f.fee_rate_bps::text          AS fee_rate_bps,
                    EXTRACT(EPOCH FROM f.filled_at)::bigint AS filled_at
               FROM pnl_records p
               JOIN fills f ON f.fill_id = p.fill_id
               LEFT JOIN orders o ON o.order_id = f.order_id
              WHERE p.platform = $1
                AND p.account_id = $2
                AND p.settlement_id = $3
                AND p.pnl_type = 'realized_fill'",
            &[&PLATFORM, &req.account_id, &req.settlement_id],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("已持久化成交集合查询失败: {e}")))?;

    let mut db_fills = Vec::with_capacity(rows.len());
    for row in &rows {
        let client_order_id: Option<String> = row.get("client_order_id");
        let direction: Option<String> = row.get("direction");
        let fee_rate_bps: Option<String> = row.get("fee_rate_bps");
        db_fills.push(
            CanonicalFill::from_db_parts(
                row.get("trade_id"),
                row.get("exchange_order_id"),
                client_order_id.as_deref(),
                direction.as_deref(),
                row.get("token_id"),
                row.get("side"),
                row.get("limit_price"),
                row.get("filled_price"),
                row.get("size"),
                row.get("fee"),
                fee_rate_bps.as_deref(),
                row.get("filled_at"),
            )
            .map_err(|e| SettlementRepoError::Db(format!("DB 成交规范化失败: {e}")))?,
        );
    }
    let mut req_fills = Vec::with_capacity(req.fills.len());
    for fact in req.fills {
        req_fills.push(CanonicalFill::from_fact(fact).map_err(SettlementRepoError::Invalid)?);
    }

    let db_digest =
        fill_set_digest(&mut db_fills).map_err(|e| conflict(format!("DB 成交集合非法: {e}")))?;
    let req_digest = fill_set_digest(&mut req_fills)
        .map_err(|e| SettlementRepoError::Invalid(format!("请求成交集合非法: {e}")))?;

    if db_digest != req_digest {
        return Err(conflict(format!(
            "持久化成交集合与本次请求不一致（{}）db={} req={}",
            digest_hint(&db_fills, &req_fills),
            &db_digest[..12.min(db_digest.len())],
            &req_digest[..12.min(req_digest.len())],
        )));
    }
    Ok(())
}

fn effect_identity(req: &SettlementCommitRequest<'_>) -> Result<String, SettlementRepoError> {
    let raw = format!(
        "{}|{}|{}|{}|{}|{}",
        req.account_id,
        req.settlement_id,
        req.token_id,
        req.outcome,
        req.settlement_ts,
        req.pnl_delta
    );
    Ok(format!("eff-{}", &sha256_hex(raw.as_bytes())[..32]))
}

/// 逻辑结算身份解析结果（DEC-0012 v4）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentityResolution {
    pub settlement_id: String,
    pub winning_asset_id: String,
    pub created: bool,
}

/// 同一事务内的身份解析（显式锁定流程，禁用 CTE）：
/// 1) condition 终态存在且 winner 一致；
/// 2) `sik:account:condition` advisory lock；
/// 3) SELECT 既有行 → 比对 winner；无行则派生 sid 并 INSERT（唯一索引兜底）。
#[allow(clippy::too_many_arguments)]
async fn resolve_identity_in_tx(
    tx: &Transaction<'_>,
    account_id: &str,
    condition_raw: &str,
    winning_raw: &str,
    token_id: &str,
    outcome_text: &str,
    ts: DateTime<Utc>,
    forced_sid: Option<&str>,
) -> Result<IdentityResolution, SettlementRepoError> {
    let cid = normalize_condition_id(condition_raw)
        .map_err(|e| SettlementRepoError::Invalid(format!("condition_id: {e}")))?;
    let wid = normalize_winning_asset_id(winning_raw)
        .map_err(|e| SettlementRepoError::Invalid(format!("winning_asset_id: {e}")))?;

    // 1) condition 终态必须存在且 winner 一致；不得在候选阶段结算。
    let final_row = tx
        .query_opt(
            "SELECT winning_asset_id FROM condition_resolutions
              WHERE chain_id = $1 AND protocol = $2 AND condition_id = $3",
            &[&137i64, &"polymarket-clob", &cid],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("condition 终态查询失败: {e}")))?;
    let Some(row) = final_row else {
        return Err(SettlementRepoError::Conflict {
            settlement_id: cid.clone(),
            reason: "condition 尚未达到终态（禁止候选结算）".into(),
        });
    };
    let final_wid: String = row.get(0);
    if final_wid != wid {
        return Err(SettlementRepoError::Conflict {
            settlement_id: cid,
            reason: format!("condition 终态 winner={final_wid}，本次={wid}"),
        });
    }

    // 2) 身份锁：长度前缀编码，跨账户同 condition 互不阻塞。
    let lock_key = format!("{}:{}:{}", account_id.len(), account_id, cid);
    tx.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))",
        &[&lock_key],
    )
    .await
    .map_err(|e| SettlementRepoError::Db(format!("身份 advisory lock 获取失败: {e}")))?;

    // 3) 显式 SELECT → 比对 / INSERT。
    let existing = tx
        .query_opt(
            "SELECT settlement_id, winning_asset_id FROM settlements
              WHERE account_id = $1 AND condition_id = $2",
            &[&account_id, &cid],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("身份查询失败: {e}")))?;
    if let Some(row) = existing {
        let sid: String = row.get(0);
        let existing_wid: String = row.get(1);
        if existing_wid != wid {
            return Err(SettlementRepoError::Conflict {
                settlement_id: sid,
                reason: format!("同 condition 已绑定不同 winner: db={existing_wid} incoming={wid}"),
            });
        }
        return Ok(IdentityResolution {
            settlement_id: sid,
            winning_asset_id: existing_wid,
            created: false,
        });
    }

    let sid = match forced_sid {
        Some(s) => s.to_string(),
        None => derive_settlement_id(&cid, &wid)
            .map_err(|e| SettlementRepoError::Invalid(format!("settlement_id 派生失败: {e}")))?,
    };
    let insert = tx
        .execute(
            "INSERT INTO settlements (
                 account_id, settlement_id, platform, token_id, outcome,
                 settlement_ts, status, received_at,
                 condition_id, winning_asset_id, id_algo_version
             )
             VALUES ($1, $2, $3, $4, $5::text::numeric, $6, 'PENDING', $6, $7, $8, $9)",
            &[
                &account_id,
                &sid,
                &PLATFORM,
                &token_id,
                &outcome_text,
                &ts,
                &cid,
                &wid,
                &1i64,
            ],
        )
        .await;
    if let Err(e) = insert {
        if e.code() == Some(&tokio_postgres::error::SqlState::UNIQUE_VIOLATION) {
            return Err(SettlementRepoError::Conflict {
                settlement_id: sid,
                reason: "结算身份唯一冲突（异常路径，非幂等重放）".into(),
            });
        }
        return Err(SettlementRepoError::Db(format!(
            "settlements 身份写入失败: {e}"
        )));
    }

    Ok(IdentityResolution {
        settlement_id: sid,
        winning_asset_id: wid,
        created: true,
    })
}

async fn ensure_fill_settled(
    tx: &Transaction<'_>,
    account_id: &str,
    fact: &FillFact,
    settled_at: &DateTime<Utc>,
) -> Result<(i64, i64), SettlementRepoError> {
    let client_order_id = fact.client_order_id.clone().unwrap();
    let direction = fact.direction.clone().unwrap();
    let size = num_size(fact.size)?;
    let limit_price = num_price(fact.limit_price)?;
    let filled_price = num_price(fact.filled_price)?;
    let fee = num_fee(fact.fee)?;
    let fee_rate_bps = fact.fee_rate_bps.map(|v| v.to_string());
    let filled_at = to_ts(fact.filled_at)?;

    // 1) 保证订单行存在并与 token/side/direction 一致。
    let order_row = tx
        .query_opt(
            "INSERT INTO orders (
                 platform, account_id, client_order_id, exchange_order_id,
                 token_id, side, direction, requested_size,
                 filled_size, remaining_size, status, metadata
             )
             VALUES (
                 'polymarket', $1, $2, $3, $4, $5, $6,
                 $7::text::numeric, 0, $7::text::numeric, 'received',
                 '{\"source\":\"settlement_d1\"}'::jsonb
             )
             ON CONFLICT (platform, account_id, client_order_id)
             DO UPDATE SET
                 exchange_order_id = CASE
                     WHEN orders.exchange_order_id = '' THEN EXCLUDED.exchange_order_id
                     ELSE orders.exchange_order_id
                 END,
                 updated_at = now()
             RETURNING order_id, token_id, side, direction, exchange_order_id",
            &[
                &account_id,
                &client_order_id,
                &fact.exchange_order_id,
                &fact.token_id,
                &fact.side,
                &direction,
                &size,
            ],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("orders upsert 失败: {e}")))?
        .ok_or_else(|| SettlementRepoError::Db("orders upsert 未返回行".into()))?;

    let order_id: i64 = order_row.get("order_id");
    let existing_token: String = order_row.get("token_id");
    let existing_side: String = order_row.get("side");
    let existing_direction: String = order_row.get("direction");
    let existing_exchange: String = order_row.get("exchange_order_id");
    if existing_token != fact.token_id
        || existing_side != fact.side
        || existing_direction != direction
    {
        return Err(SettlementRepoError::Conflict {
            settlement_id: fact.trade_id.clone(),
            reason: format!("订单 {client_order_id} 的 token/side/direction 不一致"),
        });
    }
    // P2-04：已有订单的交易所订单号必须一致（空值允许被本次填入）。
    if !existing_exchange.trim().is_empty() && existing_exchange != fact.exchange_order_id {
        return Err(SettlementRepoError::Conflict {
            settlement_id: fact.trade_id.clone(),
            reason: format!(
                "订单 {client_order_id} 的 exchange_order_id 不一致: db={existing_exchange} req={}",
                fact.exchange_order_id
            ),
        });
    }

    // 2) 插入 fill（幂等）；首次插入才累加订单聚合。
    let inserted = tx
        .query_opt(
            "INSERT INTO fills (
                 platform, account_id, order_id, client_order_id,
                 exchange_order_id, trade_id, token_id, side,
                 limit_price, filled_price, size, fee, status, filled_at,
                 source, exchange_trade_ts, fee_rate_bps
             )
             VALUES (
                 'polymarket', $1, $2, $3, $4, $5, $6, $7,
                 $8::text::numeric, $9::text::numeric, $10::text::numeric,
                 $11::text::numeric, 'settled', $12, 'wal_projection', $12,
                 $13::text::numeric
             )
             ON CONFLICT (platform, account_id, trade_id)
                 WHERE trade_id <> ''
             DO NOTHING
             RETURNING fill_id",
            &[
                &account_id,
                &order_id,
                &client_order_id,
                &fact.exchange_order_id,
                &fact.trade_id,
                &fact.token_id,
                &fact.side,
                &limit_price,
                &filled_price,
                &size,
                &fee,
                &filled_at,
                &fee_rate_bps,
            ],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("fills upsert 失败: {e}")))?;

    if inserted.is_some() {
        // P2-03：结算投影首次创建订单时 `requested_size = 本笔 size`（订单原始委托量未知，
        // 不得伪造）；随成交累计后按“已成交量是否覆盖 requested_size”推进状态。
        tx.execute(
            "UPDATE orders
                SET filled_size = filled_size + $2::text::numeric,
                    requested_size = GREATEST(requested_size, filled_size + $2::text::numeric),
                    remaining_size = GREATEST(requested_size, filled_size + $2::text::numeric)
                                     - (filled_size + $2::text::numeric),
                    status = CASE
                        WHEN status IN ('filled', 'cancelled') THEN status
                        WHEN filled_size + $2::text::numeric >= requested_size THEN 'filled'
                        ELSE 'partial_filled'
                    END,
                    updated_at = now()
              WHERE order_id = $1",
            &[&order_id, &size],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("orders 聚合更新失败: {e}")))?;
    } else {
        // 已存在 → 校验关键字段，冲突不得覆盖。
        let row = tx
            .query_opt(
                "SELECT
                     (order_id = $3)                        AS order_eq,
                     (client_order_id = $4)                 AS client_eq,
                     (exchange_order_id = $5)               AS exchange_eq,
                     (side = $6)                            AS side_eq,
                     (token_id = $7)                        AS token_eq,
                     (filled_price = $8::text::numeric)     AS price_eq,
                     (size = $9::text::numeric)             AS size_eq,
                     (fee = $10::text::numeric)             AS fee_eq,
                     (limit_price IS NOT DISTINCT FROM $11::text::numeric) AS limit_eq,
                     (filled_at = $12)                      AS filled_at_eq,
                     (fee_rate_bps IS NOT DISTINCT FROM $13::text::numeric) AS fee_bps_eq
                 FROM fills
                 WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
                &[
                    &account_id,
                    &fact.trade_id,
                    &order_id,
                    &client_order_id,
                    &fact.exchange_order_id,
                    &fact.side,
                    &fact.token_id,
                    &filled_price,
                    &size,
                    &fee,
                    &limit_price,
                    &filled_at,
                    &fee_rate_bps,
                ],
            )
            .await
            .map_err(|e| SettlementRepoError::Db(format!("fills 冲突校验失败: {e}")))?;
        if let Some(row) = row {
            let checks = [
                ("order_id", row.get::<_, bool>("order_eq")),
                ("client_order_id", row.get::<_, bool>("client_eq")),
                ("exchange_order_id", row.get::<_, bool>("exchange_eq")),
                ("side", row.get::<_, bool>("side_eq")),
                ("token_id", row.get::<_, bool>("token_eq")),
                ("filled_price", row.get::<_, bool>("price_eq")),
                ("size", row.get::<_, bool>("size_eq")),
                ("fee", row.get::<_, bool>("fee_eq")),
                ("limit_price", row.get::<_, bool>("limit_eq")),
                ("filled_at", row.get::<_, bool>("filled_at_eq")),
                ("fee_rate_bps", row.get::<_, bool>("fee_bps_eq")),
            ];
            let mismatched: Vec<&str> = checks
                .iter()
                .filter(|(_, ok)| !ok)
                .map(|(name, _)| *name)
                .collect();
            if !mismatched.is_empty() {
                return Err(SettlementRepoError::Conflict {
                    settlement_id: fact.trade_id.clone(),
                    reason: format!("成交字段与既有 fill 不一致: {}", mismatched.join(", ")),
                });
            }
        }
    }

    // 3) 结算状态与时间（幂等更新）。
    tx.execute(
        "UPDATE fills
            SET status = 'settled', settled_at = $3
          WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
        &[&account_id, &fact.trade_id, settled_at],
    )
    .await
    .map_err(|e| SettlementRepoError::Db(format!("fills 结算更新失败: {e}")))?;

    let fill_id: i64 = tx
        .query_one(
            "SELECT fill_id FROM fills
              WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
            &[&account_id, &fact.trade_id],
        )
        .await
        .map_err(|e| SettlementRepoError::Db(format!("读取 fill_id 失败: {e}")))?
        .get(0);

    Ok((fill_id, order_id))
}

async fn commit(
    tx: Transaction<'_>,
    policy: &std::sync::Mutex<CommitPolicy>,
) -> Result<(), SettlementRepoError> {
    let ambiguous = {
        let mut p = policy.lock().unwrap();
        if *p == CommitPolicy::AmbiguousOnce {
            *p = CommitPolicy::Os;
            true
        } else {
            false
        }
    };
    tx.commit().await.map_err(|e| {
        // COMMIT 阶段失败可能是“服务端已提交、客户端收到错误”，
        // 不得归类为确定失败；必须由调用方按 (account_id, settlement_id) 查询判定。
        SettlementRepoError::Ambiguous(format!("COMMIT 结果不确定: {e}"))
    })?;
    if ambiguous {
        return Err(SettlementRepoError::Ambiguous(
            "模拟：COMMIT 已成功但客户端收到错误".into(),
        ));
    }
    Ok(())
}

fn num_price(v: f64) -> Result<String, SettlementRepoError> {
    quantize(v, PRICE_SCALE, "price").map_err(SettlementRepoError::Invalid)
}

fn num_size(v: f64) -> Result<String, SettlementRepoError> {
    quantize(v, SIZE_SCALE, "size").map_err(SettlementRepoError::Invalid)
}

fn num_fee(v: f64) -> Result<String, SettlementRepoError> {
    quantize(v, FEE_SCALE, "fee").map_err(SettlementRepoError::Invalid)
}

fn num_outcome(v: f64) -> Result<String, SettlementRepoError> {
    quantize(v, OUTCOME_SCALE, "outcome").map_err(SettlementRepoError::Invalid)
}

fn num_pnl(v: f64) -> Result<String, SettlementRepoError> {
    quantize(v, PNL_SCALE, "pnl").map_err(SettlementRepoError::Invalid)
}

fn num_outcome_text(text: &str) -> Result<String, SettlementRepoError> {
    crate::fast::fill_identity::quantize_text(text, OUTCOME_SCALE, "outcome")
        .map_err(SettlementRepoError::Invalid)
}

fn num_pnl_text(text: &str) -> Result<String, SettlementRepoError> {
    crate::fast::fill_identity::quantize_text(text, PNL_SCALE, "pnl")
        .map_err(SettlementRepoError::Invalid)
}

fn to_ts(secs: u64) -> Result<DateTime<Utc>, SettlementRepoError> {
    let secs_i64 = i64::try_from(secs)
        .map_err(|_| SettlementRepoError::Invalid(format!("时间戳超出 i64 范围: {secs}")))?;
    Utc.timestamp_opt(secs_i64, 0)
        .single()
        .ok_or_else(|| SettlementRepoError::Invalid(format!("非法时间戳: {secs}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fast::pg_test_support::{acquire_migration_lock, dsn, ensure_schema};
    use std::collections::HashMap;

    async fn test_repo() -> Option<SettlementRepo> {
        // T-21 / RUST-SKIP-001：缺失 PG 时 panic，不返回 None 静默跳过。
        let dsn = dsn().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let mut repo = SettlementRepo::from_conn_str(&dsn, 4).expect("构建 PG 连接池失败");
        ensure_schema(&repo.pool).await;
        // 既有测试断言以请求 sid 为键；夹具沿用请求 sid（生产默认派生）。
        repo.set_force_request_settlement_id(true);
        Some(repo)
    }

    fn fact(
        account: &str,
        trade: &str,
        client: &str,
        token: &str,
        price: f64,
        size: f64,
    ) -> FillFact {
        FillFact {
            account_id: account.into(),
            trade_id: trade.into(),
            exchange_order_id: format!("ex-{trade}"),
            client_order_id: Some(client.into()),
            direction: Some("BUY_YES".into()),
            token_id: token.into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_001_000,
        }
    }

    /// 测试夹具：由 sid seed 生成确定性 64-hex condition（每测试唯一）。
    fn test_cid(seed: &str) -> String {
        sha256_hex(seed.as_bytes())
    }

    fn request<'a>(
        account: &'a str,
        sid: &'a str,
        token: &'a str,
        ts: u64,
        pnl: f64,
        fills: &'a [FillFact],
    ) -> SettlementCommitRequest<'a> {
        let cid: &'static str = Box::leak(test_cid(sid).into_boxed_str());
        SettlementCommitRequest {
            account_id: account,
            settlement_id: sid,
            token_id: token,
            outcome: 1.0,
            settlement_ts: ts,
            pnl_delta: pnl,
            condition_id: Some(cid),
            winning_asset_id: Some("1"),
            fills,
        }
    }

    async fn scalar_i64(
        repo: &SettlementRepo,
        sql: &str,
        params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
    ) -> i64 {
        let c = repo.pool.get().await.unwrap();
        c.query_one(sql, params).await.unwrap().get(0)
    }

    #[tokio::test]
    async fn test_first_settlement_writes_effect_settlement_and_fill() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-first";
        let mut facts = vec![
            fact(account, "tr-d1-1", "cli-d1-1", "tok-d1", 0.5, 10.0),
            fact(account, "tr-d1-2", "cli-d1-1", "tok-d1", 0.5, 2.0),
        ];
        // 同一 client_order_id 的多笔 partial fill 共享同一个 exchange_order_id。
        facts[1].exchange_order_id = facts[0].exchange_order_id.clone();
        let out = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-d1-first",
                "tok-d1",
                1_700_001_100,
                12.0,
                &facts,
            ))
            .await
            .unwrap();
        assert!(matches!(
            out,
            CommitOutcome::Applied {
                fills_updated: 2,
                ..
            }
        ));

        let c = repo.pool.get().await.unwrap();
        let row = c
            .query_one(
                "SELECT status, COALESCE(pnl_delta,0)::text AS pnl
                   FROM settlements WHERE account_id=$1 AND settlement_id='stl-d1-first'",
                &[&account],
            )
            .await
            .unwrap();
        let status: String = row.get("status");
        let pnl: String = row.get("pnl");
        assert_eq!(status, "ACCOUNTED");
        assert_eq!(pnl.parse::<f64>().unwrap(), 12.0);

        let settled: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM fills WHERE account_id=$1 AND token_id='tok-d1' AND status='settled'",
            &[&account],
        )
        .await;
        assert_eq!(settled, 2);
    }

    #[tokio::test]
    async fn test_duplicate_settlement_is_idempotent_and_conflict_rejected() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-idem";
        let facts = vec![fact(account, "tr-idem", "cli-idem", "tok-idem", 0.4, 5.0)];
        let ts = 1_700_001_200;
        let first = repo
            .commit_settlement_seeded(&request(account, "stl-idem", "tok-idem", ts, 5.0, &facts))
            .await
            .unwrap();
        assert!(matches!(first, CommitOutcome::Applied { .. }));

        let second = repo
            .commit_settlement_seeded(&request(account, "stl-idem", "tok-idem", ts, 5.0, &facts))
            .await
            .unwrap();
        assert!(matches!(second, CommitOutcome::AlreadyApplied { .. }));

        let effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-idem'",
            &[&account],
        )
        .await;
        assert_eq!(effects, 1, "重复结算不得产生第二笔 effect");

        // 相同身份、不同 pnl → 冲突，不得覆盖
        let err = repo
            .commit_settlement_seeded(&request(account, "stl-idem", "tok-idem", ts, 9.0, &facts))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");

        let pnl: String = repo
            .pool
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT pnl_delta::text FROM accounting_effects
                  WHERE account_id=$1 AND settlement_id='stl-idem'",
                &[&account],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(pnl.parse::<f64>().unwrap(), 5.0, "冲突不得覆盖既有 effect");
    }

    #[tokio::test]
    async fn test_concurrent_duplicate_settlement_exactly_one_effect() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let dsn = dsn().unwrap();
        let mut other = SettlementRepo::from_conn_str(&dsn, 4).unwrap();
        other.set_force_request_settlement_id(true);
        let account = "acct-d1-conc";
        let facts = vec![fact(account, "tr-conc", "cli-conc", "tok-conc", 0.5, 4.0)];
        let ts = 1_700_001_300;

        let req1 = request(account, "stl-conc", "tok-conc", ts, 4.0, &facts);
        let req2 = request(account, "stl-conc", "tok-conc", ts, 4.0, &facts);
        let r1 = repo.commit_settlement_seeded(&req1);
        let r2 = other.commit_settlement_seeded(&req2);
        let (a, b) = tokio::join!(r1, r2);
        assert!(a.is_ok(), "{a:?}");
        assert!(b.is_ok(), "{b:?}");
        let applied = usize::from(matches!(a.unwrap(), CommitOutcome::Applied { .. }))
            + usize::from(matches!(b.unwrap(), CommitOutcome::Applied { .. }));
        assert_eq!(applied, 1, "并发重复结算只能有一次真正写入");

        let effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-conc'",
            &[&account],
        )
        .await;
        assert_eq!(effects, 1);
    }

    /// R7-REV-001 / T-01：不同 settlement_id 并发争抢同一 `(account, token)`。
    ///
    /// 三层防御下必须：恰一个 `Applied`、另一个 `Conflict`；该 (account, token)
    /// 恰 1 行 effect；失败 sid 无孤儿 `pnl_records`；重复 20 轮无穿透。
    #[tokio::test]
    async fn test_concurrent_different_settlement_ids_same_token_exactly_one_wins() {
        let Some(repo) = test_repo().await else {
            panic!("T-01 并发测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let dsn = dsn().expect("TRADING_DATABASE_URL");
        let mut other = SettlementRepo::from_conn_str(&dsn, 4).unwrap();
        other.set_force_request_settlement_id(true);

        for round in 0..20u64 {
            let account = format!("acct-d1-race-{round}");
            let token = format!("tok-d1-race-{round}");
            let facts_a = vec![fact(
                &account,
                &format!("tr-a-{round}"),
                &format!("cli-a-{round}"),
                &token,
                0.5,
                4.0,
            )];
            let facts_b = vec![fact(
                &account,
                &format!("tr-b-{round}"),
                &format!("cli-b-{round}"),
                &token,
                0.5,
                6.0,
            )];
            let sid_a = format!("stl-a-{round}");
            let sid_b = format!("stl-b-{round}");
            let ts = 1_700_002_000 + round;

            let req_a = request(&account, &sid_a, &token, ts, 0.0, &facts_a);
            let req_b = request(&account, &sid_b, &token, ts, 0.0, &facts_b);
            let (ra, rb) = tokio::join!(
                repo.commit_settlement_seeded(&req_a),
                other.commit_settlement_seeded(&req_b)
            );

            let a_applied = matches!(&ra, Ok(CommitOutcome::Applied { .. }));
            let b_applied = matches!(&rb, Ok(CommitOutcome::Applied { .. }));
            let a_conflict = matches!(&ra, Err(SettlementRepoError::Conflict { .. }));
            let b_conflict = matches!(&rb, Err(SettlementRepoError::Conflict { .. }));

            assert_eq!(
                u8::from(a_applied) + u8::from(b_applied),
                1,
                "round {round}: 必须恰一个 Applied；a={ra:?} b={rb:?}"
            );
            assert_eq!(
                u8::from(a_conflict) + u8::from(b_conflict),
                1,
                "round {round}: 另一个必须是 Conflict；a={ra:?} b={rb:?}"
            );

            let effects: i64 = scalar_i64(
                &repo,
                "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND token_id=$2",
                &[&account, &token],
            )
            .await;
            assert_eq!(
                effects, 1,
                "round {round}: (account, token) 必须恰一行 effect"
            );

            let failed_sid = if a_applied { &sid_b } else { &sid_a };
            let orphans: i64 = scalar_i64(
                &repo,
                "SELECT count(*) FROM pnl_records WHERE account_id=$1 AND settlement_id=$2",
                &[&account, failed_sid],
            )
            .await;
            assert_eq!(orphans, 0, "round {round}: 失败 sid 不得留下 pnl_records");
        }
    }

    /// R7-REV-001 / T-01 测试 A：同一 settlement_id 并发重复提交必须保持幂等，
    /// advisory lock 不得把 AlreadyApplied 变成 Conflict。
    #[tokio::test]
    async fn test_concurrent_same_settlement_id_stays_idempotent() {
        let Some(repo) = test_repo().await else {
            panic!("T-01 并发测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let dsn = dsn().expect("TRADING_DATABASE_URL");
        let mut other = SettlementRepo::from_conn_str(&dsn, 4).unwrap();
        other.set_force_request_settlement_id(true);

        let account = "acct-d1-same-sid";
        let token = "tok-d1-same-sid";
        let mut facts = vec![
            fact(account, "tr-same-1", "cli-same", token, 0.5, 4.0),
            fact(account, "tr-same-2", "cli-same", token, 0.5, 6.0),
        ];
        // 同一 client_order_id 的多笔 partial fill 必须共享 exchange_order_id。
        facts[1].exchange_order_id = facts[0].exchange_order_id.clone();
        let sid = "stl-same-sid";
        let ts = 1_700_003_000;
        let req1 = request(account, sid, token, ts, 10.0, &facts);
        let req2 = request(account, sid, token, ts, 10.0, &facts);

        let (a, b) = tokio::join!(
            repo.commit_settlement_seeded(&req1),
            other.commit_settlement_seeded(&req2)
        );
        let applied = u8::from(matches!(&a, Ok(CommitOutcome::Applied { .. })))
            + u8::from(matches!(&b, Ok(CommitOutcome::Applied { .. })));
        let already = u8::from(matches!(&a, Ok(CommitOutcome::AlreadyApplied { .. })))
            + u8::from(matches!(&b, Ok(CommitOutcome::AlreadyApplied { .. })));
        assert_eq!(applied, 1, "a={a:?} b={b:?}");
        assert_eq!(already, 1, "a={a:?} b={b:?}");

        let effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND token_id=$2",
            &[&account, &token],
        )
        .await;
        assert_eq!(effects, 1);
        let audits: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM pnl_records WHERE account_id=$1 AND settlement_id=$2",
            &[&account, &sid],
        )
        .await;
        assert_eq!(audits, facts.len() as i64, "同 sid 不得重复写审计行");
    }

    /// R7-REV-001 / T-01 测试 B：不同账户、同一 token、不同 sid 必须互不冲突。
    #[tokio::test]
    async fn test_concurrent_different_accounts_same_token_do_not_conflict() {
        let Some(repo) = test_repo().await else {
            panic!("T-01 并发测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let dsn = dsn().expect("TRADING_DATABASE_URL");
        let mut other = SettlementRepo::from_conn_str(&dsn, 4).unwrap();
        other.set_force_request_settlement_id(true);

        let account_a = "acct-d1-multi-a";
        let account_b = "acct-d1-multi-b";
        let token = "tok-d1-multi";
        let facts_a = vec![fact(
            account_a,
            "tr-multi-a",
            "cli-multi-a",
            token,
            0.5,
            4.0,
        )];
        let facts_b = vec![fact(
            account_b,
            "tr-multi-b",
            "cli-multi-b",
            token,
            0.5,
            6.0,
        )];
        let ts = 1_700_004_000;
        let req_a = request(account_a, "stl-multi-a", token, ts, 4.0, &facts_a);
        let req_b = request(account_b, "stl-multi-b", token, ts, 0.0, &facts_b);

        let (ra, rb) = tokio::join!(
            repo.commit_settlement_seeded(&req_a),
            other.commit_settlement_seeded(&req_b)
        );
        assert!(
            matches!(ra, Ok(CommitOutcome::Applied { .. })),
            "账户 A 必须成功: {ra:?}"
        );
        assert!(
            matches!(rb, Ok(CommitOutcome::Applied { .. })),
            "账户 B 不得被误判 Conflict: {rb:?}"
        );

        let a_effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND token_id=$2",
            &[&account_a, &token],
        )
        .await;
        let b_effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND token_id=$2",
            &[&account_b, &token],
        )
        .await;
        assert_eq!(a_effects, 1);
        assert_eq!(b_effects, 1);
    }

    /// R7-REV-010 / DEC-0011：settlement 路径同样必须按账户隔离 client_order_id。
    #[tokio::test]
    async fn test_settlement_same_client_order_id_across_accounts_isolated() {
        let Some(repo) = test_repo().await else {
            panic!("T-08 多账户测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let account_a = "acct-t08-stl-a";
        let account_b = "acct-t08-stl-b";
        let client = "cli-t08-stl-shared";
        let token = "tok-t08-stl";

        let facts_a = vec![fact(account_a, "tr-t08-stl-a", client, token, 0.5, 10.0)];
        let facts_b = vec![fact(account_b, "tr-t08-stl-b", client, token, 0.5, 10.0)];
        let ts = 1_700_009_000;
        let req_a = request(account_a, "stl-t08-a", token, ts, 0.0, &facts_a);
        let req_b = request(account_b, "stl-t08-b", token, ts, 0.0, &facts_b);

        assert!(matches!(
            repo.commit_settlement_seeded(&req_a).await,
            Ok(CommitOutcome::Applied { .. })
        ));
        assert!(matches!(
            repo.commit_settlement_seeded(&req_b).await,
            Ok(CommitOutcome::Applied { .. })
        ));

        let client_conn = repo.pool.get().await.unwrap();
        let orders = client_conn
            .query(
                "SELECT account_id FROM orders
                  WHERE platform='polymarket' AND client_order_id=$1
                  ORDER BY account_id",
                &[&client],
            )
            .await
            .unwrap();
        assert_eq!(orders.len(), 2, "两账户必须各自成单");

        let cross: i64 = client_conn
            .query_one(
                "SELECT count(*) FROM fills f JOIN orders o ON o.order_id=f.order_id
                  WHERE o.client_order_id=$1 AND f.account_id <> o.account_id",
                &[&client],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(cross, 0, "成交不得跨账户挂接");
    }

    #[tokio::test]
    async fn test_mid_transaction_failure_rolls_back_everything() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-rollback";
        // 先占用 client_order_id，且 token 与本次不同 → 事务中途冲突
        let existing = vec![fact(
            account,
            "tr-existing",
            "cli-conflict",
            "tok-other",
            0.5,
            1.0,
        )];
        repo.commit_settlement_seeded(&request(
            account,
            "stl-existing",
            "tok-other",
            1_700_001_400,
            0.0,
            &existing,
        ))
        .await
        .unwrap();

        let conflicting = vec![fact(
            account,
            "tr-conflict",
            "cli-conflict",
            "tok-rb",
            0.5,
            1.0,
        )];
        let err = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-rb",
                "tok-rb",
                1_700_001_500,
                1.0,
                &conflicting,
            ))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");

        let effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-rb'",
            &[&account],
        )
        .await;
        assert_eq!(effects, 0, "事务失败不得留下 effect");
        let settlements: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM settlements WHERE account_id=$1 AND settlement_id='stl-rb'",
            &[&account],
        )
        .await;
        assert_eq!(settlements, 0, "事务失败不得留下 settlement 行");
    }

    #[tokio::test]
    async fn test_ambiguous_commit_is_recoverable_by_query() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-ambig";
        let facts = vec![fact(
            account,
            "tr-ambig",
            "cli-ambig",
            "tok-ambig",
            0.5,
            3.0,
        )];
        let ts = 1_700_001_600;

        repo.set_commit_policy(CommitPolicy::AmbiguousOnce);
        let err = repo
            .commit_settlement_seeded(&request(account, "stl-ambig", "tok-ambig", ts, 3.0, &facts))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Ambiguous(_)), "{err}");

        // COMMIT 实际已成功 → 查询应确认 ACCOUNTED
        assert_eq!(
            repo.query_state(account, "stl-ambig").await.unwrap(),
            SettlementStatus::Accounted {
                pnl_delta: "3.000000".into()
            }
        );

        // 重试 → 幂等，不产生第二笔 effect
        let retry = repo
            .commit_settlement_seeded(&request(account, "stl-ambig", "tok-ambig", ts, 3.0, &facts))
            .await
            .unwrap();
        assert!(matches!(retry, CommitOutcome::AlreadyApplied { .. }));
        let effects: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-ambig'",
            &[&account],
        )
        .await;
        assert_eq!(effects, 1);
    }

    #[tokio::test]
    async fn test_daily_pnl_uses_accounting_effects_only() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-daily";
        let f1 = vec![fact(account, "tr-day1", "cli-day1", "tok-day1", 0.5, 1.0)];
        let f2 = vec![fact(account, "tr-day2", "cli-day2", "tok-day2", 0.5, 1.0)];
        // 2026-01-01 UTC 与 2026-01-02 UTC（不同 token：每个市场仅结算一次）
        repo.commit_settlement_seeded(&request(
            account,
            "stl-day1",
            "tok-day1",
            1_767_225_600,
            -10.0,
            &f1,
        ))
        .await
        .unwrap();
        repo.commit_settlement_seeded(&request(
            account,
            "stl-day2",
            "tok-day2",
            1_767_225_600 + 86400,
            3.0,
            &f2,
        ))
        .await
        .unwrap();

        let d1 = repo.daily_pnl_utc(account, "2026-01-01").await.unwrap();
        let d2 = repo.daily_pnl_utc(account, "2026-01-02").await.unwrap();
        assert_eq!(d1, -10.0);
        assert_eq!(d2, 3.0);
    }

    #[tokio::test]
    async fn test_retryable_and_failed_are_persisted() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-retry";
        let facts = vec![fact(
            account,
            "tr-retry",
            "cli-retry",
            "tok-retry",
            0.5,
            1.0,
        )];
        repo.commit_settlement_seeded(&request(
            account,
            "stl-retry",
            "tok-retry",
            1_700_001_700,
            1.0,
            &facts,
        ))
        .await
        .unwrap();

        repo.mark_retryable(account, "stl-retry", "simulated pg error", None)
            .await
            .unwrap();
        assert_eq!(
            repo.query_state(account, "stl-retry").await.unwrap(),
            SettlementStatus::Accounted {
                pnl_delta: "1.000000".into()
            },
            "ACCOUNTED 不得被 RETRYABLE 覆盖"
        );

        // 对未 ACCOUNTED 的结算执行 mark_failed → FAILED + system_events(critical)
        let mut pending = fact(account, "tr-fail", "cli-fail", "tok-fail", 0.5, 1.0);
        pending.trade_id = "tr-fail".into();
        repo.commit_settlement_seeded(&request(
            account,
            "stl-fail",
            "tok-fail",
            1_700_001_800,
            1.0,
            &[pending],
        ))
        .await
        .unwrap();
        // 人为回退状态以验证 FAILED 路径（模拟尚未 ACCOUNTED 的失败）。
        // 必须同时删除 effect：已有 effect 的结算禁止标 FAILED（P1-08）。
        repo.pool
            .get()
            .await
            .unwrap()
            .execute(
                "DELETE FROM accounting_effects
                  WHERE account_id=$1 AND settlement_id='stl-fail'",
                &[&account],
            )
            .await
            .unwrap();
        repo.pool
            .get()
            .await
            .unwrap()
            .execute(
                "UPDATE settlements SET status='PENDING', pnl_delta=NULL,
                        accounting_effect_id=NULL
                  WHERE account_id=$1 AND settlement_id='stl-fail'",
                &[&account],
            )
            .await
            .unwrap();
        repo.mark_failed(account, "stl-fail", "unrecoverable")
            .await
            .unwrap();
        assert_eq!(
            repo.query_state(account, "stl-fail").await.unwrap(),
            SettlementStatus::Failed
        );
        let crit: i64 = scalar_i64(
            &repo,
            "SELECT count(*) FROM system_events
              WHERE component='settlement' AND severity='critical' AND event_type='dead_letter'",
            &[],
        )
        .await;
        assert!(crit >= 1);
    }

    #[tokio::test]
    async fn test_persisted_halt_restore_and_controlled_clear() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-gate";
        assert!(repo.load_gate_state(account).await.unwrap().is_none());

        repo.persist_halt(account, "test halt", "unit")
            .await
            .unwrap();
        let st = repo.load_gate_state(account).await.unwrap().unwrap();
        assert!(st.halted);
        assert_eq!(st.reason, "test halt");
        assert!(st.halted_at.is_some());

        // 空操作者 / 空依据 / 未确认恢复 → 拒绝清除
        assert!(matches!(
            repo.clear_halt(account, "  ", "fixed", true).await,
            Err(SettlementRepoError::Invalid(_))
        ));
        assert!(matches!(
            repo.clear_halt(account, "operator-a", "  ", true).await,
            Err(SettlementRepoError::Invalid(_))
        ));
        assert!(matches!(
            repo.clear_halt(account, "operator-a", "fixed", false).await,
            Err(SettlementRepoError::Invalid(_))
        ));
        assert!(repo.load_gate_state(account).await.unwrap().unwrap().halted);

        // 授权清除：返回清除前状态 + 记录 cleared_by + 审计行
        let result = repo
            .clear_halt(account, "operator-a", "root cause fixed", true)
            .await
            .unwrap();
        assert!(result.cleared);
        assert_eq!(result.previous_reason, "test halt");
        let cleared = repo.load_gate_state(account).await.unwrap().unwrap();
        assert!(!cleared.halted);
        assert_eq!(cleared.cleared_by, "operator-a");
        let audit: i64 = repo
            .pool()
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT count(*) FROM system_events
                  WHERE component='settlement' AND event_type='halt_cleared'
                    AND payload->>'account_id' = $1",
                &[&account],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(audit, 1, "clear_halt 必须写入审计记录");

        // 已清除后再次调用 → cleared=false，不伪造成功
        let again = repo
            .clear_halt(account, "operator-a", "idempotent check", true)
            .await
            .unwrap();
        assert!(!again.cleared);
    }

    /// P1-03：mark_retryable / mark_failed 必须在 0 行时返回 NotFound（不得静默成功）。
    #[tokio::test]
    async fn test_mark_retryable_and_failed_check_affected_rows() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-affected";

        assert!(matches!(
            repo.mark_retryable(account, "stl-missing-retry", "x", None)
                .await,
            Err(SettlementRepoError::NotFound { .. })
        ));
        // invoice：mark_failed 对不存在记录同样必须 NotFound
        assert!(matches!(
            repo.mark_failed(account, "stl-missing-fail", "x").await,
            Err(SettlementRepoError::NotFound { .. })
        ));

        // 已有 accounting_effect 的结算禁止标 FAILED
        let facts = vec![fact(account, "tr-af", "cli-af", "tok-af", 0.5, 1.0)];
        repo.commit_settlement_seeded(&request(
            account,
            "stl-af",
            "tok-af",
            1_700_006_000,
            5.0,
            &facts,
        ))
        .await
        .unwrap();
        assert!(matches!(
            repo.mark_failed(account, "stl-af", "should not happen")
                .await,
            Err(SettlementRepoError::Conflict { .. })
        ));
        assert_eq!(
            repo.query_state(account, "stl-af").await.unwrap(),
            SettlementStatus::Accounted {
                pnl_delta: "5.000000".into()
            }
        );
    }

    #[tokio::test]
    async fn test_missing_direction_rejected_before_db_write() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-nodir";
        let mut f = fact(account, "tr-nodir", "cli-nodir", "tok-nodir", 0.5, 1.0);
        f.direction = None;
        let err = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-nodir",
                "tok-nodir",
                1_700_001_900,
                1.0,
                &[f],
            ))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::FillIdentity { .. }),
            "{err}"
        );

        assert_eq!(
            repo.query_state(account, "stl-nodir").await.unwrap(),
            SettlementStatus::Missing
        );
    }

    #[tokio::test]
    async fn test_pg_unavailable_is_reported() {
        let repo = SettlementRepo::from_conn_str(
            "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
            1,
        )
        .unwrap();
        let facts = [fact(
            "acct-down",
            "tr-down",
            "cli-down",
            "tok-down",
            0.5,
            1.0,
        )];
        let err = repo
            .commit_settlement_seeded(&request(
                "acct-down",
                "stl-down",
                "tok-down",
                1_700_002_000,
                1.0,
                &facts,
            ))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Unavailable(_)), "{err}");
    }

    /// SR-001：COMMIT 之前的确定失败不得被归类为 ambiguity。
    #[tokio::test]
    async fn test_commit_failure_before_commit_is_definite_not_ambiguous() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-precommit";
        let mut f = fact(account, "tr-pre", "cli-pre", "tok-pre", 0.5, 1.0);
        // NUMERIC(10,4) 溢出 → 事务内 DB 错误（COMMIT 之前）→ 确定失败 + 回滚。
        f.fee_rate_bps = Some(1_000_000_000);
        let err = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-pre",
                "tok-pre",
                1_700_003_000,
                1.0,
                &[f],
            ))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::Db(_)),
            "COMMIT 前失败必须是确定失败，实际: {err}"
        );
        assert_eq!(
            repo.query_state(account, "stl-pre").await.unwrap(),
            SettlementStatus::Missing,
            "事务必须整笔回滚"
        );
    }

    /// P0-01：`AlreadyApplied` 必须比较完整成交集合，而不是只比较数量/总 PnL。
    #[tokio::test]
    async fn test_already_applied_requires_identical_fill_set() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-fillset";
        let sid = "stl-fillset";
        let ts = 1_700_005_000;
        // outcome=1.0；price 0.5 × size 10 → pnl 5.0
        let base = vec![fact(account, "tr-fs-1", "cli-fs", "tok-fs", 0.5, 10.0)];
        repo.commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &base))
            .await
            .unwrap();

        // 相同集合重试 → AlreadyApplied
        repo.commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &base))
            .await
            .unwrap();

        // 同 trade_id、不同 price/size，但总 PnL 相同（12.5 × (1−0.6) = 5.0）
        let mut changed = base.clone();
        changed[0].filled_price = 0.6;
        changed[0].size = 12.5;
        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &changed))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::Conflict { .. }),
            "字段不同但 PnL 相同必须 Conflict: {err}"
        );

        // filled_at 不同
        let mut time_changed = base.clone();
        time_changed[0].filled_at += 1;
        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &time_changed))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");

        // 不同 trade_id 集合、总 PnL 相同
        let mut other_trade = base.clone();
        other_trade[0].trade_id = "tr-fs-other".into();
        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &other_trade))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");

        // DB 缺失成交
        repo.pool()
            .get()
            .await
            .unwrap()
            .execute(
                "DELETE FROM fills WHERE account_id=$1 AND trade_id='tr-fs-1'",
                &[&account],
            )
            .await
            .unwrap();
        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-fs", ts, 5.0, &base))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::Conflict { .. }),
            "DB 缺失成交必须 Conflict: {err}"
        );
    }

    /// P0-01：DB 多出成交记录时也不得判定为同一结算。
    #[tokio::test]
    async fn test_already_applied_rejects_extra_db_fill() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-extra";
        let sid = "stl-extra";
        let ts = 1_700_005_100;
        let base = vec![fact(account, "tr-ex-1", "cli-ex", "tok-ex", 0.5, 10.0)];
        repo.commit_settlement_seeded(&request(account, sid, "tok-ex", ts, 5.0, &base))
            .await
            .unwrap();

        // 复制一条同 token/settled_at 的成交，trade_id 不同；并写入 settlement 关联
        // （模拟 DB 确实多出一条属于本次结算的成交）。
        repo.pool()
            .get()
            .await
            .unwrap()
            .execute(
                "INSERT INTO fills (
                     platform, account_id, order_id, client_order_id,
                     exchange_order_id, trade_id, token_id, side,
                     filled_price, size, fee, status, filled_at, settled_at
                 )
                 SELECT platform, account_id, order_id, client_order_id,
                        exchange_order_id, 'tr-ex-extra', token_id, side,
                        filled_price, size, fee, 'settled', filled_at, settled_at
                   FROM fills
                  WHERE account_id=$1 AND trade_id='tr-ex-1'",
                &[&account],
            )
            .await
            .unwrap();
        repo.pool()
            .get()
            .await
            .unwrap()
            .execute(
                "INSERT INTO pnl_records (
                     platform, account_id, pnl_type, amount, fill_id, order_id,
                     settlement_id, token_id, accounting_day
                 )
                 SELECT 'polymarket', account_id, 'realized_fill', 0, fill_id, order_id,
                        $2, token_id, (settled_at AT TIME ZONE 'UTC')::date
                   FROM fills
                  WHERE account_id=$1 AND trade_id='tr-ex-extra'",
                &[&account, &sid],
            )
            .await
            .unwrap();

        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-ex", ts, 5.0, &base))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::Conflict { .. }),
            "DB 多出成交必须 Conflict: {err}"
        );
    }

    /// P2-01：u64→i64 必须显式检查范围。
    #[test]
    fn test_to_ts_rejects_out_of_range() {
        assert!(matches!(
            to_ts(u64::MAX),
            Err(SettlementRepoError::Invalid(_))
        ));
        assert!(to_ts(1_700_000_000).is_ok());
    }

    /// R7-REV-005 / T-06：`effect_identity` 使用 `|` 拼接，含分隔符/控制字符的
    /// 身份字段必须被拒绝，否则不同身份可能拼出同一个 raw 串。
    #[test]
    fn test_validate_request_rejects_ambiguous_identity_fields() {
        let ts = 1_700_000_000u64;
        for (acct, sid, tok) in [
            ("a|b", "c", "tok"),
            ("a", "b|c", "tok"),
            ("a", "b\nc", "tok"),
            ("a", "b", "tok|1"),
            ("a", "b", "tok\u{7}"),
        ] {
            let req = request(acct, sid, tok, ts, 0.0, &[]);
            match validate_request(&req) {
                Err(SettlementRepoError::Invalid(msg)) => {
                    assert!(
                        msg.contains("非法字符"),
                        "拒绝原因应明确是字符集问题: {acct:?}/{sid:?}/{tok:?} -> {msg}"
                    );
                }
                other => {
                    panic!("必须拒绝歧义身份字段 {acct:?}/{sid:?}/{tok:?}: {other:?}")
                }
            }
        }

        // 正常身份（地址 / 数字 token / 普通 sid）必须通过
        assert!(validate_request(&request("0xabc", "stl-1", "123456", ts, 0.0, &[])).is_ok());
    }

    /// P2-03 / P2-04：结算投影的订单字段与状态语义。
    #[tokio::test]
    async fn test_projected_order_status_and_exchange_id() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-orderproj";
        let facts = vec![fact(account, "tr-op", "cli-op", "tok-op", 0.5, 10.0)];
        repo.commit_settlement_seeded(&request(
            account,
            "stl-op",
            "tok-op",
            1_700_007_000,
            5.0,
            &facts,
        ))
        .await
        .unwrap();

        let row = repo
            .pool()
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT status, requested_size::text AS r, filled_size::text AS f,
                        remaining_size::text AS rem, exchange_order_id
                   FROM orders WHERE platform='polymarket' AND client_order_id='cli-op'",
                &[],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, String>("status"), "filled");
        assert_eq!(row.get::<_, String>("r"), "10.000000");
        assert_eq!(row.get::<_, String>("f"), "10.000000");
        assert_eq!(row.get::<_, String>("rem"), "0.000000");
        assert_eq!(row.get::<_, String>("exchange_order_id"), "ex-tr-op");

        // 同 client_order_id 但 exchange_order_id 不同 → Conflict（P2-04）。
        let mut second = fact(account, "tr-op-2", "cli-op", "tok-op", 0.5, 10.0);
        second.exchange_order_id = "ex-other".into();
        let err = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-op-2",
                "tok-op",
                1_700_007_001,
                5.0,
                &[second],
            ))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
        assert_eq!(
            repo.query_state(account, "stl-op-2").await.unwrap(),
            SettlementStatus::Missing
        );
    }

    /// P0-01：同 token 不同 settlement_id 必须 fail-closed。
    #[tokio::test]
    async fn test_different_settlement_same_token_is_rejected() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-r6-token";
        let ts = 1_700_008_000;
        let f1 = vec![fact(account, "tr-tok-1", "cli-tok-1", "tok-r6", 0.5, 10.0)];
        repo.commit_settlement_seeded(&request(account, "stl-r6-a", "tok-r6", ts, 5.0, &f1))
            .await
            .unwrap();

        // 同一 token、不同 settlement_id、不同 fill 集合。
        let f2 = vec![fact(account, "tr-tok-2", "cli-tok-2", "tok-r6", 0.5, 2.0)];
        let err = repo
            .commit_settlement_seeded(&request(account, "stl-r6-b", "tok-r6", ts + 1, 1.0, &f2))
            .await
            .unwrap_err();
        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
        assert_eq!(
            repo.query_state(account, "stl-r6-b").await.unwrap(),
            SettlementStatus::Missing
        );
    }

    /// P1-08：effect 与 settlement 的关联被破坏时必须 Conflict。
    #[tokio::test]
    async fn test_already_applied_rejects_effect_link_mismatch() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-link";
        let sid = "stl-link";
        let ts = 1_700_005_200;
        let base = vec![fact(account, "tr-link", "cli-link", "tok-link", 0.5, 10.0)];
        repo.commit_settlement_seeded(&request(account, sid, "tok-link", ts, 5.0, &base))
            .await
            .unwrap();

        repo.pool()
            .get()
            .await
            .unwrap()
            .execute(
                "UPDATE settlements SET accounting_effect_id='eff-bogus'
                  WHERE account_id=$1 AND settlement_id=$2",
                &[&account, &sid],
            )
            .await
            .unwrap();

        let err = repo
            .commit_settlement_seeded(&request(account, sid, "tok-link", ts, 5.0, &base))
            .await
            .unwrap_err();
        assert!(
            matches!(err, SettlementRepoError::Conflict { .. }),
            "effect 关联损坏必须 Conflict: {err}"
        );
    }

    /// P1-14：DB 数值按字段精度（6 位小数）落库，舍入稳定。
    #[tokio::test]
    async fn test_numeric_precision_is_field_scaled_in_db() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-precision";
        let mut f = fact(
            account, "tr-prec", "cli-prec", "tok-prec", 0.1234567, 1.23456789,
        );
        f.limit_price = 0.1234567;
        f.fee = 0.0000004;
        repo.commit_settlement_seeded(&request(
            account,
            "stl-prec",
            "tok-prec",
            1_700_005_300,
            0.111111111,
            &[f],
        ))
        .await
        .unwrap();

        let client = repo.pool().get().await.unwrap();
        let fill = client
            .query_one(
                "SELECT filled_price::text AS p, size::text AS s, fee::text AS f,
                        limit_price::text AS l
                   FROM fills WHERE account_id=$1 AND trade_id='tr-prec'",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(fill.get::<_, String>("p"), "0.123457");
        assert_eq!(fill.get::<_, String>("s"), "1.234568");
        assert_eq!(fill.get::<_, String>("f"), "0.000000");
        assert_eq!(fill.get::<_, String>("l"), "0.123457");

        let effect = client
            .query_one(
                "SELECT pnl_delta::text AS pnl, outcome::text AS o
                   FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-prec'",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(effect.get::<_, String>("pnl"), "0.111111");
        assert_eq!(effect.get::<_, String>("o"), "1.0000");
    }

    /// P1-09：重复 `trade_id` 的冲突比较必须覆盖 limit_price / filled_at / fee_rate_bps。
    #[tokio::test]
    async fn test_duplicate_trade_conflict_covers_limit_price() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-d1-dupfields";
        let ts = 1_700_005_400;
        let base = vec![fact(
            account,
            "tr-dup-f",
            "cli-dup-f",
            "tok-dup-f",
            0.5,
            10.0,
        )];
        repo.commit_settlement_seeded(&request(account, "stl-dup-a", "tok-dup-f", ts, 5.0, &base))
            .await
            .unwrap();

        // 删除首笔 effect，隔离“同 token 多 settlement_id”守卫，专测 fill 字段冲突。
        repo.pool()
            .get()
            .await
            .unwrap()
            .execute(
                "DELETE FROM accounting_effects
                  WHERE account_id=$1 AND settlement_id='stl-dup-a'",
                &[&account],
            )
            .await
            .unwrap();

        // 同 trade_id、不同 limit_price（唯一索引命中既有 fill → 字段冲突）。
        let mut changed = base.clone();
        changed[0].limit_price = 0.6;
        changed[0].filled_at = 1_700_001_999;
        let err = repo
            .commit_settlement_seeded(&request(
                account,
                "stl-dup-b",
                "tok-dup-f",
                ts + 1,
                5.0,
                &changed,
            ))
            .await
            .unwrap_err();
        match err {
            SettlementRepoError::Conflict { reason, .. } => {
                assert!(
                    reason.contains("limit_price") || reason.contains("filled_at"),
                    "冲突原因必须指出关键字段: {reason}"
                );
            }
            other => panic!("应返回 Conflict，实际: {other}"),
        }
        assert_eq!(
            repo.query_state(account, "stl-dup-b").await.unwrap(),
            SettlementStatus::Missing,
            "冲突必须整笔回滚"
        );
    }

    // ========================================================================
    // DEC-0012 v4 / T-11：派生身份（condition/winner）与终态门禁
    // ========================================================================

    /// 测试夹具：URL / libpq 关键字 DSN 均可，用 Config::options 设置 search_path。
    fn schema_repo(base: &str, schema: &str, max_size: usize) -> SettlementRepo {
        let mut cfg: tokio_postgres::Config = base.parse().expect("parse DSN");
        cfg.options(format!("-c search_path={schema}"));
        SettlementRepo::from_config(cfg, max_size).expect("build repo")
    }

    async fn identity_fixture() -> Option<(tokio_postgres::Client, SettlementRepo, String)> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        // 0006 含 CREATE ROLE；统一使用测试侧共享迁移锁（只包 setup）。
        let _migration_guard = acquire_migration_lock().await;

        let base = dsn()?;
        let schema = format!("t11_id_{}", SEQ.fetch_add(1, Ordering::Relaxed));
        let (client, conn) = tokio_postgres::connect(&base, tokio_postgres::NoTls)
            .await
            .ok()?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        client
            .batch_execute(&format!(
                "DROP SCHEMA IF EXISTS {schema} CASCADE; CREATE SCHEMA {schema}; SET search_path TO {schema};"
            ))
            .await
            .unwrap();
        for file in [
            "0001_init.up.sql",
            "0002_m2_settlement_d1.up.sql",
            "0003_m3_fill_projection.up.sql",
            "0004_account_token_unique.up.sql",
            "0005_orders_platform_account_client.up.sql",
            "0006_settlement_identity.up.sql",
        ] {
            let sql =
                std::fs::read_to_string(crate::fast::pg_test_support::migrations_dir().join(file))
                    .unwrap();
            client.batch_execute(&sql).await.unwrap();
        }
        let repo = schema_repo(&base, &schema, 4);
        Some((client, repo, schema))
    }

    async fn seed_finality(client: &tokio_postgres::Client, cid: &str, wid: &str) {
        client
            .execute(
                "INSERT INTO condition_resolutions
                     (chain_id, protocol, condition_id, winning_asset_id,
                      finality_source, finalized_at, raw_evidence)
                 VALUES (137,'polymarket-clob',$1,$2,'test',now(),'{}'::jsonb)
                 ON CONFLICT DO NOTHING",
                &[&cid, &wid],
            )
            .await
            .unwrap();
    }

    fn identity_request<'a>(
        account: &'a str,
        token: &'a str,
        cid: &'a str,
        wid: &'a str,
        ts: u64,
        fills: &'a [FillFact],
    ) -> SettlementCommitRequest<'a> {
        SettlementCommitRequest {
            account_id: account,
            settlement_id: "ignored-transitional",
            token_id: token,
            outcome: 1.0,
            settlement_ts: ts,
            pnl_delta: 0.0,
            condition_id: Some(cid),
            winning_asset_id: Some(wid),
            fills,
        }
    }

    /// 终态存在 → Created/Applied；重复 → AlreadyApplied；sid 为派生值。
    #[tokio::test]
    async fn test_identity_created_then_existing() {
        let Some((client, repo, schema)) = identity_fixture().await else {
            panic!("T-11 身份测试需要真实 PostgreSQL");
        };
        let account = "acct-t11-idem";
        let cid = "a".repeat(64);
        let wid = "111";
        let token = "tok-t11-idem";
        let facts = vec![fact(
            account,
            "tr-t11-idem",
            "cli-t11-idem",
            token,
            0.5,
            10.0,
        )];
        seed_finality(&client, &cid, wid).await;

        let ts = 1_700_010_000;
        let req = identity_request(account, token, &cid, wid, ts, &facts);
        assert!(matches!(
            repo.commit_settlement_seeded(&req).await.unwrap(),
            CommitOutcome::Applied { .. }
        ));
        assert!(matches!(
            repo.commit_settlement_seeded(&req).await.unwrap(),
            CommitOutcome::AlreadyApplied { .. }
        ));

        let derived = crate::fast::settlement_identity::derive_settlement_id(&cid, wid).unwrap();
        let row = client
            .query_one(
                "SELECT settlement_id, winning_asset_id, id_algo_version,
                        condition_id, status
                   FROM settlements WHERE account_id=$1",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(row.get::<_, String>(0), derived);
        assert_eq!(row.get::<_, String>(1), wid);
        assert_eq!(row.get::<_, i64>(2), 1);
        assert_eq!(row.get::<_, String>(3), cid);
        assert_eq!(row.get::<_, String>(4), "ACCOUNTED");

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    /// 无终态不得结算；winner 不一致不得结算；均零残留。
    #[tokio::test]
    async fn test_identity_requires_finality_and_winner_match() {
        let Some((client, repo, schema)) = identity_fixture().await else {
            panic!("T-11 身份测试需要真实 PostgreSQL");
        };
        let account = "acct-t11-finality";
        let cid = "b".repeat(64);
        let token = "tok-t11-finality";
        let facts = vec![fact(account, "tr-t11-fin", "cli-t11-fin", token, 0.5, 10.0)];
        let ts = 1_700_010_100;

        // 无终态
        let req = identity_request(account, token, &cid, "111", ts, &facts);
        assert!(matches!(
            repo.commit_settlement(&req).await,
            Err(SettlementRepoError::Conflict { .. })
        ));
        let n: i64 = client
            .query_one("SELECT count(*) FROM settlements", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0, "无终态不得留下 settlements 行");

        // 终态 winner=111，本次 winner=222
        seed_finality(&client, &cid, "111").await;
        let req2 = identity_request(account, token, &cid, "222", ts, &facts);
        assert!(matches!(
            repo.commit_settlement(&req2).await,
            Err(SettlementRepoError::Conflict { .. })
        ));
        let n2: i64 = client
            .query_one("SELECT count(*) FROM settlements", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n2, 0);

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    /// 同 (account, condition) 并发：恰一 Applied、一 AlreadyApplied，恰 1 行。
    #[tokio::test]
    async fn test_identity_concurrent_get_or_create() {
        let Some((client, repo, schema)) = identity_fixture().await else {
            panic!("T-11 身份测试需要真实 PostgreSQL");
        };
        let account = "acct-t11-conc";
        let cid = "c".repeat(64);
        let wid = "111";
        let token = "tok-t11-conc";
        let facts = vec![fact(
            account,
            "tr-t11-conc",
            "cli-t11-conc",
            token,
            0.5,
            10.0,
        )];
        seed_finality(&client, &cid, wid).await;

        let base = dsn().unwrap();
        let other = schema_repo(&base, &schema, 2);
        let ts = 1_700_010_200;
        let req_a = identity_request(account, token, &cid, wid, ts, &facts);
        let req_b = identity_request(account, token, &cid, wid, ts, &facts);
        let (a, b) = tokio::join!(
            repo.commit_settlement_seeded(&req_a),
            other.commit_settlement_seeded(&req_b)
        );
        let applied = u8::from(matches!(&a, Ok(CommitOutcome::Applied { .. })))
            + u8::from(matches!(&b, Ok(CommitOutcome::Applied { .. })));
        let already = u8::from(matches!(&a, Ok(CommitOutcome::AlreadyApplied { .. })))
            + u8::from(matches!(&b, Ok(CommitOutcome::AlreadyApplied { .. })));
        assert_eq!(applied, 1, "a={a:?} b={b:?}");
        assert_eq!(already, 1, "a={a:?} b={b:?}");

        let n: i64 = client
            .query_one("SELECT count(*) FROM settlements", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 1, "同身份只能有一行");

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    /// 跨账户同 condition 必须各自成行（身份含 account）。
    #[tokio::test]
    async fn test_identity_cross_account_same_condition() {
        let Some((client, repo, schema)) = identity_fixture().await else {
            panic!("T-11 身份测试需要真实 PostgreSQL");
        };
        let cid = "d".repeat(64);
        let wid = "111";
        seed_finality(&client, &cid, wid).await;
        let ts = 1_700_010_300;

        for (account, token, trade) in [
            ("acct-t11-xa", "tok-t11-xa", "tr-t11-xa"),
            ("acct-t11-xb", "tok-t11-xb", "tr-t11-xb"),
        ] {
            let facts = vec![fact(account, trade, trade, token, 0.5, 10.0)];
            let req = identity_request(account, token, &cid, wid, ts, &facts);
            assert!(matches!(
                repo.commit_settlement_seeded(&req).await.unwrap(),
                CommitOutcome::Applied { .. }
            ));
        }
        let n: i64 = client
            .query_one(
                "SELECT count(*) FROM settlements WHERE condition_id=$1",
                &[&cid],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 2, "跨账户同 condition 必须各自成行");

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    /// T12-01 / T11-G5-002：URL 与 libpq 关键字两种 DSN 均可用（真实 PG）。
    #[tokio::test]
    async fn test_repo_accepts_url_and_libpq_dsn() {
        let Some(url) = dsn() else {
            panic!("T12-01 需要真实 PostgreSQL");
        };
        let cfg: tokio_postgres::Config = url.parse().unwrap();
        let host = cfg
            .get_hosts()
            .iter()
            .map(|h| match h {
                tokio_postgres::config::Host::Tcp(s) => s.clone(),
            })
            .next()
            .expect("tcp host");
        let port = cfg.get_ports().first().copied().unwrap_or(5432);
        let user = cfg.get_user().unwrap_or("postgres");
        let dbname = cfg.get_dbname().unwrap_or("postgres");
        let libpq = format!("host={host} port={port} user={user} dbname={dbname}");

        for dsn in [url, libpq] {
            let repo = SettlementRepo::from_conn_str(&dsn, 1).unwrap();
            let state = repo
                .query_state("acct-t12-dsn", "no-such-settlement")
                .await
                .unwrap();
            assert_eq!(
                state,
                SettlementStatus::Missing,
                "DSN 格式应可连接并查询: {dsn}"
            );
        }
    }

    async fn delete_failed_audit_rows(repo: &SettlementRepo, account: &str, trade_id: &str) {
        let client = repo.pool.get().await.unwrap();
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
    }

    async fn failed_audit_payloads(
        repo: &SettlementRepo,
        account: &str,
        trade_id: &str,
    ) -> Vec<serde_json::Value> {
        let client = repo.pool.get().await.unwrap();
        client
            .query(
                "SELECT payload::text AS payload FROM system_events
                  WHERE component = 'fill_lifecycle'
                    AND event_type = 'trade_failed_reversal'
                    AND payload->>'account_id' = $1
                    AND payload->>'trade_id' = $2
                  ORDER BY system_event_id",
                &[&account, &trade_id],
            )
            .await
            .unwrap()
            .into_iter()
            .map(|row| {
                serde_json::from_str(&row.get::<_, String>("payload"))
                    .expect("system_events.payload 必须为合法 JSON")
            })
            .collect()
    }

    /// NEX-003 D6-B follow-up：live 审计幂等（重复写不产生第二行），
    /// 重复 FAILED 补写仅在缺失时写 1 行且 `source='duplicate_backfill'`。
    #[tokio::test]
    async fn test_trade_failed_reversal_audit_idempotent_and_duplicate_backfill() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-nex003-audit-idem";
        let trade_id = "tr-nex003-audit-idem";
        delete_failed_audit_rows(&repo, account, trade_id).await;

        let audit = TradeFailedReversalAudit {
            account_id: account,
            trade_id,
            order_id: "ex-nex003-audit-idem",
            token_id: "tok-nex003-audit-idem",
            side: "BUY",
            size: 5.0,
            outcome: "released",
            status: "failed",
            action: "pending_released_and_risk_reverted",
            freed_size: 5.0,
            freed_notional: 2.5,
            source: "live",
        };
        repo.record_trade_failed_reversal(&audit).await.unwrap();
        repo.record_trade_failed_reversal(&audit).await.unwrap();
        let rows = failed_audit_payloads(&repo, account, trade_id).await;
        assert_eq!(rows.len(), 1, "live 审计重复写入必须幂等");
        assert_eq!(rows[0]["source"].as_str(), Some("live"));
        assert_eq!(rows[0]["outcome"].as_str(), Some("released"));
        assert_eq!(rows[0]["freed_size"].as_f64(), Some(5.0));
        assert_eq!(rows[0]["freed_notional"].as_f64(), Some(2.5));

        let backfill = TradeFailedReversalBackfill {
            account_id: account,
            trade_id,
            order_id: "ex-nex003-audit-idem",
            token_id: "tok-nex003-audit-idem",
            side: "BUY",
            size: 5.0,
            outcome: "duplicate_backfill",
            status: "failed",
            action: "audit_missing_backfilled",
            source: "duplicate_backfill",
        };
        assert!(
            !repo.backfill_trade_failed_reversal(&backfill).await.unwrap(),
            "审计已存在时补写必须 no-op"
        );
        assert_eq!(
            failed_audit_payloads(&repo, account, trade_id).await.len(),
            1
        );

        // 模拟崩溃导致审计行缺失（ledger/risk/cancel 已生效，仅审计未落库）
        delete_failed_audit_rows(&repo, account, trade_id).await;
        assert!(failed_audit_payloads(&repo, account, trade_id).await.is_empty());
        assert!(
            repo.backfill_trade_failed_reversal(&backfill).await.unwrap(),
            "缺失审计必须补写 1 行"
        );
        assert!(
            !repo.backfill_trade_failed_reversal(&backfill).await.unwrap(),
            "补写后再次重投不得重复写"
        );
        let rows = failed_audit_payloads(&repo, account, trade_id).await;
        assert_eq!(rows.len(), 1, "补写后必须恰好 1 行");
        assert_eq!(rows[0]["account_id"].as_str(), Some(account));
        assert_eq!(rows[0]["trade_id"].as_str(), Some(trade_id));
        assert_eq!(rows[0]["order_id"].as_str(), Some("ex-nex003-audit-idem"));
        assert_eq!(rows[0]["token_id"].as_str(), Some("tok-nex003-audit-idem"));
        assert_eq!(rows[0]["side"].as_str(), Some("BUY"));
        assert_eq!(rows[0]["size"].as_f64(), Some(5.0));
        assert_eq!(rows[0]["outcome"].as_str(), Some("duplicate_backfill"));
        assert_eq!(rows[0]["status"].as_str(), Some("failed"));
        assert_eq!(rows[0]["action"].as_str(), Some("audit_missing_backfilled"));
        assert_eq!(rows[0]["source"].as_str(), Some("duplicate_backfill"));
        assert!(
            rows[0]["freed_size"].is_null() && rows[0]["freed_notional"].is_null(),
            "重复补写不知道原冲销额，必须写 null 而非伪造 0"
        );
    }

    /// NEX-003 D6-B follow-up：启动回放从 lifecycle WAL FAILED 终态幂等补齐缺失审计，
    /// 只写可用字段 + `source='replay'`，不伪造订单/冲销字段；已存在行不重复写。
    #[tokio::test]
    async fn test_lifecycle_failed_backfill_is_idempotent_and_writes_replay_source() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-nex003-replay";
        let failed_a = "tr-nex003-replay-failed-a";
        let failed_b = "tr-nex003-replay-failed-b";
        let confirmed = "tr-nex003-replay-confirmed";
        let matched = "tr-nex003-replay-matched";
        let account_b = "acct-nex003-replay-other";
        let failed_other = "tr-nex003-replay-other-failed";
        for (acc, tr) in [
            (account, failed_a),
            (account, failed_b),
            (account, confirmed),
            (account, matched),
            (account_b, failed_other),
        ] {
            delete_failed_audit_rows(&repo, acc, tr).await;
        }

        // failed_b 已有 live 审计行：回放不得重复写，也不得覆盖
        let live = TradeFailedReversalAudit {
            account_id: account,
            trade_id: failed_b,
            order_id: "ex-replay-b",
            token_id: "tok-replay-b",
            side: "SELL",
            size: 1.0,
            outcome: "first_seen",
            status: "failed",
            action: "first_seen_marked_failed",
            freed_size: 0.0,
            freed_notional: 0.0,
            source: "live",
        };
        repo.record_trade_failed_reversal(&live).await.unwrap();

        let mut latest = HashMap::new();
        latest.insert(
            (account.to_string(), failed_a.to_string()),
            TradeStatus::Failed,
        );
        latest.insert(
            (account.to_string(), failed_b.to_string()),
            TradeStatus::Failed,
        );
        latest.insert(
            (account.to_string(), confirmed.to_string()),
            TradeStatus::Confirmed,
        );
        latest.insert(
            (account.to_string(), matched.to_string()),
            TradeStatus::Matched,
        );
        latest.insert(
            (account_b.to_string(), failed_other.to_string()),
            TradeStatus::Failed,
        );
        let report = LifecycleWalReplayReport {
            latest_statuses: latest,
            ..Default::default()
        };

        let first = repo
            .backfill_failed_reversal_audits_from_lifecycle(&report)
            .await
            .unwrap();
        assert_eq!(first, 2, "仅两个缺失的 FAILED 端点应各补 1 行");
        let second = repo
            .backfill_failed_reversal_audits_from_lifecycle(&report)
            .await
            .unwrap();
        assert_eq!(second, 0, "重复回放必须幂等");

        let rows = failed_audit_payloads(&repo, account, failed_a).await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["account_id"].as_str(), Some(account));
        assert_eq!(rows[0]["trade_id"].as_str(), Some(failed_a));
        assert_eq!(rows[0]["status"].as_str(), Some("failed"));
        assert_eq!(rows[0]["source"].as_str(), Some("replay"));
        assert!(
            rows[0]["order_id"].is_null()
                && rows[0]["token_id"].is_null()
                && rows[0]["side"].is_null()
                && rows[0]["size"].is_null()
                && rows[0]["outcome"].is_null()
                && rows[0]["action"].is_null()
                && rows[0]["freed_size"].is_null()
                && rows[0]["freed_notional"].is_null(),
            "lifecycle fact 缺失字段必须写 null（不伪造）: {}",
            rows[0]
        );

        let existing = failed_audit_payloads(&repo, account, failed_b).await;
        assert_eq!(existing.len(), 1, "已有 live 行不得被回放重复写");
        assert_eq!(existing[0]["source"].as_str(), Some("live"));
        assert_eq!(existing[0]["outcome"].as_str(), Some("first_seen"));

        let other = failed_audit_payloads(&repo, account_b, failed_other).await;
        assert_eq!(other.len(), 1);
        assert_eq!(other[0]["source"].as_str(), Some("replay"));

        assert!(
            failed_audit_payloads(&repo, account, confirmed)
                .await
                .is_empty(),
            "CONFIRMED 不得补写 FAILED 审计"
        );
        assert!(
            failed_audit_payloads(&repo, account, matched)
                .await
                .is_empty(),
            "MATCHED 不得补写 FAILED 审计"
        );
    }
}
