//! DEC-0012 v4.1 / T-11：结算生产者（CLOB + Gamma + 链上三层核验）。
//!
//! 本轮实现**可注入事件源 + 状态机**；真实 CLOB/Gamma/链上适配器待一手样本到位后接入。
//! 红线：
//! - 两 API 不一致 → 只记候选，不产生终态；
//! - 链上不可用 → 只记候选（`ChainUnavailable`），**绝不以两 API 一致放行**；
//! - 链上与 API 不一致 → 返回 ChainMismatch，由调用方 Halt + 留证；
//! - 终态写入复用 `condition_resolution::finalize`（显式锁、winner 不可覆盖）。

use chrono::{DateTime, Utc};
use deadpool_postgres::Pool;

use crate::fast::condition_resolution::{
    finalize, record_candidate, FinalityOutcome, ResolutionError, ResolutionEvidence,
    CHAIN_ID_POLYGON, FINALITY_RULE_VER, PROTOCOL_CLOB,
};
use crate::fast::settlement_identity::{normalize_condition_id, normalize_winning_asset_id};

#[derive(Debug, Clone)]
pub struct LayerObservation {
    pub source: String,
    pub raw: serde_json::Value,
    pub fetched_at: DateTime<Utc>,
    pub winning_asset_id: String,
}

#[derive(Debug, Clone)]
pub struct ChainObservation {
    pub contract_addr: String,
    pub tx_hash: String,
    pub block_number: i64,
    pub block_hash: String,
    pub log_index: i32,
    pub verified_at: DateTime<Utc>,
    pub winning_asset_id: String,
}

#[derive(Debug, Clone)]
pub struct ResolutionObservation {
    pub condition_id: String,
    pub clob: LayerObservation,
    pub gamma: LayerObservation,
    pub chain: Option<ChainObservation>,
}

