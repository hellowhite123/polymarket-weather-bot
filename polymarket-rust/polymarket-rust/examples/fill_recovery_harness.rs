//! One-shot crash/recovery evidence harness for Fill WAL + PG projection.
//!
//! Usage (from `polymarket-rust/polymarket-rust`):
//!   FILL_ARTIFACT_DIR=../../docs/samples/fill \
//!   TRADING_DATABASE_URL=... \
//!   cargo run --example fill_recovery_harness -- run
//!
//! The parent resets a dedicated test schema, spawns a child that appends
//! N>=20 FillFacts to the WAL and then sleeps, records the pre-kill snapshot,
//! kills the child with `Child::kill()` (Windows TerminateProcess; no graceful
//! SIGTERM), then runs the real startup recovery path three times.

use std::collections::{BTreeMap, HashMap};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use polymarket_rust::fast::fill_projection::{FillProjectionRepo, ProjectedFill};
use polymarket_rust::fast::fill_records::FillLedger;
use polymarket_rust::fast::fill_wal::{FillFact, FillWal, TokenIngestWatermark, WalReplayReport};
use polymarket_rust::fast::settlement_repo::SettlementRepo;
use polymarket_rust::fast::startup_gate::{
    open_and_replay_fill_wal, reconcile_fill_completeness, recover_fill_projection,
    run_startup_recovery, StartupRecoveryInput, StepStatus,
};

type BoxErr = Box<dyn std::error::Error>;

fn env_or(key: &str, default: &str) -> String {
    env::var(key).unwrap_or_else(|_| default.to_string())
}

fn artifact_dir() -> PathBuf {
    PathBuf::from(env_or(
        "FILL_ARTIFACT_DIR",
        "../../docs/samples/fill",
    ))
}

fn wal_path() -> PathBuf {
    PathBuf::from(env_or(
        "FILL_WAL_PATH",
        "../../target/fill_crash/fills.wal",
    ))
}

fn ready_path() -> PathBuf {
    PathBuf::from(env_or(
        "FILL_READY_PATH",
        "../../target/fill_crash/ready",
    ))
}

fn before_path() -> PathBuf {
    artifact_dir().join("01_before_kill.json")
}

