//! Fill 投影：WAL 成交事实 → PostgreSQL `orders` / `fills` 幂等 UPSERT（MT-P3-02-03）
//!
//! 设计约束（Round 06 / Phase 3）：
//! - **D2 = UPSERT**：同一 `(platform, account_id, trade_id)` 重复投影不得产生第二笔 fill；
//!   订单聚合 `filled_size` 只在 **fill 首次插入成功** 时累加，重复投影不再累加。
//! - **冲突不覆盖**：同一成交身份但价格/数量/费用/方向/订单/标的任一不一致 → 返回
//!   `ConflictingFill` / `ConflictingOrder`，由调用方 fail-closed 处理。
//! - **缺失身份不造假**：`client_order_id` 或 `direction` 缺失 → `MissingClientOrderId` /
//!   `MissingDirection`，**绝不**用默认值补齐。
//! - **原子性**：整批 fact 在**单个事务**内投影；任何一条失败 → 全部回滚，不留半投影。
//! - **故障语义**：PG 不可达 → `Unavailable`；SQL/约束错误 → `Db`。调用方必须保留
//!   WAL 事实并重试，不得把未持久化事实标记为已投影。

use chrono::{TimeZone, Utc};
use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod};
use tokio_postgres::NoTls;

use crate::fast::fill_identity::{quantize, FEE_SCALE, PRICE_SCALE, SIZE_SCALE};
use crate::fast::fill_wal::FillFact;

/// 投影结果（仅统计，不代表调用方可以删除 WAL）。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectionReport {
    /// 本次首次插入的 fill 数。
    pub inserted: usize,
    /// 已存在且事实一致、幂等跳过的 fill 数。
    pub idempotent: usize,
    /// 本次涉及的订单数。
    pub orders_touched: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProjectionError {
    /// 连接池取连接 / 事务开启失败（PG 不可达）。
    Unavailable(String),
    /// SQL 执行或约束错误。
    Db(String),
    InvalidFact {
        trade_id: String,
        reason: String,
    },
    /// 缺少本方订单 ID：无法建立 `fills.order_id` 外键，禁止伪造。
    MissingClientOrderId {
        trade_id: String,
    },
    /// 缺少权威方向 `BUY_YES` / `BUY_NO`：禁止默认值。
    MissingDirection {
        trade_id: String,
        client_order_id: String,
    },
    /// 同一 client_order_id 的 token / side / direction 与既有订单不一致。
    ConflictingOrder {
        client_order_id: String,
        reason: String,
    },
    /// 同一 (account_id, trade_id) 的关键字段与既有 fill 不一致。
    ConflictingFill {
        trade_id: String,
        reason: String,
    },
}

impl std::fmt::Display for ProjectionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProjectionError::Unavailable(s) => write!(f, "PostgreSQL 不可达: {s}"),
            ProjectionError::Db(s) => write!(f, "PostgreSQL 执行失败: {s}"),
            ProjectionError::InvalidFact { trade_id, reason } => {
                write!(f, "成交事实非法 trade_id={trade_id}: {reason}")
            }
            ProjectionError::MissingClientOrderId { trade_id } => {
                write!(f, "成交缺少本方 order id（client_order_id）trade_id={trade_id}")
            }
            ProjectionError::MissingDirection {
                trade_id,
                client_order_id,
            } => write!(
                f,
                "成交缺少权威方向 BUY_YES/BUY_NO trade_id={trade_id} client_order_id={client_order_id}"
            ),
            ProjectionError::ConflictingOrder {
                client_order_id,
                reason,
            } => write!(f, "订单投影冲突 client_order_id={client_order_id}: {reason}"),
            ProjectionError::ConflictingFill { trade_id, reason } => {
                write!(f, "成交投影冲突 trade_id={trade_id}: {reason}")
            }
        }
    }
}