/// 事件源抽象：测试用 fake；生产适配器需一手样本后实现。
#[allow(async_fn_in_trait)]
pub trait ResolutionSource {
    async fn fetch(&self) -> Result<Vec<ResolutionObservation>, String>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProducerOutcome {
    Finalized,
    Existing,
    /// 证据不足（API 不一致 / 链上不可用）：只记候选，不结算。
    Candidate(&'static str),
    /// 链上与 API 终态不一致：调用方必须 Halt + 人工处理。
    ChainMismatch {
        api: String,
        chain: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProducerError {
    Fetch(String),
    Invalid(String),
    Db(String),
}

impl std::fmt::Display for ProducerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Fetch(m) => write!(f, "事件源失败: {m}"),
            Self::Invalid(m) => write!(f, "事件非法: {m}"),
            Self::Db(m) => write!(f, "持久化失败: {m}"),
        }
    }
}

impl std::error::Error for ProducerError {}

impl From<ResolutionError> for ProducerError {
    fn from(e: ResolutionError) -> Self {
        match e {
            ResolutionError::Invalid(m) | ResolutionError::ChainUnavailable(m) => Self::Invalid(m),
            ResolutionError::Db(m) => Self::Db(m),
        }
    }
}

fn build_evidence(
    obs: &ResolutionObservation,
    cid: &str,
    wid: &str,
    chain: Option<&ChainObservation>,
    basis: &str,
) -> ResolutionEvidence {
    ResolutionEvidence {
        chain_id: CHAIN_ID_POLYGON,
        protocol: PROTOCOL_CLOB.to_string(),
        condition_id: cid.to_string(),
        winning_asset_id: wid.to_string(),
        clob_source: obs.clob.source.clone(),
        clob_raw: obs.clob.raw.clone(),
        clob_fetched_at: obs.clob.fetched_at,
        gamma_source: obs.gamma.source.clone(),
        gamma_raw: obs.gamma.raw.clone(),
        gamma_fetched_at: obs.gamma.fetched_at,
        contract_addr: chain.map(|c| c.contract_addr.clone()).unwrap_or_default(),
        tx_hash: chain.map(|c| c.tx_hash.clone()).unwrap_or_default(),
        block_number: chain.map(|c| c.block_number).unwrap_or(0),
        block_hash: chain.map(|c| c.block_hash.clone()).unwrap_or_default(),
        log_index: chain.map(|c| c.log_index).unwrap_or(0),
        chain_verified_at: chain.map(|c| c.verified_at),
        finality_rule_ver: FINALITY_RULE_VER.to_string(),
        finality_basis: basis.to_string(),
    }
}

/// 处理一批观测：三层一致才 finalize；其余只追加证据/候选。
pub async fn ingest_once<S: ResolutionSource>(
    pool: &Pool,
    source: &S,
) -> Result<Vec<ProducerOutcome>, ProducerError> {
    let observations = source.fetch().await.map_err(ProducerError::Fetch)?;
    let mut outcomes = Vec::with_capacity(observations.len());

    for obs in observations {
        let cid = normalize_condition_id(&obs.condition_id)
            .map_err(|e| ProducerError::Invalid(format!("condition_id: {e}")))?;
        let clob_wid = normalize_winning_asset_id(&obs.clob.winning_asset_id)
            .map_err(|e| ProducerError::Invalid(format!("clob winner: {e}")))?;
        let gamma_wid = normalize_winning_asset_id(&obs.gamma.winning_asset_id)
            .map_err(|e| ProducerError::Invalid(format!("gamma winner: {e}")))?;
        let chain_wid = match &obs.chain {
            Some(c) => Some(
                normalize_winning_asset_id(&c.winning_asset_id)
                    .map_err(|e| ProducerError::Invalid(format!("chain winner: {e}")))?,
            ),
            None => None,
        };

        let mut client = pool
            .get()
            .await
            .map_err(|e| ProducerError::Db(format!("取连接失败: {e}")))?;
        let tx = client
            .transaction()
            .await
            .map_err(|e| ProducerError::Db(format!("开启事务失败: {e}")))?;

        let outcome = if clob_wid != gamma_wid {
            let ev = build_evidence(
                &obs,
                &cid,
                &clob_wid,
                obs.chain.as_ref(),
                "clob_gamma_mismatch",
            );
            record_candidate(&tx, &ev).await?;
            ProducerOutcome::Candidate("clob/gamma mismatch")
        } else if chain_wid.is_none() {
            let ev = build_evidence(&obs, &cid, &clob_wid, None, "chain_unavailable");
            record_candidate(&tx, &ev).await?;
            ProducerOutcome::Candidate("chain unavailable")
        } else if chain_wid.as_deref() != Some(clob_wid.as_str()) {
            let ev = build_evidence(
                &obs,
                &cid,
                &clob_wid,
                obs.chain.as_ref(),
                "chain_api_mismatch",
            );
            record_candidate(&tx, &ev).await?;
            ProducerOutcome::ChainMismatch {
                api: clob_wid,
                chain: chain_wid.unwrap_or_default(),
            }
        } else {
            let ev = build_evidence(
                &obs,
                &cid,
                &clob_wid,
                obs.chain.as_ref(),
                "clob+gamma+chain",
            );
            match finalize(&tx, &ev).await? {
                FinalityOutcome::Created => ProducerOutcome::Finalized,
                FinalityOutcome::Existing => ProducerOutcome::Existing,
                FinalityOutcome::WinnerConflict { existing, incoming } => {
                    ProducerOutcome::ChainMismatch {
                        api: incoming,
                        chain: existing,
                    }
                }
            }
        };

        tx.commit()
            .await
            .map_err(|e| ProducerError::Db(format!("提交失败: {e}")))?;
        outcomes.push(outcome);
    }

    Ok(outcomes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fast::pg_test_support::{acquire_migration_lock, dsn, migrations_dir};

    const CID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn layer(winner: &str) -> LayerObservation {
        LayerObservation {
            source: "test".into(),
            raw: serde_json::json!({"winner": winner}),
            fetched_at: Utc::now(),
            winning_asset_id: winner.into(),
        }
    }

    fn chain(winner: &str) -> ChainObservation {
        ChainObservation {
            contract_addr: "0x4D97DCd97eC945f40cF65F87097ACe5EA0476045".into(),
            tx_hash: "0x1".into(),
            block_number: 1,
            block_hash: "0xabc".into(),
            log_index: 0,
            verified_at: Utc::now(),
            winning_asset_id: winner.into(),
        }
    }

    fn obs(clob: &str, gamma: &str, chain_winner: Option<&str>) -> ResolutionObservation {
        ResolutionObservation {
            condition_id: CID.into(),
            clob: layer(clob),
            gamma: layer(gamma),
            chain: chain_winner.map(chain),
        }
    }

    struct FakeSource(Vec<ResolutionObservation>);

    impl ResolutionSource for FakeSource {
        async fn fetch(&self) -> Result<Vec<ResolutionObservation>, String> {
            Ok(self.0.clone())
        }
    }

    async fn schema_pool() -> Option<(Pool, String)> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        // 0006 含 CREATE ROLE；统一使用测试侧共享迁移锁（只包 setup）。
        let _migration_guard = acquire_migration_lock().await;
        let base = dsn()?;
        let schema = format!("t11_prod_{}", SEQ.fetch_add(1, Ordering::Relaxed));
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
            let sql = std::fs::read_to_string(migrations_dir().join(file)).unwrap();
            client.batch_execute(&sql).await.unwrap();
        }
        let mut cfg: tokio_postgres::Config = base.parse().unwrap();
        cfg.options(format!("-c search_path={schema}"));
        let mgr = deadpool_postgres::Manager::from_config(
            cfg,
            tokio_postgres::NoTls,
            deadpool_postgres::ManagerConfig {
                recycling_method: deadpool_postgres::RecyclingMethod::Fast,
            },
        );
        let pool = Pool::builder(mgr).max_size(4).build().unwrap();
        Some((pool, schema))
    }

