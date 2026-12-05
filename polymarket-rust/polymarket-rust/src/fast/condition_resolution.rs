//! DEC-0012 v4.1 / T-11：condition 级结算终态与三层证据（CLOB / Gamma / 链上）。
//!
//! 设计要点（计划 §2.3）：
//! - `record_candidate` 只追加 `condition_resolution_events`，不产生终态行；
//! - `finalize` 要求链上核验字段齐全，否则 `ChainUnavailable`（**绝不**退化为“两 API 一致即放行”）；
//! - 终态行 get-or-create 使用**显式 advisory lock + SELECT + INSERT**（禁用 CTE / `ON CONFLICT DO UPDATE`）；
//! - winner 冲突：保留既有行、追加 `winner_conflict` 双份证据，返回 `WinnerConflict` 由调用方 Halt；
//! - 证据表与终态表均由触发器禁止 UPDATE/DELETE（migration 0006）。

use chrono::{DateTime, Utc};
use tokio_postgres::Transaction;

use crate::fast::settlement_identity::{
    normalize_condition_id, normalize_winning_asset_id, IdentityError,
};

pub const CHAIN_ID_POLYGON: i64 = 137;
pub const PROTOCOL_CLOB: &str = "polymarket-clob";
pub const FINALITY_RULE_VER: &str = "T11V1";

#[derive(Debug, Clone)]
pub struct ResolutionEvidence {
    pub chain_id: i64,
    pub protocol: String,
    pub condition_id: String,
    pub winning_asset_id: String,
    pub clob_source: String,
    pub clob_raw: serde_json::Value,
    pub clob_fetched_at: DateTime<Utc>,
    pub gamma_source: String,
    pub gamma_raw: serde_json::Value,
    pub gamma_fetched_at: DateTime<Utc>,
    pub contract_addr: String,
    pub tx_hash: String,
    pub block_number: i64,
    pub block_hash: String,
    pub log_index: i32,
    pub chain_verified_at: Option<DateTime<Utc>>,
    pub finality_rule_ver: String,
    pub finality_basis: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FinalityOutcome {
    Created,
    Existing,
    /// 既有 winner 与本次不同；既有行未被覆盖，差异已作为事件留证。
    WinnerConflict {
        existing: String,
        incoming: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionError {
    Invalid(String),
    /// 链上核验不可用/不完整：退避重试，**不得**以两 API 一致放行。
    ChainUnavailable(String),
    Db(String),
}

impl std::fmt::Display for ResolutionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Invalid(m) => write!(f, "终态证据非法: {m}"),
            Self::ChainUnavailable(m) => write!(f, "链上终态不可用: {m}"),
            Self::Db(m) => write!(f, "终态持久化失败: {m}"),
        }
    }
}

impl std::error::Error for ResolutionError {}

fn map_identity(field: &str, e: IdentityError) -> ResolutionError {
    ResolutionError::Invalid(format!("{field}: {e}"))
}

fn normalized(ev: &ResolutionEvidence) -> Result<(String, String), ResolutionError> {
    let cid =
        normalize_condition_id(&ev.condition_id).map_err(|e| map_identity("condition_id", e))?;
    let wid = normalize_winning_asset_id(&ev.winning_asset_id)
        .map_err(|e| map_identity("winning_asset_id", e))?;
    Ok((cid, wid))
}

fn ensure_chain_verified(ev: &ResolutionEvidence) -> Result<(), ResolutionError> {
    if ev.contract_addr.trim().is_empty()
        || ev.tx_hash.trim().is_empty()
        || ev.block_hash.trim().is_empty()
        || ev.block_number <= 0
        || ev.log_index < 0
        || ev.chain_verified_at.is_none()
    {
        return Err(ResolutionError::ChainUnavailable(
            "链上核验字段不完整（contract/tx/block/log/verified_at/rule_ver）".into(),
        ));
    }
    if ev.finality_rule_ver != FINALITY_RULE_VER {
        return Err(ResolutionError::ChainUnavailable(format!(
            "未知终态规则版本: {}",
            ev.finality_rule_ver
        )));
    }
    Ok(())
}

/// 追加候选事件：只插不改，不要求终态行、不要求链上字段。
pub async fn record_candidate(
    tx: &Transaction<'_>,
    ev: &ResolutionEvidence,
) -> Result<i64, ResolutionError> {
    let (cid, wid) = normalized(ev)?;
    insert_event(tx, ev, &cid, &wid, "candidate", None).await
}