fn dsn() -> String {
    env::var("TRADING_DATABASE_URL").expect("TRADING_DATABASE_URL is required")
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn make_facts(account: &str) -> Vec<FillFact> {
    let mut facts = Vec::new();
    let mut n = 0u64;
    for (token, direction) in [("tok-fill-yes", "BUY_YES"), ("tok-fill-no", "BUY_NO")] {
        for order in 0..3u64 {
            let client = format!("cli-{token}-{order}");
            let exchange = format!("ex-{token}-{order}");
            for part in 0..4u64 {
                let size = 3.0 + part as f64; // 3,4,5,6 -> 18 per order
                let price = 0.50 + 0.01 * part as f64 + 0.005 * order as f64;
                facts.push(FillFact {
                    account_id: account.to_string(),
                    trade_id: format!("tr-{token}-{order}-{part}"),
                    exchange_order_id: exchange.clone(),
                    client_order_id: Some(client.clone()),
                    direction: Some(direction.to_string()),
                    token_id: token.to_string(),
                    side: "BUY".to_string(),
                    limit_price: 0.60,
                    filled_price: price,
                    size,
                    fee: 0.01 * (part + 1) as f64,
                    fee_rate_bps: Some(10),
                    filled_at: 1_700_100_000 + n,
                });
                n += 1;
            }
        }
    }
    facts
}

fn trade_rows(facts: &[FillFact]) -> Value {
    let mut trades = BTreeMap::new();
    for f in facts {
        trades.insert(
            f.trade_id.clone(),
            json!({
                "token_id": f.token_id,
                "side": f.side,
                "direction": f.direction,
                "filled_price": format!("{:.6}", f.filled_price),
                "size": format!("{:.6}", f.size),
                "fee": format!("{:.6}", f.fee),
            }),
        );
    }
    Value::Object(trades.into_iter().collect())
}

fn summarize_facts(facts: &[FillFact]) -> Value {
    let mut sum_size = 0.0;
    let mut sum_fee = 0.0;
    let mut notional = 0.0;
    let mut pnl_at_1 = 0.0;
    let mut by_side: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_direction: BTreeMap<String, usize> = BTreeMap::new();
    for f in facts {
        sum_size += f.size;
        sum_fee += f.fee;
        notional += f.filled_price * f.size;
        pnl_at_1 += f.size * (1.0 - f.filled_price) - f.fee;
        *by_side.entry(f.side.clone()).or_default() += 1;
        *by_direction
            .entry(f.direction.clone().unwrap_or_default())
            .or_default() += 1;
    }
    json!({
        "count": facts.len(),
        "sum_size": round6(sum_size),
        "sum_fee": round6(sum_fee),
        "weighted_avg_price": round6(if sum_size > 0.0 { notional / sum_size } else { 0.0 }),
        "pnl_at_outcome_1": round6(pnl_at_1),
        "by_side": by_side,
        "by_direction": by_direction,
        "trades": trade_rows(facts),
    })
}

fn parse6(text: &str) -> f64 {
    text.parse::<f64>().unwrap_or(f64::NAN)
}

fn summarize_pg(rows: &[ProjectedFill]) -> Value {
    let mut sum_size = 0.0;
    let mut sum_fee = 0.0;
    let mut notional = 0.0;
    let mut pnl_at_1 = 0.0;
    let mut by_side: BTreeMap<String, usize> = BTreeMap::new();
    let mut by_direction: BTreeMap<String, usize> = BTreeMap::new();
    let mut trades = BTreeMap::new();
    for row in rows {
        let price = parse6(&row.filled_price);
        let size = parse6(&row.size);
        let fee = parse6(&row.fee);
        sum_size += size;
        sum_fee += fee;
        notional += price * size;
        pnl_at_1 += size * (1.0 - price) - fee;
        *by_side.entry(row.side.clone()).or_default() += 1;
        *by_direction.entry(row.direction.clone()).or_default() += 1;
        trades.insert(
            row.trade_id.clone(),
            json!({
                "token_id": row.token_id,
                "side": row.side,
                "direction": row.direction,
                "filled_price": row.filled_price,
                "size": row.size,
                "fee": row.fee,
            }),
        );
    }
    json!({
        "count": rows.len(),
        "sum_size": round6(sum_size),
        "sum_fee": round6(sum_fee),
        "weighted_avg_price": round6(if sum_size > 0.0 { notional / sum_size } else { 0.0 }),
        "pnl_at_outcome_1": round6(pnl_at_1),
        "by_side": by_side,
        "by_direction": by_direction,
        "trades": Value::Object(trades.into_iter().collect()),
    })
}

fn compare(before: &Value, after: &Value) -> Value {
    let keys = [
        "count",
        "sum_size",
        "sum_fee",
        "weighted_avg_price",
        "pnl_at_outcome_1",
    ];
    let mut result = serde_json::Map::new();
    for key in keys {
        result.insert(
            format!("{key}_equal"),
            json!(before[key] == after[key]),
        );
    }
    result.insert(
        "per_trade_equal".to_string(),
        json!(before["trades"] == after["trades"]),
    );
    result.insert(
        "all_equal".to_string(),
        json!(result.values().all(|v| v == &json!(true))),
    );
    Value::Object(result)
}

async fn reset_schema(dsn: &str) -> Result<(), BoxErr> {
    let (client, connection) = tokio_postgres::connect(dsn, tokio_postgres::NoTls).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
        .batch_execute("DROP SCHEMA public CASCADE; CREATE SCHEMA public;")
        .await?;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../db/migrations");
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
        let sql = fs::read_to_string(dir.join(file))?;
        client.batch_execute(&sql).await?;
    }
    Ok(())
}