/// 已投影到 PG 的单笔 fill（WAL↔PG 完整性检查用）。
///
/// `fee_rate_bps` 列由 `0003` 补入、投影已写入；完整性检查已纳入，
/// 覆盖字段为 **12 个**（9 原字段 + `limit_price` + `filled_at` + `fee_rate_bps`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectedFill {
    pub trade_id: String,
    pub token_id: String,
    pub side: String,
    pub direction: String,
    pub client_order_id: String,
    pub exchange_order_id: String,
    pub limit_price: Option<String>,
    pub filled_price: String,
    pub size: String,
    pub fee: String,
    /// 原始费率（bps，`NUMERIC(10,4)::text`）；`None` 表示 PG 为 `NULL`。
    pub fee_rate_bps: Option<String>,
    /// UTC epoch 秒（由 PG `TIMESTAMPTZ` 截断到秒级，`FLOOR(EXTRACT(EPOCH FROM filled_at))::bigint`）。
    pub filled_at: i64,
}

/// WAL → PG 投影器。
#[derive(Clone)]
pub struct FillProjectionRepo {
    pool: Pool,
}

impl FillProjectionRepo {
    /// 由 PostgreSQL 连接串构建连接池。
    pub fn from_conn_str(conn_str: &str, max_size: usize) -> Result<Self, String> {
        let mut cfg: tokio_postgres::Config = conn_str
            .parse()
            .map_err(|e| format!("解析 PostgreSQL 连接串失败: {e}"))?;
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
        Ok(Self { pool })
    }

    /// 在单事务内把一批 WAL 成交事实幂等投影到 `orders` / `fills`。
    pub async fn project(&self, facts: &[FillFact]) -> Result<ProjectionReport, ProjectionError> {
        if facts.is_empty() {
            return Ok(ProjectionReport::default());
        }

        let mut client = self
            .pool
            .get()
            .await
            .map_err(|e| ProjectionError::Unavailable(e.to_string()))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| ProjectionError::Unavailable(e.to_string()))?;

        let mut report = ProjectionReport::default();
        let mut touched_orders = std::collections::HashSet::new();

        for fact in facts {
            fact.validate()
                .map_err(|reason| ProjectionError::InvalidFact {
                    trade_id: fact.trade_id.clone(),
                    reason,
                })?;

            let client_order_id = fact
                .client_order_id
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ProjectionError::MissingClientOrderId {
                    trade_id: fact.trade_id.clone(),
                })?
                .to_string();

            let direction =
                fact.direction
                    .as_deref()
                    .ok_or_else(|| ProjectionError::MissingDirection {
                        trade_id: fact.trade_id.clone(),
                        client_order_id: client_order_id.clone(),
                    })?;
            if !matches!(direction, "BUY_YES" | "BUY_NO") {
                return Err(ProjectionError::MissingDirection {
                    trade_id: fact.trade_id.clone(),
                    client_order_id,
                });
            }

            // R7-REV-012 / DEC-0008：与 Digest / Settlement 使用同一规范化规则
            // （half-away-from-zero），不得再用 `{:.6}` 的 half-even。
            let size = num(fact, fact.size, SIZE_SCALE, "size")?;
            let limit_price = num(fact, fact.limit_price, PRICE_SCALE, "limit_price")?;
            let filled_price = num(fact, fact.filled_price, PRICE_SCALE, "filled_price")?;
            let fee = num(fact, fact.fee, FEE_SCALE, "fee")?;
            // fee_rate_bps 为整数 bps，直接十进制文本即精确；DB 列 NUMERIC(10,4) 可无损存储。
            let fee_rate_bps = fact.fee_rate_bps.map(|v| v.to_string());
            let filled_at = Utc
                .timestamp_opt(fact.filled_at as i64, 0)
                .single()
                .ok_or_else(|| ProjectionError::InvalidFact {
                    trade_id: fact.trade_id.clone(),
                    reason: format!("filled_at 无法转换为时间戳: {}", fact.filled_at),
                })?;