    #[tokio::test]
    async fn consistent_three_layers_finalize_then_existing() {
        let Some((pool, _schema)) = schema_pool().await else {
            panic!("需要真实 PostgreSQL");
        };
        let src = FakeSource(vec![obs("111", "111", Some("111"))]);
        assert_eq!(
            ingest_once(&pool, &src).await.unwrap(),
            vec![ProducerOutcome::Finalized]
        );
        assert_eq!(
            ingest_once(&pool, &src).await.unwrap(),
            vec![ProducerOutcome::Existing]
        );
        let c = pool.get().await.unwrap();
        let n: i64 = c
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 1);
    }

    #[tokio::test]
    async fn chain_unavailable_records_candidate_only() {
        let Some((pool, _schema)) = schema_pool().await else {
            panic!("需要真实 PostgreSQL");
        };
        let src = FakeSource(vec![obs("111", "111", None)]);
        assert_eq!(
            ingest_once(&pool, &src).await.unwrap(),
            vec![ProducerOutcome::Candidate("chain unavailable")]
        );
        let c = pool.get().await.unwrap();
        let n: i64 = c
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0, "链上不可用不得产生终态");
        let e: i64 = c
            .query_one(
                "SELECT count(*) FROM condition_resolution_events WHERE event_kind='candidate'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(e, 1);
    }

    #[tokio::test]
    async fn api_mismatch_records_candidate_only() {
        let Some((pool, _schema)) = schema_pool().await else {
            panic!("需要真实 PostgreSQL");
        };
        let src = FakeSource(vec![obs("111", "222", Some("111"))]);
        assert_eq!(
            ingest_once(&pool, &src).await.unwrap(),
            vec![ProducerOutcome::Candidate("clob/gamma mismatch")]
        );
        let c = pool.get().await.unwrap();
        let n: i64 = c
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn chain_mismatch_is_reported_and_not_finalized() {
        let Some((pool, _schema)) = schema_pool().await else {
            panic!("需要真实 PostgreSQL");
        };
        let src = FakeSource(vec![obs("111", "111", Some("222"))]);
        assert_eq!(
            ingest_once(&pool, &src).await.unwrap(),
            vec![ProducerOutcome::ChainMismatch {
                api: "111".into(),
                chain: "222".into()
            }]
        );
        let c = pool.get().await.unwrap();
        let n: i64 = c
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0);
    }
}