/// 追加证据行并返回 seq。
async fn insert_event(
    tx: &Transaction<'_>,
    ev: &ResolutionEvidence,
    cid: &str,
    wid: &str,
    kind: &str,
    normalized_result: Option<serde_json::Value>,
) -> Result<i64, ResolutionError> {
    let verified_at = ev.chain_verified_at.unwrap_or_else(Utc::now);
    let normalized = normalized_result.unwrap_or_else(|| {
        serde_json::json!({
            "condition_id": cid,
            "winning_asset_id": wid,
            "rule_ver": ev.finality_rule_ver,
        })
    });
    let clob_raw = serde_json::to_string(&ev.clob_raw)
        .map_err(|e| ResolutionError::Invalid(format!("clob_raw 序列化失败: {e}")))?;
    let gamma_raw = serde_json::to_string(&ev.gamma_raw)
        .map_err(|e| ResolutionError::Invalid(format!("gamma_raw 序列化失败: {e}")))?;
    let normalized = serde_json::to_string(&normalized)
        .map_err(|e| ResolutionError::Invalid(format!("normalized_result 序列化失败: {e}")))?;
    let row = tx
        .query_one(
            "INSERT INTO condition_resolution_events (
                 chain_id, protocol, condition_id, event_kind, verified_at,
                 finality_basis,
                 clob_source, clob_raw, clob_fetched_at,
                 gamma_source, gamma_raw, gamma_fetched_at,
                 contract_addr, tx_hash, block_number, block_hash, log_index,
                 chain_verified_at, finality_rule_ver, normalized_result
             )
             VALUES (
                 $1, $2, $3, $4, $5,
                 $6,
                 $7, $8::text::jsonb, $9,
                 $10, $11::text::jsonb, $12,
                 $13, $14, $15, $16, $17,
                 $18, $19, $20::text::jsonb
             )
             RETURNING seq",
            &[
                &ev.chain_id,
                &ev.protocol,
                &cid,
                &kind,
                &verified_at,
                &ev.finality_basis,
                &ev.clob_source,
                &clob_raw,
                &ev.clob_fetched_at,
                &ev.gamma_source,
                &gamma_raw,
                &ev.gamma_fetched_at,
                &ev.contract_addr,
                &ev.tx_hash,
                &ev.block_number,
                &ev.block_hash,
                &ev.log_index,
                &ev.chain_verified_at,
                &ev.finality_rule_ver,
                &normalized,
            ],
        )
        .await
        .map_err(|e| ResolutionError::Db(format!("condition_resolution_events 写入失败: {e}")))?;
    Ok(row.get("seq"))
}