            // 1) 保证订单行存在（不改 filled_size；聚合只在 fill 首次插入时累加）。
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
                         '{\"source\":\"fill_projection\"}'::jsonb
                     )
                     ON CONFLICT (platform, account_id, client_order_id)
                     DO UPDATE SET updated_at = now()
                     RETURNING order_id, token_id, side, direction",
                    &[
                        &fact.account_id,
                        &client_order_id,
                        &fact.exchange_order_id,
                        &fact.token_id,
                        &fact.side,
                        &direction,
                        &size,
                    ],
                )
                .await
                .map_err(|e| ProjectionError::Db(format!("orders upsert 失败: {e}")))?
                .ok_or_else(|| ProjectionError::Db("orders upsert 未返回行".into()))?;

            let order_id: i64 = order_row.get("order_id");
            let existing_token: String = order_row.get("token_id");
            let existing_side: String = order_row.get("side");
            let existing_direction: String = order_row.get("direction");
            if existing_token != fact.token_id
                || existing_side != fact.side
                || existing_direction != direction
            {
                return Err(ProjectionError::ConflictingOrder {
                    client_order_id,
                    reason: format!(
                        "既有订单 token/side/direction = ({existing_token}, {existing_side}, {existing_direction})，\
                         本次 = ({}, {}, {direction})",
                        fact.token_id, fact.side
                    ),
                });
            }

            // 2) 幂等插入 fill；冲突目标为部分唯一索引。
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
                         $8::text::numeric, $9::text::numeric, $10::text::numeric, $11::text::numeric,
                         'filled', $12, 'wal_projection', $12, $13::text::numeric
                     )
                     ON CONFLICT (platform, account_id, trade_id)
                         WHERE trade_id <> ''
                     DO NOTHING
                     RETURNING fill_id",
                    &[
                        &fact.account_id,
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
                .map_err(|e| ProjectionError::Db(format!("fills upsert 失败: {e}")))?;

            if inserted.is_some() {
                // 3) 首次插入成功才累加订单聚合，保证重复投影不重复计数。
                tx.execute(
                    "UPDATE orders
                        SET filled_size = filled_size + $2::text::numeric,
                            requested_size = GREATEST(
                                requested_size, filled_size + $2::text::numeric
                            ),
                            remaining_size = GREATEST(
                                requested_size, filled_size + $2::text::numeric
                            ) - (filled_size + $2::text::numeric),
                            status = CASE
                                WHEN status = 'received' THEN 'partial_filled'
                                ELSE status
                            END,
                            updated_at = now()
                      WHERE order_id = $1",
                    &[&order_id, &size],
                )
                .await
                .map_err(|e| ProjectionError::Db(format!("orders 聚合更新失败: {e}")))?;
                report.inserted += 1;
                touched_orders.insert(order_id);
            } else {
                // 4) 已存在 → 校验关键字段；任何不一致都不得静默覆盖。
                let row = tx
                    .query_opt(
                        "SELECT
                             (order_id = $3)                AS order_eq,
                             (client_order_id = $4)         AS client_eq,
                             (exchange_order_id = $5)       AS exchange_eq,
                             (side = $6)                    AS side_eq,
                             (token_id = $7)                AS token_eq,
                             (filled_price = $8::text::numeric)   AS price_eq,
                             (size = $9::text::numeric)           AS size_eq,
                             (fee = $10::text::numeric)           AS fee_eq
                         FROM fills
                         WHERE platform = 'polymarket'
                           AND account_id = $1
                           AND trade_id = $2",
                        &[
                            &fact.account_id,
                            &fact.trade_id,
                            &order_id,
                            &client_order_id,
                            &fact.exchange_order_id,
                            &fact.side,
                            &fact.token_id,
                            &filled_price,
                            &size,
                            &fee,
                        ],
                    )
                    .await
                    .map_err(|e| ProjectionError::Db(format!("fills 冲突校验失败: {e}")))?
                    .ok_or_else(|| {
                        ProjectionError::Db(format!(
                            "fill 既未插入也未查到 trade_id={}",
                            fact.trade_id
                        ))
                    })?;

                let checks = [
                    ("order_id", row.get::<_, bool>("order_eq")),
                    ("client_order_id", row.get::<_, bool>("client_eq")),
                    ("exchange_order_id", row.get::<_, bool>("exchange_eq")),
                    ("side", row.get::<_, bool>("side_eq")),
                    ("token_id", row.get::<_, bool>("token_eq")),
                    ("filled_price", row.get::<_, bool>("price_eq")),
                    ("size", row.get::<_, bool>("size_eq")),
                    ("fee", row.get::<_, bool>("fee_eq")),
                ];
                let mismatched: Vec<&str> = checks
                    .iter()
                    .filter(|(_, ok)| !ok)
                    .map(|(name, _)| *name)
                    .collect();
                if !mismatched.is_empty() {
                    return Err(ProjectionError::ConflictingFill {
                        trade_id: fact.trade_id.clone(),
                        reason: format!("字段与既有 fill 不一致: {}", mismatched.join(", ")),
                    });
                }
                report.idempotent += 1;
                touched_orders.insert(order_id);
            }
        }

        tx.commit()
            .await
            .map_err(|e| ProjectionError::Db(format!("投影事务 COMMIT 失败: {e}")))?;
        report.orders_touched = touched_orders.len();
        Ok(report)
    }

    /// T-22-01：读取 `(account_id, token_id)` 的 WAL 投影水位；无记录返回 `None`。
    pub async fn load_ingest_watermark(
        &self,
        account_id: &str,
        token_id: &str,
    ) -> Result<Option<i64>, ProjectionError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| ProjectionError::Unavailable(e.to_string()))?;
        let row = client
            .query_opt(
                "SELECT last_ingested_source_seq
                   FROM fill_ingest_state
                  WHERE account_id = $1 AND token_id = $2",
                &[&account_id, &token_id],
            )
            .await
            .map_err(|e| ProjectionError::Db(format!("读取 fill_ingest_state 失败: {e}")))?;
        Ok(row.map(|r| r.get::<_, i64>("last_ingested_source_seq")))
    }

    /// T-22-01：投影成功后推进水位；只允许单调前进，禁止回退。
    pub async fn advance_ingest_watermark(
        &self,
        account_id: &str,
        token_id: &str,
        source_seq: u64,
        trade_id: &str,
    ) -> Result<(), ProjectionError> {
        let seq = i64::try_from(source_seq)
            .map_err(|_| ProjectionError::Db(format!("source_seq 超出 i64: {source_seq}")))?;
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| ProjectionError::Unavailable(e.to_string()))?;
        client
            .execute(
                "INSERT INTO fill_ingest_state (
                     account_id, token_id, last_ingested_source_seq,
                     last_ingested_trade_id, updated_at
                 )
                 VALUES ($1, $2, $3, $4, now())
                 ON CONFLICT (account_id, token_id) DO UPDATE
                    SET last_ingested_source_seq = EXCLUDED.last_ingested_source_seq,
                        last_ingested_trade_id = EXCLUDED.last_ingested_trade_id,
                        updated_at = now()
                  WHERE fill_ingest_state.last_ingested_source_seq
                        < EXCLUDED.last_ingested_source_seq",
                &[&account_id, &token_id, &seq, &trade_id],
            )
            .await
            .map_err(|e| ProjectionError::Db(format!("推进 fill_ingest_state 失败: {e}")))?;
        Ok(())
    }

    /// T-22 扩展（P2-1 / P2-2）：读取某账户在 PG `fills` 的全部逐笔投影，供 WAL↔PG 双向完整性检查。
    ///
    /// 只读；不修改、不删除、不补建。`direction` 来自 `orders`，用于检查方向一致性。
    /// `limit_price` 保留 `Option<String>`（PG 为 NULL 而 WAL 有值必须判不符，不得当作未设置跳过）。
    /// `fee_rate_bps` 保留 `Option<String>`（`None` / `NULL` 对称合法，单边缺失或值不等判不符）。
    /// `filled_at` 统一到 **UTC 秒级精度**（`FLOOR(EXTRACT(EPOCH FROM f.filled_at))::bigint`），
    /// 禁止直接字符串比较。
    pub async fn load_account_fills(
        &self,
        account_id: &str,
    ) -> Result<Vec<ProjectedFill>, ProjectionError> {
        let client = self
            .pool
            .get()
            .await
            .map_err(|e| ProjectionError::Unavailable(e.to_string()))?;
        let rows = client
            .query(
                "SELECT f.trade_id,
                        f.token_id,
                        f.side,
                        COALESCE(o.direction, '') AS direction,
                        f.client_order_id,
                        f.exchange_order_id,
                        f.limit_price::text AS limit_price,
                        f.filled_price::text AS filled_price,
                        f.size::text AS size,
                        f.fee::text AS fee,
                        f.fee_rate_bps::text AS fee_rate_bps,
                        FLOOR(EXTRACT(EPOCH FROM f.filled_at))::bigint AS filled_at
                   FROM fills f
                   JOIN orders o ON o.order_id = f.order_id
                  WHERE f.platform = 'polymarket'
                    AND f.account_id = $1
                  ORDER BY f.token_id, f.trade_id",
                &[&account_id],
            )
            .await
            .map_err(|e| ProjectionError::Db(format!("读取 PG fills 失败: {e}")))?;
        Ok(rows
            .into_iter()
            .map(|row| ProjectedFill {
                trade_id: row.get("trade_id"),
                token_id: row.get("token_id"),
                side: row.get("side"),
                direction: row.get("direction"),
                client_order_id: row.get("client_order_id"),
                exchange_order_id: row.get("exchange_order_id"),
                limit_price: row.get("limit_price"),
                filled_price: row.get("filled_price"),
                size: row.get("size"),
                fee: row.get("fee"),
                fee_rate_bps: row.get("fee_rate_bps"),
                filled_at: row.get("filled_at"),
            })
            .collect())
    }
}

