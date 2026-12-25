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

/// 测试迁移全局锁：串行化所有会重放含 0006 migration 的测试 setup。
///
/// 0006 中的 `IF NOT EXISTS ... CREATE ROLE app_role` 非原子，且 role 属于
/// cluster 全局；多个测试模块并行在各自 schema 上重放 0006 会在同一集群上
/// 竞争创建 `app_role`（`duplicate key` / catalog `tuple concurrently updated`）。
/// 因此所有会重放 0001~0006 的测试 setup 路径都必须先获取本锁。
///
/// 约定：
/// - 只包 setup（建 schema / 重放 migration），不要把测试主体放进临界区；
/// - 不得持锁调用 `ensure_schema()` 或重复调用 `acquire_migration_lock()`
///   （`tokio::sync::Mutex` 不可重入，会导致死锁）；
/// - 必须绑定为命名变量（如 `let _migration_guard = acquire_migration_lock().await;`），
///   不能写 `let _ = ...`，否则 guard 立即释放、锁形同虚设。
static MIGRATION_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// 获取跨模块共享的测试迁移锁；返回的 guard 在 drop 时释放。
pub(crate) async fn acquire_migration_lock() -> tokio::sync::MutexGuard<'static, ()> {
    MIGRATION_LOCK.lock().await
}

/// 初始化一次：重置 public schema 并应用 0001~0008。
///
/// `OnceCell` 只串行化同一进程内对 public schema 的初始化；独立 schema 的
/// 测试 setup 仍会与之并发，因此在初始化闭包内先持有共享迁移锁。
pub async fn ensure_schema(pool: &Pool) {
    static INIT: tokio::sync::OnceCell<()> = tokio::sync::OnceCell::const_new();
    INIT.get_or_init(|| async {
        let _migration_guard = acquire_migration_lock().await;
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
            "0008_fill_lifecycle.up.sql",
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
        // 本测试在隔离 schema 上重放 0006（含 CREATE ROLE app_role），
        // 与 ensure_schema 及其他模块的独立 schema setup 共用同一把迁移锁。
        let _migration_guard = acquire_migration_lock().await;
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

#[cfg(test)]
mod migration_lock_tests {
    use super::*;

    /// 确定性验证：同一时刻只允许一个持有者；drop 后可以重新获取。
    #[tokio::test]
    async fn migration_lock_is_mutually_exclusive() {
        let guard = acquire_migration_lock().await;
        assert!(
            MIGRATION_LOCK.try_lock().is_err(),
            "持有迁移锁期间不得再次获取"
        );
        drop(guard);
        assert!(
            MIGRATION_LOCK.try_lock().is_ok(),
            "释放迁移锁后应可重新获取"
        );
    }
}