/// 终态 get-or-create + winner 比对（显式锁定流程）。
///
/// 锁键：`crk:{chain_id}:{protocol}:{condition_id}`；锁序由调用方与结算身份锁
/// （`sik:`）保持固定：**先 condition 终态锁，后 account/token 记账锁**。
pub async fn finalize(
    tx: &Transaction<'_>,
    ev: &ResolutionEvidence,
) -> Result<FinalityOutcome, ResolutionError> {
    ensure_chain_verified(ev)?;
    let (cid, wid) = normalized(ev)?;

    let lock_key = format!("crk:{}:{}:{}", ev.chain_id, ev.protocol, cid);
    tx.execute(
        "SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))",
        &[&lock_key],
    )
    .await
    .map_err(|e| ResolutionError::Db(format!("终态锁获取失败: {e}")))?;

    let existing = tx
        .query_opt(
            "SELECT winning_asset_id, raw_evidence::text AS raw_evidence
               FROM condition_resolutions
              WHERE chain_id = $1 AND protocol = $2 AND condition_id = $3",
            &[&ev.chain_id, &ev.protocol, &cid],
        )
        .await
        .map_err(|e| ResolutionError::Db(format!("终态查询失败: {e}")))?;

    if let Some(row) = existing {
        let existing_wid: String = row.get("winning_asset_id");
        if existing_wid == wid {
            // 终态后相同结果 → 幂等；仍追加 finalized 证据（只插不改）。
            insert_event(tx, ev, &cid, &wid, "finalized", None).await?;
            return Ok(FinalityOutcome::Existing);
        }

        let existing_text: String = row.get("raw_evidence");
        let existing_raw: serde_json::Value =
            serde_json::from_str(&existing_text).unwrap_or(serde_json::Value::Null);
        let evidence = serde_json::json!({
            "existing": { "winning_asset_id": existing_wid, "raw_evidence": existing_raw },
            "incoming": {
                "winning_asset_id": wid,
                "clob_raw": ev.clob_raw,
                "gamma_raw": ev.gamma_raw,
                "chain": {
                    "contract_addr": ev.contract_addr,
                    "tx_hash": ev.tx_hash,
                    "block_number": ev.block_number,
                    "block_hash": ev.block_hash,
                    "log_index": ev.log_index,
                }
            }
        });
        insert_event(tx, ev, &cid, &wid, "winner_conflict", Some(evidence)).await?;
        return Ok(FinalityOutcome::WinnerConflict {
            existing: existing_wid,
            incoming: wid,
        });
    }

    let raw_evidence = serde_json::json!({
        "clob_raw": ev.clob_raw,
        "gamma_raw": ev.gamma_raw,
        "chain": {
            "contract_addr": ev.contract_addr,
            "tx_hash": ev.tx_hash,
            "block_number": ev.block_number,
            "block_hash": ev.block_hash,
            "log_index": ev.log_index,
        },
        "rule_ver": ev.finality_rule_ver,
    });
    let raw_evidence = serde_json::to_string(&raw_evidence)
        .map_err(|e| ResolutionError::Invalid(format!("raw_evidence 序列化失败: {e}")))?;
    tx.execute(
        "INSERT INTO condition_resolutions (
             chain_id, protocol, condition_id, winning_asset_id,
             finality_source, finalized_at, raw_evidence
         )
         VALUES ($1, $2, $3, $4, $5, $6, $7::text::jsonb)",
        &[
            &ev.chain_id,
            &ev.protocol,
            &cid,
            &wid,
            &ev.finality_basis,
            &ev.chain_verified_at.unwrap_or_else(Utc::now),
            &raw_evidence,
        ],
    )
    .await
    .map_err(|e| ResolutionError::Db(format!("condition_resolutions 写入失败: {e}")))?;

    insert_event(tx, ev, &cid, &wid, "finalized", None).await?;
    Ok(FinalityOutcome::Created)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fast::pg_test_support::{dsn, migrations_dir};

    fn ev(cid: &str, wid: &str, tx_hash: &str) -> ResolutionEvidence {
        ResolutionEvidence {
            chain_id: CHAIN_ID_POLYGON,
            protocol: PROTOCOL_CLOB.into(),
            condition_id: cid.into(),
            winning_asset_id: wid.into(),
            clob_source: "clob:/markets".into(),
            clob_raw: serde_json::json!({"winner": wid}),
            clob_fetched_at: Utc::now(),
            gamma_source: "gamma:/markets".into(),
            gamma_raw: serde_json::json!({"winner": wid}),
            gamma_fetched_at: Utc::now(),
            contract_addr: "0x4D97DCd97eC945f40cF65F87097ACe5EA0476045".into(),
            tx_hash: tx_hash.into(),
            block_number: 1,
            block_hash: "0xabc".into(),
            log_index: 0,
            chain_verified_at: Some(Utc::now()),
            finality_rule_ver: FINALITY_RULE_VER.into(),
            finality_basis: "chain-final".into(),
        }
    }

    async fn schema_client() -> Option<(tokio_postgres::Client, String)> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        // 0006 含 CREATE ROLE；并行迁移会触发 catalog "tuple concurrently updated"。
        static SETUP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
        let _setup = SETUP.lock().await;
        let schema = format!("t11_cr_{}", SEQ.fetch_add(1, Ordering::Relaxed));
        let dsn = dsn()?;
        let (client, connection) = tokio_postgres::connect(&dsn, tokio_postgres::NoTls)
            .await
            .ok()?;
        tokio::spawn(async move {
            let _ = connection.await;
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
        Some((client, schema))
    }

    const CID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[tokio::test]
    async fn candidate_does_not_create_finality() {
        let Some((mut client, schema)) = schema_client().await else {
            panic!("需要真实 PostgreSQL");
        };
        let tx = client.transaction().await.unwrap();
        record_candidate(&tx, &ev(CID, "111", "0x1")).await.unwrap();
        tx.commit().await.unwrap();

        let n: i64 = client
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0, "candidate 不得产生终态");
        let e: i64 = client
            .query_one("SELECT count(*) FROM condition_resolution_events", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(e, 1);

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn chain_unavailable_does_not_finalize() {
        let Some((mut client, schema)) = schema_client().await else {
            panic!("需要真实 PostgreSQL");
        };
        let mut bad = ev(CID, "111", "");
        bad.chain_verified_at = None;
        let tx = client.transaction().await.unwrap();
        let err = finalize(&tx, &bad).await.unwrap_err();
        assert!(matches!(err, ResolutionError::ChainUnavailable(_)));
        tx.rollback().await.unwrap();
        let n: i64 = client
            .query_one("SELECT count(*) FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(n, 0);

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn finalize_is_idempotent_and_conflict_preserves_existing() {
        let Some((mut client, schema)) = schema_client().await else {
            panic!("需要真实 PostgreSQL");
        };
        let tx = client.transaction().await.unwrap();
        assert_eq!(
            finalize(&tx, &ev(CID, "111", "0x1")).await.unwrap(),
            FinalityOutcome::Created
        );
        tx.commit().await.unwrap();

        let tx = client.transaction().await.unwrap();
        assert_eq!(
            finalize(&tx, &ev(CID, "111", "0x2")).await.unwrap(),
            FinalityOutcome::Existing
        );
        tx.commit().await.unwrap();

        let tx = client.transaction().await.unwrap();
        let out = finalize(&tx, &ev(CID, "222", "0x3")).await.unwrap();
        assert_eq!(
            out,
            FinalityOutcome::WinnerConflict {
                existing: "111".into(),
                incoming: "222".into()
            }
        );
        tx.commit().await.unwrap();

        // 既有终态未被覆盖；冲突证据已追加
        let wid: String = client
            .query_one("SELECT winning_asset_id FROM condition_resolutions", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(wid, "111");
        let conflicts: i64 = client
            .query_one(
                "SELECT count(*) FROM condition_resolution_events WHERE event_kind='winner_conflict'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(conflicts, 1);

        client
            .batch_execute(&format!(
                "SET search_path TO public; DROP SCHEMA IF EXISTS {schema} CASCADE;"
            ))
            .await
            .unwrap();
    }
}
