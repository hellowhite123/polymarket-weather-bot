//! 测试用真实 PostgreSQL 辅助（仅在 `cfg(test)` 下编译）。
//!
//! 所有 PG 集成测试共享同一个 schema 初始化流程，避免多个测试模块并发
//! `DROP SCHEMA` 互相破坏。数据库通过 `TRADING_DATABASE_URL` 注入。

use deadpool_postgres::Pool;
use std::path::PathBuf;

pub fn dsn() -> Option<String> {
    std::env::var("TRADING_DATABASE_URL")
        .ok()
        .filter(|s| !s.trim().is_empty())
}

fn migrations_dir() -> PathBuf {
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
