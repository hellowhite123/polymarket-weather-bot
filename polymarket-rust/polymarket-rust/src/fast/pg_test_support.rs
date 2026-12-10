//! 测试用真实 PostgreSQL 辅助（仅在 `cfg(test)` 下编译）。
//!
//! 所有 PG 集成测试共享同一个 schema 初始化流程，避免多个测试模块并发
//! `DROP SCHEMA` 互相破坏。数据库通过 `TRADING_DATABASE_URL` 注入。

use deadpool_postgres::Pool;
use std::path::PathBuf;

/// RUST-SKIP-001 / T-21 方案 A：PG 依赖测试禁止静默 skip。
///
/// 未配置 `TRADING_DATABASE_URL` 时直接 panic，让测试显式失败而不是
/// 以 `ok` 假阳性通过。
pub fn dsn() -> Option<String> {
    let dsn = std::env::var("TRADING_DATABASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty());
    if dsn.is_none() {
        panic!("PG 环境缺失：TRADING_DATABASE_URL 未设置（PG 测试必须显式失败，禁止静默 skip）");
    }
    dsn
}

pub(crate) fn migrations_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations")
}

/// 初始化一次：重置 public schema 并应用 0001~0004。
pub async fn ensure_schema(pool: &Pool) {
    static INIT: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    INIT.get_or_init(|| async {
        let client = pool.get().await.expect("get pg client for schema init");
        client
            .batch_execute("DROP SCHEMA public CASCADE; CREATE SCHEMA public;")
            .await
            .expect("reset public schema");
        for file in [
            "0001_init.up.sql",
            "0002_m2_settlement_d1.up.sql",
            "0003_m3_fill_projection.up.sql",
            "0004_account_token_unique.up.sql",
            "0005_orders_platform_account_client.up.sql",
            "0006_settlement_identity.up.sql",
            "0007_fill_ingest_state.up.sql",
        ] {
            let sql = std::fs::read_to_string(migrations_dir().join(file))
                .unwrap_or_else(|e| panic!("read migration {file}: {e}"));
            client
                .batch_execute(&sql)
                .await
                .unwrap_or_else(|e| panic!("apply migration {file}: {e}"));
        }
    })
    .await;
}

#[cfg(test)]
mod t11_schema_tests {
    use super::*;

    /// T-11 / 0006：在隔离 schema 中应用 0001–0006，验证
    /// 1) identity 列 NOT NULL + (account_id, condition_id) 唯一索引；
    /// 2) 追加式表 UPDATE/DELETE 被触发器拒绝；
    /// 3) down.sql 在存在业务数据时拒绝（数据保护门禁）。
    #[tokio::test]
    async fn test_0006_schema_append_only_and_down_gate() {
        let Some(dsn) = dsn() else {
            panic!("T-11 0006 迁移测试需要真实 PostgreSQL（TRADING_DATABASE_URL）");
        };
        let repo = crate::fast::settlement_repo::SettlementRepo::from_conn_str(&dsn, 1)
            .expect("build repo pool");
        let client = repo.pool().get().await.unwrap();

        client
            .batch_execute(
                "DROP SCHEMA IF EXISTS t11_test CASCADE; \
                 CREATE SCHEMA t11_test; SET search_path TO t11_test;",
            )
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
            let sql = std::fs::read_to_string(migrations_dir().join(file))
                .unwrap_or_else(|e| panic!("read {file}: {e}"));
            if let Err(e) = client.batch_execute(&sql).await {
                let _ = client
                    .batch_execute(
                        "SET search_path TO public; DROP SCHEMA IF EXISTS t11_test CASCADE;",
                    )
                    .await;
                panic!("apply {file}: {e}");
            }
        }

        let nulls: i64 = client
            .query_one(
                "SELECT count(*) FROM information_schema.columns
                  WHERE table_schema='t11_test' AND table_name='settlements'
                    AND column_name IN ('condition_id','winning_asset_id','id_algo_version')
                    AND is_nullable='YES'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(nulls, 0, "三列必须 NOT NULL");

        let idx: i64 = client
            .query_one(
                "SELECT count(*) FROM pg_indexes
                  WHERE schemaname='t11_test' AND indexname='uq_settlements_account_condition'",
                &[],
            )
            .await
            .unwrap()
            .get(0);
        assert_eq!(idx, 1, "必须存在 (account_id, condition_id) 唯一索引");

        client
            .batch_execute(
                "INSERT INTO condition_resolutions
                     (condition_id, winning_asset_id, finality_source, finalized_at, raw_evidence)
                 VALUES ('cond-1','111','test', now(), '{}'::jsonb);",
            )
            .await
            .unwrap();
        let upd = client
            .batch_execute("UPDATE condition_resolutions SET winning_asset_id='222' WHERE condition_id='cond-1'")
            .await;
        assert!(upd.is_err(), "condition_resolutions 必须禁止 UPDATE");
        let del = client
            .batch_execute("DELETE FROM condition_resolutions WHERE condition_id='cond-1'")
            .await;
        assert!(del.is_err(), "condition_resolutions 必须禁止 DELETE");

        client
            .batch_execute(
                "INSERT INTO condition_resolution_events
                     (chain_id, protocol, condition_id, event_kind, verified_at)
                 VALUES (137,'polymarket-clob','cond-1','finalized', now());",
            )
            .await
            .unwrap();
        let eupd = client
            .batch_execute("UPDATE condition_resolution_events SET event_kind='x'")
            .await;
        assert!(eupd.is_err(), "events 必须禁止 UPDATE");

        let down =
            std::fs::read_to_string(migrations_dir().join("0006_settlement_identity.down.sql"))
                .unwrap();
        let blocked = client.batch_execute(&down).await;
        assert!(blocked.is_err(), "有业务数据时 down 必须被拒绝");
        // down.sql 以 BEGIN 开头；DO 抛错后事务处于 aborted，需 ROLLBACK 才能继续查询。
        client.batch_execute("ROLLBACK;").await.ok();
        let still: i64 = client
            .query_one("SELECT count(*) FROM condition_resolution_events", &[])
            .await
            .unwrap()
            .get(0);
        assert_eq!(still, 1, "down 失败后数据必须保持完好");

        client
            .batch_execute("SET search_path TO public; DROP SCHEMA IF EXISTS t11_test CASCADE;")
            .await
            .unwrap();
    }
}