async fn child() -> Result<(), BoxErr> {
    let path = wal_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let account = env_or("FILL_ACCOUNT", "acct-fill-crash");
    let facts = make_facts(&account);
    let wal = FillWal::open(&path).map_err(|e| format!("open wal: {e}"))?;
    for fact in &facts {
        let seq = wal
            .append_fill(fact)
            .map_err(|e| format!("append {}: {e}", fact.trade_id))?;
        assert!(seq > 0, "unexpected duplicate {}", fact.trade_id);
    }
    fs::create_dir_all(artifact_dir())?;
    let before = json!({
        "phase": "before_kill",
        "killed_by": "Child::kill() / Windows TerminateProcess (no graceful SIGTERM)",
        "wal_path": path.display().to_string(),
        "account_id": account,
        "facts": facts,
        "summary": summarize_facts(&facts),
    });
    fs::write(before_path(), serde_json::to_string_pretty(&before)?)?;
    fs::write(ready_path(), b"ready\n")?;
    println!("CHILD_READY pid={} facts={}", std::process::id(), facts.len());
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

async fn recover_once(
    dsn: &str,
    wal: &Path,
    account: &str,
    before: &Value,
    restart_index: usize,
) -> Result<Value, BoxErr> {
    let boot = open_and_replay_fill_wal(wal)?;
    let ledger = FillLedger::new();
    let applied = ledger
        .rebuild_from_wal_facts(&boot.report.facts)
        .map_err(|e| format!("rebuild ledger: {e}"))?;
    ledger
        .verify_matches_wal(&boot.report.facts)
        .map_err(|e| format!("verify ledger: {e}"))?;

    let projection = FillProjectionRepo::from_conn_str(dsn, 4)
        .map_err(|e| format!("projection repo: {e}"))?;
    let settlement = SettlementRepo::from_conn_str(dsn, 4)
        .map_err(|e| format!("settlement repo: {e}"))?;
    let input = StartupRecoveryInput {
        wal_report: Some(&boot.report),
        projection_repo: Some(&projection),
        settlement_repo: Some(&settlement),
        account_id: account,
    };
    let recovery = run_startup_recovery(&input).await;
    if recovery.fill_projection != StepStatus::Ok {
        return Err(format!("fill_projection recovery not Ok: {:?}", recovery.fill_projection).into());
    }

    let rows = projection
        .load_account_fills(account)
        .await
        .map_err(|e| format!("load pg fills: {e}"))?;
    let reconciliation = reconcile_fill_completeness(&projection, &boot.report, account)
        .await
        .map_err(|e| format!("completeness: {e}"))?;
    if reconciliation.has_hard_failure() || !reconciliation.missing_in_pg.is_empty() {
        return Err(format!("completeness not closed: {}", reconciliation.summary()).into());
    }

    let after = summarize_pg(&rows);
    let comparison = compare(&before["summary"], &after);
    if comparison["all_equal"] != json!(true) {
        return Err(format!("snapshot mismatch: {comparison}").into());
    }

    Ok(json!({
        "restart_index": restart_index,
        "fill_projection_status": format!("{:?}", recovery.fill_projection),
        "ledger_applied": applied,
        "wal_facts": boot.report.facts.len(),
        "pg_rows": rows.len(),
        "summary": after,
        "comparison": comparison,
        "completeness": reconciliation.summary(),
        "pnl_at_outcome_1": after["pnl_at_outcome_1"],
    }))
}

async fn parent() -> Result<(), BoxErr> {
    let dsn = dsn();
    let wal = wal_path();
    let ready = ready_path();
    let account = env_or("FILL_ACCOUNT", "acct-fill-crash");
    fs::create_dir_all(artifact_dir())?;
    if let Some(parent) = wal.parent() {
        fs::create_dir_all(parent)?;
    }
    for p in [&wal, &ready, &before_path()] {
        let _ = fs::remove_file(p);
    }
    reset_schema(&dsn).await?;
    println!("SCHEMA_RESET dsn=<redacted>");

    let exe = std::env::current_exe()?;
    let mut child = Command::new(exe)
        .arg("child")
        .env("TRADING_DATABASE_URL", &dsn)
        .env("FILL_WAL_PATH", &wal)
        .env("FILL_READY_PATH", &ready)
        .env("FILL_ARTIFACT_DIR", artifact_dir())
        .env("FILL_ACCOUNT", &account)
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .spawn()?;
    let wait_until = Instant::now() + Duration::from_secs(30);
    while !ready.exists() {
        if let Some(status) = child.try_wait()? {
            return Err(format!("child exited before ready: {status}").into());
        }
        if Instant::now() > wait_until {
            let _ = child.kill();
            return Err("child ready timeout".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let before: Value = serde_json::from_str(&fs::read_to_string(before_path())?)?;
    let count = before["summary"]["count"].as_u64().unwrap_or(0);
    assert!(count >= 20, "N>=20 required, got {count}");
    println!("PRE_KILL facts={count} wal={}", wal.display());

    child.kill()?;
    let status = child.wait()?;
    println!("KILLED child status={status}");

    let run1 = recover_once(&dsn, &wal, &account, &before, 1).await?;
    fs::write(
        artifact_dir().join("02_after_restart.json"),
        serde_json::to_string_pretty(&json!({
            "phase": "after_restart",
            "restart": 1,
            "before": before["summary"],
            "after": run1,
        }))?,
    )?;
    println!("RESTART_1 {}", serde_json::to_string(&run1)?);

    let mut all_runs = vec![run1];
    for i in 2..=4usize {
        let run = recover_once(&dsn, &wal, &account, &before, i).await?;
        println!("RESTART_{i} {}", serde_json::to_string(&run)?);
        all_runs.push(run);
    }
    let no_duplicates = all_runs
        .iter()
        .all(|r| r["pg_rows"].as_u64() == Some(count));
    let pnl_equal = all_runs
        .iter()
        .all(|r| r["pnl_at_outcome_1"] == all_runs[0]["pnl_at_outcome_1"]);
    let all_equal = all_runs
        .iter()
        .all(|r| r["comparison"]["all_equal"] == json!(true));
    let first_restart = all_runs[0].clone();
    let three_restarts = all_runs[1..].to_vec();
    fs::write(
        artifact_dir().join("03_restart_3x.json"),
        serde_json::to_string_pretty(&json!({
            "phase": "restart_3x",
            "expected_count": count,
            "first_restart": first_restart,
            "runs": three_restarts,
            "no_duplicates": no_duplicates,
            "pnl_not_double_counted": pnl_equal,
            "all_snapshots_equal": all_equal,
        }))?,
    )?;
    println!(
        "SUMMARY no_duplicates={no_duplicates} pnl_not_double_counted={pnl_equal} all_snapshots_equal={all_equal}"
    );
    Ok(())
}

fn probe_fact(account: &str, token: &str, trade_id: &str, price: f64) -> FillFact {
    FillFact {
        account_id: account.to_string(),
        trade_id: trade_id.to_string(),
        exchange_order_id: format!("ex-{trade_id}"),
        client_order_id: Some(format!("cli-{trade_id}")),
        direction: Some("BUY_YES".to_string()),
        token_id: token.to_string(),
        side: "BUY".to_string(),
        limit_price: 0.6,
        filled_price: price,
        size: 10.0,
        fee: 0.01,
        fee_rate_bps: Some(10),
        filled_at: 1_700_200_000,
    }
}

fn probe_report(facts: Vec<FillFact>) -> WalReplayReport {
    let mut report = WalReplayReport::default();
    let mut watermarks: HashMap<(String, String), TokenIngestWatermark> = HashMap::new();
    let last_seq = facts.len() as u64;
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
    report.total_records = report.facts.len();
    report.last_seq = last_seq;
    report.watermarks = watermarks;
    report
}

async fn failures() -> Result<(), BoxErr> {
    let dsn = dsn();
    let artifact = artifact_dir();
    fs::create_dir_all(&artifact)?;
    tracing_subscriber::fmt()
        .with_max_level(tracing::Level::WARN)
        .init();

    let account = "acct-fill-failure-probe";
    let token = "tok-fill-failure";
    let mut cases = Vec::new();

    // 1) WAL 有一笔、PG 无 → 检出 + 告警，随后投影补齐。
    reset_schema(&dsn).await?;
    let repo = FillProjectionRepo::from_conn_str(&dsn, 4).map_err(|e| format!("repo: {e}"))?;
    let f1 = probe_fact(account, token, "tr-fail-missing", 0.5);
    let report = probe_report(vec![f1]);
    let pre = reconcile_fill_completeness(&repo, &report, account)
        .await
        .map_err(|e| format!("reconcile: {e}"))?;
    assert_eq!(pre.missing_in_pg, vec![format!("{token}/tr-fail-missing")]);
    assert!(!pre.has_hard_failure());
    let (status, _) = recover_fill_projection(&repo, &report, account).await;
    assert_eq!(status, StepStatus::Ok, "{status:?}");
    let rows = repo
        .load_account_fills(account)
        .await
        .map_err(|e| format!("load: {e}"))?;
    assert_eq!(rows.len(), 1);
    cases.push(json!({
        "case": "wal_has_pg_missing",
        "detected": true,
        "missing_in_pg": pre.missing_in_pg,
        "alert": "tracing::warn!(fill completeness: WAL 有 ... PG 无) + then idempotent project",
        "recovery_status": format!("{status:?}"),
        "pg_count_after": rows.len(),
        "deleted": false,
    }));
    println!("CASE1 missing_detected=true pg_after={}", rows.len());

    // 2) PG 有一笔、WAL 无 → 检出 + Halt，不删除。
    reset_schema(&dsn).await?;
    let repo = FillProjectionRepo::from_conn_str(&dsn, 4).map_err(|e| format!("repo: {e}"))?;
    let f1 = probe_fact(account, token, "tr-fail-extra-1", 0.5);
    let report = probe_report(vec![f1.clone()]);
    repo.project(&[f1]).await.map_err(|e| format!("seed: {e}"))?;
    let extra = probe_fact(account, token, "tr-fail-extra-2", 0.6);
    repo.project(&[extra]).await.map_err(|e| format!("seed extra: {e}"))?;
    let pre = reconcile_fill_completeness(&repo, &report, account)
        .await
        .map_err(|e| format!("reconcile: {e}"))?;
    assert_eq!(pre.extra_in_pg, vec![format!("{token}/tr-fail-extra-2")]);
    assert!(pre.has_hard_failure());
    let (status, _) = recover_fill_projection(&repo, &report, account).await;
    assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
    let rows = repo
        .load_account_fills(account)
        .await
        .map_err(|e| format!("load: {e}"))?;
    assert_eq!(rows.len(), 2, "不得删除 PG 多余行");
    cases.push(json!({
        "case": "pg_has_wal_missing",
        "detected": true,
        "extra_in_pg": pre.extra_in_pg,
        "recovery_status": format!("{status:?}"),
        "pg_count_after": rows.len(),
        "deleted": false,
    }));
    println!("CASE2 extra_detected=true pg_after={}", rows.len());

    // 3) 笔数一致但金额不符 → 检出 + 保留双方证据。
    reset_schema(&dsn).await?;
    let repo = FillProjectionRepo::from_conn_str(&dsn, 4).map_err(|e| format!("repo: {e}"))?;
    let f1 = probe_fact(account, token, "tr-fail-mismatch", 0.5);
    let report = probe_report(vec![f1.clone()]);
    repo.project(&[f1]).await.map_err(|e| format!("seed: {e}"))?;
    let (client, connection) = tokio_postgres::connect(&dsn, tokio_postgres::NoTls).await?;
    tokio::spawn(async move {
        let _ = connection.await;
    });
    client
        .execute(
            "UPDATE fills SET filled_price = 0.9
              WHERE platform='polymarket' AND account_id=$1 AND trade_id=$2",
            &[&account, &"tr-fail-mismatch"],
        )
        .await?;
    let pre = reconcile_fill_completeness(&repo, &report, account)
        .await
        .map_err(|e| format!("reconcile: {e}"))?;
    assert!(pre
        .field_mismatches
        .iter()
        .any(|m| m.contains("filled_price")));
    assert!(pre.has_hard_failure());
    let (status, _) = recover_fill_projection(&repo, &report, account).await;
    assert!(matches!(status, StepStatus::Failed(_)), "{status:?}");
    let rows = repo
        .load_account_fills(account)
        .await
        .map_err(|e| format!("load: {e}"))?;
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].filled_price, "0.900000", "不得覆盖 PG 原值");
    cases.push(json!({
        "case": "same_count_field_mismatch",
        "detected": true,
        "field_mismatches": pre.field_mismatches,
        "recovery_status": format!("{status:?}"),
        "pg_count_after": rows.len(),
        "pg_filled_price_after": rows[0].filled_price,
        "overwritten": false,
    }));
    println!(
        "CASE3 mismatch_detected=true pg_price={}",
        rows[0].filled_price
    );

    let doc = json!({
        "authority": "POC-3 Fill completeness probe; real PostgreSQL 16.16",
        "database": "aiweather_fill_test",
        "cases": cases,
    });
    fs::write(
        artifact.join("05_completeness_failures.json"),
        serde_json::to_string_pretty(&doc)?,
    )?;
    println!("WROTE 05_completeness_failures.json");
    Ok(())
}

#[tokio::main]
async fn main() -> Result<(), BoxErr> {
    match env::args().nth(1).as_deref() {
        Some("child") => child().await,
        Some("failures") => failures().await,
        _ => parent().await,
    }
}