/// DEC-0008 / T-04：投影数值规范化必须与 `FillFact` 身份（Digest）一致。
///
/// 复用 `fill_identity::quantize`（half-away-from-zero），并按字段选择 scale；
/// 失败返回 `InvalidFact`，**不得**静默转 0 或截断。
fn num(fact: &FillFact, value: f64, scale: u32, field: &str) -> Result<String, ProjectionError> {
    quantize(value, scale, field).map_err(|reason| ProjectionError::InvalidFact {
        trade_id: fact.trade_id.clone(),
        reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fast::pg_test_support::{dsn, ensure_schema};

    async fn test_repo() -> Option<FillProjectionRepo> {
        // T-21 / RUST-SKIP-001：缺失 PG 时 panic，不返回 None 静默跳过。
        let dsn = dsn().expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let repo = FillProjectionRepo::from_conn_str(&dsn, 4).expect("构建 PG 连接池失败");
        ensure_schema(&repo.pool).await;
        Some(repo)
    }

    fn fact(account: &str, trade: &str, client: &str, price: f64, size: f64) -> FillFact {
        FillFact {
            account_id: account.into(),
            trade_id: trade.into(),
            exchange_order_id: format!("ex-{trade}"),
            client_order_id: Some(client.into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok-proj".into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_500,
        }
    }

    async fn count(repo: &FillProjectionRepo, sql: &str, account: &str) -> i64 {
        let client = repo.pool.get().await.unwrap();
        let row = client.query_one(sql, &[&account]).await.unwrap();
        row.get(0)
    }

    #[tokio::test]
    async fn test_projection_inserts_and_is_idempotent() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-proj-idem";
        let f1 = fact(account, "tr-p1", "cli-p1", 0.5, 10.0);
        let f2 = fact(account, "tr-p2", "cli-p1", 0.6, 5.0);

        let first = repo.project(&[f1.clone(), f2.clone()]).await.unwrap();
        assert_eq!(first.inserted, 2);
        assert_eq!(first.idempotent, 0);

        let second = repo.project(&[f1, f2]).await.unwrap();
        assert_eq!(second.inserted, 0);
        assert_eq!(second.idempotent, 2);

        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM fills WHERE account_id=$1 AND trade_id LIKE 'tr-p%'",
                account
            )
            .await,
            2
        );
        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM orders WHERE account_id=$1 AND client_order_id='cli-p1'",
                account
            )
            .await,
            1
        );
        let row = repo
            .pool
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT filled_size::text FROM orders WHERE account_id=$1 AND client_order_id='cli-p1'",
                &[&account],
            )
            .await
            .unwrap();
        let filled: String = row.get(0);
        assert_eq!(
            filled.parse::<f64>().unwrap(),
            15.0,
            "重复投影不得重复累加 filled_size"
        );
    }

    #[tokio::test]
    async fn test_projection_conflict_rejected_and_batch_atomic() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-proj-conflict";
        repo.project(&[fact(account, "tr-c1", "cli-c1", 0.5, 10.0)])
            .await
            .unwrap();

        // 同 trade_id 但价格不同 → 冲突，不得覆盖
        let err = repo
            .project(&[fact(account, "tr-c1", "cli-c1", 0.7, 10.0)])
            .await
            .unwrap_err();
        assert!(
            matches!(err, ProjectionError::ConflictingFill { .. }),
            "{err}"
        );

        // 批量中混入冲突：合法项也不得提交（整事务回滚）
        let err = repo
            .project(&[
                fact(account, "tr-c2", "cli-c1", 0.5, 1.0),
                fact(account, "tr-c1", "cli-c1", 0.9, 10.0),
            ])
            .await
            .unwrap_err();
        assert!(matches!(err, ProjectionError::ConflictingFill { .. }));
        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM fills WHERE account_id=$1 AND trade_id='tr-c2'",
                account
            )
            .await,
            0,
            "事务回滚后不得留下部分投影"
        );
        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM fills WHERE account_id=$1 AND trade_id='tr-c1' AND filled_price=0.5",
                account
            )
            .await,
            1,
            "既有成交不得被覆盖"
        );
    }

    #[tokio::test]
    async fn test_projection_requires_direction_and_client_order_id() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-proj-missing";

        let mut no_direction = fact(account, "tr-m1", "cli-m1", 0.5, 1.0);
        no_direction.direction = None;
        let err = repo.project(&[no_direction]).await.unwrap_err();
        assert!(
            matches!(err, ProjectionError::MissingDirection { .. }),
            "{err}"
        );

        let mut no_client = fact(account, "tr-m2", "cli-m2", 0.5, 1.0);
        no_client.client_order_id = None;
        let err = repo.project(&[no_client]).await.unwrap_err();
        assert!(
            matches!(err, ProjectionError::MissingClientOrderId { .. }),
            "{err}"
        );

        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM fills WHERE account_id=$1 AND trade_id LIKE 'tr-m%'",
                account
            )
            .await,
            0,
            "缺失身份时不得写入任何投影"
        );
    }

    #[tokio::test]
    async fn test_projection_pg_unavailable_is_reported() {
        // 端口 1 必然拒绝连接；用短超时避免测试挂起
        let repo = FillProjectionRepo::from_conn_str(
            "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
            1,
        )
        .unwrap();
        let err = repo
            .project(&[fact("acct-down", "tr-down", "cli-down", 0.5, 1.0)])
            .await
            .unwrap_err();
        assert!(matches!(err, ProjectionError::Unavailable(_)), "{err}");
    }

    #[tokio::test]
    async fn test_projection_concurrent_and_restart_replay_no_duplicates() {
        let repo = test_repo()
            .await
            .expect("PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        let account = "acct-proj-concurrent";
        let f = fact(account, "tr-cc", "cli-cc", 0.5, 7.0);

        let a = repo.clone();
        let b = repo.clone();
        let f1 = f.clone();
        let f2 = f.clone();
        let (r1, r2) = tokio::join!(
            tokio::spawn(async move { a.project(&[f1]).await }),
            tokio::spawn(async move { b.project(&[f2]).await })
        );
        let r1 = r1.unwrap().unwrap();
        let r2 = r2.unwrap().unwrap();
        assert_eq!(r1.inserted + r2.inserted, 1, "并发投影同一成交只能插入一次");

        // 模拟进程重启：新连接池重放同一事实 → 幂等，不重复
        let restarted = FillProjectionRepo::from_conn_str(&dsn().unwrap(), 2).unwrap();
        let again = restarted.project(&[f]).await.unwrap();
        assert_eq!(again.inserted, 0);
        assert_eq!(again.idempotent, 1);

        assert_eq!(
            count(
                &repo,
                "SELECT count(*) FROM fills WHERE account_id=$1 AND trade_id='tr-cc'",
                account
            )
            .await,
            1
        );
        let row = repo
            .pool
            .get()
            .await
            .unwrap()
            .query_one(
                "SELECT filled_size::text FROM orders WHERE account_id=$1 AND client_order_id='cli-cc'",
                &[&account],
            )
            .await
            .unwrap();
        let filled: String = row.get(0);
        assert_eq!(filled.parse::<f64>().unwrap(), 7.0);
    }

    // ========================================================================
    // R7-REV-012 / DEC-0008 / T-04：投影与 Digest 统一 quantize
    // ========================================================================

    /// 纯函数：`num()` 必须与 `fill_identity::quantize` 完全一致（含负数半值）。
    #[test]
    fn test_num_matches_digest_quantize() {
        let f = fact("acct-t04-num", "tr-t04-num", "cli-t04-num", 0.5, 1.0);
        for value in [0.1234565, 0.0000005, -0.1234565, 0.1234564, 1.0, 0.0] {
            assert_eq!(
                num(&f, value, 6, "x").unwrap(),
                quantize(value, 6, "x").unwrap(),
                "value={value}"
            );
        }
        // 旧 half-even 会得到 0.123456 / 0.000000；DEC-0008 要求 half-away。
        assert_eq!(num(&f, 0.1234565, 6, "x").unwrap(), "0.123457");
        assert_eq!(num(&f, 0.0000005, 6, "x").unwrap(), "0.000001");
        assert_eq!(num(&f, -0.1234565, 6, "x").unwrap(), "-0.123457");
    }

    /// 纯函数：非有限值与 1e12 边界必须明确失败（不得静默转 0）。
    #[test]
    fn test_num_rejects_non_finite_and_guard() {
        let f = fact("acct-t04-guard", "tr-t04-guard", "cli-t04-guard", 0.5, 1.0);
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1e12, -1e12] {
            assert!(num(&f, bad, 6, "x").is_err(), "必须拒绝 {bad}");
        }
        assert!(num(&f, 9.999_999e11, 6, "x").is_ok(), "1e12 以内必须可用");
    }

    /// 真实 PG：写入→读取的值必须等于 Digest 规范化值（六位半值边界）。
    #[tokio::test]
    async fn test_pg_roundtrip_matches_quantize() {
        let Some(repo) = test_repo().await else {
            panic!("T-04 PG 往返测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let account = "acct-t04-roundtrip";
        let mut f = fact(
            account,
            "tr-t04-roundtrip",
            "cli-t04-rt",
            0.1234565,
            1.0000005,
        );
        f.limit_price = 0.1234565;
        f.fee = 0.0000005;
        repo.project(&[f.clone()]).await.unwrap();

        let client = repo.pool.get().await.unwrap();
        let row = client
            .query_one(
                "SELECT limit_price::text, filled_price::text, size::text, fee::text
                   FROM fills WHERE account_id=$1 AND trade_id=$2",
                &[&account, &"tr-t04-roundtrip"],
            )
            .await
            .unwrap();

        let expected = (
            quantize(0.1234565, PRICE_SCALE, "limit_price").unwrap(),
            quantize(0.1234565, PRICE_SCALE, "filled_price").unwrap(),
            quantize(1.0000005, SIZE_SCALE, "size").unwrap(),
            quantize(0.0000005, FEE_SCALE, "fee").unwrap(),
        );
        let actual = (
            row.get::<_, String>(0),
            row.get::<_, String>(1),
            row.get::<_, String>(2),
            row.get::<_, String>(3),
        );
        assert_eq!(actual, expected, "PG 往返必须与 Digest 规范化一致");
        assert_eq!(actual.0, "0.123457");
        assert_eq!(actual.2, "1.000001");
        assert_eq!(actual.3, "0.000001");
    }

    /// 真实 PG：不同原始事实不得因舍入相同被合并；重复投影保持幂等。
    #[tokio::test]
    async fn test_pg_distinct_raw_facts_not_merged() {
        let Some(repo) = test_repo().await else {
            panic!("T-04 PG 测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let account = "acct-t04-distinct";
        let f1 = fact(account, "tr-t04-d1", "cli-t04-d1", 0.1234565, 1.0);
        let f2 = fact(account, "tr-t04-d2", "cli-t04-d2", 0.1234564, 1.0);
        let report = repo.project(&[f1.clone(), f2.clone()]).await.unwrap();
        assert_eq!(report.inserted, 2, "两笔不同事实必须各自入账");

        let client = repo.pool.get().await.unwrap();
        let rows = client
            .query(
                "SELECT trade_id, filled_price::text FROM fills
                  WHERE account_id=$1 AND trade_id IN ('tr-t04-d1','tr-t04-d2')
                  ORDER BY trade_id",
                &[&account],
            )
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        let p1: String = rows[0].get(1);
        let p2: String = rows[1].get(1);
        // ORDER BY trade_id：d1=0.1234565 → 0.123457；d2=0.1234564 → 0.123456
        assert_eq!(p1, "0.123457");
        assert_eq!(p2, "0.123456");
        assert_ne!(p1, p2, "不同原始事实不得被舍入合并");

        // 重复投影必须幂等，不得新增或覆盖
        let again = repo.project(&[f1, f2]).await.unwrap();
        assert_eq!(again.inserted, 0);
        assert_eq!(again.idempotent, 2);
    }

    /// R7-REV-010 / DEC-0011：不同账户使用相同 client_order_id 必须各自成立，
    /// 成交只能挂到本账户订单。
    #[tokio::test]
    async fn test_projection_same_client_order_id_across_accounts_isolated() {
        let Some(repo) = test_repo().await else {
            panic!("T-08 多账户测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let account_a = "acct-t08-a";
        let account_b = "acct-t08-b";
        let client = "cli-t08-shared";

        let fa = fact(account_a, "tr-t08-a", client, 0.5, 10.0);
        let fb = fact(account_b, "tr-t08-b", client, 0.5, 10.0);
        let report = repo.project(&[fa.clone(), fb.clone()]).await.unwrap();
        assert_eq!(report.inserted, 2, "两账户各自必须插入一条 fill");

        let conn = repo.pool.get().await.unwrap();
        let orders = conn
            .query(
                "SELECT account_id, order_id FROM orders
                  WHERE platform='polymarket' AND client_order_id=$1
                  ORDER BY account_id",
                &[&client],
            )
            .await
            .unwrap();
        assert_eq!(orders.len(), 2, "同 client_order_id 必须按账户各自成单");
        assert_ne!(
            orders[0].get::<_, i64>("order_id"),
            orders[1].get::<_, i64>("order_id")
        );

        let cross: i64 = conn
            .query_one(
                "SELECT count(*) FROM fills f JOIN orders o ON o.order_id=f.order_id
                  WHERE o.client_order_id=$1 AND f.account_id <> o.account_id",
                &[&client],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(cross, 0, "成交不得跨账户挂接");

        // 同账户重复投影仍幂等
        let again = repo.project(&[fa]).await.unwrap();
        assert_eq!(again.inserted, 0);
        assert_eq!(again.idempotent, 1);
    }
}
