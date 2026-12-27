# Phase 3 — Round 07 代码 Diff 归档

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **日期**：2026-11-17
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **状态**：`FIXED_PENDING_REVIEW`（未独立复审）；整体 🔴 `LIVE NO-GO`
- **性质**：工作区**累计 diff**（相对 HEAD `fe53960`），**不是**按轮次提交的差异；本轮全部改动仍未提交

> **范围与限制**
> 1. 本轮相关源码共 7 个文件：3 个已跟踪（`server.rs`、`fill_records.rs`、`service.rs`）+ 4 个未跟踪新文件（`fill_identity.rs`、`fill_wal.rs`、`settlement_repo.rs`、`startup_gate.rs`）。
> 2. `git diff` 不显示未跟踪文件，本文对其使用 `git diff --no-index -- /dev/null <file>` 输出**整文件**内容。
> 3. 工作区另有前序轮次修改的 `executor.rs`、`market_events.rs`、`mod.rs`、`order_state.rs`、`state_sync.rs` 及文档/台账/迁移/`Cargo.*`，**不在本文展开**（清单见 §3），否则无法区分轮次。
> 4. 同一文件包含多个轮次的累计改动，无法用单个 `git diff` 隔离“仅 Round 07”。

**重新生成**：

````powershell
cd "D:\WorkBuddyData\AI Weather"
git diff --no-color -- polymarket-rust/polymarket-rust/src/bin/server.rs `
  polymarket-rust/polymarket-rust/src/fast/fill_records.rs `
  polymarket-rust/polymarket-rust/src/grpc/service.rs
git diff --no-index -- /dev/null polymarket-rust/polymarket-rust/src/fast/fill_identity.rs
````

---

## 1. 变更统计（已跟踪，本轮相关）

```text
 polymarket-rust/polymarket-rust/src/bin/server.rs  |  318 +++-
 .../polymarket-rust/src/fast/fill_records.rs       | 1309 +++++++++++++--
 .../polymarket-rust/src/grpc/service.rs            | 1713 ++++++++++++++++++--
 3 files changed, 3029 insertions(+), 311 deletions(-)
```

| 未跟踪新文件（本轮相关） | 行数（整文件） |
|---|---|
| `polymarket-rust/polymarket-rust/src/fast/fill_identity.rs` | 356 |
| `polymarket-rust/polymarket-rust/src/fast/fill_wal.rs` | 931 |
| `polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs` | 2267 |
| `polymarket-rust/polymarket-rust/src/fast/startup_gate.rs` | 633 |

---

## 2. 代码 Diff

### 2.1 `server.rs` —— 启动顺序、WAL↔Ledger 集合核对、恢复失败 Halt

````diff
diff --git a/polymarket-rust/polymarket-rust/src/bin/server.rs b/polymarket-rust/polymarket-rust/src/bin/server.rs
index 4365117..4dbbddd 100644
--- a/polymarket-rust/polymarket-rust/src/bin/server.rs
+++ b/polymarket-rust/polymarket-rust/src/bin/server.rs
@@ -23,6 +23,11 @@ use polymarket_rust::clob::client::ClobConfig;
 use polymarket_rust::fast::executor::FastExecutor;
 use polymarket_rust::fast::market_events::MarketEventPoller;
 use polymarket_rust::fast::risk_engine::{RiskConfig, RiskEngine};
+use polymarket_rust::fast::settlement_repo::SettlementRepo;
+use polymarket_rust::fast::startup_gate::{
+    evaluate_early_startup, evaluate_startup, open_and_replay_fill_wal, recovery_steps,
+    DeploymentEnv, EarlyStartupInputs, StartupError, StartupInputs, StepStatus,
+};
 use polymarket_rust::fast::state_sync::StateSync;
 use polymarket_rust::fast::trading_gate::{TradingGate, TradingGateState};
 use polymarket_rust::grpc::service::gate_after_reconcile;
@@ -39,10 +44,15 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
         .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
         .init();
 
+    // SRV-001：显式部署环境（默认 production，fail-closed）；不得由 DB URL 是否存在推断。
+    let deployment_env = DeploymentEnv::parse(env::var("TRADING_ENV").ok().as_deref())?;
+    tracing::info!("部署环境: {:?}", deployment_env);
+
     let addr = env::var("GRPC_ADDR").unwrap_or_else(|_| "127.0.0.1:50051".to_string());
     let keystore_path = env::var("KEYSTORE_PATH").unwrap_or_else(|_| "keystore.json".to_string());
-    // P0-002：优先读 WALLET_PASSWORD_FILE（Docker secret），回退 WALLET_PASSWORD
-    let password = load_wallet_password();
+    // P0-002 / P1-11：优先读 WALLET_PASSWORD_FILE（Docker secret）；**已配置但读取失败/为空 → 启动失败**，
+    // 只有未配置时才回退 WALLET_PASSWORD。
+    let password = load_wallet_password()?;
     let address = env::var("WALLET_ADDRESS").unwrap_or_default();
     let clob_host =
         env::var("CLOB_HOST").unwrap_or_else(|_| "https://clob.polymarket.com".to_string());
@@ -109,6 +119,149 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
     service.set_risk_engine(risk_engine.clone());
     tracing::info!("RiskEngine 已接入 place_order pre-check");
 
+    // ★ P0-02：FillWal 启动装配（open → replay → 校验 → 恢复内存 → 挂载）。
+    // production 必须有 WAL；任一步失败不得 READY。
+    let mut wal_step = StepStatus::Unavailable("TRADING_FILL_WAL_PATH 未配置".into());
+    match env::var("TRADING_FILL_WAL_PATH")
+        .ok()
+        .map(|p| p.trim().to_string())
+        .filter(|p| !p.is_empty())
+    {
+        Some(path) => match open_and_replay_fill_wal(&path) {
+            Ok(boot) => {
+                let mut restored_ok = false;
+                match service
+                    .fill_ledger()
+                    .rebuild_from_wal_facts(&boot.report.facts)
+                {
+                    Ok(restored) => {
+                        tracing::info!(
+                            "FillWal 已恢复: path={}, facts={}, restored={restored}",
+                            path,
+                            boot.report.facts.len()
+                        );
+                        restored_ok = true;
+                    }
+                    Err(e) => {
+                        let detail = format!("FillWal replay 事实恢复失败（疑似冲突）: {e}");
+                        tracing::error!("{detail}");
+                        trading_gate.halt(detail.clone());
+                        if deployment_env.is_production() {
+                            return Err(StartupError::WalUnavailable(detail).into());
+                        }
+                    }
+                }
+                if restored_ok {
+                    // P0-02：Replay 成功 ≠ 恢复完整；必须核对 WAL 与 Ledger 集合一致。
+                    match service.fill_ledger().verify_matches_wal(&boot.report.facts) {
+                        Ok(()) => {
+                            service.set_fill_wal(boot.wal.clone());
+                            wal_step = StepStatus::Unavailable(format!(
+                                "replay 通过且 FillLedger 集合一致（{} 条事实）；\
+                                 completeness reconciliation BLOCKED（缺交易所成交数据源）",
+                                boot.report.facts.len()
+                            ));
+                        }
+                        Err(e) => {
+                            let detail = format!("WAL/FillLedger 恢复集合不一致: {e}");
+                            tracing::error!("{detail}（FAIL-CLOSED）");
+                            trading_gate.halt(detail.clone());
+                            if deployment_env.is_production() {
+                                return Err(StartupError::WalUnavailable(detail).into());
+                            }
+                            wal_step = StepStatus::Failed(detail);
+                        }
+                    }
+                }
+            }
+            Err(e) => {
+                tracing::error!("FillWal 启动失败: {e}");
+                trading_gate.halt(format!("fill_wal_bootstrap: {e}"));
+                if deployment_env.is_production() {
+                    return Err(e.into());
+                }
+            }
+        },
+        None => {
+            if deployment_env.is_production() {
+                let e = StartupError::WalUnavailable(
+                    "production 缺少 TRADING_FILL_WAL_PATH（禁止无 WAL 运行）".into(),
+                );
+                tracing::error!("{e}");
+                trading_gate.halt(format!("fill_wal_bootstrap: {e}"));
+                return Err(e.into());
+            }
+            tracing::warn!("TRADING_FILL_WAL_PATH 未配置：非 production 允许无 WAL（仅内存）");
+        }
+    }
+    service.set_require_fill_wal(deployment_env.is_production());
+
+    // ★ MT-P3-03/04：结算 D1 仓储。production 缺失/初始化失败/Halt 不可读 → fail-closed。
+    let db_url = env::var("TRADING_DATABASE_URL")
+        .ok()
+        .filter(|u| !u.trim().is_empty());
+    let mut repository_ready = false;
+    let mut gate_state_readable = false;
+    let _settlement_repo = match db_url.as_deref() {
+        Some(url) => match SettlementRepo::from_conn_str(url, 8) {
+            Ok(repo) => {
+                let repo = Arc::new(repo);
+                service.set_settlement_repo(repo.clone());
+                repository_ready = true;
+                tracing::info!("SettlementRepo 已接入（PG D1；POC-3 前生产结算仍 fail-closed）");
+                match repo.load_gate_state(&address.to_lowercase()).await {
+                    Ok(state) => {
+                        gate_state_readable = true;
+                        if let Some(st) = state {
+                            if st.halted {
+                                trading_gate.halt(format!(
+                                    "持久化 Halt 恢复: {} (source={})",
+                                    st.reason, st.source
+                                ));
+                                tracing::error!(
+                                    "启动检测到持久化 Halt，保持 Halted（普通对账不可恢复）: {}",
+                                    st.reason
+                                );
+                            }
+                        }
+                    }
+                    Err(e) => {
+                        trading_gate.halt(format!("读取持久化 Halt 失败（FAIL-CLOSED）: {e}"));
+                        tracing::error!("读取 settlement_gate_state 失败，FAIL-CLOSED: {e}");
+                    }
+                }
+                Some(repo)
+            }
+            Err(e) => {
+                tracing::error!("SettlementRepo 初始化失败，禁止 D1 结算: {e}");
+                None
+            }
+        },
+        None => {
+            if deployment_env.is_production() {
+                tracing::error!("production 缺少 TRADING_DATABASE_URL：禁止静默退化为内存结算");
+            } else {
+                tracing::warn!("TRADING_DATABASE_URL 未配置：结算仅内存模式（非 production）");
+            }
+            None
+        }
+    };
+
+    // P1-05：Early Gate 只检查恢复所需基础设施，不要求恢复步骤已完成。
+    if deployment_env.is_production() {
+        let early = EarlyStartupInputs {
+            env: deployment_env,
+            db_url_configured: db_url.is_some(),
+            repository_ready,
+            gate_state_readable,
+        };
+        if let Err(e) = evaluate_early_startup(&early) {
+            tracing::error!("早期启动门禁拒绝（SRV-001）: {e}");
+            trading_gate.halt(format!("startup_gate: {e}"));
+            return Err(e.into());
+        }
+    }
+
     // ★ P0：初始化 FastExecutor，并完成 API Key / 钱包 / 网络预热。
     let mut fe = FastExecutor::new(wallet_mgr.clone(), clob_config.clone())?;
 
@@ -163,8 +316,21 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
 
     // 应用恢复计划，修复本地状态（成交补记 / 订单终态 / 仓位重建）
     if recovery.has_actions() {
-        let applied = service.apply_recovery(&recovery).await;
-        tracing::info!("StateSync 启动恢复计划已应用 {} 项动作", applied);
+        let report = service.apply_recovery(&recovery).await;
+        tracing::info!(
+            "StateSync 启动恢复计划: applied={}, skipped={}, failed={}",
+            report.applied,
+            report.skipped,
+            report.failed
+        );
+        if report.failed > 0 {
+            let detail = format!("启动恢复存在 {} 项失败（FAIL-CLOSED）", report.failed);
+            tracing::error!("{detail}");
+            trading_gate.halt(detail);
+        }
+        if report.applied == 0 && report.failed == 0 {
+            tracing::warn!("启动恢复计划无实际应用项（全部 skipped），后续对账将复核");
+        }
     }
     if recovery.has_unresolved() {
         tracing::error!(
@@ -270,6 +436,39 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
     );
     }
 
+    // SRV-002：READY 前的完整恢复门禁。WAL/投影/PnL/未完成 settlement 恢复
+    // 在 MT-P3-04 完成前显式为 Unavailable；production 必须因此 fail-closed。
+    let state_sync_ok = pos_report.in_sync
+        && order_report.in_sync
+        && reserve_rebuild_ok
+        && unresolved_total == 0
+        && trading_gate.state() != TradingGateState::Halted;
+    let state_sync_detail = format!(
+        "positions_in_sync={}, orders_in_sync={}, reserve_rebuild_ok={}, unresolved={}",
+        pos_report.in_sync, order_report.in_sync, reserve_rebuild_ok, unresolved_total
+    );
+    let steps = recovery_steps(state_sync_ok, &state_sync_detail, wal_step);
+    if !deployment_env.is_production() {
+        for step in &steps {
+            if !matches!(step.status, StepStatus::Ok) {
+                tracing::warn!("非 production：启动步骤 {} 未通过/未实现", step.name);
+            }
+        }
+    }
+    let recovery = StartupInputs {
+        env: deployment_env,
+        db_url_configured: db_url.is_some(),
+        repository_ready,
+        gate_state_readable,
+        halted: trading_gate.state() == TradingGateState::Halted,
+        steps,
+    };
+    if let Err(e) = evaluate_startup(&recovery) {
+        tracing::error!("启动恢复门禁拒绝（SRV-002）: {e}");
+        trading_gate.halt(format!("startup_recovery_gate: {e}"));
+        return Err(e.into());
+    }
+
     // P1-007：StateSync 后台周期对账（每 30s），断线/差异自动告警
     let service = Arc::new(service);
     let state_sync = Arc::new(state_sync);
@@ -338,8 +537,21 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
                         // A2：预留重建失败标记（fail-closed，不进入 READY）
                         let mut rebuild_failed = false;
                         if recovery.has_actions() {
-                            applied = svc.apply_recovery(&recovery).await;
-                            tracing::info!("StateSync 后台对账恢复 {} 项动作", applied);
+                            let report = svc.apply_recovery(&recovery).await;
+                            applied = report.applied;
+                            tracing::info!(
+                                "StateSync 后台对账恢复: applied={}, skipped={}, failed={}",
+                                report.applied,
+                                report.skipped,
+                                report.failed
+                            );
+                            if report.failed > 0 {
+                                rebuild_failed = true;
+                                tracing::error!(
+                                    "StateSync 后台恢复存在 {} 项失败，保持 FAIL-CLOSED",
+                                    report.failed
+                                );
+                            }
                         }
                         if recovery.has_unresolved() {
                             tracing::warn!(
@@ -472,13 +684,21 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
                     Ok(ids) => ids,
                     Err(e) => {
                         tracing::error!(
-                            "MarketEventPoller: 读取监控 token 注册表失败（本轮无监控标的）: {e}"
+                            "MarketEventPoller: 读取监控 token 注册表失败（禁止空列表启动）: {e}"
                         );
-                        Vec::new()
+                        return Err(format!(
+                            "MarketEventPoller 已启用但注册表读取失败 ({registry_path}): {e}"
+                        )
+                        .into());
                     }
                 }
             }
         };
+        if token_ids.is_empty() {
+            return Err(
+                "MarketEventPoller 已启用但监控 token 列表为空（禁止启动）".into(),
+            );
+        }
         tracing::info!("MarketEventPoller 监控 token 数: {}", token_ids.len());
 
         // P0-EXEC-004：挂载 L2 认证（/data/trades、/data/orders 需 HMAC 头）
@@ -527,25 +747,43 @@ async fn main() -> Result<(), Box<dyn std::error::Error>> {
     Ok(())
 }
 
-/// 解析钱包密码：优先文件内容（trim），回退环境变量值。
+/// 解析钱包密码（P1-11）。
+///
+/// - 文件已配置：读取失败或内容为空 **必须失败**（不得静默回退 env）；
+/// - 文件未配置：回退 `WALLET_PASSWORD`（可为空，由上层 fail-closed）。
+///
 /// 抽为纯函数便于单测（不触碰全局环境变量）。
-fn resolve_password(file_content: Option<String>, env_password: String) -> String {
+fn resolve_password(
+    file_content: Option<Result<String, String>>,
+    env_password: String,
+) -> Result<String, String> {
     match file_content {
-        Some(s) if !s.trim().is_empty() => s.trim().to_string(),
-        _ => env_password,
+        Some(Ok(content)) => {
+            let trimmed = content.trim();
+            if trimmed.is_empty() {
+                return Err("WALLET_PASSWORD_FILE 已配置但内容为空".into());
+            }
+            Ok(trimmed.to_string())
+        }
+        Some(Err(e)) => Err(e),
+        None => Ok(env_password.trim().to_string()),
     }
 }
 
-/// 读取钱包密码（P0-002）。
+/// 读取钱包密码（P0-002 / P1-11）。
 ///
-/// 优先读取 `WALLET_PASSWORD_FILE` 指向的 Docker secret 文件并 trim；
-/// 未配置或读失败时回退 `WALLET_PASSWORD` 环境变量；两者均为空则返回空串，
-/// 由上层（`!password.is_empty()` 检查）保持 fail-closed。
-fn load_wallet_password() -> String {
-    let file_content = env::var("WALLET_PASSWORD_FILE")
+/// 仅当 `WALLET_PASSWORD_FILE` **未配置**时才回退 `WALLET_PASSWORD`；
+/// 已配置但读取失败/为空 → 启动失败。
+fn load_wallet_password() -> Result<String, String> {
+    let file = env::var("WALLET_PASSWORD_FILE")
         .ok()
-        .and_then(|path| std::fs::read_to_string(path).ok());
-    resolve_password(file_content, env::var("WALLET_PASSWORD").unwrap_or_default())
+        .map(|p| p.trim().to_string())
+        .filter(|p| !p.is_empty())
+        .map(|path| {
+            std::fs::read_to_string(&path)
+                .map_err(|e| format!("WALLET_PASSWORD_FILE 已配置但读取失败 ({path}): {e}"))
+        });
+    resolve_password(file, env::var("WALLET_PASSWORD").unwrap_or_default())
 }
 
 #[cfg(test)]
@@ -553,32 +791,42 @@ mod tests {
     use super::resolve_password;
 
     #[test]
-    fn secret_loaded_consistently_in_docker_file_priority() {
-        // Docker secret 文件内容应优先，且 trim 掉换行/空白
+    fn secret_file_takes_priority_and_trims() {
         assert_eq!(
-            resolve_password(Some("  supersecret\n".to_string()), "env-pass".to_string()),
+            resolve_password(
+                Some(Ok("  supersecret\n".to_string())),
+                "env-pass".to_string()
+            )
+            .unwrap(),
             "supersecret"
         );
     }
 
     #[test]
-    fn secret_loaded_consistently_in_docker_env_fallback() {
-        // 未配置文件 → 回退环境变量
-        assert_eq!(resolve_password(None, "env-pass".to_string()), "env-pass");
-    }
-
-    #[test]
-    fn secret_loaded_consistently_in_docker_empty_file_falls_back() {
-        // 文件存在但内容全空白 → 视为无效，回退环境变量
+    fn secret_missing_falls_back_to_env() {
         assert_eq!(
-            resolve_password(Some("   \n\t".to_string()), "env-pass".to_string()),
+            resolve_password(None, "env-pass".to_string()).unwrap(),
             "env-pass"
         );
     }
 
     #[test]
-    fn secret_loaded_consistently_in_docker_both_empty_fail_closed() {
-        // 两者都空 → 返回空串，上层 fail-closed
-        assert_eq!(resolve_password(None, String::new()), "");
+    fn secret_configured_read_error_fails_without_fallback() {
+        let err = resolve_password(
+            Some(Err("permission denied".to_string())),
+            "env-pass".to_string(),
+        )
+        .unwrap_err();
+        assert!(err.contains("permission denied"), "{err}");
+    }
+
+    #[test]
+    fn secret_configured_empty_fails_without_fallback() {
+        assert!(resolve_password(Some(Ok("   \n\t".to_string())), "env-pass".to_string()).is_err());
+    }
+
+    #[test]
+    fn both_missing_returns_empty_for_upper_layer_fail_closed() {
+        assert_eq!(resolve_password(None, String::new()).unwrap(), "");
     }
 }
````

### 2.2 `fill_records.rs` —— `FillRecord` 完整身份、`from_fact`、`preview_settled`、`verify_matches_wal`

````diff
diff --git a/polymarket-rust/polymarket-rust/src/fast/fill_records.rs b/polymarket-rust/polymarket-rust/src/fast/fill_records.rs
index 96969cd..df4cb04 100644
--- a/polymarket-rust/polymarket-rust/src/fast/fill_records.rs
+++ b/polymarket-rust/polymarket-rust/src/fast/fill_records.rs
@@ -28,10 +28,14 @@
 //! ```
 
 use serde::{Deserialize, Serialize};
-use std::collections::{HashMap, HashSet};
+use std::collections::{BTreeMap, HashMap, HashSet};
 use std::sync::RwLock;
 use std::time::{SystemTime, UNIX_EPOCH};
 
+use crate::fast::fill_identity::{
+    fill_set_digest, quantize, CanonicalFill, FEE_RATE_SCALE, FEE_SCALE, PRICE_SCALE, SIZE_SCALE,
+};
+
 /// 当前 unix 秒
 pub fn now_secs() -> u64 {
     SystemTime::now()
@@ -102,6 +106,15 @@ pub struct FillRecord {
     pub pnl: Option<f64>,
     /// 状态
     pub status: FillStatus,
+    /// 客户端订单 ID（P1-01：完整身份；旧 JSON 缺失时为 None）
+    #[serde(default)]
+    pub client_order_id: Option<String>,
+    /// 权威方向 `BUY_YES` / `BUY_NO`（None 表示未知）
+    #[serde(default)]
+    pub direction: Option<String>,
+    /// 原始费率（bps），None 表示未知
+    #[serde(default)]
+    pub fee_rate_bps: Option<u64>,
 }
 
 impl FillRecord {
@@ -133,6 +146,9 @@ impl FillRecord {
             slippage_pct: 0.0,
             pnl: None,
             status: FillStatus::Filled,
+            client_order_id: None,
+            direction: None,
+            fee_rate_bps: None,
         }
     }
 
@@ -147,6 +163,34 @@ impl FillRecord {
         self.status = FillStatus::Filled;
     }
 
+    /// 由规范化 `FillFact` 构造内存成交记录（A2 / P1-01）。
+    ///
+    /// WAL 与 FillLedger 必须来自**同一个** fact，避免限价/成交时间/费用口径分叉。
+    pub fn from_fact(fact: &crate::fast::fill_wal::FillFact) -> Self {
+        let mut rec = Self::new(
+            fact.exchange_order_id.clone(),
+            fact.token_id.clone(),
+            fact.side.clone(),
+            fact.limit_price,
+            fact.size,
+        );
+        rec.trade_id = fact.trade_id.clone();
+        rec.filled_at = fact.filled_at;
+        rec.filled_price = fact.filled_price;
+        rec.fee = fact.fee;
+        rec.client_order_id = fact.client_order_id.clone();
+        rec.direction = fact.direction.clone();
+        rec.fee_rate_bps = fact.fee_rate_bps;
+        let (slippage, slippage_pct) =
+            compute_slippage(fact.limit_price, fact.filled_price, fact.size);
+        rec.slippage = slippage;
+        rec.slippage_pct = slippage_pct;
+        rec.settled_at = None;
+        rec.pnl = None;
+        rec.status = FillStatus::Filled;
+        rec
+    }
+
     /// 记录结算（填充结算时间 + 盈亏）。
     pub fn mark_settled(&mut self, pnl: f64) {
         self.settled_at = Some(now_secs());
@@ -287,17 +331,42 @@ pub fn compute_slippage(limit: f64, filled: f64, size: f64) -> (f64, f64) {
 // 盈亏计算
 // ============================================================================
 
+/// `compute_pnl` 的错误（P2-05：未知 side 必须显式报错，禁止默认 0）。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum PnlError {
+    UnknownSide(String),
+    Invalid(String),
+}
+
+impl std::fmt::Display for PnlError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            PnlError::UnknownSide(side) => write!(f, "未知成交方向 side={side}"),
+            PnlError::Invalid(reason) => write!(f, "成交字段非法: {reason}"),
+        }
+    }
+}
+
+impl std::error::Error for PnlError {}
+
 /// 计算单笔成交的结算盈亏。
 ///
 /// `settlement` 为该 token 的最终结算价（二元市场为 0.0 或 1.0）。
 ///
 /// - `BUY`（做多）：pnl = size × (settlement − filled_price) − fee
 /// - `SELL`（做空）：pnl = size × (filled_price − settlement) − fee
-pub fn compute_pnl(side: &str, size: f64, filled_price: f64, settlement: f64, fee: f64) -> f64 {
+/// - 其它 side → [`PnlError::UnknownSide`]（不得静默返回 0）
+pub fn compute_pnl(
+    side: &str,
+    size: f64,
+    filled_price: f64,
+    settlement: f64,
+    fee: f64,
+) -> Result<f64, PnlError> {
     match side {
-        "BUY" => size * (settlement - filled_price) - fee,
-        "SELL" => size * (filled_price - settlement) - fee,
-        _ => 0.0,
+        "BUY" => Ok(size * (settlement - filled_price) - fee),
+        "SELL" => Ok(size * (filled_price - settlement) - fee),
+        other => Err(PnlError::UnknownSide(other.to_string())),
     }
 }
 
@@ -307,95 +376,283 @@ pub fn compute_pnl(side: &str, size: f64, filled_price: f64, settlement: f64, fe
 
 /// 成交记录账簿。
 ///
-/// 线程安全（内部 `RwLock<HashMap>`），可被 executor / service 共享。
+/// 线程安全；`fills` / `orders` / `seen_trade_ids` 由**同一把** `RwLock` 保护，
+/// 保证「成交明细 + 订单聚合 + 去重集合」三者原子一致（MT-P3 Batch 1 / FR-004）。
 ///
 /// ## 双索引结构（P1-029）
 ///
-/// - `fills`：fill 级历史，每笔成交独立（key = trade_id，空则回退 order_id），
-///   供 `list` / `stats` / `to_json` 输出「每笔成交」明细，不再互相覆盖。
+/// - `fills`：fill 级历史，每笔成交独立（key = `trade_id`，**不再回退** `order_id`），
+///   供 `list` / `stats` / `to_json` 输出「每笔成交」明细。
 /// - `orders`：订单级聚合，`order_id → OrderFill`，累计该订单所有 fill 的
 ///   成交量/加权平均价/手续费/滑点，供订单级 API（`get` / `settle` / `cancel`）使用。
 #[derive(Debug, Default)]
 pub struct FillLedger {
-    /// fill 级历史：fill key → 单笔成交记录（P1-029）
-    fills: RwLock<HashMap<String, FillRecord>>,
-    /// 订单级聚合：order_id → 订单成交汇总（P1-029）
-    orders: RwLock<HashMap<String, OrderFill>>,
-    /// fill 幂等去重集合（trade_id），P0-015
-    seen_trade_ids: RwLock<HashSet<String>>,
+    inner: RwLock<LedgerInner>,
+}
+
+#[derive(Debug, Default)]
+struct LedgerInner {
+    fills: HashMap<String, FillRecord>,
+    orders: HashMap<String, OrderFill>,
+    seen_trade_ids: HashSet<String>,
+}
+
+/// [`FillLedger::record`] 的结果。
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum RecordOutcome {
+    /// 首次写入；`fills` / `orders` / `seen` 已在同一锁内更新。
+    Inserted,
+    /// 同 `trade_id` 且事实一致；未重复累计订单聚合。
+    Duplicate,
+}
+
+/// [`FillLedger::record`] 的拒绝原因。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum RecordError {
+    /// 空 `trade_id`：无法建立成交身份，禁止回退到 `order_id`。
+    EmptyTradeId,
+    /// 成交字段非法（side / 价格 / 数量 / 费用 / 时间）。
+    Invalid { field: &'static str, reason: String },
+    /// 同 `trade_id` 但事实不一致；不覆盖原成交。
+    Conflict {
+        trade_id: String,
+        fields: Vec<&'static str>,
+    },
+}
+
+impl std::fmt::Display for RecordError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            RecordError::EmptyTradeId => write!(f, "成交缺少 trade_id（拒绝入账）"),
+            RecordError::Invalid { field, reason } => {
+                write!(f, "成交字段非法 {field}: {reason}")
+            }
+            RecordError::Conflict { trade_id, fields } => write!(
+                f,
+                "成交身份冲突 trade_id={trade_id}: 字段不一致 [{}]",
+                fields.join(", ")
+            ),
+        }
+    }
+}
+
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum FillLedgerCommitError {
+    /// Fill 集合身份/字段/PnL 在 Preview 与 Commit 间发生变化；不得局部修改内存账本。
+    PreviewMismatch,
+}
+
+impl std::fmt::Display for FillLedgerCommitError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            FillLedgerCommitError::PreviewMismatch => {
+                write!(f, "Preview 与 Commit 的成交快照不一致")
+            }
+        }
+    }
+}
+
+/// 结算候选快照（只读生成；`fills` 按 `trade_id` 升序稳定排列）。
+#[derive(Debug, Clone, PartialEq)]
+pub struct SettlementPreview {
+    pub token_id: String,
+    pub outcome: f64,
+    /// 按 `trade_id` 升序；Commit 必须逐笔一致。
+    pub fills: Vec<PreviewFill>,
+    /// 按上述稳定顺序累加所得总 PnL。
+    pub total_pnl: f64,
+    /// 覆盖身份 + 关键字段 + 顺序 + 金额 bit 的摘要。
+    pub digest: String,
+}
+
+/// 快照中的单笔成交（完整身份 + 该笔 PnL）。
+#[derive(Debug, Clone, PartialEq)]
+pub struct PreviewFill {
+    /// 完整规范化身份（digest 唯一来源）。
+    pub canonical: CanonicalFill,
+    pub pnl: f64,
 }
 
 impl FillLedger {
     pub fn new() -> Self {
         Self {
-            fills: RwLock::new(HashMap::new()),
-            orders: RwLock::new(HashMap::new()),
-            seen_trade_ids: RwLock::new(HashSet::new()),
+            inner: RwLock::new(LedgerInner::default()),
         }
     }
 
-    /// P0-015：fill 幂等去重。首次见到该 `trade_id` 返回 `true`（并登记），
-    /// 已处理过返回 `false`（调用方应忽略）。空 `trade_id` 不启用去重（保持旧行为）。
-    pub fn claim_trade(&self, trade_id: &str) -> bool {
-        if trade_id.is_empty() {
-            return true;
+    /// 只读检查某 `trade_id` 是否已在内存账簿登记（用于 WAL `append_fill` 前快速判重）。
+    ///
+    /// 该检查**不构成**幂等提交；真正的幂等提交由 [`Self::record`] 原子完成。
+    pub fn has_trade(&self, trade_id: &str) -> bool {
+        if trade_id.trim().is_empty() {
+            return false;
         }
-        let mut seen = self.seen_trade_ids.write().unwrap();
-        seen.insert(trade_id.to_string())
+        self.inner.read().unwrap().seen_trade_ids.contains(trade_id)
+    }
+
+    /// 已登记成交的 `filled_at`（用于交易所时间缺失时的稳定回退，P1-06）。
+    pub fn existing_filled_at(&self, trade_id: &str) -> Option<u64> {
+        self.inner
+            .read()
+            .unwrap()
+            .fills
+            .get(trade_id)
+            .map(|r| r.filled_at)
     }
 
-    /// 记录一笔成交。
+    /// 只读判断某笔待入账成交与已存在记录的关系：
+    /// `None` = 未见过的 `trade_id`；`Some(true)` = 事实一致（Duplicate）；
+    /// `Some(false)` = 同 ID 异内容（Conflict）。
     ///
-    /// P1-029：不再以 `order_id` 覆盖式存储——而是：
-    /// 1. 把该笔 fill 写入 `fills`（key = trade_id 非空 ? trade_id : order_id），
-    ///    同订单多笔 fill 各自独立，不互相覆盖；
-    /// 2. 聚合到 `orders[order_id]`（累计 size / 加权平均价 / fee / 滑点）。
-    pub fn record(&self, rec: FillRecord) {
-        let fill_key = if rec.trade_id.is_empty() {
-            rec.order_id.clone()
-        } else {
-            rec.trade_id.clone()
-        };
-        self.fills.write().unwrap().insert(fill_key, rec.clone());
+    /// 与 [`Self::record`] 使用**同一套**字段集合（含 `filled_at`），避免
+    /// “预检通过、最终判冲突”的口径分叉（P1-06）。
+    pub fn known_trade_matches(&self, rec: &FillRecord) -> Option<bool> {
+        if rec.trade_id.trim().is_empty() {
+            return None;
+        }
+        self.inner
+            .read()
+            .unwrap()
+            .fills
+            .get(&rec.trade_id)
+            .map(|existing| fact_mismatches(existing, rec, true).is_empty())
+    }
 
-        let mut orders = self.orders.write().unwrap();
-        match orders.get_mut(&rec.order_id) {
-            Some(o) => o.accumulate(&rec),
+    /// MT-P3-01：由已校验的 WAL `FillFact` 列表幂等重建 `FillLedger`。
+    ///
+    /// 每笔 fact 通过 [`Self::record`] **一次性**完成「去重 + 明细 + 聚合」，
+    /// 不再使用「先 claim 再 record」的两步流程（FR-003），因此不存在
+    /// “已 claim、未写入、重放又跳过”的窗口。返回本次新写入的 fill 数量；
+    /// 同 ID 异内容返回 [`RecordError::Conflict`]。
+    pub fn rebuild_from_wal_facts(
+        &self,
+        facts: &[crate::fast::fill_wal::FillFact],
+    ) -> Result<usize, RecordError> {
+        let mut applied = 0usize;
+        for fact in facts {
+            // P1-01：必须由同一个 FillFact 生成，保留 client/direction/fee_rate_bps。
+            let rec = FillRecord::from_fact(fact);
+            match self.record(rec)? {
+                RecordOutcome::Inserted => applied += 1,
+                RecordOutcome::Duplicate => {}
+            }
+        }
+        Ok(applied)
+    }
+
+    /// 记录一笔成交（原子幂等）。
+    ///
+    /// 1. **拒绝空 `trade_id`**（无法建立成交身份，禁止回退到 `order_id`）；
+    /// 2. 同 `trade_id` 且事实一致 → [`RecordOutcome::Duplicate`]，不重复累计订单聚合；
+    /// 3. 同 `trade_id` 但事实不一致 → [`RecordError::Conflict`]，不覆盖原成交；
+    /// 4. 首次写入时 `fills` / `orders` / `seen_trade_ids` 在同一把写锁内更新。
+    pub fn record(&self, rec: FillRecord) -> Result<RecordOutcome, RecordError> {
+        if rec.trade_id.trim().is_empty() {
+            return Err(RecordError::EmptyTradeId);
+        }
+        // P1-07：字段级合法性（finite / 正数 / side / 时间）。
+        if !matches!(rec.side.as_str(), "BUY" | "SELL") {
+            return Err(RecordError::Invalid {
+                field: "side",
+                reason: rec.side.clone(),
+            });
+        }
+        if !rec.size.is_finite() || rec.size <= 0.0 {
+            return Err(RecordError::Invalid {
+                field: "size",
+                reason: rec.size.to_string(),
+            });
+        }
+        if !rec.filled_price.is_finite() || rec.filled_price <= 0.0 {
+            return Err(RecordError::Invalid {
+                field: "filled_price",
+                reason: rec.filled_price.to_string(),
+            });
+        }
+        if !rec.limit_price.is_finite() || rec.limit_price <= 0.0 {
+            return Err(RecordError::Invalid {
+                field: "limit_price",
+                reason: rec.limit_price.to_string(),
+            });
+        }
+        if !rec.fee.is_finite() || rec.fee < 0.0 {
+            return Err(RecordError::Invalid {
+                field: "fee",
+                reason: rec.fee.to_string(),
+            });
+        }
+        if rec.filled_at == 0 {
+            return Err(RecordError::Invalid {
+                field: "filled_at",
+                reason: "0".into(),
+            });
+        }
+        let mut inner = self.inner.write().unwrap();
+        if let Some(existing) = inner.fills.get(&rec.trade_id) {
+            let fields = fact_mismatches(existing, &rec, true);
+            if fields.is_empty() {
+                return Ok(RecordOutcome::Duplicate);
+            }
+            return Err(RecordError::Conflict {
+                trade_id: rec.trade_id.clone(),
+                fields,
+            });
+        }
+        // P1-07：订单聚合的 token/side 必须与成交一致（防止混单）。
+        if let Some(order) = inner.orders.get(&rec.order_id) {
+            let mut fields = Vec::new();
+            if order.token_id != rec.token_id {
+                fields.push("orders.token_id");
+            }
+            if order.side != rec.side {
+                fields.push("orders.side");
+            }
+            if !fields.is_empty() {
+                return Err(RecordError::Conflict {
+                    trade_id: rec.trade_id.clone(),
+                    fields,
+                });
+            }
+        }
+        match inner.orders.get_mut(&rec.order_id) {
+            Some(order) => order.accumulate(&rec),
             None => {
-                orders.insert(rec.order_id.clone(), OrderFill::from_fill(&rec));
+                inner
+                    .orders
+                    .insert(rec.order_id.clone(), OrderFill::from_fill(&rec));
             }
         }
+        inner.seen_trade_ids.insert(rec.trade_id.clone());
+        inner.fills.insert(rec.trade_id.clone(), rec);
+        Ok(RecordOutcome::Inserted)
     }
 
     /// 获取订单级成交聚合。
     pub fn get(&self, order_id: &str) -> Option<OrderFill> {
-        self.orders.read().unwrap().get(order_id).cloned()
+        self.inner.read().unwrap().orders.get(order_id).cloned()
     }
 
     /// 结算：更新指定订单的盈亏（返回是否命中）。
     ///
-    /// 订单级操作：更新 `orders[order_id]` 的结算状态与盈亏，并回写该订单
-    /// 所有 fill 的状态为 `Settled`（fill 的 `pnl` 保持 `None`，订单盈亏在聚合层）。
+    /// - `Cancelled` / `Settled` 为终态，返回 `false`（不得非法转换）；
+    /// - 只把 `Filled` 的 fill 置为 `Settled`；`Cancelled` fill 保持不变（P1-15/FR-012）。
     pub fn settle(&self, order_id: &str, pnl: f64) -> bool {
-        let mut orders = self.orders.write().unwrap();
-        let hit = match orders.get_mut(order_id) {
-            Some(o) => {
-                o.mark_settled(pnl);
-                true
-            }
-            None => false,
+        let mut inner = self.inner.write().unwrap();
+        let Some(order) = inner.orders.get_mut(order_id) else {
+            return false;
         };
-        drop(orders);
-        if hit {
-            let mut fills = self.fills.write().unwrap();
-            for rec in fills.values_mut() {
-                if rec.order_id == order_id {
-                    rec.status = FillStatus::Settled;
-                    rec.settled_at = Some(now_secs());
-                }
+        if matches!(order.status, FillStatus::Settled | FillStatus::Cancelled) {
+            return false;
+        }
+        order.mark_settled(pnl);
+        let now = now_secs();
+        for rec in inner.fills.values_mut() {
+            if rec.order_id == order_id && rec.status == FillStatus::Filled {
+                rec.status = FillStatus::Settled;
+                rec.settled_at = Some(now);
             }
         }
-        hit
+        true
     }
 
     /// 按 token 批量结算：给定某市场的结算结果（outcome 0.0 或 1.0），
@@ -406,9 +663,10 @@ impl FillLedger {
     ///
     /// 兼容包装：内部委托 [`Self::settle_by_token_with_pnl`] 并丢弃 `pnl_delta`；
     /// 结算路径的权威时间戳请改用 `settle_by_token_with_pnl`（M1 / P0-RISK-001）。
-    pub fn settle_by_token(&self, token_id: &str, outcome: f64) -> usize {
-        self.settle_by_token_with_pnl(token_id, outcome, now_secs())
-            .0
+    pub fn settle_by_token(&self, token_id: &str, outcome: f64) -> Result<usize, PnlError> {
+        Ok(self
+            .settle_by_token_with_pnl(token_id, outcome, now_secs())?
+            .0)
     }
 
     /// 按 token 批量结算并返回权威 `pnl_delta`（M1 / P0-RISK-001）。
@@ -423,12 +681,12 @@ impl FillLedger {
         token_id: &str,
         settlement_price: f64,
         settled_at: u64,
-    ) -> (usize, f64) {
-        let mut fills = self.fills.write().unwrap();
-        let mut order_pnl: HashMap<String, f64> = HashMap::new();
-        let mut total_pnl = 0.0f64;
-        let mut count = 0usize;
-        for rec in fills.values_mut() {
+    ) -> Result<(usize, f64), PnlError> {
+        let mut inner = self.inner.write().unwrap();
+        // 两阶段：先按 `trade_id` 稳定顺序计算全部 PnL（未知 side 直接报错、不落任何修改），
+        // 再统一写回，避免部分结算。
+        let mut candidates: Vec<(String, String, f64)> = Vec::new();
+        for rec in inner.fills.values() {
             if rec.token_id == token_id && rec.status == FillStatus::Filled {
                 let pnl = compute_pnl(
                     &rec.side,
@@ -436,67 +694,168 @@ impl FillLedger {
                     rec.filled_price,
                     settlement_price,
                     rec.fee,
-                );
-                rec.settled_at = Some(settled_at);
-                rec.pnl = Some(pnl);
-                rec.status = FillStatus::Settled;
-                *order_pnl.entry(rec.order_id.clone()).or_insert(0.0) += pnl;
-                total_pnl += pnl;
-                count += 1;
+                )?;
+                candidates.push((rec.trade_id.clone(), rec.order_id.clone(), pnl));
             }
         }
-        drop(fills);
+        candidates.sort_by(|a, b| a.0.cmp(&b.0));
+
+        let mut order_pnl: BTreeMap<String, f64> = BTreeMap::new();
+        let mut total_pnl = 0.0f64;
+        for (key, order_id, pnl) in &candidates {
+            let rec = inner
+                .fills
+                .get_mut(key)
+                .expect("key 来自同一把写锁内的快照");
+            rec.settled_at = Some(settled_at);
+            rec.pnl = Some(*pnl);
+            rec.status = FillStatus::Settled;
+            *order_pnl.entry(order_id.clone()).or_insert(0.0) += pnl;
+            total_pnl += pnl;
+        }
 
-        let mut orders = self.orders.write().unwrap();
         for (order_id, pnl) in order_pnl {
-            if let Some(o) = orders.get_mut(&order_id) {
+            if let Some(o) = inner.orders.get_mut(&order_id) {
                 o.mark_settled_at(pnl, settled_at);
             }
         }
-        (count, total_pnl)
+        Ok((candidates.len(), total_pnl))
+    }
+
+    /// 只读生成结算候选快照。
+    ///
+    /// - 仅包含 `status == Filled` 且 `token_id` 匹配的成交；
+    /// - 按 `trade_id` 升序稳定排列，`total_pnl` 按该顺序累加；
+    /// - `digest` 覆盖身份、关键字段与金额 bit，用于 Commit 校验；
+    /// - 未知 side → [`PnlError`]（不生成快照）。
+    pub fn preview_settlement(
+        &self,
+        token_id: &str,
+        outcome: f64,
+    ) -> Result<SettlementPreview, PnlError> {
+        build_settlement_preview(&self.inner.read().unwrap(), token_id, outcome)
+    }
+
+    /// 已结算快照（同一 `settled_at`）：用于内存已提交后的 `AlreadyApplied` 复核。
+    pub fn preview_settled(
+        &self,
+        token_id: &str,
+        outcome: f64,
+        settled_at: u64,
+    ) -> Result<SettlementPreview, PnlError> {
+        build_settled_preview(&self.inner.read().unwrap(), token_id, outcome, settled_at)
+    }
+
+    /// P0-02：启动恢复后核对「FillLedger 当前成交集合」与「WAL 事实集合」完全一致。
+    ///
+    /// Replay 成功 ≠ 恢复完整；必须逐笔、顺序无关地比较规范化集合摘要。
+    pub fn verify_matches_wal(
+        &self,
+        facts: &[crate::fast::fill_wal::FillFact],
+    ) -> Result<(), String> {
+        let inner = self.inner.read().unwrap();
+        let mut ledger: Vec<CanonicalFill> = inner
+            .fills
+            .values()
+            .map(canonical_from_record)
+            .collect::<Result<Vec<_>, PnlError>>()
+            .map_err(|e| format!("Ledger 成交规范化失败: {e}"))?;
+        let mut wal: Vec<CanonicalFill> = facts
+            .iter()
+            .map(CanonicalFill::from_fact)
+            .collect::<Result<Vec<_>, String>>()?;
+        let ledger_digest = fill_set_digest(&mut ledger)?;
+        let wal_digest = fill_set_digest(&mut wal)?;
+        if ledger_digest != wal_digest {
+            return Err(format!(
+                "WAL 与 FillLedger 成交集合不一致（ledger_n={}, wal_n={}, ledger={}, wal={}）",
+                ledger.len(),
+                wal.len(),
+                &ledger_digest[..12.min(ledger_digest.len())],
+                &wal_digest[..12.min(wal_digest.len())],
+            ));
+        }
+        Ok(())
+    }
+
+    /// 内存结算提交。必须在持久 D1 COMMIT 成功后调用。
+    ///
+    /// 只有在当前成交快照与 Preview **完全一致**（集合身份、关键字段、顺序、金额 bit）
+    /// 时才修改内存；否则不修改任何 fill 并返回 [`FillLedgerCommitError::PreviewMismatch`]。
+    pub fn commit_settlement(
+        &self,
+        preview: &SettlementPreview,
+        settled_at: u64,
+    ) -> Result<(usize, f64), FillLedgerCommitError> {
+        let mut inner = self.inner.write().unwrap();
+        let actual = build_settlement_preview(&inner, &preview.token_id, preview.outcome)
+            .map_err(|_| FillLedgerCommitError::PreviewMismatch)?;
+        // Preview 自身必须自洽：digest 覆盖逐笔字段，total 必须等于按序累加。
+        let expected_digest = settlement_digest(&preview.fills);
+        let expected_total = preview.fills.iter().fold(0.0f64, |acc, f| acc + f.pnl);
+        if preview.digest != expected_digest
+            || preview.total_pnl.to_bits() != expected_total.to_bits()
+            || actual.digest != expected_digest
+            || actual.fills.len() != preview.fills.len()
+        {
+            return Err(FillLedgerCommitError::PreviewMismatch);
+        }
+
+        let mut order_pnl: BTreeMap<String, f64> = BTreeMap::new();
+        for f in &actual.fills {
+            let Some(rec) = inner.fills.get_mut(&f.canonical.trade_id) else {
+                return Err(FillLedgerCommitError::PreviewMismatch);
+            };
+            rec.settled_at = Some(settled_at);
+            rec.pnl = Some(f.pnl);
+            rec.status = FillStatus::Settled;
+            *order_pnl.entry(f.canonical.order_id.clone()).or_insert(0.0) += f.pnl;
+        }
+        for (order_id, pnl) in order_pnl {
+            if let Some(order) = inner.orders.get_mut(&order_id) {
+                order.mark_settled_at(pnl, settled_at);
+            }
+        }
+        Ok((actual.fills.len(), actual.total_pnl))
     }
 
     /// 取消：标记指定订单为已取消（返回是否命中）。
     ///
-    /// 订单级操作：更新 `orders[order_id]`，并回写该订单所有 fill 的状态为 `Cancelled`。
+    /// P1-15：只取消**未成交剩余**；已成交 fill 保持 `Filled`（Settlement Preview
+    /// 仍必须包含这些成交）。`Settled` / `Cancelled` 为终态，重复取消返回 `false`。
     pub fn cancel(&self, order_id: &str) -> bool {
-        let mut orders = self.orders.write().unwrap();
-        let hit = match orders.get_mut(order_id) {
-            Some(o) => {
-                o.mark_cancelled();
-                true
-            }
-            None => false,
+        let mut inner = self.inner.write().unwrap();
+        let Some(order) = inner.orders.get_mut(order_id) else {
+            return false;
         };
-        drop(orders);
-        if hit {
-            let mut fills = self.fills.write().unwrap();
-            for rec in fills.values_mut() {
-                if rec.order_id == order_id {
-                    rec.status = FillStatus::Cancelled;
-                }
-            }
+        if matches!(order.status, FillStatus::Settled | FillStatus::Cancelled) {
+            return false;
         }
-        hit
+        order.mark_cancelled();
+        true
     }
 
-    /// 列出全部成交记录（fill 级，每笔成交一条，按下单时间升序）。
+    /// 列出全部成交记录（fill 级，每笔成交一条，按下单时间/`trade_id` 升序）。
     ///
     /// P1-029：返回 fill 级历史，同订单多笔 fill 各自独立，不再互相覆盖。
     pub fn list(&self) -> Vec<FillRecord> {
-        let mut v: Vec<FillRecord> = self.fills.read().unwrap().values().cloned().collect();
-        v.sort_by_key(|r| r.placed_at);
+        let mut v: Vec<FillRecord> = self.inner.read().unwrap().fills.values().cloned().collect();
+        v.sort_by(|a, b| {
+            a.placed_at
+                .cmp(&b.placed_at)
+                .then_with(|| a.trade_id.cmp(&b.trade_id))
+        });
         v
     }
 
     /// 成交笔数（fill 级）。
     pub fn len(&self) -> usize {
-        self.fills.read().unwrap().len()
+        self.inner.read().unwrap().fills.len()
     }
 
     /// 是否为空。
     pub fn is_empty(&self) -> bool {
-        self.fills.read().unwrap().is_empty()
+        self.inner.read().unwrap().fills.is_empty()
     }
 
     /// 序列化为 JSON（供 gRPC / 文件持久化）。
@@ -510,17 +869,18 @@ impl FillLedger {
     /// P1-029：`total`/`total_fee`/`total_slippage`/`avg_slippage_pct` 基于 fill 级历史；
     /// `settled`/`total_pnl` 基于订单级聚合（盈亏是订单维度的）。
     pub fn stats(&self) -> FillStats {
-        let fills = self.fills.read().unwrap();
-        let orders = self.orders.read().unwrap();
-        let list: Vec<FillRecord> = fills.values().cloned().collect();
+        let inner = self.inner.read().unwrap();
+        let mut list: Vec<&FillRecord> = inner.fills.values().collect();
+        list.sort_by(|a, b| a.trade_id.cmp(&b.trade_id));
         let total = list.len();
-        let settled = orders
+        let settled = inner
+            .orders
             .values()
             .filter(|o| o.status == FillStatus::Settled)
             .count();
         let total_fee: f64 = list.iter().map(|r| r.fee).sum();
         let total_slippage: f64 = list.iter().map(|r| r.slippage).sum();
-        let total_pnl: f64 = orders.values().filter_map(|o| o.pnl).sum();
+        let total_pnl: f64 = inner.orders.values().filter_map(|o| o.pnl).sum();
         let avg_slippage_pct = if total > 0 {
             list.iter().map(|r| r.slippage_pct).sum::<f64>() / total as f64
         } else {
@@ -537,6 +897,130 @@ impl FillLedger {
     }
 }
 
+/// 比较同一 `trade_id` 的账务关键字段（不含 `placed_at`/`settled_at`/`pnl` 等
+/// 生命周期间可变字段，也不含 `slippage` 等派生值）。
+fn fact_mismatches(a: &FillRecord, b: &FillRecord, compare_filled_at: bool) -> Vec<&'static str> {
+    let mut fields = Vec::new();
+    if a.order_id != b.order_id {
+        fields.push("order_id");
+    }
+    if a.token_id != b.token_id {
+        fields.push("token_id");
+    }
+    if a.side != b.side {
+        fields.push("side");
+    }
+    if a.limit_price.to_bits() != b.limit_price.to_bits() {
+        fields.push("limit_price");
+    }
+    if a.filled_price.to_bits() != b.filled_price.to_bits() {
+        fields.push("filled_price");
+    }
+    if a.size.to_bits() != b.size.to_bits() {
+        fields.push("size");
+    }
+    if a.fee.to_bits() != b.fee.to_bits() {
+        fields.push("fee");
+    }
+    if a.client_order_id != b.client_order_id {
+        fields.push("client_order_id");
+    }
+    if a.direction != b.direction {
+        fields.push("direction");
+    }
+    if a.fee_rate_bps != b.fee_rate_bps {
+        fields.push("fee_rate_bps");
+    }
+    if compare_filled_at && a.filled_at != b.filled_at {
+        fields.push("filled_at");
+    }
+    fields
+}
+
+/// 在给定锁状态下构造结算候选快照（调用方必须已持有读锁或写锁）。
+fn build_settlement_preview(
+    inner: &LedgerInner,
+    token_id: &str,
+    outcome: f64,
+) -> Result<SettlementPreview, PnlError> {
+    build_preview_filtered(inner, token_id, outcome, |rec| {
+        rec.status == FillStatus::Filled
+    })
+}
+
+/// 已结算成交快照（同一 `settled_at`），用于内存已提交后的 `AlreadyApplied` 复核。
+fn build_settled_preview(
+    inner: &LedgerInner,
+    token_id: &str,
+    outcome: f64,
+    settled_at: u64,
+) -> Result<SettlementPreview, PnlError> {
+    build_preview_filtered(inner, token_id, outcome, |rec| {
+        rec.status == FillStatus::Settled && rec.settled_at == Some(settled_at)
+    })
+}
+
+fn build_preview_filtered<F>(
+    inner: &LedgerInner,
+    token_id: &str,
+    outcome: f64,
+    keep: F,
+) -> Result<SettlementPreview, PnlError>
+where
+    F: Fn(&FillRecord) -> bool,
+{
+    let mut fills: Vec<PreviewFill> = Vec::new();
+    for rec in inner
+        .fills
+        .values()
+        .filter(|rec| rec.token_id == token_id && keep(rec))
+    {
+        let canonical = canonical_from_record(rec)?;
+        let pnl = compute_pnl(&rec.side, rec.size, rec.filled_price, outcome, rec.fee)?;
+        fills.push(PreviewFill { canonical, pnl });
+    }
+    fills.sort_by(|a, b| a.canonical.trade_id.cmp(&b.canonical.trade_id));
+    let total_pnl = fills.iter().fold(0.0f64, |acc, f| acc + f.pnl);
+    let digest = settlement_digest(&fills);
+    Ok(SettlementPreview {
+        token_id: token_id.to_string(),
+        outcome,
+        fills,
+        total_pnl,
+        digest,
+    })
+}
+
+fn canonical_from_record(rec: &FillRecord) -> Result<CanonicalFill, PnlError> {
+    Ok(CanonicalFill {
+        trade_id: rec.trade_id.clone(),
+        order_id: rec.order_id.clone(),
+        client_order_id: rec.client_order_id.clone(),
+        direction: rec.direction.clone(),
+        token_id: rec.token_id.clone(),
+        side: rec.side.clone(),
+        limit_price: quantize(rec.limit_price, PRICE_SCALE, "limit_price")
+            .map_err(PnlError::Invalid)?,
+        filled_price: quantize(rec.filled_price, PRICE_SCALE, "filled_price")
+            .map_err(PnlError::Invalid)?,
+        size: quantize(rec.size, SIZE_SCALE, "size").map_err(PnlError::Invalid)?,
+        fee: quantize(rec.fee, FEE_SCALE, "fee").map_err(PnlError::Invalid)?,
+        fee_rate_bps: rec
+            .fee_rate_bps
+            .map(|v| quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps"))
+            .transpose()
+            .map_err(PnlError::Invalid)?,
+        filled_at: i64::try_from(rec.filled_at)
+            .map_err(|_| PnlError::Invalid(format!("filled_at 超出 i64: {}", rec.filled_at)))?,
+    })
+}
+
+/// 快照摘要：v2 长度前缀编码（见 `fill_identity`）。
+fn settlement_digest(fills: &[PreviewFill]) -> String {
+    let mut canonical: Vec<CanonicalFill> = fills.iter().map(|f| f.canonical.clone()).collect();
+    fill_set_digest(&mut canonical).unwrap_or_else(|_| "invalid".to_string())
+}
+
 /// 成交账簿统计。
 #[derive(Debug, Clone, Default, Serialize, Deserialize)]
 pub struct FillStats {
@@ -628,20 +1112,28 @@ mod tests {
         let ledger = FillLedger::new();
         assert!(ledger.is_empty());
 
-        ledger.record(FillRecord::new(
+        let mut a = FillRecord::new(
             "ord-a".to_string(),
             "t1".to_string(),
             "BUY".to_string(),
             0.5,
             10.0,
-        ));
-        ledger.record(FillRecord::new(
+        );
+        a.trade_id = "tr-a".to_string();
+        a.mark_filled(0.5, 0.0);
+        ledger.record(a).unwrap();
+
+        let mut b = FillRecord::new(
             "ord-b".to_string(),
             "t2".to_string(),
             "SELL".to_string(),
             0.6,
             5.0,
-        ));
+        );
+        b.trade_id = "tr-b".to_string();
+        b.mark_filled(0.6, 0.0);
+        ledger.record(b).unwrap();
+
         assert_eq!(ledger.len(), 2);
         assert_eq!(ledger.list().len(), 2);
         assert!(ledger.get("ord-a").is_some());
@@ -651,26 +1143,32 @@ mod tests {
     #[test]
     fn test_ledger_settle_and_cancel() {
         let ledger = FillLedger::new();
-        ledger.record(FillRecord::new(
+        let mut s = FillRecord::new(
             "ord-s".to_string(),
             "t1".to_string(),
             "BUY".to_string(),
             0.5,
             10.0,
-        ));
+        );
+        s.trade_id = "tr-s".to_string();
+        s.mark_filled(0.5, 0.0);
+        ledger.record(s).unwrap();
 
         assert!(ledger.settle("ord-s", 3.0));
         let rec = ledger.get("ord-s").unwrap();
         assert_eq!(rec.status, FillStatus::Settled);
         assert!(rec.pnl.is_some());
 
-        ledger.record(FillRecord::new(
+        let mut c = FillRecord::new(
             "ord-c".to_string(),
             "t2".to_string(),
             "SELL".to_string(),
             0.5,
             10.0,
-        ));
+        );
+        c.trade_id = "tr-c".to_string();
+        c.mark_filled(0.5, 0.0);
+        ledger.record(c).unwrap();
         assert!(ledger.cancel("ord-c"));
         assert_eq!(ledger.get("ord-c").unwrap().status, FillStatus::Cancelled);
         assert!(!ledger.settle("missing", 1.0));
@@ -686,9 +1184,10 @@ mod tests {
             0.5,
             10.0,
         );
+        r1.trade_id = "tr-o1".to_string();
         r1.mark_filled(0.5, 1.0);
         r1.mark_settled(2.0);
-        ledger.record(r1);
+        ledger.record(r1).unwrap();
 
         let mut r2 = FillRecord::new(
             "o2".to_string(),
@@ -697,8 +1196,9 @@ mod tests {
             0.5,
             10.0,
         );
+        r2.trade_id = "tr-o2".to_string();
         r2.mark_filled(0.5, 1.0);
-        ledger.record(r2);
+        ledger.record(r2).unwrap();
 
         let stats = ledger.stats();
         assert_eq!(stats.total, 2);
@@ -710,13 +1210,16 @@ mod tests {
     #[test]
     fn test_ledger_to_json() {
         let ledger = FillLedger::new();
-        ledger.record(FillRecord::new(
+        let mut r = FillRecord::new(
             "o1".to_string(),
             "t1".to_string(),
             "BUY".to_string(),
             0.5,
             10.0,
-        ));
+        );
+        r.trade_id = "tr-json".to_string();
+        r.mark_filled(0.5, 0.0);
+        ledger.record(r).unwrap();
         let json = ledger.to_json();
         assert!(json.contains("o1"));
         assert!(json.contains("token"));
@@ -725,31 +1228,31 @@ mod tests {
     #[test]
     fn test_compute_pnl_buy_win() {
         // 做多 10 股 @ 0.5，结算 1.0，fee 0 → 盈利 5.0
-        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 0.0);
+        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 0.0).unwrap();
         assert!((pnl - 5.0).abs() < 1e-9, "pnl={}", pnl);
     }
 
     #[test]
     fn test_compute_pnl_buy_loss() {
         // 做多 10 股 @ 0.5，结算 0.0，fee 0 → 亏损 -5.0
-        let pnl = compute_pnl("BUY", 10.0, 0.5, 0.0, 0.0);
+        let pnl = compute_pnl("BUY", 10.0, 0.5, 0.0, 0.0).unwrap();
         assert!((pnl + 5.0).abs() < 1e-9, "pnl={}", pnl);
     }
 
     #[test]
     fn test_compute_pnl_sell() {
         // 做空 10 股 @ 0.5，结算 1.0（做空方向看错）→ 亏损 -5.0
-        let pnl = compute_pnl("SELL", 10.0, 0.5, 1.0, 0.0);
+        let pnl = compute_pnl("SELL", 10.0, 0.5, 1.0, 0.0).unwrap();
         assert!((pnl + 5.0).abs() < 1e-9, "pnl={}", pnl);
         // 做空 10 股 @ 0.5，结算 0.0（做空方向看对）→ 盈利 5.0
-        let pnl2 = compute_pnl("SELL", 10.0, 0.5, 0.0, 0.0);
+        let pnl2 = compute_pnl("SELL", 10.0, 0.5, 0.0, 0.0).unwrap();
         assert!((pnl2 - 5.0).abs() < 1e-9, "pnl={}", pnl2);
     }
 
     #[test]
     fn test_compute_pnl_with_fee() {
         // 做多 10 股 @ 0.5，结算 1.0，fee 1.0 → 盈利 5.0 - 1.0 = 4.0
-        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 1.0);
+        let pnl = compute_pnl("BUY", 10.0, 0.5, 1.0, 1.0).unwrap();
         assert!((pnl - 4.0).abs() < 1e-9, "pnl={}", pnl);
     }
 
@@ -764,8 +1267,9 @@ mod tests {
             0.5,
             10.0,
         );
+        r1.trade_id = "tr-sbt-1".to_string();
         r1.mark_filled(0.5, 0.0);
-        ledger.record(r1);
+        ledger.record(r1).unwrap();
 
         let mut r2 = FillRecord::new(
             "o2".to_string(),
@@ -774,8 +1278,9 @@ mod tests {
             0.4,
             20.0,
         );
+        r2.trade_id = "tr-sbt-2".to_string();
         r2.mark_filled(0.4, 0.0);
-        ledger.record(r2);
+        ledger.record(r2).unwrap();
 
         let mut r3 = FillRecord::new(
             "o3".to_string(),
@@ -784,11 +1289,12 @@ mod tests {
             0.6,
             5.0,
         );
+        r3.trade_id = "tr-sbt-3".to_string();
         r3.mark_filled(0.6, 0.0);
-        ledger.record(r3);
+        ledger.record(r3).unwrap();
 
         // 结算 t1（outcome=1.0）
-        let n = ledger.settle_by_token("t1", 1.0);
+        let n = ledger.settle_by_token("t1", 1.0).unwrap();
         assert_eq!(n, 2, "应结算 2 条 t1 记录");
 
         let o1 = ledger.get("o1").unwrap();
@@ -809,18 +1315,331 @@ mod tests {
     }
 
     #[test]
-    fn test_claim_trade_dedup() {
+    fn test_fill_record_from_fact_preserves_identity_fields() {
+        use crate::fast::fill_wal::FillFact;
+
+        let fact = FillFact {
+            account_id: "acct".into(),
+            trade_id: "tr-from-fact".into(),
+            exchange_order_id: "ex-1".into(),
+            client_order_id: Some("cli-1".into()),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok".into(),
+            side: "BUY".into(),
+            limit_price: 0.4,
+            filled_price: 0.5,
+            size: 10.0,
+            fee: 0.01,
+            fee_rate_bps: Some(0),
+            filled_at: 1_700_000_123,
+        };
+        let rec = FillRecord::from_fact(&fact);
+
+        assert_eq!(rec.trade_id, "tr-from-fact");
+        assert_eq!(rec.order_id, "ex-1");
+        assert_eq!(rec.limit_price, 0.4, "限价不得被成交价覆盖");
+        assert_eq!(rec.filled_price, 0.5);
+        assert_eq!(rec.filled_at, 1_700_000_123, "必须保留交易所时间");
+        assert_eq!(rec.fee, 0.01);
+        assert!((rec.slippage - 1.0).abs() < 1e-9);
+        assert_eq!(rec.status, FillStatus::Filled);
+        assert!(rec.pnl.is_none());
+    }
+
+    #[test]
+    fn test_record_rejects_invalid_fields_and_mixed_order() {
+        let ledger = FillLedger::new();
+
+        let mut bad_side = FillRecord::new("o-bad".into(), "t1".into(), "HOLD".into(), 0.5, 1.0);
+        bad_side.trade_id = "tr-bad".into();
+        assert!(matches!(
+            ledger.record(bad_side),
+            Err(RecordError::Invalid { field: "side", .. })
+        ));
+
+        let mut zero_size = FillRecord::new("o-zero".into(), "t1".into(), "BUY".into(), 0.5, 1.0);
+        zero_size.trade_id = "tr-zero".into();
+        zero_size.size = 0.0;
+        assert!(matches!(
+            ledger.record(zero_size),
+            Err(RecordError::Invalid { field: "size", .. })
+        ));
+
+        let mut first = FillRecord::new("o-mix".into(), "t1".into(), "BUY".into(), 0.5, 1.0);
+        first.trade_id = "tr-mix-1".into();
+        ledger.record(first).unwrap();
+
+        let mut second = FillRecord::new("o-mix".into(), "t1".into(), "SELL".into(), 0.5, 1.0);
+        second.trade_id = "tr-mix-2".into();
+        match ledger.record(second) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"orders.side"), "fields={fields:?}");
+            }
+            other => panic!("expected Conflict, got {other:?}"),
+        }
+        assert_eq!(ledger.get("o-mix").unwrap().fill_count, 1);
+    }
+
+    #[test]
+    fn test_compute_pnl_unknown_side_is_error() {
+        assert!(matches!(
+            compute_pnl("HOLD", 1.0, 0.5, 1.0, 0.0),
+            Err(PnlError::UnknownSide(_))
+        ));
+        assert!(matches!(
+            compute_pnl("", 1.0, 0.5, 1.0, 0.0),
+            Err(PnlError::UnknownSide(_))
+        ));
+    }
+
+    /// P1-15：取消只影响“未成交剩余”；已成交 fill 必须保持 `Filled`，
+    /// 且 `Cancelled` / `Settled` 为终态。
+    #[test]
+    fn test_cancel_keeps_filled_fills_and_is_terminal() {
+        let ledger = FillLedger::new();
+        let mut f = FillRecord::new("o-cx".into(), "t".into(), "BUY".into(), 0.5, 10.0);
+        f.trade_id = "tr-cx".into();
+        f.mark_filled(0.5, 0.0);
+        ledger.record(f).unwrap();
+
+        assert!(ledger.cancel("o-cx"));
+        assert_eq!(ledger.get("o-cx").unwrap().status, FillStatus::Cancelled);
+        assert_eq!(
+            ledger.list()[0].status,
+            FillStatus::Filled,
+            "已成交 fill 不得被取消"
+        );
+        assert!(!ledger.cancel("o-cx"), "终态不可重复取消");
+        assert!(!ledger.settle("o-cx", 1.0), "Cancelled 不可再结算");
+
+        // 结算仍必须包含该笔已成交 fill（Preview 不得排除）。
+        let preview = ledger.preview_settlement("t", 1.0).unwrap();
+        assert_eq!(preview.fills.len(), 1);
+    }
+
+    #[test]
+    fn test_verify_matches_wal_detects_set_differences() {
+        use crate::fast::fill_wal::FillFact;
+
+        let mk = |trade: &str, price: f64| FillFact {
+            account_id: "acct".into(),
+            trade_id: trade.into(),
+            exchange_order_id: format!("ex-{trade}"),
+            client_order_id: Some("cli".into()),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok".into(),
+            side: "BUY".into(),
+            limit_price: 0.5,
+            filled_price: price,
+            size: 1.0,
+            fee: 0.0,
+            fee_rate_bps: Some(0),
+            filled_at: 1_700_000_000,
+        };
+
+        let ledger = FillLedger::new();
+        let f1 = mk("tr-wal-a", 0.5);
+        ledger.rebuild_from_wal_facts(std::slice::from_ref(&f1)).unwrap();
+        assert!(ledger.verify_matches_wal(std::slice::from_ref(&f1)).is_ok());
+
+        // Ledger 多出一条（WAL 没有）→ 不一致
+        assert!(ledger.verify_matches_wal(&[]).is_err());
+
+        // WAL 多出一条（Ledger 缺失）→ 不一致
+        assert!(ledger
+            .verify_matches_wal(&[f1.clone(), mk("tr-wal-b", 0.5)])
+            .is_err());
+
+        // 同 trade_id 异事实 → 不一致
+        assert!(ledger.verify_matches_wal(&[mk("tr-wal-a", 0.9)]).is_err());
+    }
+
+    #[test]
+    fn test_record_rejects_empty_trade_id() {
+        let ledger = FillLedger::new();
+        let rec = FillRecord::new(
+            "o-empty".to_string(),
+            "t-empty".to_string(),
+            "BUY".to_string(),
+            0.5,
+            1.0,
+        );
+        assert_eq!(ledger.record(rec), Err(RecordError::EmptyTradeId));
+        assert!(ledger.is_empty());
+        assert!(ledger.get("o-empty").is_none());
+        assert!(!ledger.has_trade(""));
+    }
+
+    #[test]
+    fn test_record_duplicate_does_not_double_count_order() {
         let ledger = FillLedger::new();
-        assert!(ledger.claim_trade("trade-1")); // 首次
-        assert!(!ledger.claim_trade("trade-1")); // 重复
-        assert!(ledger.claim_trade("trade-2")); // 不同 trade
+        let mut r = FillRecord::new(
+            "o-dup".to_string(),
+            "t-dup".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        r.trade_id = "tr-dup".to_string();
+        r.mark_filled(0.5, 0.0);
+        assert_eq!(ledger.record(r.clone()), Ok(RecordOutcome::Inserted));
+        assert_eq!(ledger.record(r), Ok(RecordOutcome::Duplicate));
+
+        let agg = ledger.get("o-dup").unwrap();
+        assert_eq!(agg.fill_count, 1, "重复成交不得重复累计订单聚合");
+        assert!((agg.total_size - 10.0).abs() < 1e-9);
+        assert!((agg.total_fee - 0.0).abs() < 1e-12);
+    }
+
+    #[test]
+    fn test_record_conflict_does_not_overwrite() {
+        let ledger = FillLedger::new();
+        let mut a = FillRecord::new(
+            "o-conf".to_string(),
+            "t-conf".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        a.trade_id = "tr-conf".to_string();
+        a.mark_filled(0.5, 0.0);
+        ledger.record(a).unwrap();
+
+        let mut b = FillRecord::new(
+            "o-conf".to_string(),
+            "t-conf".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        b.trade_id = "tr-conf".to_string();
+        b.mark_filled(0.52, 0.0);
+        match ledger.record(b) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"filled_price"), "fields={fields:?}");
+            }
+            other => panic!("expected Conflict, got {other:?}"),
+        }
+
+        let agg = ledger.get("o-conf").unwrap();
+        assert_eq!(agg.fill_count, 1);
+        assert!((agg.avg_filled_price - 0.5).abs() < 1e-12, "不得覆盖原成交");
+    }
+
+    /// P1-01：完整身份字段（client_order_id / direction / fee_rate_bps）参与冲突判定。
+    #[test]
+    fn test_record_conflicts_on_full_identity_fields() {
+        let ledger = FillLedger::new();
+        let mut base = FillRecord::new(
+            "o-ident".to_string(),
+            "t-ident".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        base.trade_id = "tr-ident".to_string();
+        base.client_order_id = Some("cli-ident".to_string());
+        base.direction = Some("BUY_YES".to_string());
+        base.fee_rate_bps = Some(0);
+        base.mark_filled(0.5, 0.0);
+        ledger.record(base.clone()).unwrap();
+
+        let mut client = base.clone();
+        client.client_order_id = Some("cli-other".to_string());
+        match ledger.record(client) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"client_order_id"), "fields={fields:?}")
+            }
+            other => panic!("client_order_id 变化必须 Conflict，实际 {other:?}"),
+        }
+
+        let mut direction = base.clone();
+        direction.direction = Some("BUY_NO".to_string());
+        match ledger.record(direction) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"direction"), "fields={fields:?}")
+            }
+            other => panic!("direction 变化必须 Conflict，实际 {other:?}"),
+        }
+
+        let mut fee_rate = base.clone();
+        fee_rate.fee_rate_bps = Some(10);
+        match ledger.record(fee_rate) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"fee_rate_bps"), "fields={fields:?}")
+            }
+            other => panic!("fee_rate_bps 变化必须 Conflict，实际 {other:?}"),
+        }
+
+        // NULL 与 0 也必须区分
+        let mut null_rate = base;
+        null_rate.fee_rate_bps = None;
+        match ledger.record(null_rate) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"fee_rate_bps"), "fields={fields:?}")
+            }
+            other => panic!("NULL fee_rate_bps 必须 Conflict，实际 {other:?}"),
+        }
+
+        assert_eq!(ledger.get("o-ident").unwrap().fill_count, 1);
     }
 
+    /// P1-01：filled_at 参与身份比较。
     #[test]
-    fn test_claim_trade_empty_always_true() {
+    fn test_record_conflicts_on_filled_at() {
         let ledger = FillLedger::new();
-        assert!(ledger.claim_trade(""));
-        assert!(ledger.claim_trade(""));
+        let mut base = FillRecord::new(
+            "o-time".to_string(),
+            "t-time".to_string(),
+            "BUY".to_string(),
+            0.5,
+            1.0,
+        );
+        base.trade_id = "tr-time".to_string();
+        base.filled_at = 1_700_000_000;
+        ledger.record(base.clone()).unwrap();
+
+        let mut later = base;
+        later.filled_at += 1;
+        match ledger.record(later) {
+            Err(RecordError::Conflict { fields, .. }) => {
+                assert!(fields.contains(&"filled_at"), "fields={fields:?}")
+            }
+            other => panic!("filled_at 变化必须 Conflict，实际 {other:?}"),
+        }
+    }
+
+    #[test]
+    fn test_record_concurrent_duplicate_inserts_once() {
+        let ledger = std::sync::Arc::new(FillLedger::new());
+        let mut rec = FillRecord::new(
+            "o-conc".to_string(),
+            "t-conc".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        rec.trade_id = "tr-conc".to_string();
+        rec.mark_filled(0.5, 0.0);
+
+        let mut handles = Vec::new();
+        for _ in 0..8 {
+            let l = ledger.clone();
+            let r = rec.clone();
+            handles.push(std::thread::spawn(move || l.record(r)));
+        }
+        let mut inserted = 0;
+        for h in handles {
+            match h.join().unwrap() {
+                Ok(RecordOutcome::Inserted) => inserted += 1,
+                Ok(RecordOutcome::Duplicate) => {}
+                Err(e) => panic!("unexpected error: {e}"),
+            }
+        }
+        assert_eq!(inserted, 1, "并发重复只允许一次插入");
+        let agg = ledger.get("o-conc").unwrap();
+        assert_eq!(agg.fill_count, 1);
+        assert!((agg.total_size - 10.0).abs() < 1e-9);
     }
 
     /// P1-029：同订单多笔 fill 不互相覆盖——fill 级历史 3 条独立，订单级聚合累计。
@@ -831,17 +1650,17 @@ mod tests {
         let mut f1 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 30.0);
         f1.trade_id = "trade-1".to_string();
         f1.mark_filled(0.50, 0.1);
-        ledger.record(f1);
+        ledger.record(f1).unwrap();
 
         let mut f2 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 20.0);
         f2.trade_id = "trade-2".to_string();
         f2.mark_filled(0.55, 0.1);
-        ledger.record(f2);
+        ledger.record(f2).unwrap();
 
         let mut f3 = FillRecord::new("ord-x".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 50.0);
         f3.trade_id = "trade-3".to_string();
         f3.mark_filled(0.45, 0.1);
-        ledger.record(f3);
+        ledger.record(f3).unwrap();
 
         // fill 级历史：3 笔独立，不覆盖
         assert_eq!(ledger.len(), 3, "同订单 3 笔 fill 应各自独立，不覆盖");
@@ -870,15 +1689,15 @@ mod tests {
         let mut f1 = FillRecord::new("ord-y".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 30.0);
         f1.trade_id = "trade-1".to_string();
         f1.mark_filled(0.50, 0.0);
-        ledger.record(f1);
+        ledger.record(f1).unwrap();
 
         let mut f2 = FillRecord::new("ord-y".to_string(), "t1".to_string(), "BUY".to_string(), 0.5, 20.0);
         f2.trade_id = "trade-2".to_string();
         f2.mark_filled(0.60, 0.0);
-        ledger.record(f2);
+        ledger.record(f2).unwrap();
 
         // 结算 t1（outcome=1.0），应结算 2 笔 fill
-        let n = ledger.settle_by_token("t1", 1.0);
+        let n = ledger.settle_by_token("t1", 1.0).unwrap();
         assert_eq!(n, 2, "应结算 2 笔 fill");
 
         // 每笔 fill 独立盈亏之和：30*(1.0-0.5) + 20*(1.0-0.6) = 15 + 8 = 23
@@ -913,7 +1732,7 @@ mod tests {
         );
         f1.trade_id = "tr1".to_string();
         f1.mark_filled(0.50, 0.0);
-        ledger.record(f1);
+        ledger.record(f1).unwrap();
         let mut f2 = FillRecord::new(
             "ob".to_string(),
             "t".to_string(),
@@ -923,10 +1742,10 @@ mod tests {
         );
         f2.trade_id = "tr2".to_string();
         f2.mark_filled(0.40, 0.0);
-        ledger.record(f2);
+        ledger.record(f2).unwrap();
 
         let ts = 1_700_000_000u64; // 权威结算时间戳（非 now_secs()）
-        let (count, delta) = ledger.settle_by_token_with_pnl("t", 1.0, ts);
+        let (count, delta) = ledger.settle_by_token_with_pnl("t", 1.0, ts).unwrap();
         assert_eq!(count, 2);
         // BUY 10@0.5 → +5.0；SELL 20@0.4 → 20*(0.4-1.0) = -12.0 → 合计 -7.0
         assert!(
@@ -943,7 +1762,209 @@ mod tests {
         assert_eq!(ledger.get("ob").unwrap().settled_at, Some(ts));
 
         // 幂等：二次调用返回 (0, 0.0)
-        let (c2, d2) = ledger.settle_by_token_with_pnl("t", 1.0, ts);
+        let (c2, d2) = ledger.settle_by_token_with_pnl("t", 1.0, ts).unwrap();
         assert_eq!((c2, d2), (0, 0.0), "重复结算必须幂等返回 (0, 0.0)");
     }
+
+    #[test]
+    fn test_preview_settlement_is_read_only_and_commit_checks_snapshot() {
+        let ledger = FillLedger::new();
+        let mut fill = FillRecord::new(
+            "order-preview".to_string(),
+            "token-preview".to_string(),
+            "BUY".to_string(),
+            0.25,
+            8.0,
+        );
+        fill.trade_id = "trade-preview".to_string();
+        fill.mark_filled(0.25, 0.0);
+        ledger.record(fill).unwrap();
+
+        let preview = ledger.preview_settlement("token-preview", 0.0).unwrap();
+        assert_eq!(preview.fills.len(), 1);
+        assert!((preview.total_pnl + 2.0).abs() < 1e-9);
+        let before = ledger.get("order-preview").unwrap();
+        assert_eq!(before.status, FillStatus::Filled);
+        assert!(before.pnl.is_none());
+        assert!(before.settled_at.is_none());
+
+        // 数量/总 PnL 相同但集合身份不同 → 必须拒绝（FR-002）。
+        let mut tampered = preview.clone();
+        tampered.fills[0].canonical.trade_id = "other-trade".to_string();
+        assert_eq!(
+            ledger.commit_settlement(&tampered, 1_700_000_000),
+            Err(FillLedgerCommitError::PreviewMismatch)
+        );
+
+        // 数量相同但总 PnL 被篡改 → 拒绝。
+        let mut tampered_pnl = preview.clone();
+        tampered_pnl.total_pnl += 1.0;
+        tampered_pnl.digest = crate::fast::fill_wal::sha256_hex(b"bad");
+        assert_eq!(
+            ledger.commit_settlement(&tampered_pnl, 1_700_000_000),
+            Err(FillLedgerCommitError::PreviewMismatch)
+        );
+
+        let after_mismatch = ledger.get("order-preview").unwrap();
+        assert_eq!(after_mismatch.status, FillStatus::Filled);
+        assert!(after_mismatch.pnl.is_none());
+        assert!(after_mismatch.settled_at.is_none());
+
+        let committed = ledger.commit_settlement(&preview, 1_700_000_000).unwrap();
+        assert_eq!(committed.0, 1);
+        assert!((committed.1 - preview.total_pnl).abs() < 1e-9);
+        let after_commit = ledger.get("order-preview").unwrap();
+        assert_eq!(after_commit.status, FillStatus::Settled);
+        assert_eq!(after_commit.settled_at, Some(1_700_000_000));
+        assert!((after_commit.pnl.unwrap() - preview.total_pnl).abs() < 1e-9);
+    }
+
+    /// FR-002/FR-008：数量相同、总 PnL 相同，但成交集合不同 → 必须拒绝。
+    #[test]
+    fn test_preview_commit_rejects_same_count_and_pnl_but_different_set() {
+        let ledger = FillLedger::new();
+        for (trade, price, size) in [("tr-x", 0.40, 10.0), ("tr-y", 0.60, 10.0)] {
+            let mut r = FillRecord::new(
+                format!("o-{trade}"),
+                "tok-z".to_string(),
+                "BUY".to_string(),
+                price,
+                size,
+            );
+            r.trade_id = trade.to_string();
+            r.mark_filled(price, 0.0);
+            ledger.record(r).unwrap();
+        }
+        // outcome=0.5 → 两笔 PnL 分别为 +1.0 / -1.0，合计 0；且各自为 0。
+        let preview = ledger.preview_settlement("tok-z", 0.5).unwrap();
+        assert_eq!(preview.fills.len(), 2);
+        assert_eq!(preview.total_pnl.to_bits(), 0.0f64.to_bits());
+
+        // 去掉一笔、加入另一笔（order/price 不同但 PnL 同为 0），数量与总额仍相同。
+        let mut tampered = preview.clone();
+        let mut other = preview.fills[0].canonical.clone();
+        other.trade_id = "tr-other".into();
+        other.order_id = "o-other".into();
+        other.limit_price = "0.900000".into();
+        other.filled_price = "0.900000".into();
+        other.size = "1.000000".into();
+        tampered.fills[0] = PreviewFill {
+            canonical: other,
+            pnl: 0.0,
+        };
+        assert_eq!(
+            ledger.commit_settlement(&tampered, 1_700_000_000),
+            Err(FillLedgerCommitError::PreviewMismatch)
+        );
+        assert_eq!(ledger.len(), 2);
+        assert_eq!(ledger.get("o-tr-x").unwrap().status, FillStatus::Filled);
+    }
+
+    /// FR-008：Preview 后并发生成新成交 → Commit 必须拒绝，且不修改任何 fill。
+    #[test]
+    fn test_preview_commit_rejects_after_concurrent_fill() {
+        let ledger = FillLedger::new();
+        let mut first = FillRecord::new(
+            "o-c1".to_string(),
+            "tok-c".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        first.trade_id = "tr-c1".to_string();
+        first.mark_filled(0.5, 0.0);
+        ledger.record(first).unwrap();
+
+        let preview = ledger.preview_settlement("tok-c", 1.0).unwrap();
+
+        // Preview 之后新增一笔成交（模拟并发 fill 到达）。
+        let mut late = FillRecord::new(
+            "o-c2".to_string(),
+            "tok-c".to_string(),
+            "BUY".to_string(),
+            0.5,
+            4.0,
+        );
+        late.trade_id = "tr-c2".to_string();
+        late.mark_filled(0.5, 0.0);
+        ledger.record(late).unwrap();
+
+        assert_eq!(
+            ledger.commit_settlement(&preview, 1_700_000_000),
+            Err(FillLedgerCommitError::PreviewMismatch)
+        );
+        assert_eq!(ledger.get("o-c1").unwrap().status, FillStatus::Filled);
+        assert_eq!(ledger.get("o-c2").unwrap().status, FillStatus::Filled);
+    }
+
+    /// FR-008：不同插入顺序 → 相同摘要与总 PnL。
+    #[test]
+    fn test_rebuild_from_wal_facts_conflict_is_reported_and_replay_safe() {
+        use crate::fast::fill_wal::FillFact;
+
+        let ledger = FillLedger::new();
+        let fact = |trade: &str, price: f64| FillFact {
+            account_id: "acct".into(),
+            trade_id: trade.into(),
+            exchange_order_id: format!("ex-{trade}"),
+            client_order_id: Some("cli".into()),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok".into(),
+            side: "BUY".into(),
+            limit_price: price,
+            filled_price: price,
+            size: 1.0,
+            fee: 0.0,
+            fee_rate_bps: None,
+            filled_at: 1_700_000_000,
+        };
+        let good = fact("tr-good", 0.5);
+        let bad = fact("tr-good", 0.6);
+
+        let err = ledger
+            .rebuild_from_wal_facts(&[good.clone(), bad.clone()])
+            .unwrap_err();
+        assert!(matches!(err, RecordError::Conflict { .. }), "{err}");
+        assert_eq!(ledger.len(), 1, "冲突笔不得写入");
+        assert_eq!(ledger.get("ex-tr-good").unwrap().fill_count, 1);
+
+        // 中断后重放：首笔 Duplicate、冲突笔仍报错，且不重复累计。
+        assert!(ledger.rebuild_from_wal_facts(&[good, bad]).is_err());
+        assert_eq!(ledger.len(), 1);
+        assert_eq!(ledger.get("ex-tr-good").unwrap().fill_count, 1);
+    }
+
+    /// FR-008：不同插入顺序 → 相同摘要与总 PnL。
+    #[test]
+    fn test_preview_digest_is_order_independent() {
+        fn build(order: &[(&str, f64)]) -> SettlementPreview {
+            let ledger = FillLedger::new();
+            for (trade, price) in order {
+                let mut r = FillRecord::new(
+                    format!("o-{trade}"),
+                    "tok-o".to_string(),
+                    "BUY".to_string(),
+                    *price,
+                    3.0,
+                );
+                r.trade_id = (*trade).to_string();
+                r.mark_filled(*price, 0.0);
+                r.filled_at = 1_700_000_000;
+                ledger.record(r).unwrap();
+            }
+            ledger.preview_settlement("tok-o", 1.0).unwrap()
+        }
+
+        let a = build(&[("tr-1", 0.2), ("tr-2", 0.3), ("tr-3", 0.4)]);
+        let b = build(&[("tr-3", 0.4), ("tr-1", 0.2), ("tr-2", 0.3)]);
+        assert_eq!(a.digest, b.digest);
+        assert_eq!(a.total_pnl.to_bits(), b.total_pnl.to_bits());
+        assert_eq!(
+            a.fills
+                .iter()
+                .map(|f| f.canonical.trade_id.as_str())
+                .collect::<Vec<_>>(),
+            vec!["tr-1", "tr-2", "tr-3"]
+        );
+    }
 }
````

### 2.3 `service.rs` —— WAL-first、空 Preview 复核、`apply_recovery` 冲突 → Failed + Halt

````diff
diff --git a/polymarket-rust/polymarket-rust/src/grpc/service.rs b/polymarket-rust/polymarket-rust/src/grpc/service.rs
index f54e966..d6edefe 100644
--- a/polymarket-rust/polymarket-rust/src/grpc/service.rs
+++ b/polymarket-rust/polymarket-rust/src/grpc/service.rs
@@ -15,13 +15,17 @@ use tonic::{Request, Response, Status};
 
 use crate::clob::client::ClobConfig;
 use crate::fast::executor::FastExecutor;
-use crate::fast::fill_records::{compute_slippage, now_secs, FillLedger, FillRecord};
+use crate::fast::fill_records::{
+    compute_slippage, now_secs, FillLedger, FillRecord, RecordOutcome, SettlementPreview,
+};
+use crate::fast::fill_wal::{FillFact, FillWal, WalAppendError};
 use crate::fast::market_events::{MarketEvent, TradeEvent};
 use crate::fast::order_state::OrderStore;
 use crate::fast::risk_engine::{BreachLevel, RiskEngine};
-use crate::fast::state_sync::{
-    InDoubtOrder, InDoubtResolution, RecoveryAction, RecoveryPlan,
+use crate::fast::settlement_repo::{
+    CommitOutcome, SettlementCommitRequest, SettlementRepo, SettlementRepoError, SettlementStatus,
 };
+use crate::fast::state_sync::{InDoubtOrder, InDoubtResolution, RecoveryAction, RecoveryPlan};
 use crate::fast::trading_gate::TradingGate;
 use crate::order::OrderFlow;
 use crate::types::enums::{OrderType, Side};
@@ -46,6 +50,122 @@ fn direction_to_side(direction: i32) -> Result<Side, Status> {
     }
 }
 
+/// MT-P3-02-01：proto Direction → PostgreSQL `orders.direction` 权威值。
+///
+/// 未知方向一律 `Err`（fail-closed），**不得**回退到任何默认值。
+/// 返回 `String` 错误而非 `Status`，避免把体积较大的 `tonic::Status` 带入本函数 Err 通道。
+fn direction_to_db_direction(direction: i32) -> Result<&'static str, String> {
+    match direction {
+        x if x == pb::Direction::BuyYes as i32 => Ok("BUY_YES"),
+        x if x == pb::Direction::BuyNo as i32 => Ok("BUY_NO"),
+        _ => Err(format!("未知方向: {direction}")),
+    }
+}
+
+/// 结算结果（MT-P3-03）。
+#[derive(Debug, Clone, PartialEq)]
+pub struct SettlementOutcome {
+    pub settled_count: usize,
+    pub pnl_delta: f64,
+    /// DB 已存在且内容一致（未重复写入、未重复上报 PnL）。
+    pub already_applied: bool,
+}
+
+impl SettlementOutcome {
+    pub fn noop() -> Self {
+        Self {
+            settled_count: 0,
+            pnl_delta: 0.0,
+            already_applied: false,
+        }
+    }
+}
+
+/// 结算错误（必须沿调用链传播，禁止退化为 `(0, 0.0)`）。
+#[derive(Debug, Clone, PartialEq)]
+pub enum SettlementError {
+    /// 非法输入（outcome/时间戳）；不改变风控状态。
+    InvalidInput(String),
+    /// 缺少生产 `settlement_id`（POC-3 前不得推导）。
+    IdentityUnavailable(String),
+    /// 成交缺少订单身份/方向，无法建立 PG 外键。
+    UnresolvedFillIdentity(String),
+    /// 同一结算身份内容冲突。
+    Conflict(String),
+    /// 持久化失败；`retryable` 表示可安全重试。
+    Persistence { retryable: bool, detail: String },
+    /// COMMIT 结果不确定且无法从权威状态判定。
+    Uncertain(String),
+    /// DB 已提交但内存提交失败。
+    LedgerCommit(String),
+}
+
+impl std::fmt::Display for SettlementError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            SettlementError::InvalidInput(s) => write!(f, "结算输入非法: {s}"),
+            SettlementError::IdentityUnavailable(s) => write!(f, "结算身份不可用: {s}"),
+            SettlementError::UnresolvedFillIdentity(s) => write!(f, "成交身份不完整: {s}"),
+            SettlementError::Conflict(s) => write!(f, "结算内容冲突: {s}"),
+            SettlementError::Persistence { retryable, detail } => {
+                write!(f, "结算持久化失败 (retryable={retryable}): {detail}")
+            }
+            SettlementError::Uncertain(s) => write!(f, "结算结果不确定: {s}"),
+            SettlementError::LedgerCommit(s) => write!(f, "内存结算提交失败: {s}"),
+        }
+    }
+}
+
+impl SettlementError {
+    /// 是否属于需要 fail-closed（Halt）的关键故障。
+    pub fn is_fatal(&self) -> bool {
+        !matches!(self, SettlementError::InvalidInput(_))
+    }
+}
+
+/// Halt 持久化结果（P1-04）：区分“内存已关闭”与“durable 已落库”。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum HaltDurability {
+    /// 内存闩锁已关闭，且 `settlement_gate_state` 已持久化。
+    MemoryAndDurable,
+    /// 内存闩锁已关闭，但 durable 写入失败/未配置；重启可能丢失。
+    MemoryOnly(String),
+}
+
+/// 把 CanonicalFill 的定点十进制文本还原为 f64（仅用于重建 FillFact；失败即 fail-closed）。
+fn parse_canonical_f64(text: &str, field: &str) -> Result<f64, SettlementError> {
+    text.parse::<f64>()
+        .map_err(|e| SettlementError::InvalidInput(format!("{field} 规范化值解析失败 ({text}): {e}")))
+}
+
+/// 单条恢复动作结果（P2-07）。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum RecoveryItemOutcome {
+    Applied,
+    Skipped(String),
+    Failed(String),
+}
+
+/// 恢复计划逐项结果（P2-07：不得只返回动作数量）。
+#[derive(Debug, Clone, Default, PartialEq, Eq)]
+pub struct RecoveryApplyReport {
+    pub items: Vec<RecoveryItemOutcome>,
+    pub applied: usize,
+    pub skipped: usize,
+    pub failed: usize,
+}
+
+impl RecoveryApplyReport {
+    fn push(&mut self, outcome: RecoveryItemOutcome) {
+        match &outcome {
+            RecoveryItemOutcome::Applied => self.applied += 1,
+            RecoveryItemOutcome::Skipped(_) => self.skipped += 1,
+            RecoveryItemOutcome::Failed(_) => self.failed += 1,
+        }
+        self.items.push(outcome);
+    }
+}
+
 /// 已有订单状态 → 幂等返回的 OrderResult。
 fn existing_order_result(existing: &crate::fast::order_state::OrderState) -> pb::OrderResult {
     use crate::fast::order_state::OrderStateStatus;
@@ -249,6 +369,15 @@ pub struct ExecutionServiceImpl {
 
     /// 风控引擎（可选）—— 挂载后 place_order 强制走 pre_check（R2-P0-08）。
     risk_engine: Option<Arc<RiskEngine>>,
+
+    /// 成交耐久日志（MT-P3-01，可选）—— 挂载后 `on_market_trade` 先 `append + fsync` 成功再更新内存。
+    fill_wal: Option<Arc<FillWal>>,
+
+    /// 结算 D1 仓储（MT-P3-03，可选）—— 挂载后 `apply_settlement` 必须同步等待 PG COMMIT。
+    settlement_repo: Option<Arc<SettlementRepo>>,
+
+    /// P0-02：production 下成交处理必须先有耐久 WAL；未挂载时 fail-closed。
+    require_fill_wal: bool,
 }
 
 /// 内部风控状态 (对应 proto RiskState)。
@@ -327,6 +456,9 @@ impl ExecutionServiceImpl {
             order_store: Arc::new(OrderStore::new()),
             trading_gate,
             risk_engine: None,
+            fill_wal: None,
+            settlement_repo: None,
+            require_fill_wal: false,
         }
     }
     /// 获取当前本地仍处于活动状态的远端订单 ID。
@@ -426,6 +558,58 @@ impl ExecutionServiceImpl {
             order_store: Arc::new(OrderStore::new()),
             trading_gate: Arc::new(TradingGate::new()),
             risk_engine: None,
+            fill_wal: None,
+            settlement_repo: None,
+            require_fill_wal: false,
+        }
+    }
+
+    /// 挂载成交耐久日志（MT-P3-01）。此后 `on_market_trade` 强制先写 WAL + fsync 再改内存账簿。
+    pub fn set_fill_wal(&mut self, wal: Arc<FillWal>) {
+        self.fill_wal = Some(wal);
+    }
+
+    /// 挂载结算 D1 仓储（MT-P3-03）。挂载后 `apply_settlement` 走 PG D1，必须携带 `settlement_id`。
+    pub fn set_settlement_repo(&mut self, repo: Arc<SettlementRepo>) {
+        self.settlement_repo = Some(repo);
+    }
+
+    /// P0-02：production 下要求成交必须先写耐久 WAL；未挂载时拒绝处理并 Halt。
+    pub fn set_require_fill_wal(&mut self, required: bool) {
+        self.require_fill_wal = required;
+    }
+
+    /// 结算账户 ID：生产使用钱包地址（小写）；未配置时回退 `default`（仅内存/测试）。
+    fn settlement_account_id(&self) -> String {
+        if self.wallet_address.trim().is_empty() {
+            "default".to_string()
+        } else {
+            self.wallet_address.to_lowercase()
+        }
+    }
+
+    /// 持久化 Halt（内存闩锁 + PG `settlement_gate_state`，后者 best-effort）。
+    /// 持久化 Halt（内存闩锁 + PG `settlement_gate_state`）。
+    ///
+    /// 返回 [`HaltDurability`]，调用方可区分“仅内存 Halt”与“durable 已落库”；
+    /// 持久化失败不得伪装成功（P1-04）。
+    async fn halt_persisted(&self, reason: &str) -> HaltDurability {
+        // 先关内存闸门：即使 durable 写入失败，当前进程也必须停单。
+        self.trading_gate.halt(reason.to_string());
+        let Some(repo) = self.settlement_repo.as_ref() else {
+            return HaltDurability::MemoryOnly(
+                "未配置 SettlementRepo（无 durable Halt）".to_string(),
+            );
+        };
+        match repo
+            .persist_halt(&self.settlement_account_id(), reason, "settlement")
+            .await
+        {
+            Ok(()) => HaltDurability::MemoryAndDurable,
+            Err(e) => {
+                tracing::error!("持久化 Halt 失败（内存已 Halt，重启可能丢失）: {e}");
+                HaltDurability::MemoryOnly(e.to_string())
+            }
         }
     }
 
@@ -452,60 +636,62 @@ impl ExecutionServiceImpl {
         self.fill_ledger.to_json()
     }
 
-    /// M1 / P0-RISK-001：结算事件统一入口（进程内受控闭环）。
+    /// 结算事件统一入口（MT-P3-03）。
     ///
-    /// **唯一性约束（Phase 1 / P0-RISK-004）**：本方法是全仓**唯一**的结算消费与
-    /// 风险入账入口。此前存在的 `settle_token` / `settle_fill` 旁路入口已删除，
-    /// 结算事实只允许经 `MarketEvent::Settlement` → `consume_trade_events` → 本方法流转。
+    /// **唯一性**：全仓唯一结算消费与风险入账入口。
     ///
-    /// `MarketEvent::Settlement` 经 `consume_trade_events` 转发至此：
-    /// 1. 入口 FAIL-CLOSED：拒绝 NaN / 超出 `[0,1]` 的 `outcome`、`settlement_ts == 0`、
-    ///    以及未来异常时间戳（> now + 3600s 容差），不触碰任何风控状态；
-    /// 2. `FillLedger::settle_by_token_with_pnl` 结算该市场全部未结算 fill
-    ///    （进程内幂等：已结算 fill 跳过，重复调用返回 `(0, 0.0)`），
-    ///    `settled_at` 使用权威 `settlement_ts`；
-    /// 3. 结算日归属三态（`classify_settlement_day`）：
-    ///    - 同 UTC 日 → 将权威 `pnl_delta` 上报 `RiskEngine::report_pnl` 并同步投影；
-    ///    - 历史跨日迟到 → `warn!` + 跳过今日累加（权威归属交后续 PG `accounting_effects`）；
-    ///    - 日期转换失败 / 未来日异常 → `error!` + **`TradingGate::halt` 闩锁
-    ///      （FAIL-CLOSED；普通后台对账 `reconcile_complete` 不会恢复 Halted）**，
-    ///      绝不视为跨日、绝不静默跳过风控；结算事实已入账，不被丢弃；
-    ///      **被跳过的 PnL 无自动追回**（依赖 M2 PG `accounting_effects` 聚合或人工处置）。
-    ///
-    /// 返回 `(settled_count, pnl_delta)`。
+    /// 两种模式：
+    /// 1. **未挂载 `SettlementRepo`**：保持 M1 进程内闭环（仅内存，非生产）。
+    /// 2. **已挂载 `SettlementRepo`**：`Preview → PG D1 COMMIT → 内存 commit → report_pnl`；
+    ///    缺少 `settlement_id`、身份不完整、内容冲突或持久化失败均返回 `Err` 并 fail-closed。
     pub async fn apply_settlement(
         &self,
         token_id: &str,
         outcome: f64,
         settlement_ts: u64,
-    ) -> (usize, f64) {
-        self.apply_settlement_at(token_id, outcome, settlement_ts, now_secs())
+    ) -> Result<SettlementOutcome, SettlementError> {
+        self.apply_settlement_with_id(token_id, outcome, settlement_ts, None)
+            .await
+    }
+
+    /// 携带结算身份（`settlement_id`）的入口；由唯一消费者传入。
+    pub async fn apply_settlement_with_id(
+        &self,
+        token_id: &str,
+        outcome: f64,
+        settlement_ts: u64,
+        settlement_id: Option<&str>,
+    ) -> Result<SettlementOutcome, SettlementError> {
+        self.apply_settlement_at(token_id, outcome, settlement_ts, now_secs(), settlement_id)
             .await
     }
 
-    /// `apply_settlement` 核心逻辑（`now` 可注入，供测试覆盖三种日归属分支）。
+    /// 核心逻辑（`now` / `settlement_id` 可注入）。
     async fn apply_settlement_at(
         &self,
         token_id: &str,
         outcome: f64,
         settlement_ts: u64,
         now: u64,
-    ) -> (usize, f64) {
-        // 1. 入口 FAIL-CLOSED 校验
+        settlement_id: Option<&str>,
+    ) -> Result<SettlementOutcome, SettlementError> {
+        // 1. 入口 FAIL-CLOSED 校验（不改变风控状态）
         if !outcome.is_finite() || !(0.0..=1.0).contains(&outcome) {
             tracing::error!(
                 "apply_settlement: 非法 outcome={} token={} 拒绝处理（FAIL-CLOSED）",
                 outcome,
                 token_id
             );
-            return (0, 0.0);
+            return Err(SettlementError::InvalidInput(format!(
+                "非法 outcome={outcome}"
+            )));
         }
         if settlement_ts == 0 {
             tracing::error!(
                 "apply_settlement: settlement_ts=0 token={} 拒绝处理（FAIL-CLOSED）",
                 token_id
             );
-            return (0, 0.0);
+            return Err(SettlementError::InvalidInput("settlement_ts=0".into()));
         }
         if settlement_ts > now + 3600 {
             tracing::error!(
@@ -514,15 +700,34 @@ impl ExecutionServiceImpl {
                 now,
                 token_id
             );
-            return (0, 0.0);
+            return Err(SettlementError::InvalidInput(format!(
+                "未来异常 settlement_ts={settlement_ts}"
+            )));
         }
 
-        // 2. 权威结算记账（进程内幂等；结算事实先入账，不随后续风控失败丢弃）
+        // 2. 已挂载 D1 Repo → PostgreSQL 事务路径（Preview → COMMIT → 内存 commit）
+        if let Some(repo) = self.settlement_repo.as_ref() {
+            return self
+                .apply_settlement_pg(repo, token_id, outcome, settlement_ts, now, settlement_id)
+                .await;
+        }
+
+        // 3. 未挂载 Repo → 保持 M1 进程内闭环（非生产路径，仅内存）
         let (settled, pnl_delta) =
-            self.fill_ledger
-                .settle_by_token_with_pnl(token_id, outcome, settlement_ts);
+            match self
+                .fill_ledger
+                .settle_by_token_with_pnl(token_id, outcome, settlement_ts)
+            {
+                Ok(v) => v,
+                Err(e) => {
+                    let detail = format!("结算 PnL 计算失败（未知 side 等）: {e}");
+                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                    self.halt_persisted(&detail).await;
+                    return Err(SettlementError::LedgerCommit(detail));
+                }
+            };
         if settled == 0 {
-            return (0, 0.0);
+            return Ok(SettlementOutcome::noop());
         }
         if !pnl_delta.is_finite() {
             tracing::error!(
@@ -530,9 +735,99 @@ impl ExecutionServiceImpl {
                 pnl_delta,
                 token_id
             );
-            return (settled, 0.0);
+            return Err(SettlementError::InvalidInput(format!(
+                "非有限 pnl_delta={pnl_delta}"
+            )));
+        }
+
+        self.report_settlement_pnl(token_id, settlement_ts, settled, pnl_delta, now)
+            .await;
+        Ok(SettlementOutcome {
+            settled_count: settled,
+            pnl_delta,
+            already_applied: false,
+        })
+    }
+
+    /// COMMIT 已确认持久化后提交内存；失败必须 Halt 且返回 `LedgerCommit`（SVC-01/02）。
+    async fn commit_memory_or_halt(
+        &self,
+        preview: &SettlementPreview,
+        settled_at: u64,
+    ) -> Result<(usize, f64), SettlementError> {
+        match self.fill_ledger.commit_settlement(preview, settled_at) {
+            Ok(v) => Ok(v),
+            Err(e) => {
+                let detail =
+                    format!("DB 已 COMMIT 但内存结算提交失败（集合/字段/PnL 不一致，需恢复）: {e}");
+                tracing::error!("apply_settlement: {detail}");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::LedgerCommit(detail))
+            }
+        }
+    }
+
+    /// 无待结算成交时的状态收敛：只有 `Missing` / `Accounted` 才算成功。
+    /// `PENDING` / `RETRYABLE` / `FAILED` 一律不得伪装成成功 noop（SVC-03）。
+    async fn settle_without_pending_fills(
+        &self,
+        repo: &SettlementRepo,
+        account_id: &str,
+        settlement_id: &str,
+    ) -> Result<SettlementOutcome, SettlementError> {
+        match repo.query_state(account_id, settlement_id).await {
+            Ok(SettlementStatus::Accounted { pnl_delta }) => {
+                // 内存没有任何成交事实：无法证明 DB 已 ACCOUNTED 的成交集合与本次
+                // 请求一致。不得仅凭 ACCOUNTED 返回 AlreadyApplied（P0-01）。
+                let detail = format!(
+                    "内存无成交事实，无法证明与已 ACCOUNTED 结算一致（db_pnl={pnl_delta}；\
+                     Schema v3.1 缺少 fills.settlement_id，需审批 migration）"
+                );
+                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Conflict(detail))
+            }
+            Ok(SettlementStatus::Missing) => Ok(SettlementOutcome::noop()),
+            Ok(SettlementStatus::Pending) | Ok(SettlementStatus::Retryable) => {
+                let detail = "持久化结算处于 PENDING/RETRYABLE，但内存无待结算成交（不得视为成功）"
+                    .to_string();
+                let _ = repo
+                    .mark_retryable(account_id, settlement_id, &detail, None)
+                    .await;
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Persistence {
+                    retryable: true,
+                    detail,
+                })
+            }
+            Ok(SettlementStatus::Failed) => {
+                let detail = "持久化结算已 FAILED，但内存无待结算成交（需人工处置）".to_string();
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Persistence {
+                    retryable: false,
+                    detail,
+                })
+            }
+            Err(e) => {
+                let detail = format!("查询结算状态失败: {e}");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Persistence {
+                    retryable: true,
+                    detail,
+                })
+            }
         }
+    }
 
+    /// 结算日归属 + 日亏上报（仅在结算事实已持久/已入账后调用）。
+    async fn report_settlement_pnl(
+        &self,
+        token_id: &str,
+        settlement_ts: u64,
+        settled: usize,
+        pnl_delta: f64,
+        now: u64,
+    ) {
         // 3. 结算日归属三态判定
         match classify_settlement_day(settlement_ts, now) {
             // 同 UTC 日 → 上报日亏风控 + 同步投影
@@ -581,7 +876,235 @@ impl ExecutionServiceImpl {
                 ));
             }
         }
-        (settled, pnl_delta)
+    }
+
+    /// PG D1 路径：Preview（快照）→ COMMIT → 内存 commit → `report_pnl`。
+    ///
+    /// - Preview 生成稳定快照，Commit 用同一快照校验内存未被并发修改（FR-002/FR-008）；
+    /// - COMMIT 明确失败（事务回滚）与结果不确定（`Ambiguous`）严格区分（SR-001）；
+    /// - 所有 `Accounted` 恢复路径的内存 commit 失败都必须 Halt 并返回错误（SVC-01/02）。
+    async fn apply_settlement_pg(
+        &self,
+        repo: &SettlementRepo,
+        token_id: &str,
+        outcome: f64,
+        settlement_ts: u64,
+        now: u64,
+        settlement_id: Option<&str>,
+    ) -> Result<SettlementOutcome, SettlementError> {
+        let account_id = self.settlement_account_id();
+        let sid = settlement_id
+            .map(str::trim)
+            .filter(|s| !s.is_empty())
+            .map(str::to_string);
+        let Some(sid) = sid else {
+            let detail = "缺少生产 settlement_id（POC-3 前禁止推导/硬编码）".to_string();
+            tracing::error!("apply_settlement: {detail} token={token_id}（FAIL-CLOSED）");
+            self.halt_persisted(&format!("{detail} token={token_id}"))
+                .await;
+            return Err(SettlementError::IdentityUnavailable(detail));
+        };
+
+        // Preview：只读快照（身份 + 关键字段 + 稳定顺序 + 摘要）
+        let preview = match self.fill_ledger.preview_settlement(token_id, outcome) {
+            Ok(p) => p,
+            Err(e) => {
+                let detail = format!("结算 Preview 失败（成交 side 非法等）: {e}");
+                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                return Err(SettlementError::LedgerCommit(detail));
+            }
+        };
+        // 空 Preview 不能直接当作成功：内存可能已结算（需要按 settled_at 复核），
+        // 也可能缺失成交事实（必须 fail-closed）。
+        let mut expected = preview;
+        let already_settled = expected.fills.is_empty();
+        if already_settled {
+            expected = match self
+                .fill_ledger
+                .preview_settled(token_id, outcome, settlement_ts)
+            {
+                Ok(p) => p,
+                Err(e) => {
+                    let detail = format!("已结算成交快照失败: {e}");
+                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                    self.halt_persisted(&detail).await;
+                    return Err(SettlementError::LedgerCommit(detail));
+                }
+            };
+            if expected.fills.is_empty() {
+                return self
+                    .settle_without_pending_fills(repo, &account_id, &sid)
+                    .await;
+            }
+        }
+
+        // 构造逐笔事实；缺失订单身份/方向 → fail-closed（不得默认值）
+        let mut facts: Vec<FillFact> = Vec::with_capacity(expected.fills.len());
+        for rec in &expected.fills {
+            let canonical = &rec.canonical;
+            let existing = self
+                .order_store
+                .get_by_exchange_order_id(&canonical.order_id);
+            let client_order_id = existing.as_ref().map(|s| s.client_order_id.clone());
+            let direction = existing.as_ref().and_then(|s| s.direction.clone());
+            let unresolved = client_order_id.as_deref().unwrap_or("").trim().is_empty()
+                || !matches!(direction.as_deref(), Some("BUY_YES") | Some("BUY_NO"));
+            if unresolved {
+                let detail = format!(
+                    "成交缺少订单身份/方向，无法 D1 投影 trade_id={} order_id={}",
+                    canonical.trade_id, canonical.order_id
+                );
+                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                return Err(SettlementError::UnresolvedFillIdentity(detail));
+            }
+            facts.push(FillFact {
+                account_id: account_id.clone(),
+                trade_id: canonical.trade_id.clone(),
+                exchange_order_id: canonical.order_id.clone(),
+                client_order_id,
+                direction,
+                token_id: canonical.token_id.clone(),
+                side: canonical.side.clone(),
+                limit_price: parse_canonical_f64(&canonical.limit_price, "limit_price")?,
+                filled_price: parse_canonical_f64(&canonical.filled_price, "filled_price")?,
+                size: parse_canonical_f64(&canonical.size, "size")?,
+                fee: parse_canonical_f64(&canonical.fee, "fee")?,
+                fee_rate_bps: canonical
+                    .fee_rate_bps
+                    .as_deref()
+                    .map(|v| parse_canonical_f64(v, "fee_rate_bps").map(|x| x.round() as u64))
+                    .transpose()?,
+                filled_at: u64::try_from(canonical.filled_at)
+                    .map_err(|_| SettlementError::InvalidInput("filled_at 非法".into()))?,
+            });
+        }
+
+        let request = SettlementCommitRequest {
+            account_id: &account_id,
+            settlement_id: &sid,
+            token_id,
+            outcome,
+            settlement_ts,
+            pnl_delta: expected.total_pnl,
+            fills: &facts,
+        };
+
+        // 内存已结算：只做持久化身份复核，不重复内存提交 / report_pnl。
+        if already_settled {
+            return match repo.verify_already_applied(&request).await {
+                Ok(_) => Ok(SettlementOutcome {
+                    settled_count: expected.fills.len(),
+                    pnl_delta: expected.total_pnl,
+                    already_applied: true,
+                }),
+                Err(e) => {
+                    let detail = format!("AlreadyApplied 复核失败（成交集合不可证明一致）: {e}");
+                    tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                    self.halt_persisted(&detail).await;
+                    Err(SettlementError::Conflict(detail))
+                }
+            };
+        }
+
+        match repo.commit_settlement(&request).await {
+            Ok(CommitOutcome::Applied { .. }) => {
+                let (settled, pnl_delta) =
+                    self.commit_memory_or_halt(&expected, settlement_ts).await?;
+                self.report_settlement_pnl(token_id, settlement_ts, settled, pnl_delta, now)
+                    .await;
+                Ok(SettlementOutcome {
+                    settled_count: settled,
+                    pnl_delta,
+                    already_applied: false,
+                })
+            }
+            Ok(CommitOutcome::AlreadyApplied { pnl_delta: db_pnl }) => {
+                // DB 已 ACCOUNTED（例如 COMMIT 后崩溃）：补齐内存，但不重复 report_pnl。
+                let (settled, _) = self.commit_memory_or_halt(&expected, settlement_ts).await?;
+                Ok(SettlementOutcome {
+                    settled_count: settled,
+                    pnl_delta: db_pnl,
+                    already_applied: true,
+                })
+            }
+            Err(SettlementRepoError::Ambiguous(msg)) => {
+                match repo.query_state(&account_id, &sid).await {
+                    Ok(SettlementStatus::Accounted { pnl_delta: db_pnl }) => {
+                        let (settled, _) =
+                            self.commit_memory_or_halt(&expected, settlement_ts).await?;
+                        Ok(SettlementOutcome {
+                            settled_count: settled,
+                            pnl_delta: db_pnl.parse().unwrap_or(expected.total_pnl),
+                            already_applied: true,
+                        })
+                    }
+                    Ok(SettlementStatus::Pending) | Ok(SettlementStatus::Retryable) => {
+                        let detail = format!(
+                            "COMMIT 结果不确定且持久状态为 PENDING/RETRYABLE（不得视为成功）: {msg}"
+                        );
+                        let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
+                        self.halt_persisted(&detail).await;
+                        Err(SettlementError::Persistence {
+                            retryable: true,
+                            detail,
+                        })
+                    }
+                    Ok(SettlementStatus::Failed) => {
+                        let detail = format!(
+                            "COMMIT 结果不确定且持久结算已 FAILED（需人工处置，禁止自动重试）: {msg}"
+                        );
+                        self.halt_persisted(&detail).await;
+                        Err(SettlementError::Persistence {
+                            retryable: false,
+                            detail,
+                        })
+                    }
+                    Ok(SettlementStatus::Missing) => {
+                        let detail = format!(
+                            "COMMIT 结果不确定且未找到持久结算记录（事务未提交，可安全重试）: {msg}"
+                        );
+                        let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
+                        self.halt_persisted(&detail).await;
+                        Err(SettlementError::Persistence {
+                            retryable: true,
+                            detail,
+                        })
+                    }
+                    Err(e) => {
+                        let detail = format!("COMMIT 不确定且无法查询权威状态: {msg}; query: {e}");
+                        self.halt_persisted(&detail).await;
+                        Err(SettlementError::Uncertain(detail))
+                    }
+                }
+            }
+            Err(SettlementRepoError::Conflict { reason, .. }) => {
+                let detail = format!("结算内容冲突 settlement_id={sid}: {reason}");
+                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Conflict(detail))
+            }
+            Err(SettlementRepoError::FillIdentity { trade_id, reason }) => {
+                let detail = format!("成交身份不完整 trade_id={trade_id}: {reason}");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::UnresolvedFillIdentity(detail))
+            }
+            Err(e @ SettlementRepoError::Invalid(_)) => {
+                Err(SettlementError::InvalidInput(e.to_string()))
+            }
+            Err(e) => {
+                let retryable = matches!(
+                    e,
+                    SettlementRepoError::Unavailable(_) | SettlementRepoError::Db(_)
+                );
+                let detail = e.to_string();
+                let _ = repo.mark_retryable(&account_id, &sid, &detail, None).await;
+                tracing::error!("apply_settlement: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                Err(SettlementError::Persistence { retryable, detail })
+            }
+        }
     }
 
     /// P1-006：异步成交同步。
@@ -601,12 +1124,111 @@ impl ExecutionServiceImpl {
             }
         };
 
-        // P0-015：fill 幂等——同一 trade_id 只处理一次（防双路/重复轮询重复记账）
-        if !self.fill_ledger.claim_trade(&trade.trade_id) {
-            tracing::debug!("on_market_trade: trade_id={} 已处理，跳过", trade.trade_id);
+        // P0-02：production 下未挂载 WAL 时不得处理任何成交（否则崩溃即丢事实）。
+        if self.require_fill_wal && self.fill_wal.is_none() {
+            let detail = "production 要求 FillWal 已挂载，但当前未挂载（拒绝成交处理）".to_string();
+            tracing::error!("on_market_trade: {detail}");
+            self.halt_persisted(&detail).await;
+            return;
+        }
+
+        // FR-001：空 trade_id 无法建立成交身份 → fail-closed（禁止回退 order_id 或去重）。
+        if trade.trade_id.trim().is_empty() {
+            let detail = format!("成交事件缺少 trade_id（order_id={}）", trade.order_id);
+            tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
+            self.halt_persisted(&detail).await;
             return;
         }
 
+        // A2 / P1-01：WAL 与 FillLedger 共用同一规范化成交事实。
+        // `filled_at`：优先交易所时间；缺失时沿用已登记值（跨秒重复轮询不误判）。
+        let filled_at = if trade.timestamp > 0 {
+            trade.timestamp
+        } else {
+            self.fill_ledger
+                .existing_filled_at(&trade.trade_id)
+                .unwrap_or_else(now_secs)
+        };
+        let account_id = if self.wallet_address.trim().is_empty() {
+            "default".to_string()
+        } else {
+            self.wallet_address.to_lowercase()
+        };
+        let existing_order = self.order_store.get_by_exchange_order_id(&trade.order_id);
+        let client_order_id = existing_order.as_ref().map(|s| s.client_order_id.clone());
+        // MT-P3-02-01：方向只能来自下单时持久化的权威值；缺失保持 None（禁止默认值）。
+        let direction = existing_order.as_ref().and_then(|s| s.direction.clone());
+        // 限价优先取订单簿；未知时回退成交价（仅作滑点基准，不伪造订单限价）。
+        let limit_price = existing_order
+            .as_ref()
+            .map(|s| s.limit_price)
+            .filter(|&p| p > 0.0)
+            .unwrap_or(trade.price);
+        let fact = FillFact {
+            account_id,
+            trade_id: trade.trade_id.clone(),
+            exchange_order_id: trade.order_id.clone(),
+            client_order_id,
+            direction,
+            token_id: trade.token_id.clone(),
+            side: trade.side.clone(),
+            limit_price,
+            filled_price: trade.price,
+            size: trade.size,
+            fee: 0.0,
+            fee_rate_bps: None,
+            filled_at,
+        };
+        let rec = FillRecord::from_fact(&fact);
+        // P1-01：WAL 是成交事实的耐久权威。必须先完成 append/幂等判定，再更新内存。
+        // WAL 内部对同 `(account_id, trade_id)` 做完整身份比较：
+        //   同事实 → Duplicate（不追加）；异事实 → Conflict（fail-closed）。
+        if let Some(wal) = self.fill_wal.as_ref() {
+            match wal.append_fill(&fact) {
+                Ok(_) => {}
+                Err(e @ WalAppendError::Conflict(_)) => {
+                    let detail = format!(
+                        "WAL 成交身份冲突 trade_id={} order_id={}: {e}",
+                        trade.trade_id, trade.order_id
+                    );
+                    tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
+                    self.halt_persisted(&detail).await;
+                    return;
+                }
+                Err(e) => {
+                    tracing::error!(
+                        "on_market_trade: FillWal append/fsync 失败（FAIL-CLOSED 停新单，内存未入账）trade_id={} order_id={}: {e}",
+                        trade.trade_id,
+                        trade.order_id
+                    );
+                    self.trading_gate.halt(format!(
+                        "FillWal 耐久写入失败 trade_id={}: {e}",
+                        trade.trade_id
+                    ));
+                    return;
+                }
+            }
+        }
+
+        // P0-015 / FR-001/003/004：原子入账（去重 + 明细 + 订单聚合同一把锁）。
+        // 与前面只读判重之间仍可能并发，record() 负责最终裁决。
+        match self.fill_ledger.record(rec) {
+            Ok(RecordOutcome::Inserted) => {}
+            Ok(RecordOutcome::Duplicate) => {
+                tracing::debug!("on_market_trade: trade_id={} 已处理，跳过", trade.trade_id);
+                return;
+            }
+            Err(e) => {
+                let detail = format!(
+                    "成交入账失败 trade_id={} order_id={}: {e}",
+                    trade.trade_id, trade.order_id
+                );
+                tracing::error!("on_market_trade: {detail}（FAIL-CLOSED）");
+                self.halt_persisted(&detail).await;
+                return;
+            }
+        }
+
         let notional = trade.price * trade.size;
 
         // B1 / P1-008：在适配层解析订单身份与限价，算出**订单级**预留释放额。
@@ -655,19 +1277,7 @@ impl ExecutionServiceImpl {
             }
         }
 
-        // 3. FillLedger 成交账簿
-        if !trade.order_id.is_empty() {
-            let mut rec = FillRecord::new(
-                trade.order_id.clone(),
-                trade.token_id.clone(),
-                trade.side.clone(),
-                trade.price,
-                trade.size,
-            );
-            rec.trade_id = trade.trade_id.clone(); // P0-015：fill 级 identity
-            rec.mark_filled(trade.price, 0.0);
-            self.fill_ledger.record(rec);
-        }
+        // 3. FillLedger 已在入口处原子入账（见上）；此处不再重复写入。
 
         // 4. OrderStore 订单状态（P0-016：trade.order_id 是交易所订单 ID，
         //    需按 exchange_order_id 反查，而非 client_order_id；
@@ -684,10 +1294,11 @@ impl ExecutionServiceImpl {
     /// - `MarkOrderNonFilled` → 标记 cancelled（终态，清除 pending）
     /// - `RebuildPosition` → 以远端为权威重建 risk_state 与 RiskEngine 仓位
     ///
-    /// 返回应用的恢复动作数量。
-    pub async fn apply_recovery(&self, plan: &RecoveryPlan) -> usize {
+    /// 返回逐项结果（P2-07），不再只返回动作数量。
+    pub async fn apply_recovery(&self, plan: &RecoveryPlan) -> RecoveryApplyReport {
+        let mut report = RecoveryApplyReport::default();
         for action in &plan.actions {
-            match action {
+            let outcome = match action {
                 RecoveryAction::MarkOrderFilled {
                     order_id,
                     token_id,
@@ -697,34 +1308,86 @@ impl ExecutionServiceImpl {
                     trade_id,
                 } => {
                     if trade_id.trim().is_empty() {
-                        tracing::warn!(
-                            "apply_recovery: 拒绝缺少 trade_id 的成交恢复 order_id={}",
-                            order_id
-                        );
-                        continue;
+                        RecoveryItemOutcome::Skipped("missing trade_id".into())
+                    } else {
+                        // P0-02：准确区分 Duplicate / Conflict / Applied。
+                        let account_id = if self.wallet_address.trim().is_empty() {
+                            "default".to_string()
+                        } else {
+                            self.wallet_address.to_lowercase()
+                        };
+                        let existing = self.order_store.get_by_exchange_order_id(order_id);
+                        let filled_at = self
+                            .fill_ledger
+                            .existing_filled_at(trade_id)
+                            .unwrap_or_else(now_secs);
+                        let fact = FillFact {
+                            account_id,
+                            trade_id: trade_id.clone(),
+                            exchange_order_id: order_id.clone(),
+                            client_order_id: existing.as_ref().map(|s| s.client_order_id.clone()),
+                            direction: existing.as_ref().and_then(|s| s.direction.clone()),
+                            token_id: token_id.clone(),
+                            side: side.clone(),
+                            limit_price: existing
+                                .as_ref()
+                                .map(|s| s.limit_price)
+                                .filter(|p| *p > 0.0)
+                                .unwrap_or(*price),
+                            filled_price: *price,
+                            size: *size,
+                            fee: 0.0,
+                            fee_rate_bps: None,
+                            filled_at,
+                        };
+                        let rec = FillRecord::from_fact(&fact);
+                        match self.fill_ledger.known_trade_matches(&rec) {
+                            Some(true) => RecoveryItemOutcome::Skipped("duplicate trade_id".into()),
+                            Some(false) => {
+                                let detail =
+                                    format!("恢复成交身份冲突 trade_id={trade_id}（同 id 异事实）");
+                                tracing::error!("apply_recovery: {detail}（FAIL-CLOSED）");
+                                self.halt_persisted(&detail).await;
+                                RecoveryItemOutcome::Failed(detail)
+                            }
+                            None => {
+                                let trade = TradeEvent {
+                                    token_id: token_id.clone(),
+                                    trade_id: trade_id.clone(),
+                                    order_id: order_id.clone(),
+                                    side: side.clone(),
+                                    price: *price,
+                                    size: *size,
+                                    timestamp: 0,
+                                    taker_order_id: order_id.clone(),
+                                    maker_order_id: String::new(),
+                                    trader_side: "TAKER".to_string(),
+                                    owner: String::new(),
+                                    status: "MATCHED".to_string(),
+                                };
+                                self.on_market_trade(&trade).await;
+                                if self.fill_ledger.has_trade(trade_id) {
+                                    RecoveryItemOutcome::Applied
+                                } else {
+                                    RecoveryItemOutcome::Failed(
+                                        "trade 未被 FillLedger 接收（Halt/错误）".into(),
+                                    )
+                                }
+                            }
+                        }
                     }
-
-                    let trade = TradeEvent {
-                        token_id: token_id.clone(),
-                        trade_id: trade_id.clone(),
-                        order_id: order_id.clone(),
-                        side: side.clone(),
-                        price: *price,
-                        size: *size,
-                        timestamp: 0,
-                        taker_order_id: order_id.clone(),
-                        maker_order_id: String::new(),
-                        trader_side: "TAKER".to_string(),
-                        owner: String::new(),
-                        status: "MATCHED".to_string(),
-                    };
-                    self.on_market_trade(&trade).await;
                 }
                 RecoveryAction::MarkOrderNonFilled { order_id } => {
-                    // P0-016 / G4：order_id 是交易所订单 ID；单写锁内原子取消
-                    //（终态保护，不覆盖并发成交）。
-                    self.order_store
-                        .mark_cancelled_by_exchange_order_id(order_id);
+                    // P0-016 / G4：order_id 是交易所订单 ID；单写锁内原子取消（终态保护）。
+                    if self
+                        .order_store
+                        .mark_cancelled_by_exchange_order_id(order_id)
+                        .is_some()
+                    {
+                        RecoveryItemOutcome::Applied
+                    } else {
+                        RecoveryItemOutcome::Skipped("order not found or terminal".into())
+                    }
                 }
                 RecoveryAction::RebuildPosition {
                     token_id,
@@ -742,10 +1405,12 @@ impl ExecutionServiceImpl {
                     if let Some(re) = self.risk_engine.as_ref() {
                         re.sync_position(token_id, *qty, *notional);
                     }
+                    RecoveryItemOutcome::Applied
                 }
-            }
+            };
+            report.push(outcome);
         }
-        plan.actions.len()
+        report
     }
 
     /// G1-003 / P0-RISK-003：获取当前 gas 价（gwei）供风控预检。
@@ -895,7 +1560,7 @@ impl ExecutionServiceImpl {
 ///
 /// 只处理 `MarketEvent::Trade`，其余变体（OrderBookUpdate / OrderStateChange /
 /// Settlement）当前阶段静默忽略，不误跑 `on_market_trade`。
-/// trade_id 幂等由下层 `on_market_trade`（`FillLedger::claim_trade`）单点负责，
+/// trade_id 幂等由下层 `on_market_trade`（`FillLedger::record`）单点负责，
 /// 本层不重复做。
 pub async fn consume_trade_events(
     service: Arc<ExecutionServiceImpl>,
@@ -909,9 +1574,28 @@ pub async fn consume_trade_events(
             // M1 / P0-RISK-001：结算事件接入进程内受控闭环
             //（apply_settlement 内部 FAIL-CLOSED + 同 UTC 日校验 + 进程内幂等）
             Ok(MarketEvent::Settlement(evt)) => {
-                service
-                    .apply_settlement(&evt.token_id, evt.outcome, evt.settled_at)
-                    .await;
+                match service
+                    .apply_settlement_with_id(
+                        &evt.token_id,
+                        evt.outcome,
+                        evt.settled_at,
+                        evt.settlement_id.as_deref(),
+                    )
+                    .await
+                {
+                    Ok(out) => tracing::info!(
+                        "settlement 已处理 token={} settled={} pnl={:.4} already_applied={}",
+                        evt.token_id,
+                        out.settled_count,
+                        out.pnl_delta,
+                        out.already_applied
+                    ),
+                    Err(e) => tracing::error!(
+                        "settlement 处理失败 token={} settlement_id={:?}: {e}",
+                        evt.token_id,
+                        evt.settlement_id
+                    ),
+                }
             }
             // 其他非 Trade 事件：当前阶段不处理
             Ok(_other) => {}
@@ -948,6 +1632,9 @@ impl pb::execution_service_server::ExecutionService for ExecutionServiceImpl {
 
         // 方向转换（提前到幂等检查之前，供原子占位使用）
         let side = direction_to_side(order.direction)?;
+        // MT-P3-02-01：权威方向（BUY_YES / BUY_NO）与 Side 分离保存；未知方向 fail-closed
+        let db_direction =
+            direction_to_db_direction(order.direction).map_err(Status::invalid_argument)?;
 
         // ★ P0-004 幂等：原子 claim_or_retry 占位，并发下只允许一个请求下单；
         // 可重试终态（Rejected/Expired/Cancelled）会被重置并重新下单。
@@ -973,6 +1660,30 @@ impl pb::execution_service_server::ExecutionService for ExecutionServiceImpl {
                 }
             }
 
+        // MT-P3-02-01：在下单时持久化权威方向；写入失败一律 fail-closed 拒绝下单，
+        // 绝不使用默认方向继续执行。
+        if !order.order_id.is_empty() {
+            if let Err(e) = self.order_store.set_direction(&order.order_id, db_direction) {
+                tracing::error!(
+                    "订单方向持久化失败，FAIL-CLOSED 拒绝下单 order_id={} direction={}: {e}",
+                    order.order_id,
+                    db_direction
+                );
+                self.order_store.mark_rejected(&order.order_id);
+                return Ok(Response::new(pb::OrderResult {
+                    order_id: order.order_id.clone(),
+                    success: false,
+                    exchange_order_id: String::new(),
+                    error_message: format!("订单方向持久化失败，禁止下单: {e}"),
+                    timestamp: Utc::now().to_rfc3339(),
+                    filled_price: 0.0,
+                    filled_size: 0.0,
+                    status: pb::ExecutionStatus::Rejected as i32,
+                    ..Default::default()
+                }));
+            }
+        }
+
         // G4 / P1-RISK-006：记录下单价，供取消时按 remaining×price 释放预留。
         if !order.order_id.is_empty() {
             self.order_store
@@ -1019,8 +1730,19 @@ impl pb::execution_service_server::ExecutionService for ExecutionServiceImpl {
                 order.target_price,
                 order.quantity,
             );
+            // FR-001：纸面成交使用确定性身份（每单一次），避免空 trade_id 回退。
+            rec.trade_id = format!("paper_{}", order.order_id);
             rec.mark_filled(order.target_price, 0.0);
-            self.fill_ledger.record(rec);
+            match self.fill_ledger.record(rec) {
+                Ok(RecordOutcome::Inserted) | Ok(RecordOutcome::Duplicate) => {}
+                Err(e) => {
+                    let detail =
+                        format!("[PAPER] 纸面成交入账失败 order_id={}: {e}", order.order_id);
+                    tracing::error!("{detail}");
+                    self.halt_persisted(&detail).await;
+                    return Err(Status::failed_precondition(detail));
+                }
+            }
 
             return Ok(Response::new(pb::OrderResult {
                 order_id: order.order_id.clone(),
@@ -2053,6 +2775,7 @@ mod tests {
             outcome: 1.0,
             settled_at: 0,
             uma_proposal: false,
+            settlement_id: None,
         }));
 
         tokio::time::sleep(std::time::Duration::from_millis(150)).await;
@@ -2210,8 +2933,8 @@ mod tests {
             unresolved_orders: Vec::new(),
         };
 
-        let applied = service.apply_recovery(&plan).await;
-        assert_eq!(applied, 2);
+        let report = service.apply_recovery(&plan).await;
+        assert_eq!(report.applied, 2);
 
         // 非成交订单 → cancelled，退出 pending
         assert_eq!(
@@ -2337,8 +3060,8 @@ mod tests {
             unresolved_orders: Vec::new(),
         };
 
-        let applied = service.apply_recovery(&plan).await;
-        assert_eq!(applied, 1);
+        let report = service.apply_recovery(&plan).await;
+        assert_eq!(report.applied, 1);
 
         // FillLedger 记 1 条
         assert_eq!(service.fill_ledger().list().len(), 1);
@@ -2385,7 +3108,9 @@ mod tests {
                 unresolved_orders: Vec::new(),
             };
 
-            service.apply_recovery(&plan).await;
+            let report = service.apply_recovery(&plan).await;
+            assert_eq!(report.skipped, 1, "空 trade_id 必须跳过并记录");
+            assert_eq!(report.failed, 0);
 
             assert!(
                 service.fill_ledger().list().is_empty(),
@@ -2408,6 +3133,65 @@ mod tests {
         }
     }
 
+    /// P0-02：恢复动作必须准确区分 conflict（Failed + Halt）与 duplicate（Skipped）。
+    #[tokio::test]
+    async fn test_recovery_report_distinguishes_conflict() {
+        use crate::fast::state_sync::{RecoveryAction, RecoveryPlan};
+        use crate::fast::trading_gate::TradingGateState;
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
+        service.order_store.create(
+            "client-rc".to_string(),
+            "tok-rc".to_string(),
+            "BUY".to_string(),
+            10.0,
+        );
+        if let Some(mut st) = service.order_store.get("client-rc") {
+            st.mark_submitted("exchange-rc".to_string());
+            st.mark_live();
+            service.order_store.upsert(st);
+        }
+
+        let mut rec = FillRecord::new(
+            "exchange-rc".to_string(),
+            "tok-rc".to_string(),
+            "BUY".to_string(),
+            0.5,
+            10.0,
+        );
+        rec.trade_id = "tr-rc".to_string();
+        rec.client_order_id = Some("client-rc".to_string());
+        rec.direction = Some("BUY_YES".to_string());
+        rec.mark_filled(0.5, 0.0);
+        service.fill_ledger().record(rec).unwrap();
+
+        let plan = RecoveryPlan {
+            actions: vec![RecoveryAction::MarkOrderFilled {
+                order_id: "exchange-rc".to_string(),
+                token_id: "tok-rc".to_string(),
+                side: "BUY".to_string(),
+                price: 0.9,
+                size: 10.0,
+                trade_id: "tr-rc".to_string(),
+            }],
+            unresolved_orders: Vec::new(),
+        };
+
+        let report = service.apply_recovery(&plan).await;
+        assert_eq!(report.failed, 1, "同 trade_id 异事实必须 Failed");
+        assert_eq!(report.applied, 0);
+        assert_eq!(report.skipped, 0);
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+
+        let fills = service.fill_ledger().list();
+        assert_eq!(fills.len(), 1);
+        assert!(
+            (fills[0].filled_price - 0.5).abs() < 1e-12,
+            "不得覆盖原成交"
+        );
+    }
+
     /// G1-003：eth_gasPrice 十六进制 Wei → gwei 解析（向下取整）。
     #[test]
     fn test_parse_gas_price_hex_to_gwei() {
@@ -3094,10 +3878,15 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
-        let (settled, pnl) = service.apply_settlement("t-m1", 0.0, now_secs()).await;
-        assert_eq!(settled, 1);
+        let out = service
+            .apply_settlement("t-m1", 0.0, now_secs())
+            .await
+            .unwrap();
+        let settled = out.settled_count;
+        let pnl = out.pnl_delta;
+        assert_eq!(settled, 1);
         assert!(
             (pnl + 5.0).abs() < 1e-9,
             "权威 pnl_delta 应为 -5.0，实际 {}",
@@ -3164,10 +3953,15 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let yesterday = now_secs() - 86400;
-        let (settled, pnl) = service.apply_settlement("t-late", 0.0, yesterday).await;
+        let out = service
+            .apply_settlement("t-late", 0.0, yesterday)
+            .await
+            .unwrap();
+        let settled = out.settled_count;
+        let pnl = out.pnl_delta;
         assert_eq!(settled, 1, "fill 应正常结算（记账层）");
         assert!((pnl + 5.0).abs() < 1e-9);
 
@@ -3212,15 +4006,21 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let today = now_secs();
-        let first = service.apply_settlement("t-idem", 1.0, today).await;
-        assert_eq!(first.0, 1);
-        assert!((first.1 - 5.0).abs() < 1e-9);
+        let first = service
+            .apply_settlement("t-idem", 1.0, today)
+            .await
+            .unwrap();
+        assert_eq!(first.settled_count, 1);
+        assert!((first.pnl_delta - 5.0).abs() < 1e-9);
 
-        let second = service.apply_settlement("t-idem", 1.0, today).await;
-        assert_eq!(second, (0, 0.0), "重复结算必须幂等返回 (0, 0.0)");
+        let second = service
+            .apply_settlement("t-idem", 1.0, today)
+            .await
+            .unwrap();
+        assert_eq!(second, SettlementOutcome::noop(), "重复结算必须幂等 no-op");
 
         let engine = service.risk_engine.as_ref().unwrap();
         assert!(
@@ -3248,24 +4048,33 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let today = now_secs();
         for (outcome, ts) in [
-            (1.5, today),        // outcome 超上界
-            (-0.1, today),       // outcome 超下界
-            (f64::NAN, today),   // NaN
-            (0.5, 0),            // settlement_ts == 0
-            (0.5, today + 7200), // 未来异常时间戳
+            (f64::NAN, today),          // NaN
+            (f64::INFINITY, today),     // +Inf
+            (f64::NEG_INFINITY, today), // -Inf
+            (-0.1, today),              // outcome < 0
+            (1.5, today),               // outcome > 1
+            (0.5, 0),                   // settlement_ts == 0
+            (0.5, today + 7200),        // 超过 now + 3600s 容差
         ] {
             let r = service.apply_settlement("t-bad", outcome, ts).await;
-            assert_eq!(
-                r,
-                (0, 0.0),
-                "非法输入必须 FAIL-CLOSED 返回 (0, 0.0): outcome={} ts={}",
+            assert!(
+                matches!(r, Err(SettlementError::InvalidInput(_))),
+                "非法输入必须 FAIL-CLOSED 返回 InvalidInput: outcome={} ts={}",
                 outcome,
                 ts
             );
+
+            // 每种非法输入后都确认未产生部分账本/PnL变更或日亏熔断。
+            let fill = service.fill_ledger().get("o-bad").unwrap();
+            assert_eq!(fill.status, FillStatus::Filled);
+            assert!(fill.pnl.is_none());
+            let engine = service.risk_engine.as_ref().unwrap();
+            assert_eq!(engine.daily_pnl(), 0.0);
+            assert_eq!(engine.daily_breach_level(), BreachLevel::Normal);
         }
 
         // 风控状态未被污染
@@ -3306,7 +4115,7 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let (tx, rx) = broadcast::channel(8);
         let svc = Arc::new(service.clone());
@@ -3315,6 +4124,7 @@ mod tests {
             outcome: 0.0,
             settled_at: crate::fast::fill_records::now_secs(),
             uma_proposal: false,
+            settlement_id: None,
         }))
         .unwrap();
         drop(tx);
@@ -3419,13 +4229,16 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         // 注入 now = i64::MAX → utc_day_of(now) 转换失败；
         // settlement_ts=100 通过入口校验（非 0、非未来）。
-        let (settled, pnl) = service
-            .apply_settlement_at("t-conv", 0.0, 100, i64::MAX as u64)
-            .await;
+        let out = service
+            .apply_settlement_at("t-conv", 0.0, 100, i64::MAX as u64, None)
+            .await
+            .unwrap();
+        let settled = out.settled_count;
+        let pnl = out.pnl_delta;
         assert_eq!(settled, 1, "结算事实必须入账，不因风控失败丢弃");
         assert!((pnl + 5.0).abs() < 1e-9);
 
@@ -3518,15 +4331,18 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         // now = 2026-01-01 23:50:00；settlement_ts = 2026-01-02 00:00:10
         // （now+610s ≤ now+3600 容差 → 通过入口；但属未来 UTC 日 → Err，非历史迟到）
         let now = MIDNIGHT_2026 - 600;
         let future_ts = MIDNIGHT_2026 + 10;
-        let (settled, pnl) = service
-            .apply_settlement_at("t-fut", 0.0, future_ts, now)
-            .await;
+        let out = service
+            .apply_settlement_at("t-fut", 0.0, future_ts, now, None)
+            .await
+            .unwrap();
+        let settled = out.settled_count;
+        let pnl = out.pnl_delta;
         assert_eq!(settled, 1, "结算事实必须入账（记账层不因异常日丢弃）");
         assert!((pnl + 5.0).abs() < 1e-9);
 
@@ -3566,10 +4382,12 @@ mod tests {
     // Phase 1 / P0-RISK-004：唯一结算入口（生产链路内存闭环）
     // ========================================================================
 
-    /// Phase 1（关键）：完整生产链路内存闭环——
-    /// `MarketEventPoller::mark_settled(权威 settled_at) → 广播 →
+    /// Phase 1（关键）：**内存消费链路**闭环——
+    /// `MarketEventPoller::mark_settled(调用方提供 settled_at) → 广播 →
     /// consume_trade_events → apply_settlement（唯一入口）→ FillLedger 结算 +
     /// RiskEngine::report_pnl + 投影 → TradingGate Halt 实际拒单`。
+    /// 本测试**不覆盖**真实外部权威结算源接入、PostgreSQL 持久化事务、COMMIT 后崩溃恢复
+    /// 或跨重启幂等；它也不验证传入时间戳的来源是否权威。
     #[tokio::test]
     async fn test_phase1_mark_settled_end_to_end_unique_entry() {
         use crate::fast::fill_records::{now_secs, FillRecord, FillStatus};
@@ -3596,21 +4414,23 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         // 生产者（Poller，纯事件）与唯一消费者接线
         let poller = MarketEventPoller::new("https://example.com");
         let rx = poller.subscribe();
         let svc = Arc::new(service);
 
-        // 生产者广播结算事件（权威 settled_at = 今日，非 now_secs 伪造于生产者内）
-        let authoritative_ts = now_secs();
-        poller.mark_settled("t-p1", 0.0, authoritative_ts);
+        // 测试调用方提供本次内存测试使用的 settled_at；不验证生产来源是否权威。
+        let supplied_settled_at = now_secs();
+        assert!(poller
+            .mark_settled("t-p1", 0.0, supplied_settled_at)
+            .is_ok());
         drop(poller); // 关闭广播发送端 → 消费者处理完缓冲事件后退出
 
         consume_trade_events(svc.clone(), rx).await;
 
-        // FillLedger 结算事实 + 权威 settled_at
+        // FillLedger 结算事实 + 原样记录的测试输入 settled_at。
         let f = svc
             .fill_ledger()
             .list()
@@ -3622,7 +4442,7 @@ mod tests {
             FillStatus::Settled,
             "事件必须经唯一入口落到 FillLedger"
         );
-        assert_eq!(f.settled_at, Some(authoritative_ts));
+        assert_eq!(f.settled_at, Some(supplied_settled_at));
         assert!((f.pnl.unwrap() + 5.0).abs() < 1e-9);
 
         // RiskEngine 投影
@@ -3671,7 +4491,7 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let (tx, rx) = broadcast::channel(8);
         let svc = Arc::new(service);
@@ -3681,6 +4501,7 @@ mod tests {
             outcome: 1.0,
             settled_at: ts,
             uma_proposal: false,
+            settlement_id: None,
         };
         tx.send(MarketEvent::Settlement(mk())).unwrap();
         tx.send(MarketEvent::Settlement(mk())).unwrap(); // 重复事件
@@ -3723,7 +4544,7 @@ mod tests {
             10.0,
         );
         rec.mark_filled(0.5, 0.0);
-        service.fill_ledger().record(rec);
+        record_test_fill(&service, rec);
 
         let (tx, rx) = broadcast::channel(8);
         let svc = Arc::new(service);
@@ -3733,6 +4554,7 @@ mod tests {
                 outcome,
                 settled_at: ts,
                 uma_proposal: false,
+                settlement_id: None,
             }))
             .unwrap();
         }
@@ -3755,4 +4577,631 @@ mod tests {
             "非法事件不应误触 halt"
         );
     }
+
+    // ========================================================================
+    // Phase 3 第二阶段（MT-P3-01）：Fill WAL 先写后改内存 + 冷启动无 pending 恢复
+    // ========================================================================
+
+    #[tokio::test]
+    async fn test_stage2_fill_wal_ordering_and_restart_replay() {
+        use crate::fast::fill_wal::{replay_and_validate, FillWal, SyncPolicy};
+        use crate::fast::trading_gate::TradingGateState;
+
+        let dir = tempfile::tempdir().unwrap();
+        let wal_path = dir.path().join("stage2_fills.wal");
+        let wal = Arc::new(FillWal::open(&wal_path).unwrap());
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
+        service.set_fill_wal(wal.clone());
+
+        let trade = TradeEvent {
+            token_id: "tok-wal".to_string(),
+            trade_id: "tr-wal-1".to_string(),
+            order_id: "ex-ord-1".to_string(),
+            side: "BUY".to_string(),
+            price: 0.40,
+            size: 25.0,
+            timestamp: 1_700_000_200,
+            taker_order_id: "ex-ord-1".to_string(),
+            maker_order_id: String::new(),
+            trader_side: "TAKER".to_string(),
+            owner: String::new(),
+            status: "MATCHED".to_string(),
+        };
+
+        // 1) 注入单次 fsync 失败 → 不得污染内存 FillLedger、不得消耗幂等位，且触发 Halt
+        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
+        service.on_market_trade(&trade).await;
+        assert!(
+            service.fill_ledger().list().is_empty(),
+            "fsync 失败时不得将成交写入内存 FillLedger"
+        );
+        assert!(!service.fill_ledger().has_trade("tr-wal-1"));
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+
+        // 2) 重试同一笔成交（此时 fsync 恢复正常）→ 先落盘 WAL 再写入内存 FillLedger
+        service.on_market_trade(&trade).await;
+        assert_eq!(service.fill_ledger().list().len(), 1);
+        assert!(service.fill_ledger().has_trade("tr-wal-1"));
+
+        // 3) 模拟进程冷启动（全新 FillLedger、无本地 pending orders）：从 WAL 独立恢复逐笔 Fill
+        let rep = replay_and_validate(&wal_path).unwrap();
+        assert_eq!(rep.facts.len(), 1);
+        let recovered_ledger = FillLedger::new();
+        let applied = recovered_ledger.rebuild_from_wal_facts(&rep.facts).unwrap();
+        assert_eq!(applied, 1);
+        // 二次重放幂等
+        assert_eq!(
+            recovered_ledger.rebuild_from_wal_facts(&rep.facts).unwrap(),
+            0
+        );
+
+        let preview = recovered_ledger.preview_settlement("tok-wal", 1.0).unwrap();
+        assert_eq!(preview.fills.len(), 1);
+        assert!((preview.total_pnl - 15.0).abs() < 1e-9);
+    }
+
+    // ========================================================================
+    // MT-P3-03：apply_settlement 错误传播 / D1 闭环 / 持久 Halt
+    // ========================================================================
+
+    use crate::fast::settlement_repo::{SettlementRepo, SettlementStatus};
+
+    fn repo_for_tests() -> Option<Arc<SettlementRepo>> {
+        let dsn = crate::fast::pg_test_support::dsn()?;
+        let repo = SettlementRepo::from_conn_str(&dsn, 4).ok()?;
+        Some(Arc::new(repo))
+    }
+
+    /// 测试专用：为缺少 `trade_id` 的成交补齐确定性身份后入账。
+    /// 生产路径**禁止**此回退（`FillLedger::record` 会拒绝空 `trade_id`）。
+    fn record_test_fill(service: &ExecutionServiceImpl, mut rec: FillRecord) {
+        if rec.trade_id.trim().is_empty() {
+            rec.trade_id = format!("tr-{}", rec.order_id);
+        }
+        service.fill_ledger().record(rec).expect("测试成交入账失败");
+    }
+
+    fn seed_d1_fill(service: &ExecutionServiceImpl) {
+        let mut st =
+            service
+                .order_store
+                .create("cli-svc".into(), "tok-svc".into(), "BUY".into(), 10.0);
+        st.mark_submitted("ex-svc".into());
+        service.order_store.upsert(st);
+        service
+            .order_store
+            .set_direction("cli-svc", "BUY_YES")
+            .unwrap();
+
+        let mut rec = FillRecord::new("ex-svc".into(), "tok-svc".into(), "BUY".into(), 0.5, 10.0);
+        rec.trade_id = "tr-svc".into();
+        rec.mark_filled(0.5, 0.0);
+        record_test_fill(service, rec);
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_invalid_input_returns_err_without_halt() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        let err = service
+            .apply_settlement("t-bad", f64::NAN, now_secs())
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementError::InvalidInput(_)), "{err}");
+        assert_eq!(
+            service.trading_gate.state(),
+            TradingGateState::Ready,
+            "非法输入不应触发 Halt"
+        );
+
+        let err = service.apply_settlement("t-bad", 0.5, 0).await.unwrap_err();
+        assert!(matches!(err, SettlementError::InvalidInput(_)));
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_legacy_in_memory_path_still_works() {
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
+
+        let mut rec = FillRecord::new("o-legacy".into(), "t-legacy".into(), "BUY".into(), 0.5, 2.0);
+        rec.mark_filled(0.5, 0.0);
+        record_test_fill(&service, rec);
+
+        let out = service
+            .apply_settlement("t-legacy", 1.0, now_secs())
+            .await
+            .unwrap();
+        assert_eq!(out.settled_count, 1);
+        assert!((out.pnl_delta - 1.0).abs() < 1e-9);
+        assert!(!out.already_applied);
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_missing_identity_fails_closed_and_persists_halt() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let Some(repo) = repo_for_tests() else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = "acct-svc-missing-id".into();
+        service.set_settlement_repo(repo.clone());
+        service.trading_gate.set_state(TradingGateState::Ready);
+        seed_d1_fill(&service);
+
+        let err = service
+            .apply_settlement("tok-svc", 1.0, now_secs())
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementError::IdentityUnavailable(_)),
+            "{err}"
+        );
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+
+        let st = repo.load_gate_state("acct-svc-missing-id").await.unwrap();
+        assert!(st.expect("gate state").halted, "Halt 必须持久化");
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_unresolved_direction_fails_closed() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let Some(repo) = repo_for_tests() else { return };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = "acct-svc-nodir".into();
+        service.set_settlement_repo(repo.clone());
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        // 只有 fill，没有订单方向
+        let mut rec = FillRecord::new(
+            "ex-nodir".into(),
+            "tok-nodir".into(),
+            "BUY".into(),
+            0.5,
+            1.0,
+        );
+        rec.trade_id = "tr-nodir".into();
+        rec.mark_filled(0.5, 0.0);
+        record_test_fill(&service, rec);
+
+        let err = service
+            .apply_settlement_with_id("tok-nodir", 1.0, now_secs(), Some("stl-svc-nodir"))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementError::UnresolvedFillIdentity(_)),
+            "{err}"
+        );
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+        assert_eq!(
+            repo.query_state("acct-svc-nodir", "stl-svc-nodir")
+                .await
+                .unwrap(),
+            SettlementStatus::Missing,
+            "身份不完整不得写入 PG"
+        );
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_pg_happy_path_and_idempotent_replay() {
+        use crate::fast::fill_records::FillStatus;
+        use crate::fast::trading_gate::TradingGateState;
+
+        let Some(repo) = repo_for_tests() else { return };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = "acct-svc-happy".into();
+        service.set_settlement_repo(repo.clone());
+        service.set_risk_engine(Arc::new(RiskEngine::new(RiskConfig::default())));
+        service.trading_gate.set_state(TradingGateState::Ready);
+        seed_d1_fill(&service);
+
+        let ts = now_secs();
+        let out = service
+            .apply_settlement_with_id("tok-svc", 0.0, ts, Some("stl-svc-happy"))
+            .await
+            .unwrap();
+        assert_eq!(out.settled_count, 1);
+        assert!((out.pnl_delta + 5.0).abs() < 1e-9);
+        assert!(!out.already_applied);
+
+        let f = service.fill_ledger().get("ex-svc").unwrap();
+        assert_eq!(f.status, FillStatus::Settled, "COMMIT 后内存才提交");
+
+        assert_eq!(
+            repo.query_state("acct-svc-happy", "stl-svc-happy")
+                .await
+                .unwrap(),
+            SettlementStatus::Accounted {
+                pnl_delta: "-5.000000".into()
+            }
+        );
+
+        // 重放同一结算：幂等，不重复 PnL
+        let again = service
+            .apply_settlement_with_id("tok-svc", 0.0, ts, Some("stl-svc-happy"))
+            .await
+            .unwrap();
+        assert!(again.already_applied, "重放必须 already_applied");
+        let engine = service.risk_engine.as_ref().unwrap();
+        assert!(
+            (engine.daily_pnl() + 5.0).abs() < 1e-9,
+            "重放不得重复累计日 PnL，实际 {}",
+            engine.daily_pnl()
+        );
+        assert_eq!(
+            service.trading_gate.state(),
+            TradingGateState::Ready,
+            "正常结算不应误触 Halt"
+        );
+    }
+
+    #[tokio::test]
+    async fn test_mt_p3_03_pg_unavailable_propagates_and_halts() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let repo = Arc::new(
+            SettlementRepo::from_conn_str(
+                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
+                1,
+            )
+            .unwrap(),
+        );
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = "acct-svc-down".into();
+        service.set_settlement_repo(repo);
+        service.trading_gate.set_state(TradingGateState::Ready);
+        seed_d1_fill(&service);
+
+        let err = service
+            .apply_settlement_with_id("tok-svc", 0.0, now_secs(), Some("stl-svc-down"))
+            .await
+            .unwrap_err();
+        match err {
+            SettlementError::Persistence { retryable, .. } => assert!(retryable),
+            other => panic!("应返回可重试持久化错误，实际: {other}"),
+        }
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+    }
+
+    // ========================================================================
+    // MT-P3 Batch 1：FR-001/003/004 与 SVC-01/02
+    // ========================================================================
+
+    fn trade_event(token: &str, trade_id: &str, order: &str, size: f64) -> TradeEvent {
+        TradeEvent {
+            token_id: token.to_string(),
+            trade_id: trade_id.to_string(),
+            order_id: order.to_string(),
+            side: "BUY".to_string(),
+            price: 0.5,
+            size,
+            timestamp: 0,
+            taker_order_id: order.to_string(),
+            maker_order_id: String::new(),
+            trader_side: "TAKER".to_string(),
+            owner: String::new(),
+            status: "MATCHED".to_string(),
+        }
+    }
+
+    #[tokio::test]
+    async fn test_batch1_empty_trade_id_fails_closed_without_recording() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        service
+            .on_market_trade(&trade_event("tok-empty", "   ", "ord-empty", 1.0))
+            .await;
+
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+        assert_eq!(service.fill_ledger().len(), 0, "空 trade_id 不得入账");
+        assert!(service.fill_ledger().get("ord-empty").is_none());
+    }
+
+    #[tokio::test]
+    async fn test_batch1_duplicate_trade_is_idempotent_for_ledger_and_order() {
+        let service = ExecutionServiceImpl::new_mock();
+        let trade = trade_event("tok-dup-svc", "tr-dup-svc", "ord-dup-svc", 5.0);
+
+        service.on_market_trade(&trade).await;
+        service.on_market_trade(&trade).await;
+
+        assert_eq!(service.fill_ledger().len(), 1);
+        let agg = service.fill_ledger().get("ord-dup-svc").unwrap();
+        assert_eq!(agg.fill_count, 1, "重复成交不得重复累计订单");
+        assert!((agg.total_size - 5.0).abs() < 1e-9);
+    }
+
+    #[tokio::test]
+    async fn test_batch1_conflicting_trade_id_halts_without_overwrite() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        service
+            .on_market_trade(&trade_event(
+                "tok-conf-svc",
+                "tr-conf-svc",
+                "ord-conf-svc",
+                5.0,
+            ))
+            .await;
+
+        let mut changed = trade_event("tok-conf-svc", "tr-conf-svc", "ord-conf-svc", 5.0);
+        changed.price = 0.9;
+        service.on_market_trade(&changed).await;
+
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+        let agg = service.fill_ledger().get("ord-conf-svc").unwrap();
+        assert_eq!(agg.fill_count, 1);
+        assert!(
+            (agg.avg_filled_price - 0.5).abs() < 1e-12,
+            "冲突不得覆盖原成交"
+        );
+    }
+
+    #[tokio::test]
+    async fn test_batch1_memory_commit_failure_halts_and_returns_error() {
+        use crate::fast::fill_records::FillStatus;
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+        seed_d1_fill(&service);
+
+        let preview = service
+            .fill_ledger()
+            .preview_settlement("tok-svc", 1.0)
+            .unwrap();
+        // Preview 之后新增一笔成交 → 内存提交必须拒绝（FR-002/FR-008）。
+        record_test_fill(
+            &service,
+            FillRecord::new("ex-late".into(), "tok-svc".into(), "BUY".into(), 0.5, 1.0),
+        );
+
+        let err = service
+            .commit_memory_or_halt(&preview, 1_700_000_000)
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementError::LedgerCommit(_)), "{err}");
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+        assert_eq!(
+            service.fill_ledger().get("ex-svc").unwrap().status,
+            FillStatus::Filled,
+            "内存提交失败不得部分修改状态"
+        );
+    }
+
+    #[tokio::test]
+    async fn test_batch1_pending_without_pending_fills_is_not_success_noop() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let Some(repo) = repo_for_tests() else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let account = "acct-svc-pending-nofill";
+        let sid = "stl-pending-nofill";
+        let ts: u64 = 1_700_004_000;
+        let ts_dt = Utc.timestamp_opt(ts as i64, 0).single().unwrap();
+        let client = repo.pool().get().await.unwrap();
+        client
+            .execute(
+                "INSERT INTO settlements (
+                     account_id, settlement_id, platform, token_id, outcome,
+                     settlement_ts, status, received_at
+                 )
+                 VALUES ($1, $2, 'polymarket', 'tok-pending-nofill',
+                         $3::text::numeric, $4, 'PENDING', $4)",
+                &[&account, &sid, &"1.0".to_string(), &ts_dt],
+            )
+            .await
+            .unwrap();
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = account.into();
+        service.set_settlement_repo(repo.clone());
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        let err = service
+            .apply_settlement_with_id("tok-pending-nofill", 1.0, ts, Some(sid))
+            .await
+            .unwrap_err();
+        match err {
+            SettlementError::Persistence { retryable, .. } => assert!(retryable),
+            other => panic!("PENDING 不得视为成功 noop，实际: {other}"),
+        }
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+    }
+
+    /// P1-06：交易所时间缺失时，重复轮询（跨秒）必须复用首次 `filled_at`，
+    /// 不得因本机时间变化误判为 Conflict。
+    #[tokio::test]
+    async fn test_batch_a_duplicate_without_exchange_time_reuses_filled_at() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        service.trading_gate.set_state(TradingGateState::Ready);
+        let trade = trade_event("tok-stable", "tr-stable", "ord-stable", 3.0);
+        assert_eq!(trade.timestamp, 0);
+
+        service.on_market_trade(&trade).await;
+        let first = service
+            .fill_ledger()
+            .existing_filled_at("tr-stable")
+            .expect("首笔必须入账");
+
+        // 跨秒后再次收到同一成交（模拟重复轮询）。
+        std::thread::sleep(std::time::Duration::from_millis(1100));
+        service.on_market_trade(&trade).await;
+
+        assert_eq!(service.trading_gate.state(), TradingGateState::Ready);
+        assert_eq!(service.fill_ledger().len(), 1);
+        assert_eq!(
+            service.fill_ledger().existing_filled_at("tr-stable"),
+            Some(first),
+            "重复轮询不得改写 filled_at"
+        );
+    }
+
+    // ========================================================================
+    // MT-P3 Batch B：WAL 必需性 / Halt 持久化结果
+    // ========================================================================
+
+    #[tokio::test]
+    async fn test_batch_b_production_requires_fill_wal() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.set_require_fill_wal(true);
+        service.trading_gate.set_state(TradingGateState::Ready);
+
+        service
+            .on_market_trade(&trade_event("tok-nowal", "tr-nowal", "ord-nowal", 1.0))
+            .await;
+
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+        assert_eq!(service.fill_ledger().len(), 0, "无 WAL 不得入账");
+    }
+
+    #[tokio::test]
+    async fn test_batch_b_halt_persisted_reports_memory_only_without_repo() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let service = ExecutionServiceImpl::new_mock();
+        let durability = service.halt_persisted("unit halt").await;
+
+        assert!(matches!(durability, HaltDurability::MemoryOnly(_)));
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+    }
+
+    #[tokio::test]
+    async fn test_batch_b_halt_persisted_memory_only_on_db_failure() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let repo = Arc::new(
+            SettlementRepo::from_conn_str(
+                "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
+                1,
+            )
+            .unwrap(),
+        );
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = "acct-halt-down".into();
+        service.set_settlement_repo(repo);
+
+        let durability = service.halt_persisted("db down").await;
+        match durability {
+            HaltDurability::MemoryOnly(err) => assert!(!err.is_empty()),
+            other => panic!("DB 不可达必须 MemoryOnly，实际 {other:?}"),
+        }
+        assert_eq!(service.trading_gate.state(), TradingGateState::Halted);
+    }
+
+    #[tokio::test]
+    async fn test_batch_b_halt_persisted_durable_with_repo() {
+        let Some(repo) = repo_for_tests() else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let account = "acct-svc-halt-durable";
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.wallet_address = account.into();
+        service.set_settlement_repo(repo.clone());
+
+        let durability = service.halt_persisted("durable halt test").await;
+        assert_eq!(durability, HaltDurability::MemoryAndDurable);
+        let state = repo.load_gate_state(account).await.unwrap().unwrap();
+        assert!(state.halted);
+        assert_eq!(state.reason, "durable halt test");
+    }
+
+    #[tokio::test]
+    async fn test_batch_b_service_uses_mounted_wal() {
+        use crate::fast::fill_wal::replay_and_validate;
+
+        let nanos = std::time::SystemTime::now()
+            .duration_since(std::time::UNIX_EPOCH)
+            .unwrap()
+            .as_nanos();
+        let path =
+            std::env::temp_dir().join(format!("p3-svc-wal-{}-{nanos}.wal", std::process::id()));
+        let wal = Arc::new(FillWal::open(&path).unwrap());
+
+        let mut service = ExecutionServiceImpl::new_mock();
+        service.set_require_fill_wal(true);
+        service.set_fill_wal(wal);
+
+        service
+            .on_market_trade(&trade_event("tok-wal-ok", "tr-wal-ok", "ord-wal-ok", 2.0))
+            .await;
+
+        assert_eq!(service.fill_ledger().len(), 1);
+        let rep = replay_and_validate(&path).unwrap();
+        assert_eq!(rep.facts.len(), 1, "成交必须已 fsync 到 WAL");
+        assert_eq!(rep.facts[0].trade_id, "tr-wal-ok");
+
+        drop(service);
+        let _ = std::fs::remove_file(&path);
+    }
+
+    /// P0-01：DB 已 ACCOUNTED 但内存没有任何成交事实时，不得返回成功。
+    #[tokio::test]
+    async fn test_r6_accounted_without_memory_facts_fails_closed() {
+        use crate::fast::trading_gate::TradingGateState;
+
+        let Some(repo) = repo_for_tests() else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        crate::fast::pg_test_support::ensure_schema(repo.pool()).await;
+
+        let account = "acct-r6-empty";
+        let sid = "stl-r6-empty";
+        let ts = now_secs();
+
+        // 先正常结算一笔，建立 ACCOUNTED + pnl_records 关联。
+        let mut seeder = ExecutionServiceImpl::new_mock();
+        seeder.wallet_address = account.into();
+        seeder.set_settlement_repo(repo.clone());
+        seeder.trading_gate.set_state(TradingGateState::Ready);
+        seed_d1_fill(&seeder);
+        seeder
+            .apply_settlement_with_id("tok-svc", 0.0, ts, Some(sid))
+            .await
+            .unwrap();
+
+        // 新 service：内存无成交事实；不得仅凭 ACCOUNTED 返回 success。
+        let mut fresh = ExecutionServiceImpl::new_mock();
+        fresh.wallet_address = account.into();
+        fresh.set_settlement_repo(repo.clone());
+        fresh.trading_gate.set_state(TradingGateState::Ready);
+        let err = fresh
+            .apply_settlement_with_id("tok-svc", 0.0, ts, Some(sid))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementError::Conflict(_)), "{err}");
+        assert_eq!(fresh.trading_gate.state(), TradingGateState::Halted);
+    }
 }
````

### 2.4 未跟踪新文件（整文件）

#### 2.4.1 `src/fast/fill_identity.rs` —— Digest v2 / CanonicalFill / 碰撞测试

````diff
diff --git a/polymarket-rust/polymarket-rust/src/fast/fill_identity.rs b/polymarket-rust/polymarket-rust/src/fast/fill_identity.rs
new file mode 100644
index 0000000..12c026e
--- /dev/null
+++ b/polymarket-rust/polymarket-rust/src/fast/fill_identity.rs
@@ -0,0 +1,386 @@
+//! 成交身份规范化与集合摘要（Round 06：P0-01 / P1-01）
+//!
+//! 目标：同一笔成交在 **WAL**、**FillLedger**、**PostgreSQL** 三处使用同一套
+//! 规范化字段与精度，从而可以稳定比较「本次请求的成交集合」与「数据库已持久化
+//! 的成交集合」。
+//!
+//! ## 编码（v2）
+//!
+//! Digest 使用**长度前缀编码**，不依赖分隔符：
+//!
+//! ```text
+//! "FILLS" | version:u16 | count:u32 |
+//!   trade_id:str | order_id:str |
+//!   client_order_id:opt_str | direction:opt_str |
+//!   token_id:str | side:str |
+//!   limit_price:str | filled_price:str | size:str | fee:str |
+//!   fee_rate_bps:opt_str | filled_at:i64
+//! ```
+//!
+//! - `str` = `len:u32` + UTF-8 bytes；
+//! - `opt_str` = `tag:u8`（0=NULL，1=SOME）+（SOME 时 `str`）；
+//! - 整数使用大端定长；小数使用字段级 scale 的定点十进制文本；
+//! - 集合按全部字段稳定排序；空/重复 `trade_id` 直接拒绝；
+//! - 版本号写入哈希输入，未来升级可识别。
+
+use std::collections::BTreeSet;
+
+use crate::fast::fill_wal::{sha256_hex, FillFact};
+
+/// `fills.limit_price` / `filled_price`：`NUMERIC(10,6)`。
+pub const PRICE_SCALE: u32 = 6;
+/// `fills.size` / `orders.requested_size`：`NUMERIC(20,6)`。
+pub const SIZE_SCALE: u32 = 6;
+/// `fills.fee`：`NUMERIC(20,6)`。
+pub const FEE_SCALE: u32 = 6;
+/// `settlements.outcome` / `accounting_effects.outcome`：`NUMERIC(6,4)`。
+pub const OUTCOME_SCALE: u32 = 4;
+/// `accounting_effects.pnl_delta`：`NUMERIC(20,6)`。
+pub const PNL_SCALE: u32 = 6;
+/// `fills.fee_rate_bps`：`NUMERIC(10,4)`。
+pub const FEE_RATE_SCALE: u32 = 4;
+
+/// Digest 编码版本。
+pub const DIGEST_VERSION: u16 = 2;
+
+/// 规范化后的一笔成交（可比较、可排序、可摘要）。
+///
+/// `client_order_id` / `direction` / `fee_rate_bps` 保留 `None`，
+/// **不得**把 NULL 折叠成空串或 0。
+#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
+pub struct CanonicalFill {
+    pub trade_id: String,
+    /// 交易所订单 ID（DB `fills.exchange_order_id`）。
+    pub order_id: String,
+    pub client_order_id: Option<String>,
+    /// `BUY_YES` / `BUY_NO`；`None` 表示未知。
+    pub direction: Option<String>,
+    pub token_id: String,
+    pub side: String,
+    pub limit_price: String,
+    pub filled_price: String,
+    pub size: String,
+    pub fee: String,
+    /// 原始费率（bps），`None` 表示未知。
+    pub fee_rate_bps: Option<String>,
+    pub filled_at: i64,
+}
+
+impl CanonicalFill {
+    pub fn from_fact(fact: &FillFact) -> Result<Self, String> {
+        Ok(Self {
+            trade_id: fact.trade_id.clone(),
+            order_id: fact.exchange_order_id.clone(),
+            client_order_id: fact.client_order_id.clone(),
+            direction: fact.direction.clone(),
+            token_id: fact.token_id.clone(),
+            side: fact.side.clone(),
+            limit_price: quantize(fact.limit_price, PRICE_SCALE, "limit_price")?,
+            filled_price: quantize(fact.filled_price, PRICE_SCALE, "filled_price")?,
+            size: quantize(fact.size, SIZE_SCALE, "size")?,
+            fee: quantize(fact.fee, FEE_SCALE, "fee")?,
+            fee_rate_bps: fact
+                .fee_rate_bps
+                .map(|v| quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps"))
+                .transpose()?,
+            filled_at: i64::try_from(fact.filled_at)
+                .map_err(|_| format!("filled_at 超出 i64: {}", fact.filled_at))?,
+        })
+    }
+
+    /// 从数据库文本构造（NUMERIC::text / TIMESTAMPTZ epoch）。
+    #[allow(clippy::too_many_arguments)]
+    pub fn from_db_parts(
+        trade_id: &str,
+        order_id: &str,
+        client_order_id: Option<&str>,
+        direction: Option<&str>,
+        token_id: &str,
+        side: &str,
+        limit_price: &str,
+        filled_price: &str,
+        size: &str,
+        fee: &str,
+        fee_rate_bps: Option<&str>,
+        filled_at: i64,
+    ) -> Result<Self, String> {
+        Ok(Self {
+            trade_id: trade_id.to_string(),
+            order_id: order_id.to_string(),
+            client_order_id: client_order_id.map(str::to_string),
+            direction: direction.map(str::to_string),
+            token_id: token_id.to_string(),
+            side: side.to_string(),
+            limit_price: quantize_text(limit_price, PRICE_SCALE, "limit_price")?,
+            filled_price: quantize_text(filled_price, PRICE_SCALE, "filled_price")?,
+            size: quantize_text(size, SIZE_SCALE, "size")?,
+            fee: quantize_text(fee, FEE_SCALE, "fee")?,
+            fee_rate_bps: fee_rate_bps
+                .map(|v| quantize_text(v, FEE_RATE_SCALE, "fee_rate_bps"))
+                .transpose()?,
+            filled_at,
+        })
+    }
+}
+
+/// 规范化一组成交并校验 `trade_id` 唯一，返回摘要。
+pub fn fill_set_digest(fills: &mut [CanonicalFill]) -> Result<String, String> {
+    fills.sort();
+    let mut seen = BTreeSet::new();
+    for f in fills.iter() {
+        if f.trade_id.trim().is_empty() {
+            return Err("成交集合包含空 trade_id".into());
+        }
+        if !seen.insert(f.trade_id.as_str()) {
+            return Err(format!("成交集合包含重复 trade_id: {}", f.trade_id));
+        }
+    }
+    Ok(digest_sorted(fills))
+}
+
+fn push_str(buf: &mut Vec<u8>, s: &str) {
+    let bytes = s.as_bytes();
+    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
+    buf.extend_from_slice(bytes);
+}
+
+fn push_opt_str(buf: &mut Vec<u8>, value: &Option<String>) {
+    match value {
+        None => buf.push(0),
+        Some(s) => {
+            buf.push(1);
+            push_str(buf, s);
+        }
+    }
+}
+
+/// 已排序集合的摘要（调用方保证排序与唯一性）。
+fn digest_sorted(fills: &[CanonicalFill]) -> String {
+    let mut buf = Vec::with_capacity(64 + fills.len() * 192);
+    buf.extend_from_slice(b"FILLS");
+    buf.extend_from_slice(&DIGEST_VERSION.to_be_bytes());
+    buf.extend_from_slice(&(fills.len() as u32).to_be_bytes());
+    for f in fills {
+        push_str(&mut buf, &f.trade_id);
+        push_str(&mut buf, &f.order_id);
+        push_opt_str(&mut buf, &f.client_order_id);
+        push_opt_str(&mut buf, &f.direction);
+        push_str(&mut buf, &f.token_id);
+        push_str(&mut buf, &f.side);
+        push_str(&mut buf, &f.limit_price);
+        push_str(&mut buf, &f.filled_price);
+        push_str(&mut buf, &f.size);
+        push_str(&mut buf, &f.fee);
+        push_opt_str(&mut buf, &f.fee_rate_bps);
+        buf.extend_from_slice(&f.filled_at.to_be_bytes());
+    }
+    sha256_hex(&buf)
+}
+
+/// 集合差异提示（用于 Conflict 日志；不做逐字段全量 diff）。
+pub fn digest_hint(db: &[CanonicalFill], req: &[CanonicalFill]) -> String {
+    let db_ids: BTreeSet<&str> = db.iter().map(|f| f.trade_id.as_str()).collect();
+    let req_ids: BTreeSet<&str> = req.iter().map(|f| f.trade_id.as_str()).collect();
+    let missing: Vec<&str> = req_ids.difference(&db_ids).take(5).copied().collect();
+    let extra: Vec<&str> = db_ids.difference(&req_ids).take(5).copied().collect();
+    format!(
+        "db_count={}, req_count={}, missing_in_db=[{}], extra_in_db=[{}]",
+        db.len(),
+        req.len(),
+        missing.join(","),
+        extra.join(",")
+    )
+}
+
+/// 金额规范化：乘以 10^scale 后四舍五入（half away from zero），定点渲染。
+pub fn quantize(value: f64, scale: u32, field: &str) -> Result<String, String> {
+    if !value.is_finite() {
+        return Err(format!("{field} 非有限: {value}"));
+    }
+    // DB 列宽上限远小于 1e12；超出即视为非法，避免 i128 溢出与精度失真。
+    if value.abs() >= 1e12 {
+        return Err(format!("{field} 超出可规范化范围: {value}"));
+    }
+    let factor = 10f64.powi(scale as i32);
+    let scaled = (value * factor).round();
+    let scaled = if scaled == 0.0 { 0.0 } else { scaled };
+    Ok(render_scaled(scaled as i128, scale))
+}
+
+/// 规范化数据库 NUMERIC 文本。
+pub fn quantize_text(text: &str, scale: u32, field: &str) -> Result<String, String> {
+    let v: f64 = text
+        .trim()
+        .parse()
+        .map_err(|e| format!("{field} 解析失败 ({text}): {e}"))?;
+    quantize(v, scale, field)
+}
+
+fn render_scaled(v: i128, scale: u32) -> String {
+    let negative = v < 0;
+    let abs = v.unsigned_abs();
+    let factor = 10u128.pow(scale);
+    let int_part = abs / factor;
+    let frac_part = abs % factor;
+    let mut out = String::new();
+    if negative {
+        out.push('-');
+    }
+    out.push_str(&int_part.to_string());
+    if scale > 0 {
+        out.push('.');
+        out.push_str(&format!("{frac_part:0width$}", width = scale as usize));
+    }
+    out
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    fn fact(trade: &str, price: f64, size: f64, filled_at: u64) -> FillFact {
+        FillFact {
+            account_id: "acct".into(),
+            trade_id: trade.into(),
+            exchange_order_id: "ex-1".into(),
+            client_order_id: Some("cli-1".into()),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok".into(),
+            side: "BUY".into(),
+            limit_price: 0.5,
+            filled_price: price,
+            size,
+            fee: 0.0,
+            fee_rate_bps: Some(0),
+            filled_at,
+        }
+    }
+
+    #[test]
+    fn quantize_rounds_half_away_from_zero() {
+        assert_eq!(quantize(0.1234565, 6, "x").unwrap(), "0.123457");
+        assert_eq!(quantize(-0.1234565, 6, "x").unwrap(), "-0.123457");
+        assert_eq!(quantize(1.0, 6, "x").unwrap(), "1.000000");
+        assert_eq!(quantize(-0.0, 6, "x").unwrap(), "0.000000");
+        assert!(quantize(f64::NAN, 6, "x").is_err());
+        assert!(quantize(f64::INFINITY, 6, "x").is_err());
+    }
+
+    #[test]
+    fn quantize_uses_field_scale_for_outcome() {
+        assert_eq!(quantize(1.0, OUTCOME_SCALE, "outcome").unwrap(), "1.0000");
+        assert_eq!(
+            quantize(0.12345, OUTCOME_SCALE, "outcome").unwrap(),
+            "0.1235"
+        );
+        assert_eq!(quantize(0.5, OUTCOME_SCALE, "outcome").unwrap(), "0.5000");
+    }
+
+    #[test]
+    fn quantize_text_matches_numeric_rendering() {
+        assert_eq!(quantize_text("0.500000", 6, "p").unwrap(), "0.500000");
+        assert_eq!(quantize_text("5", 6, "p").unwrap(), "5.000000");
+        assert!(quantize_text("abc", 6, "p").is_err());
+    }
+
+    #[test]
+    fn digest_is_order_independent() {
+        let a = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
+        let b = CanonicalFill::from_fact(&fact("tr-2", 0.3, 4.0, 100)).unwrap();
+        let mut x = vec![a.clone(), b.clone()];
+        let mut y = vec![b, a];
+        assert_eq!(
+            fill_set_digest(&mut x).unwrap(),
+            fill_set_digest(&mut y).unwrap()
+        );
+    }
+
+    #[test]
+    fn digest_detects_each_identity_field() {
+        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
+        let mut base_vec = vec![base.clone()];
+        let d0 = fill_set_digest(&mut base_vec).unwrap();
+
+        let mut price = base.clone();
+        price.filled_price = "0.200001".into();
+        assert_ne!(fill_set_digest(&mut [price]).unwrap(), d0);
+
+        let mut size = base.clone();
+        size.size = "3.000001".into();
+        assert_ne!(fill_set_digest(&mut [size]).unwrap(), d0);
+
+        let mut ts = base.clone();
+        ts.filled_at = 101;
+        assert_ne!(fill_set_digest(&mut [ts]).unwrap(), d0);
+
+        let mut direction = base.clone();
+        direction.direction = None;
+        assert_ne!(fill_set_digest(&mut [direction]).unwrap(), d0);
+
+        let mut token = base;
+        token.token_id = "tok-2".into();
+        assert_ne!(fill_set_digest(&mut [token]).unwrap(), d0);
+    }
+
+    /// P0-01：字段内容包含分隔符时不得产生结构性碰撞。
+    #[test]
+    fn digest_is_delimiter_collision_resistant() {
+        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
+        let mut d0v = vec![base.clone()];
+        let d0 = fill_set_digest(&mut d0v).unwrap();
+
+        let mut a = base.clone();
+        a.trade_id = "x|y".into();
+        let mut b = base.clone();
+        b.trade_id = "x".into();
+        b.order_id = "y|ex-1".into();
+        assert_ne!(fill_set_digest(&mut [a]).unwrap(), d0);
+        assert_ne!(
+            fill_set_digest(&mut [b]).unwrap(),
+            fill_set_digest(&mut [base.clone()]).unwrap()
+        );
+
+        let mut semicolon = base;
+        semicolon.trade_id = "x;y".into();
+        assert_ne!(fill_set_digest(&mut [semicolon]).unwrap(), d0);
+    }
+
+    /// P0-01：NULL 与空串必须区分；fee_rate_bps 参与身份。
+    #[test]
+    fn digest_distinguishes_null_empty_and_fee_rate() {
+        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
+
+        let mut null_client = base.clone();
+        null_client.client_order_id = None;
+        let mut empty_client = base.clone();
+        empty_client.client_order_id = Some(String::new());
+        assert_ne!(
+            fill_set_digest(&mut [null_client]).unwrap(),
+            fill_set_digest(&mut [empty_client]).unwrap()
+        );
+
+        let mut no_rate = base.clone();
+        no_rate.fee_rate_bps = None;
+        let mut zero_rate = base.clone();
+        zero_rate.fee_rate_bps = Some("0.0000".into());
+        assert_ne!(
+            fill_set_digest(&mut [no_rate]).unwrap(),
+            fill_set_digest(&mut [zero_rate]).unwrap()
+        );
+
+        let mut other_rate = base;
+        other_rate.fee_rate_bps = Some("10.0000".into());
+        assert_ne!(
+            fill_set_digest(&mut [other_rate]).unwrap(),
+            fill_set_digest(&mut [CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap()])
+                .unwrap()
+        );
+    }
+
+    #[test]
+    fn duplicate_trade_ids_are_rejected() {
+        let a = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
+        let b = CanonicalFill::from_fact(&fact("tr-1", 0.3, 3.0, 100)).unwrap();
+        assert!(fill_set_digest(&mut [a, b]).is_err());
+    }
+}
````

#### 2.4.2 `src/fast/fill_wal.rs` —— 事实索引、幂等/冲突 append、严格 `conflicts_with`

````diff
diff --git a/polymarket-rust/polymarket-rust/src/fast/fill_wal.rs b/polymarket-rust/polymarket-rust/src/fast/fill_wal.rs
new file mode 100644
index 0000000..aaa65ae
--- /dev/null
+++ b/polymarket-rust/polymarket-rust/src/fast/fill_wal.rs
@@ -0,0 +1,959 @@
+//! FillWAL — 耐久成交摄取日志与完整性对账（MT-P3-01）
+//!
+//! ## 设计契约（Round 06 / Phase 3 第二阶段）
+//! 1. **写入顺序**：成交必须先 `append_fill`（含 `flush` + `sync_all`）成功，调用方才允许更新
+//!    `FillLedger` / `RiskEngine` / `OrderStore`。`fsync` 失败时不得将成交视为已耐久接收。
+//! 2. **记录格式**：单行 JSON（JSONL），字段：`v`（版本）、`seq`（单调序号）、`sha256`（对规范化
+//!    负载的 SHA-256 十六进制摘要）、`payload`（[`FillFact`]）。记录以 `\n` 作为严格边界。
+//! 3. **启动校验与重放**：逐行校验版本、字段合法性、SHA-256 校验和、序号连续性以及完整行尾 `\n`。
+//!    任何损坏、截断或校验和错误均 fail-closed 返回 `Err`。
+//! 4. **幂等与冲突检测**：以 `(account_id, trade_id)` 为稳定成交身份。完全相同的重复记录在重放时
+//!    幂等跳过；若同一身份的价格、数量、方向、费用、标的或订单号不一致，立即返回内容冲突错误。
+//! 5. **能力边界**：WAL 仅能恢复曾被本进程成功接收并 `fsync` 的成交，不能凭空恢复从未接收到的
+//!    交易所成交；必须配合 [`reconcile_token_completeness`] 与交易所历史成交对账识别缺口。
+
+use serde::{Deserialize, Serialize};
+use sha2::{Digest, Sha256};
+use std::collections::HashMap;
+use std::fs::{File, OpenOptions};
+use std::io::{Read, Seek, SeekFrom, Write};
+use std::path::{Path, PathBuf};
+use std::sync::Mutex;
+
+use crate::fast::state_sync::RemoteTrade;
+
+pub const WAL_SCHEMA_VERSION: u32 = 1;
+pub const DEFAULT_WAL_MAX_BYTES: u64 = 64 * 1024 * 1024;
+pub const DEFAULT_MAX_RETAINED_ARCHIVES: usize = 32;
+
+/// 单笔成交耐久事实。
+#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
+pub struct FillFact {
+    pub account_id: String,
+    pub trade_id: String,
+    pub exchange_order_id: String,
+    pub client_order_id: Option<String>,
+    pub direction: Option<String>,
+    pub token_id: String,
+    pub side: String,
+    pub limit_price: f64,
+    pub filled_price: f64,
+    pub size: f64,
+    pub fee: f64,
+    pub fee_rate_bps: Option<u64>,
+    pub filled_at: u64,
+}
+
+impl FillFact {
+    pub fn validate(&self) -> Result<(), String> {
+        if self.account_id.trim().is_empty() {
+            return Err("account_id 不能为空".into());
+        }
+        if self.trade_id.trim().is_empty() {
+            return Err("trade_id 不能为空".into());
+        }
+        if self.exchange_order_id.trim().is_empty() {
+            return Err("exchange_order_id 不能为空".into());
+        }
+        if self.token_id.trim().is_empty() {
+            return Err("token_id 不能为空".into());
+        }
+        if !matches!(self.side.as_str(), "BUY" | "SELL") {
+            return Err(format!("非法 side: {}", self.side));
+        }
+        if let Some(ref dir) = self.direction {
+            if !matches!(dir.as_str(), "BUY_YES" | "BUY_NO") {
+                return Err(format!("非法 direction: {dir}"));
+            }
+        }
+        if !self.limit_price.is_finite()
+            || !self.filled_price.is_finite()
+            || !self.size.is_finite()
+            || !self.fee.is_finite()
+        {
+            return Err("价格/数量/费用必须为有限浮点数".into());
+        }
+        if self.filled_price <= 0.0 || self.limit_price <= 0.0 {
+            return Err("成交价与限价必须 > 0".into());
+        }
+        if self.size <= 0.0 {
+            return Err("size 必须 > 0".into());
+        }
+        if self.fee < 0.0 {
+            return Err("fee 不能为负".into());
+        }
+        if self.filled_at == 0 {
+            return Err("filled_at 不能为 0".into());
+        }
+        Ok(())
+    }
+
+    pub fn canonical_json(&self) -> Result<String, String> {
+        serde_json::to_string(self).map_err(|e| format!("序列化 FillFact 失败: {e}"))
+    }
+
+    pub fn payload_sha256(&self) -> Result<String, String> {
+        let json = self.canonical_json()?;
+        Ok(sha256_hex(json.as_bytes()))
+    }
+
+    /// 检查与另一条同 `(account_id, trade_id)` 记录的核心账务字段是否一致。
+    pub fn conflicts_with(&self, other: &Self) -> Option<String> {
+        if self.account_id != other.account_id || self.trade_id != other.trade_id {
+            return None;
+        }
+        if self.token_id != other.token_id {
+            return Some(format!(
+                "token_id 冲突: {} vs {}",
+                self.token_id, other.token_id
+            ));
+        }
+        if self.exchange_order_id != other.exchange_order_id {
+            return Some(format!(
+                "exchange_order_id 冲突: {} vs {}",
+                self.exchange_order_id, other.exchange_order_id
+            ));
+        }
+        if self.side != other.side {
+            return Some(format!("side 冲突: {} vs {}", self.side, other.side));
+        }
+        if self.limit_price.to_bits() != other.limit_price.to_bits() {
+            return Some(format!(
+                "limit_price 冲突: {} vs {}",
+                self.limit_price, other.limit_price
+            ));
+        }
+        if self.filled_price.to_bits() != other.filled_price.to_bits() {
+            return Some(format!(
+                "filled_price 冲突: {} vs {}",
+                self.filled_price, other.filled_price
+            ));
+        }
+        if self.size.to_bits() != other.size.to_bits() {
+            return Some(format!("size 冲突: {} vs {}", self.size, other.size));
+        }
+        if self.fee.to_bits() != other.fee.to_bits() {
+            return Some(format!("fee 冲突: {} vs {}", self.fee, other.fee));
+        }
+        if self.client_order_id != other.client_order_id {
+            return Some(format!(
+                "client_order_id 冲突: {:?} vs {:?}",
+                self.client_order_id, other.client_order_id
+            ));
+        }
+        if self.direction != other.direction {
+            return Some(format!(
+                "direction 冲突: {:?} vs {:?}",
+                self.direction, other.direction
+            ));
+        }
+        if self.fee_rate_bps != other.fee_rate_bps {
+            return Some(format!(
+                "fee_rate_bps 冲突: {:?} vs {:?}",
+                self.fee_rate_bps, other.fee_rate_bps
+            ));
+        }
+        if self.filled_at != other.filled_at {
+            return Some(format!(
+                "filled_at 冲突: {} vs {}",
+                self.filled_at, other.filled_at
+            ));
+        }
+        None
+    }
+}
+
+pub fn sha256_hex(bytes: &[u8]) -> String {
+    let mut hasher = Sha256::new();
+    hasher.update(bytes);
+    hex::encode(hasher.finalize())
+}
+
+/// 单行 WAL 记录。
+#[derive(Debug, Clone, Serialize, Deserialize)]
+pub struct WalRecord {
+    pub v: u32,
+    pub seq: u64,
+    pub sha256: String,
+    pub payload: FillFact,
+}
+
+/// 注入策略：生产固定 `Os`，测试可注入写入/同步失败。
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum SyncPolicy {
+    Os,
+    FailFsyncOnce,
+    FailFsyncAlways,
+    FailDiskFullOnce,
+}
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum WalAppendError {
+    Validation(String),
+    Io(String),
+    DiskFull(String),
+    FsyncFailed(String),
+    /// 同 `(account_id, trade_id)` 已存在但事实不一致（P1-01）。
+    Conflict(String),
+}
+
+impl std::fmt::Display for WalAppendError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            WalAppendError::Validation(s) => write!(f, "WAL 字段校验失败: {s}"),
+            WalAppendError::Io(s) => write!(f, "WAL IO 错误: {s}"),
+            WalAppendError::DiskFull(s) => write!(f, "WAL 磁盘空间不足: {s}"),
+            WalAppendError::FsyncFailed(s) => write!(f, "WAL fsync 失败: {s}"),
+            WalAppendError::Conflict(s) => write!(f, "WAL 成交身份冲突: {s}"),
+        }
+    }
+}
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum WalReplayError {
+    Io(String),
+    TruncatedRecord {
+        line: usize,
+        reason: String,
+    },
+    CorruptRecord {
+        line: usize,
+        reason: String,
+    },
+    ChecksumMismatch {
+        line: usize,
+        expected: String,
+        actual: String,
+    },
+    ConflictingDuplicate {
+        trade_id: String,
+        first_seq: u64,
+        conflicting_seq: u64,
+        reason: String,
+    },
+}
+
+impl std::fmt::Display for WalReplayError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            WalReplayError::Io(s) => write!(f, "读取 WAL 失败: {s}"),
+            WalReplayError::TruncatedRecord { line, reason } => {
+                write!(f, "WAL 第 {line} 行截断: {reason}")
+            }
+            WalReplayError::CorruptRecord { line, reason } => {
+                write!(f, "WAL 第 {line} 行损坏: {reason}")
+            }
+            WalReplayError::ChecksumMismatch {
+                line,
+                expected,
+                actual,
+            } => write!(
+                f,
+                "WAL 第 {line} 行 checksum 不匹配: expected={expected}, actual={actual}"
+            ),
+            WalReplayError::ConflictingDuplicate {
+                trade_id,
+                first_seq,
+                conflicting_seq,
+                reason,
+            } => write!(
+                f,
+                "WAL 成交身份冲突 trade_id={trade_id} (seq {first_seq} vs {conflicting_seq}): {reason}"
+            ),
+        }
+    }
+}
+
+/// 每个 `(account_id, token_id)` 的本地摄取水位。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub struct TokenIngestWatermark {
+    pub account_id: String,
+    pub token_id: String,
+    pub last_seq: u64,
+    pub last_trade_id: String,
+    pub last_filled_at: u64,
+    pub unique_trades: usize,
+}
+
+#[derive(Debug, Clone, Default)]
+pub struct WalReplayReport {
+    pub facts: Vec<FillFact>,
+    pub total_records: usize,
+    pub duplicates_skipped: usize,
+    pub last_seq: u64,
+    pub watermarks: HashMap<(String, String), TokenIngestWatermark>,
+}
+
+/// 严格校验并重放单个或多个 WAL 文件（按从旧到新顺序传入）。
+pub fn replay_and_validate_paths(paths: &[PathBuf]) -> Result<WalReplayReport, WalReplayError> {
+    let mut report = WalReplayReport::default();
+    let mut by_identity: HashMap<(String, String), (u64, FillFact)> = HashMap::new();
+    let mut expected_seq: Option<u64> = None;
+
+    for path in paths {
+        if !path.exists() {
+            continue;
+        }
+        let mut bytes = Vec::new();
+        File::open(path)
+            .and_then(|mut f| f.read_to_end(&mut bytes))
+            .map_err(|e| WalReplayError::Io(format!("{}: {e}", path.display())))?;
+
+        if bytes.is_empty() {
+            continue;
+        }
+        if *bytes.last().unwrap() != b'\n' {
+            let line_count = bytes.iter().filter(|&&b| b == b'\n').count() + 1;
+            return Err(WalReplayError::TruncatedRecord {
+                line: line_count,
+                reason: "文件末尾缺少换行符（疑似半条写入/截断）".into(),
+            });
+        }
+
+        let content = String::from_utf8(bytes).map_err(|e| WalReplayError::CorruptRecord {
+            line: 1,
+            reason: format!("非合法 UTF-8: {e}"),
+        })?;
+
+        for (idx, raw_line) in content.split('\n').enumerate() {
+            let line_no = idx + 1;
+            let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
+            if line.is_empty() {
+                continue;
+            }
+            let rec: WalRecord =
+                serde_json::from_str(line).map_err(|e| WalReplayError::CorruptRecord {
+                    line: line_no,
+                    reason: format!("JSON 解析失败: {e}"),
+                })?;
+
+            if rec.v != WAL_SCHEMA_VERSION {
+                return Err(WalReplayError::CorruptRecord {
+                    line: line_no,
+                    reason: format!("不支持的 WAL 版本: {}", rec.v),
+                });
+            }
+            if rec.seq == 0 {
+                return Err(WalReplayError::CorruptRecord {
+                    line: line_no,
+                    reason: "seq 不能为 0".into(),
+                });
+            }
+            if let Some(exp) = expected_seq {
+                if rec.seq != exp {
+                    return Err(WalReplayError::CorruptRecord {
+                        line: line_no,
+                        reason: format!("seq 不连续: 期望 {exp}，实际 {}", rec.seq),
+                    });
+                }
+            }
+            expected_seq = Some(rec.seq + 1);
+
+            rec.payload
+                .validate()
+                .map_err(|e| WalReplayError::CorruptRecord {
+                    line: line_no,
+                    reason: e,
+                })?;
+
+            let computed =
+                rec.payload
+                    .payload_sha256()
+                    .map_err(|e| WalReplayError::CorruptRecord {
+                        line: line_no,
+                        reason: e,
+                    })?;
+            if computed != rec.sha256 {
+                return Err(WalReplayError::ChecksumMismatch {
+                    line: line_no,
+                    expected: rec.sha256,
+                    actual: computed,
+                });
+            }
+
+            report.total_records += 1;
+            report.last_seq = rec.seq;
+
+            let key = (rec.payload.account_id.clone(), rec.payload.trade_id.clone());
+            if let Some((first_seq, existing)) = by_identity.get(&key) {
+                if let Some(conflict) = existing.conflicts_with(&rec.payload) {
+                    return Err(WalReplayError::ConflictingDuplicate {
+                        trade_id: rec.payload.trade_id.clone(),
+                        first_seq: *first_seq,
+                        conflicting_seq: rec.seq,
+                        reason: conflict,
+                    });
+                }
+                report.duplicates_skipped += 1;
+                continue;
+            }
+
+            let wm_key = (rec.payload.account_id.clone(), rec.payload.token_id.clone());
+            let entry = report
+                .watermarks
+                .entry(wm_key)
+                .or_insert_with(|| TokenIngestWatermark {
+                    account_id: rec.payload.account_id.clone(),
+                    token_id: rec.payload.token_id.clone(),
+                    last_seq: rec.seq,
+                    last_trade_id: rec.payload.trade_id.clone(),
+                    last_filled_at: rec.payload.filled_at,
+                    unique_trades: 0,
+                });
+            entry.last_seq = rec.seq;
+            entry.last_trade_id = rec.payload.trade_id.clone();
+            if rec.payload.filled_at >= entry.last_filled_at {
+                entry.last_filled_at = rec.payload.filled_at;
+            }
+            entry.unique_trades += 1;
+
+            by_identity.insert(key, (rec.seq, rec.payload.clone()));
+            report.facts.push(rec.payload);
+        }
+    }
+
+    Ok(report)
+}
+
+pub fn replay_and_validate(path: impl AsRef<Path>) -> Result<WalReplayReport, WalReplayError> {
+    replay_and_validate_paths(&[path.as_ref().to_path_buf()])
+}
+
+/// 耐久成交日志写入器。
+pub struct FillWal {
+    path: PathBuf,
+    max_bytes: u64,
+    max_archives: usize,
+    inner: Mutex<WalInner>,
+}
+
+struct WalInner {
+    file: File,
+    next_seq: u64,
+    policy: SyncPolicy,
+    /// 已持久化事实索引：`(account_id, trade_id) -> FillFact`（P1-01 幂等/冲突）。
+    index: HashMap<(String, String), FillFact>,
+}
+
+impl FillWal {
+    pub fn open(path: impl Into<PathBuf>) -> Result<Self, String> {
+        Self::open_with_options(
+            path,
+            DEFAULT_WAL_MAX_BYTES,
+            DEFAULT_MAX_RETAINED_ARCHIVES,
+            SyncPolicy::Os,
+        )
+    }
+
+    pub fn open_with_options(
+        path: impl Into<PathBuf>,
+        max_bytes: u64,
+        max_archives: usize,
+        policy: SyncPolicy,
+    ) -> Result<Self, String> {
+        let path = path.into();
+        if let Some(parent) = path.parent() {
+            if !parent.as_os_str().is_empty() {
+                std::fs::create_dir_all(parent)
+                    .map_err(|e| format!("创建 WAL 目录失败 {}: {e}", parent.display()))?;
+            }
+        }
+        let all_paths = collect_archive_and_active_paths(&path, max_archives);
+        let report =
+            replay_and_validate_paths(&all_paths).map_err(|e| format!("WAL 启动校验失败: {e}"))?;
+
+        let mut file = OpenOptions::new()
+            .create(true)
+            .truncate(false)
+            .read(true)
+            .write(true)
+            .open(&path)
+            .map_err(|e| format!("打开 WAL 文件失败 {}: {e}", path.display()))?;
+        file.seek(SeekFrom::End(0))
+            .map_err(|e| format!("定位 WAL 文件末尾失败 {}: {e}", path.display()))?;
+
+        Ok(Self {
+            path,
+            max_bytes: max_bytes.max(512),
+            max_archives: max_archives.max(1),
+            inner: Mutex::new(WalInner {
+                file,
+                next_seq: report.last_seq + 1,
+                policy,
+                index: report
+                    .facts
+                    .iter()
+                    .map(|f| ((f.account_id.clone(), f.trade_id.clone()), f.clone()))
+                    .collect(),
+            }),
+        })
+    }
+
+    pub fn path(&self) -> &Path {
+        &self.path
+    }
+
+    pub fn set_sync_policy(&self, policy: SyncPolicy) {
+        self.inner.lock().unwrap().policy = policy;
+    }
+
+    /// 追加单笔成交并执行 `fsync`。
+    ///
+    /// 若写入或 `fsync` 失败：回滚文件尾部到写入前长度，不递增 `seq`，并返回 `Err`。
+    pub fn append_fill(&self, fact: &FillFact) -> Result<u64, WalAppendError> {
+        fact.validate().map_err(WalAppendError::Validation)?;
+        let sha256 = fact.payload_sha256().map_err(WalAppendError::Validation)?;
+
+        let mut guard = self.inner.lock().unwrap();
+        let key = (fact.account_id.clone(), fact.trade_id.clone());
+        // P1-01：WAL 是成交事实的耐久权威；同身份同事实 → Duplicate（不再追加），
+        // 同身份异事实 → Conflict（禁止把冲突当 Duplicate）。
+        if let Some(existing) = guard.index.get(&key) {
+            return match existing.conflicts_with(fact) {
+                Some(reason) => Err(WalAppendError::Conflict(format!(
+                    "trade_id={} {reason}",
+                    fact.trade_id
+                ))),
+                None => Ok(0),
+            };
+        }
+        self.rotate_locked_if_needed(&mut guard)?;
+
+        let seq = guard.next_seq;
+        let rec = WalRecord {
+            v: WAL_SCHEMA_VERSION,
+            seq,
+            sha256,
+            payload: fact.clone(),
+        };
+        let mut encoded = serde_json::to_vec(&rec)
+            .map_err(|e| WalAppendError::Validation(format!("序列化记录失败: {e}")))?;
+        encoded.push(b'\n');
+
+        let start_len = guard
+            .file
+            .metadata()
+            .map_err(|e| WalAppendError::Io(format!("读取 WAL 元数据失败: {e}")))?
+            .len();
+
+        if guard.policy == SyncPolicy::FailDiskFullOnce {
+            guard.policy = SyncPolicy::Os;
+            return Err(WalAppendError::DiskFull("模拟磁盘空间不足".into()));
+        }
+
+        guard
+            .file
+            .seek(SeekFrom::Start(start_len))
+            .map_err(|e| WalAppendError::Io(format!("定位 WAL 写入偏移失败: {e}")))?;
+
+        if let Err(e) = guard
+            .file
+            .write_all(&encoded)
+            .and_then(|_| guard.file.flush())
+        {
+            let _ = guard.file.set_len(start_len);
+            let _ = guard.file.seek(SeekFrom::Start(start_len));
+            return Err(WalAppendError::Io(format!("写入 WAL 失败: {e}")));
+        }
+
+        let sync_res = match guard.policy {
+            SyncPolicy::Os => guard.file.sync_all().map_err(|e| e.to_string()),
+            SyncPolicy::FailFsyncOnce => {
+                guard.policy = SyncPolicy::Os;
+                Err("模拟单次 fsync 失败".into())
+            }
+            SyncPolicy::FailFsyncAlways => Err("模拟持续 fsync 失败".into()),
+            SyncPolicy::FailDiskFullOnce => unreachable!(),
+        };
+
+        if let Err(reason) = sync_res {
+            guard
+                .file
+                .set_len(start_len)
+                .map_err(|e| WalAppendError::Io(format!("fsync 失败且回滚 WAL 长度失败: {e}")))?;
+            let _ = guard.file.seek(SeekFrom::Start(start_len));
+            return Err(WalAppendError::FsyncFailed(reason));
+        }
+
+        guard.index.insert(key, fact.clone());
+        guard.next_seq += 1;
+        Ok(seq)
+    }
+
+    pub fn replay_all(&self) -> Result<WalReplayReport, WalReplayError> {
+        let _guard = self.inner.lock().unwrap();
+        let paths = collect_archive_and_active_paths(&self.path, self.max_archives);
+        replay_and_validate_paths(&paths)
+    }
+
+    fn rotate_locked_if_needed(&self, guard: &mut WalInner) -> Result<(), WalAppendError> {
+        let len = guard
+            .file
+            .metadata()
+            .map_err(|e| WalAppendError::Io(format!("读取 WAL 长度失败: {e}")))?
+            .len();
+        if len < self.max_bytes {
+            return Ok(());
+        }
+        guard
+            .file
+            .sync_all()
+            .map_err(|e| WalAppendError::FsyncFailed(format!("轮转前 fsync 失败: {e}")))?;
+
+        for idx in (1..self.max_archives).rev() {
+            let src = archive_path(&self.path, idx);
+            let dst = archive_path(&self.path, idx + 1);
+            if src.exists() {
+                std::fs::rename(&src, &dst).map_err(|e| {
+                    WalAppendError::Io(format!(
+                        "轮转重命名 {} -> {} 失败: {e}",
+                        src.display(),
+                        dst.display()
+                    ))
+                })?;
+            }
+        }
+        let first_archive = archive_path(&self.path, 1);
+        std::fs::rename(&self.path, &first_archive).map_err(|e| {
+            WalAppendError::Io(format!(
+                "轮转活动 WAL -> {} 失败: {e}",
+                first_archive.display()
+            ))
+        })?;
+
+        guard.file = OpenOptions::new()
+            .create(true)
+            .truncate(false)
+            .read(true)
+            .write(true)
+            .open(&self.path)
+            .map_err(|e| WalAppendError::Io(format!("创建新 WAL 文件失败: {e}")))?;
+        Ok(())
+    }
+
+    /// 仅当某归档内全部记录的 `seq <= durable_projected_seq` 时才允许安全清理该归档。
+    pub fn cleanup_projected_archives(
+        &self,
+        durable_projected_seq: u64,
+    ) -> Result<usize, WalReplayError> {
+        let _guard = self.inner.lock().unwrap();
+        let mut removed = 0usize;
+        for idx in (1..=self.max_archives).rev() {
+            let arch = archive_path(&self.path, idx);
+            if !arch.exists() {
+                continue;
+            }
+            let rep = replay_and_validate(&arch)?;
+            if rep.total_records > 0 && rep.last_seq <= durable_projected_seq {
+                std::fs::remove_file(&arch).map_err(|e| {
+                    WalReplayError::Io(format!("删除已投影归档 {} 失败: {e}", arch.display()))
+                })?;
+                removed += 1;
+            }
+        }
+        Ok(removed)
+    }
+}
+
+pub fn archive_path(base: &Path, index: usize) -> PathBuf {
+    let mut s = base.as_os_str().to_os_string();
+    s.push(format!(".{index}"));
+    PathBuf::from(s)
+}
+
+fn collect_archive_and_active_paths(base: &Path, max_archives: usize) -> Vec<PathBuf> {
+    let mut paths = Vec::new();
+    for idx in (1..=max_archives).rev() {
+        let p = archive_path(base, idx);
+        if p.exists() {
+            paths.push(p);
+        }
+    }
+    paths.push(base.to_path_buf());
+    paths
+}
+
+// ============================================================================
+// 摄取完整性判定（WAL 水位 vs 交易所对账）
+// ============================================================================
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum IngestCompleteness {
+    Complete {
+        watermark: Option<TokenIngestWatermark>,
+    },
+    Gap {
+        reason: String,
+    },
+    Unknown {
+        reason: String,
+    },
+}
+
+impl IngestCompleteness {
+    pub fn is_complete(&self) -> bool {
+        matches!(self, IngestCompleteness::Complete { .. })
+    }
+}
+
+/// 对比本地已耐久化的 WAL 事实与交易所成交列表，判断指定 `(account_id, token_id)` 是否完整。
+///
+/// - 交易所查询失败 / 权限不足 / 历史窗口不完整 → `Unknown`（调用方必须 fail-closed）；
+/// - 交易所存在本地未记录的 `trade_id`，或同 `trade_id` 关键字段不一致 → `Gap`（fail-closed）；
+/// - 全部远端成交均在本地耐久存在且一致 → `Complete`。
+pub fn reconcile_token_completeness(
+    account_id: &str,
+    token_id: &str,
+    wal_report: &WalReplayReport,
+    exchange_trades: Result<&[RemoteTrade], &str>,
+    exchange_history_complete: bool,
+) -> IngestCompleteness {
+    let remote = match exchange_trades {
+        Ok(list) => list,
+        Err(err) => {
+            return IngestCompleteness::Unknown {
+                reason: format!("交易所成交查询失败或权限不足: {err}"),
+            };
+        }
+    };
+    if !exchange_history_complete {
+        return IngestCompleteness::Unknown {
+            reason: format!("token={token_id} 交易所历史窗口或分页不完整"),
+        };
+    }
+
+    let local_by_trade: HashMap<&str, &FillFact> = wal_report
+        .facts
+        .iter()
+        .filter(|f| f.account_id == account_id && f.token_id == token_id)
+        .map(|f| (f.trade_id.as_str(), f))
+        .collect();
+
+    for rt in remote.iter().filter(|t| t.asset_id == token_id) {
+        let tid = rt.id.trim();
+        if tid.is_empty() {
+            return IngestCompleteness::Gap {
+                reason: format!("token={token_id} 远端成交缺少 trade_id"),
+            };
+        }
+        let Some(local) = local_by_trade.get(tid) else {
+            return IngestCompleteness::Gap {
+                reason: format!("token={token_id} 本地 WAL 缺失远端成交 trade_id={tid}"),
+            };
+        };
+        let Ok(r_price) = rt.price() else {
+            return IngestCompleteness::Gap {
+                reason: format!("token={token_id} 远端成交 trade_id={tid} 价格非法"),
+            };
+        };
+        let Ok(r_size) = rt.size() else {
+            return IngestCompleteness::Gap {
+                reason: format!("token={token_id} 远端成交 trade_id={tid} 数量非法"),
+            };
+        };
+        if (local.filled_price - r_price).abs() > 1e-9 || (local.size - r_size).abs() > 1e-9 {
+            return IngestCompleteness::Gap {
+                reason: format!(
+                    "token={token_id} 成交 trade_id={tid} 本地与远端价量不一致: local=({}, {}) remote=({}, {})",
+                    local.filled_price, local.size, r_price, r_size
+                ),
+            };
+        }
+    }
+
+    let watermark = wal_report
+        .watermarks
+        .get(&(account_id.to_string(), token_id.to_string()))
+        .cloned();
+    IngestCompleteness::Complete { watermark }
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    fn sample_fact(trade_id: &str, price: f64, size: f64) -> FillFact {
+        FillFact {
+            account_id: "default".into(),
+            trade_id: trade_id.into(),
+            exchange_order_id: format!("ex-{trade_id}"),
+            client_order_id: Some(format!("cli-{trade_id}")),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok-1".into(),
+            side: "BUY".into(),
+            limit_price: price,
+            filled_price: price,
+            size,
+            fee: 0.0,
+            fee_rate_bps: Some(0),
+            filled_at: 1_700_000_100,
+        }
+    }
+
+    #[test]
+    fn test_wal_append_fsync_failure_and_disk_full_do_not_accept() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = dir.path().join("fills.wal");
+        let wal = FillWal::open(&path).unwrap();
+
+        wal.set_sync_policy(SyncPolicy::FailFsyncOnce);
+        let err = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap_err();
+        assert!(matches!(err, WalAppendError::FsyncFailed(_)));
+
+        let rep = wal.replay_all().unwrap();
+        assert!(rep.facts.is_empty());
+
+        wal.set_sync_policy(SyncPolicy::FailDiskFullOnce);
+        let err2 = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap_err();
+        assert!(matches!(err2, WalAppendError::DiskFull(_)));
+        assert!(wal.replay_all().unwrap().facts.is_empty());
+
+        let seq = wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();
+        assert_eq!(seq, 1);
+        let rep2 = wal.replay_all().unwrap();
+        assert_eq!(rep2.facts.len(), 1);
+        assert_eq!(rep2.facts[0].trade_id, "t1");
+    }
+
+    #[test]
+    fn test_wal_truncation_and_checksum_error_fail_closed() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = dir.path().join("fills.wal");
+        let wal = FillWal::open(&path).unwrap();
+        wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();
+
+        let content = std::fs::read_to_string(&path).unwrap();
+        let tampered = content.replace("\"size\":10.0", "\"size\":99.0");
+        let bad_checksum_path = dir.path().join("bad_checksum.wal");
+        std::fs::write(&bad_checksum_path, tampered).unwrap();
+        assert!(matches!(
+            replay_and_validate(&bad_checksum_path),
+            Err(WalReplayError::ChecksumMismatch { line: 1, .. })
+        ));
+
+        let mut raw = std::fs::read(&path).unwrap();
+        raw.pop();
+        let truncated_path = dir.path().join("truncated.wal");
+        std::fs::write(&truncated_path, &raw).unwrap();
+        assert!(matches!(
+            replay_and_validate(&truncated_path),
+            Err(WalReplayError::TruncatedRecord { line: 1, .. })
+        ));
+    }
+
+    #[test]
+    fn test_wal_idempotent_duplicate_and_conflict_detection() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = dir.path().join("fills.wal");
+        let wal = FillWal::open(&path).unwrap();
+
+        let f1 = sample_fact("t-dup", 0.5, 10.0);
+        wal.append_fill(&f1).unwrap();
+        // P1-01：同身份同事实 → Duplicate（不再追加记录）。
+        assert_eq!(wal.append_fill(&f1).unwrap(), 0);
+
+        let rep = wal.replay_all().unwrap();
+        assert_eq!(rep.total_records, 1);
+        assert_eq!(rep.duplicates_skipped, 0);
+        assert_eq!(rep.facts.len(), 1);
+
+        let mut conflicting = f1.clone();
+        conflicting.filled_price = 0.6;
+        assert!(matches!(
+            wal.append_fill(&conflicting),
+            Err(WalAppendError::Conflict(_))
+        ));
+        assert_eq!(wal.replay_all().unwrap().facts.len(), 1);
+
+        // P1-01：client_order_id / direction / fee_rate_bps 同样参与身份比较。
+        let mut client = f1.clone();
+        client.client_order_id = Some("cli-other".into());
+        assert!(matches!(
+            wal.append_fill(&client),
+            Err(WalAppendError::Conflict(_))
+        ));
+        let mut direction = f1.clone();
+        direction.direction = Some("BUY_NO".into());
+        assert!(matches!(
+            wal.append_fill(&direction),
+            Err(WalAppendError::Conflict(_))
+        ));
+        let mut fee_rate = f1.clone();
+        fee_rate.fee_rate_bps = Some(10);
+        assert!(matches!(
+            wal.append_fill(&fee_rate),
+            Err(WalAppendError::Conflict(_))
+        ));
+        assert_eq!(wal.replay_all().unwrap().facts.len(), 1);
+    }
+
+    #[test]
+    fn test_wal_rotation_and_safe_cleanup() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = dir.path().join("fills.wal");
+        let wal = FillWal::open_with_options(&path, 512, 4, SyncPolicy::Os).unwrap();
+
+        for i in 1..=6 {
+            wal.append_fill(&sample_fact(&format!("t-{i}"), 0.5, 10.0))
+                .unwrap();
+        }
+        assert!(archive_path(&path, 1).exists(), "超过阈值应产生归档 .1");
+
+        let rep = wal.replay_all().unwrap();
+        assert_eq!(rep.facts.len(), 6);
+        assert_eq!(rep.last_seq, 6);
+
+        assert_eq!(wal.cleanup_projected_archives(0).unwrap(), 0);
+        assert!(archive_path(&path, 1).exists());
+
+        let removed = wal.cleanup_projected_archives(6).unwrap();
+        assert!(removed >= 1);
+    }
+
+    #[test]
+    fn test_reconcile_completeness_detects_missing_and_unknown() {
+        let dir = tempfile::tempdir().unwrap();
+        let path = dir.path().join("fills.wal");
+        let wal = FillWal::open(&path).unwrap();
+        wal.append_fill(&sample_fact("t1", 0.5, 10.0)).unwrap();
+        let rep = wal.replay_all().unwrap();
+
+        let remote_ok = vec![RemoteTrade {
+            id: "t1".into(),
+            taker_order_id: "ex-t1".into(),
+            maker_order_id: String::new(),
+            side: "BUY".into(),
+            price: serde_json::json!("0.5"),
+            size: serde_json::json!("10.0"),
+            asset_id: "tok-1".into(),
+        }];
+        assert!(
+            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_ok), true)
+                .is_complete()
+        );
+
+        let mut remote_gap = remote_ok.clone();
+        remote_gap.push(RemoteTrade {
+            id: "t-missing".into(),
+            taker_order_id: "ex-2".into(),
+            maker_order_id: String::new(),
+            side: "BUY".into(),
+            price: serde_json::json!("0.5"),
+            size: serde_json::json!("5.0"),
+            asset_id: "tok-1".into(),
+        });
+        assert!(matches!(
+            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_gap), true),
+            IngestCompleteness::Gap { .. }
+        ));
+
+        assert!(matches!(
+            reconcile_token_completeness("default", "tok-1", &rep, Err("401 unauthorized"), true),
+            IngestCompleteness::Unknown { .. }
+        ));
+        assert!(matches!(
+            reconcile_token_completeness("default", "tok-1", &rep, Ok(&remote_ok), false),
+            IngestCompleteness::Unknown { .. }
+        ));
+    }
+}
````

#### 2.4.3 `src/fast/settlement_repo.rs` —— `AlreadyApplied` 成交集合校验、`pnl_records` 关联、同 token 单 settlement

````diff
diff --git a/polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs b/polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs
new file mode 100644
index 0000000..40e4185
--- /dev/null
+++ b/polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs
@@ -0,0 +1,2350 @@
+//! SettlementAccountingRepo — Settlement D1 事务（MT-P3-03）
+//!
+//! 契约（Round 06 / MT-P3-03）：
+//! 1. **原子性**：`settlements`、`accounting_effects`、`fills` 在同一事务提交；
+//!    任一步失败整笔回滚，不把部分成功当结算成功。
+//! 2. **幂等身份**：`(account_id, settlement_id)`；完全相同的重复请求返回
+//!    `AlreadyApplied`（不产生第二笔 effect）；内容冲突返回 `Conflict`（不覆盖）。
+//! 3. **durable boundary**：`COMMIT`；仅 COMMIT 成功后调用方才能改内存账本。
+//! 4. **COMMIT 歧义**：可注入“已提交但返回错误”的模拟；调用方必须用
+//!    [`SettlementRepo::query_state`] 判定，不得直接重记账。
+//! 5. **不新增 Settlement spool**：重试队列复用 `settlements(PENDING/RETRYABLE)`。
+
+use chrono::{DateTime, TimeZone, Utc};
+use deadpool_postgres::{Manager, ManagerConfig, Pool, RecyclingMethod, Transaction};
+use tokio_postgres::NoTls;
+
+use crate::fast::fill_identity::{
+    digest_hint, fill_set_digest, quantize, CanonicalFill, FEE_SCALE, OUTCOME_SCALE, PNL_SCALE,
+    PRICE_SCALE, SIZE_SCALE,
+};
+use crate::fast::fill_records::compute_pnl;
+use crate::fast::fill_wal::{sha256_hex, FillFact};
+
+pub const PLATFORM: &str = "polymarket";
+
+#[derive(Debug, Clone, PartialEq)]
+pub struct SettlementCommitRequest<'a> {
+    pub account_id: &'a str,
+    pub settlement_id: &'a str,
+    pub token_id: &'a str,
+    pub outcome: f64,
+    pub settlement_ts: u64,
+    pub pnl_delta: f64,
+    /// 待结算的逐笔成交（必须携带 `client_order_id` + `direction`）。
+    pub fills: &'a [FillFact],
+}
+
+#[derive(Debug, Clone, PartialEq)]
+pub enum CommitOutcome {
+    /// 本次真正写入 effect 并更新 settlement / fills。
+    Applied {
+        effect_id: String,
+        fills_updated: usize,
+    },
+    /// 该结算已存在且内容一致；未重复写入。
+    AlreadyApplied { pnl_delta: f64 },
+}
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum SettlementStatus {
+    Missing,
+    Pending,
+    Retryable,
+    Accounted { pnl_delta: String },
+    Failed,
+}
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub struct GateState {
+    pub halted: bool,
+    pub reason: String,
+    pub source: String,
+    pub halted_at: Option<String>,
+    pub cleared_by: String,
+}
+
+/// `clear_halt` 的结果（含清除前状态，供审计）。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub struct ClearHaltResult {
+    pub cleared: bool,
+    pub previous_reason: String,
+    pub previous_source: String,
+}
+
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum SettlementRepoError {
+    Unavailable(String),
+    Db(String),
+    Invalid(String),
+    /// 同一 `(account_id, settlement_id)` 已存在但内容不一致。
+    Conflict {
+        settlement_id: String,
+        reason: String,
+    },
+    /// 目标 settlement 不存在（UPDATE 影响 0 行）。
+    NotFound {
+        settlement_id: String,
+    },
+    /// 成交缺少 PG 投影所需的订单身份/方向。
+    FillIdentity {
+        trade_id: String,
+        reason: String,
+    },
+    /// COMMIT 结果不确定（例如已提交但客户端收到错误）。
+    Ambiguous(String),
+}
+
+impl std::fmt::Display for SettlementRepoError {
+    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
+        match self {
+            SettlementRepoError::Unavailable(s) => write!(f, "PostgreSQL 不可达: {s}"),
+            SettlementRepoError::Db(s) => write!(f, "PostgreSQL 执行失败: {s}"),
+            SettlementRepoError::Invalid(s) => write!(f, "结算请求非法: {s}"),
+            SettlementRepoError::Conflict {
+                settlement_id,
+                reason,
+            } => write!(f, "结算身份冲突 settlement_id={settlement_id}: {reason}"),
+            SettlementRepoError::NotFound { settlement_id } => {
+                write!(f, "结算记录不存在 settlement_id={settlement_id}")
+            }
+            SettlementRepoError::FillIdentity { trade_id, reason } => {
+                write!(f, "成交缺少投影身份 trade_id={trade_id}: {reason}")
+            }
+            SettlementRepoError::Ambiguous(s) => write!(f, "COMMIT 结果不确定: {s}"),
+        }
+    }
+}
+
+/// 测试用 COMMIT 故障注入。
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum CommitPolicy {
+    /// 生产默认：真实 COMMIT。
+    Os,
+    /// 测试：真实 COMMIT 成功后返回 `Ambiguous`（模拟“已提交但客户端未知”）。
+    AmbiguousOnce,
+}
+
+pub struct SettlementRepo {
+    pool: Pool,
+    policy: std::sync::Mutex<CommitPolicy>,
+}
+
+impl SettlementRepo {
+    pub fn from_conn_str(conn_str: &str, max_size: usize) -> Result<Self, String> {
+        let mut cfg: tokio_postgres::Config = conn_str
+            .parse()
+            .map_err(|e| format!("解析 PostgreSQL 连接串失败: {e}"))?;
+        cfg.connect_timeout(std::time::Duration::from_secs(5));
+        let mgr = Manager::from_config(
+            cfg,
+            NoTls,
+            ManagerConfig {
+                recycling_method: RecyclingMethod::Fast,
+            },
+        );
+        let pool = Pool::builder(mgr)
+            .max_size(max_size.max(1))
+            .build()
+            .map_err(|e| format!("构建 PostgreSQL 连接池失败: {e}"))?;
+        Ok(Self {
+            pool,
+            policy: std::sync::Mutex::new(CommitPolicy::Os),
+        })
+    }
+
+    pub fn set_commit_policy(&self, policy: CommitPolicy) {
+        *self.policy.lock().unwrap() = policy;
+    }
+
+    /// 连接池引用（供测试初始化 schema）。
+    pub fn pool(&self) -> &Pool {
+        &self.pool
+    }
+
+    /// 结算 D1：同一事务写 `settlements` + `accounting_effects` + `fills`。
+    pub async fn commit_settlement(
+        &self,
+        req: &SettlementCommitRequest<'_>,
+    ) -> Result<CommitOutcome, SettlementRepoError> {
+        validate_request(req)?;
+
+        let mut client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let tx = client
+            .transaction()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+
+        let ts = to_ts(req.settlement_ts)?;
+        let outcome = num_outcome(req.outcome)?;
+        let pnl = num_pnl(req.pnl_delta)?;
+        // 结算身份（effect 主键派生）；用于 AlreadyApplied 的关联校验与首次写入。
+        let effect_id = effect_identity(req)?;
+
+        // P0-01：同一 token 只允许一个 ACCOUNTED settlement_id；否则拒绝，
+        // 避免用不同 settlement_id 重复结算同一市场。
+        let other = tx
+            .query_opt(
+                "SELECT settlement_id FROM accounting_effects
+                  WHERE account_id = $1 AND token_id = $2
+                    AND settlement_id <> $3
+                  LIMIT 1",
+                &[&req.account_id, &req.token_id, &req.settlement_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("token 结算身份检查失败: {e}")))?;
+        if let Some(row) = other {
+            let other_sid: String = row.get(0);
+            return Err(SettlementRepoError::Conflict {
+                settlement_id: req.settlement_id.to_string(),
+                reason: format!(
+                    "token 已由其他 settlement_id 结算: {other_sid}（禁止同 token 多结算身份）"
+                ),
+            });
+        }
+
+        // 1) 确保 settlement 行存在（PENDING）；已有则保持原状态。
+        tx.execute(
+            "INSERT INTO settlements (
+                 account_id, settlement_id, platform, token_id, outcome,
+                 settlement_ts, status, received_at
+             )
+             VALUES ($1, $2, $3, $4, $5::text::numeric, $6, 'PENDING', $6)
+             ON CONFLICT (account_id, settlement_id) DO NOTHING",
+            &[
+                &req.account_id,
+                &req.settlement_id,
+                &PLATFORM,
+                &req.token_id,
+                &outcome,
+                &ts,
+            ],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("settlements upsert 失败: {e}")))?;
+
+        // 2) 冲突检查：已存在的 effect 是否与本次 canonical 内容完全一致。
+        let existing = tx
+            .query_opt(
+                "SELECT
+                     (token_id = $3)                          AS token_eq,
+                     (outcome = $4::text::numeric)            AS outcome_eq,
+                     (settlement_ts = $5)                     AS ts_eq,
+                     (pnl_delta = $6::text::numeric)          AS pnl_eq,
+                     pnl_delta::text                          AS pnl_text
+                 FROM accounting_effects
+                 WHERE account_id = $1 AND settlement_id = $2",
+                &[
+                    &req.account_id,
+                    &req.settlement_id,
+                    &req.token_id,
+                    &outcome,
+                    &ts,
+                    &pnl,
+                ],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("effect 冲突检查失败: {e}")))?;
+
+        if let Some(row) = existing {
+            let checks = [
+                ("token_id", row.get::<_, bool>("token_eq")),
+                ("outcome", row.get::<_, bool>("outcome_eq")),
+                ("settlement_ts", row.get::<_, bool>("ts_eq")),
+                ("pnl_delta", row.get::<_, bool>("pnl_eq")),
+            ];
+            let mismatched: Vec<&str> = checks
+                .iter()
+                .filter(|(_, ok)| !ok)
+                .map(|(name, _)| *name)
+                .collect();
+            if !mismatched.is_empty() {
+                return Err(SettlementRepoError::Conflict {
+                    settlement_id: req.settlement_id.to_string(),
+                    reason: format!(
+                        "与既有 accounting_effects 不一致: {}",
+                        mismatched.join(", ")
+                    ),
+                });
+            }
+            // 内容一致后，仍必须验证「持久化成交集合」与「settlement 行关联」；
+            // 仅凭 canonical fields / 总 PnL 不能认定同一结算（P0-01 / P1-08）。
+            validate_already_applied(&*tx, req, &effect_id).await?;
+
+            // 确保 settlement 已标记 ACCOUNTED（崩溃恢复场景）。
+            tx.execute(
+                "UPDATE settlements
+                    SET status = 'ACCOUNTED', pnl_delta = $3::text::numeric,
+                        processed_at = COALESCE(processed_at, now()), updated_at = now()
+                  WHERE account_id = $1 AND settlement_id = $2
+                    AND status <> 'ACCOUNTED'",
+                &[&req.account_id, &req.settlement_id, &pnl],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("settlement 幂等更新失败: {e}")))?;
+
+            commit(tx, &self.policy).await?;
+            return Ok(CommitOutcome::AlreadyApplied {
+                pnl_delta: row
+                    .get::<_, String>("pnl_text")
+                    .parse()
+                    .unwrap_or(req.pnl_delta),
+            });
+        }
+
+        // 3) 写入 effect。
+        tx.execute(
+            "INSERT INTO accounting_effects (
+                 account_id, settlement_id, token_id, outcome,
+                 pnl_delta, settlement_ts
+             )
+             VALUES ($1, $2, $3, $4::text::numeric, $5::text::numeric, $6)",
+            &[
+                &req.account_id,
+                &req.settlement_id,
+                &req.token_id,
+                &outcome,
+                &pnl,
+                &ts,
+            ],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("accounting_effects 写入失败: {e}")))?;
+
+        // 4) settlement → ACCOUNTED（同一事务）。
+        let updated = tx
+            .execute(
+                "UPDATE settlements
+                    SET status = 'ACCOUNTED', pnl_delta = $3::text::numeric,
+                        accounting_effect_id = $4, processed_at = $5,
+                        attempt_count = attempt_count + 1,
+                        last_error = '', next_attempt_at = NULL, updated_at = now()
+                  WHERE account_id = $1 AND settlement_id = $2
+                    AND status <> 'ACCOUNTED'",
+                &[&req.account_id, &req.settlement_id, &pnl, &effect_id, &ts],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("settlement 更新失败: {e}")))?;
+        if updated != 1 {
+            return Err(SettlementRepoError::Db(
+                "settlement 未从非 ACCOUNTED 状态更新（可能已并发结算）".into(),
+            ));
+        }
+
+        // 5) fills 结算投影 + settlement↔fill 审计关联（同一事务）。
+        //
+        // Schema v3.1 的 `fills` 没有 `settlement_id` 列；`pnl_records` 是现有
+        // 唯一带 `(settlement_id, fill_id)` 的持久化关联表（仅审计用途，不参与
+        // daily PnL 聚合）。在同一 D1 事务内写 `realized_fill` 审计行，作为
+        // `AlreadyApplied` 验证成交集合归属的**原子证据**。
+        let mut fills_updated = 0usize;
+        for fact in req.fills {
+            let (fill_id, order_id) = ensure_fill_settled(&tx, req.account_id, fact, &ts).await?;
+            let amount = compute_pnl(
+                &fact.side,
+                fact.size,
+                fact.filled_price,
+                req.outcome,
+                fact.fee,
+            )
+            .map_err(|e| SettlementRepoError::Invalid(e.to_string()))?;
+            let amount_text = num_pnl(amount)?;
+            tx.execute(
+                "INSERT INTO pnl_records (
+                     platform, account_id, pnl_type, amount, fill_id, order_id,
+                     settlement_id, token_id, accounting_day
+                 )
+                 VALUES ($1, $2, 'realized_fill', $3::text::numeric, $4, $5, $6, $7,
+                         ($8::timestamptz AT TIME ZONE 'UTC')::date)
+                 ON CONFLICT DO NOTHING",
+                &[
+                    &PLATFORM,
+                    &req.account_id,
+                    &amount_text,
+                    &fill_id,
+                    &order_id,
+                    &req.settlement_id,
+                    &req.token_id,
+                    &ts,
+                ],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("pnl_records 审计写入失败: {e}")))?;
+
+            let linked: i64 = tx
+                .query_one(
+                    "SELECT count(*) FROM pnl_records
+                      WHERE platform = $1 AND account_id = $2
+                        AND pnl_type = 'realized_fill'
+                        AND fill_id = $3 AND settlement_id = $4",
+                    &[&PLATFORM, &req.account_id, &fill_id, &req.settlement_id],
+                )
+                .await
+                .map_err(|e| SettlementRepoError::Db(format!("审计关联校验失败: {e}")))?
+                .get(0);
+            if linked != 1 {
+                return Err(SettlementRepoError::Conflict {
+                    settlement_id: req.settlement_id.to_string(),
+                    reason: format!(
+                        "fill_id={fill_id} 已关联其他 settlement_id 或审计关联写入失败"
+                    ),
+                });
+            }
+            fills_updated += 1;
+        }
+
+        commit(tx, &self.policy).await?;
+        Ok(CommitOutcome::Applied {
+            effect_id,
+            fills_updated,
+        })
+    }
+
+    /// 查询持久化权威状态（COMMIT 歧义恢复用）。
+    pub async fn query_state(
+        &self,
+        account_id: &str,
+        settlement_id: &str,
+    ) -> Result<SettlementStatus, SettlementRepoError> {
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let row = client
+            .query_opt(
+                "SELECT status, COALESCE(pnl_delta, 0)::text AS pnl_text
+                   FROM settlements WHERE account_id = $1 AND settlement_id = $2",
+                &[&account_id, &settlement_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(e.to_string()))?;
+        let Some(row) = row else {
+            return Ok(SettlementStatus::Missing);
+        };
+        let status: String = row.get("status");
+        Ok(match status.as_str() {
+            "ACCOUNTED" => SettlementStatus::Accounted {
+                pnl_delta: row.get("pnl_text"),
+            },
+            "PENDING" => SettlementStatus::Pending,
+            "RETRYABLE" => SettlementStatus::Retryable,
+            "FAILED" => SettlementStatus::Failed,
+            other => {
+                return Err(SettlementRepoError::Db(format!(
+                    "未知 settlement status: {other}"
+                )))
+            }
+        })
+    }
+
+    /// 只读验证“本次请求是否与已持久化结算完全一致”（不写任何状态）。
+    ///
+    /// 用于内存成交已被结算（Preview 为空）时确认 `AlreadyApplied`；调用方不得
+    /// 在未验证的情况下仅凭 `ACCOUNTED` 返回成功。
+    pub async fn verify_already_applied(
+        &self,
+        req: &SettlementCommitRequest<'_>,
+    ) -> Result<CommitOutcome, SettlementRepoError> {
+        validate_request(req)?;
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let effect_id = effect_identity(req)?;
+        let exists = client
+            .query_opt(
+                "SELECT 1 FROM accounting_effects
+                  WHERE account_id = $1 AND settlement_id = $2",
+                &[&req.account_id, &req.settlement_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("effect 存在性检查失败: {e}")))?;
+        if exists.is_none() {
+            return Err(SettlementRepoError::NotFound {
+                settlement_id: req.settlement_id.to_string(),
+            });
+        }
+        validate_already_applied(&**client, req, &effect_id).await?;
+        Ok(CommitOutcome::AlreadyApplied {
+            pnl_delta: req.pnl_delta,
+        })
+    }
+
+    /// 标记可重试（持久化重试队列，复用 `settlements`）。
+    pub async fn mark_retryable(
+        &self,
+        account_id: &str,
+        settlement_id: &str,
+        error: &str,
+        next_attempt_ts: Option<u64>,
+    ) -> Result<(), SettlementRepoError> {
+        let next = match next_attempt_ts {
+            Some(ts) => Some(to_ts(ts)?),
+            None => None,
+        };
+        // P1-03：先区分终态/缺失；ACCOUNTED 为不可逆终态，标记重试应为幂等 no-op。
+        match self.query_state(account_id, settlement_id).await? {
+            SettlementStatus::Missing => {
+                return Err(SettlementRepoError::NotFound {
+                    settlement_id: settlement_id.to_string(),
+                })
+            }
+            SettlementStatus::Accounted { .. } => return Ok(()),
+            _ => {}
+        }
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let n = client
+            .execute(
+                "UPDATE settlements
+                    SET status = 'RETRYABLE', attempt_count = attempt_count + 1,
+                        last_error = $3, next_attempt_at = $4, updated_at = now()
+                  WHERE account_id = $1 AND settlement_id = $2
+                    AND status <> 'ACCOUNTED'",
+                &[&account_id, &settlement_id, &error, &next],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("mark_retryable 失败: {e}")))?;
+        if n == 0 {
+            return Err(SettlementRepoError::NotFound {
+                settlement_id: settlement_id.to_string(),
+            });
+        }
+        Ok(())
+    }
+
+    /// 标记死信：`FAILED` + `system_events(critical)`（同一事务）。
+    pub async fn mark_failed(
+        &self,
+        account_id: &str,
+        settlement_id: &str,
+        error: &str,
+    ) -> Result<(), SettlementRepoError> {
+        let mut client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let tx = client
+            .transaction()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        // P1-08：已有 accounting_effect 的结算不得标为 FAILED（账务事实不可被死信覆盖）。
+        let has_effect = tx
+            .query_opt(
+                "SELECT 1 FROM accounting_effects
+                  WHERE account_id = $1 AND settlement_id = $2",
+                &[&account_id, &settlement_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("mark_failed effect 检查失败: {e}")))?
+            .is_some();
+        if has_effect {
+            return Err(SettlementRepoError::Conflict {
+                settlement_id: settlement_id.to_string(),
+                reason: "已存在 accounting_effect，禁止标记 FAILED".into(),
+            });
+        }
+        let n = tx
+            .execute(
+                "UPDATE settlements
+                    SET status = 'FAILED', last_error = $3, updated_at = now()
+                  WHERE account_id = $1 AND settlement_id = $2
+                    AND status <> 'ACCOUNTED'",
+                &[&account_id, &settlement_id, &error],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("mark_failed 失败: {e}")))?;
+        if n == 0 {
+            return Err(SettlementRepoError::NotFound {
+                settlement_id: settlement_id.to_string(),
+            });
+        }
+        tx.execute(
+            "INSERT INTO system_events (component, event_type, severity, payload)
+             VALUES ('settlement', 'dead_letter', 'critical',
+                     jsonb_build_object(
+                         'account_id', $1::text,
+                         'settlement_id', $2::text,
+                         'error', $3::text
+                     ))",
+            &[&account_id, &settlement_id, &error],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("system_events 写入失败: {e}")))?;
+        tx.commit()
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("mark_failed COMMIT 失败: {e}")))?;
+        Ok(())
+    }
+
+    /// 从 `accounting_effects` 汇总指定 UTC 日的权威 PnL（禁止使用 `pnl_records`）。
+    pub async fn daily_pnl_utc(
+        &self,
+        account_id: &str,
+        utc_day: &str,
+    ) -> Result<f64, SettlementRepoError> {
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let row = client
+            .query_one(
+                "SELECT COALESCE(SUM(pnl_delta), 0)::text AS total
+                   FROM accounting_effects
+                  WHERE account_id = $1
+                    AND (settlement_ts AT TIME ZONE 'UTC')::date = $2::text::date",
+                &[&account_id, &utc_day],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("daily_pnl 查询失败: {e}")))?;
+        let total: String = row.get("total");
+        total
+            .parse::<f64>()
+            .map_err(|e| SettlementRepoError::Db(format!("daily_pnl 解析失败: {e}")))
+    }
+
+    /// 持久化 Halt 闩锁。
+    pub async fn persist_halt(
+        &self,
+        account_id: &str,
+        reason: &str,
+        source: &str,
+    ) -> Result<(), SettlementRepoError> {
+        if reason.trim().is_empty() || source.trim().is_empty() {
+            return Err(SettlementRepoError::Invalid(
+                "persist_halt 需要非空 reason 与 source".into(),
+            ));
+        }
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        client
+            .execute(
+                "INSERT INTO settlement_gate_state
+                     (account_id, halted, reason, source, halted_at)
+                 VALUES ($1, true, $2, $3, now())
+                 ON CONFLICT (account_id) DO UPDATE
+                    SET halted = true, reason = EXCLUDED.reason,
+                        source = EXCLUDED.source, halted_at = now(),
+                        cleared_at = NULL, cleared_by = '', updated_at = now()",
+                &[&account_id, &reason, &source],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("persist_halt 失败: {e}")))?;
+        Ok(())
+    }
+
+    pub async fn load_gate_state(
+        &self,
+        account_id: &str,
+    ) -> Result<Option<GateState>, SettlementRepoError> {
+        let client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let row = client
+            .query_opt(
+                "SELECT halted, reason, source, halted_at::text AS halted_at, cleared_by
+                   FROM settlement_gate_state WHERE account_id = $1",
+                &[&account_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("load_gate_state 失败: {e}")))?;
+        Ok(row.map(|r| GateState {
+            halted: r.get("halted"),
+            reason: r.get("reason"),
+            source: r.get("source"),
+            halted_at: r.get("halted_at"),
+            cleared_by: r.get("cleared_by"),
+        }))
+    }
+
+    /// 受控清除 Halt：必须提供操作者、恢复依据，并显式确认根因已修复。
+    ///
+    /// 清除与审计（`system_events.halt_cleared`）在同一事务内完成；未 Halt 时
+    /// 返回 `cleared=false` 并保留原状态（不伪造“已清除”）。
+    pub async fn clear_halt(
+        &self,
+        account_id: &str,
+        actor: &str,
+        reason: &str,
+        recovery_confirmed: bool,
+    ) -> Result<ClearHaltResult, SettlementRepoError> {
+        if actor.trim().is_empty() {
+            return Err(SettlementRepoError::Invalid(
+                "clear_halt 需要明确的操作者（审计要求）".into(),
+            ));
+        }
+        if reason.trim().is_empty() {
+            return Err(SettlementRepoError::Invalid(
+                "clear_halt 需要恢复依据/修复说明（审计要求）".into(),
+            ));
+        }
+        if !recovery_confirmed {
+            return Err(SettlementRepoError::Invalid(
+                "clear_halt 必须先确认根因已修复（recovery_confirmed=true）".into(),
+            ));
+        }
+        let mut client = self
+            .pool
+            .get()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+        let tx = client
+            .transaction()
+            .await
+            .map_err(|e| SettlementRepoError::Unavailable(e.to_string()))?;
+
+        let row = tx
+            .query_opt(
+                "SELECT halted, reason, source
+                   FROM settlement_gate_state
+                  WHERE account_id = $1
+                  FOR UPDATE",
+                &[&account_id],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("clear_halt 读取失败: {e}")))?;
+        let Some(row) = row else {
+            return Err(SettlementRepoError::NotFound {
+                settlement_id: account_id.to_string(),
+            });
+        };
+        let halted: bool = row.get("halted");
+        let previous_reason: String = row.get("reason");
+        let previous_source: String = row.get("source");
+        if !halted {
+            tx.commit()
+                .await
+                .map_err(|e| SettlementRepoError::Db(format!("clear_halt COMMIT 失败: {e}")))?;
+            return Ok(ClearHaltResult {
+                cleared: false,
+                previous_reason,
+                previous_source,
+            });
+        }
+
+        let n = tx
+            .execute(
+                "UPDATE settlement_gate_state
+                    SET halted = false, cleared_at = now(), cleared_by = $2,
+                        reason = '', updated_at = now()
+                  WHERE account_id = $1 AND halted = true",
+                &[&account_id, &actor],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("clear_halt 失败: {e}")))?;
+        if n != 1 {
+            return Err(SettlementRepoError::Db(
+                "clear_halt 未命中预期行（并发状态变化）".into(),
+            ));
+        }
+        tx.execute(
+            "INSERT INTO system_events (component, event_type, severity, payload)
+             VALUES ('settlement', 'halt_cleared', 'warning',
+                     jsonb_build_object(
+                         'account_id', $1::text,
+                         'actor', $2::text,
+                         'reason', $3::text,
+                         'previous_reason', $4::text,
+                         'previous_source', $5::text
+                     ))",
+            &[
+                &account_id,
+                &actor,
+                &reason,
+                &previous_reason,
+                &previous_source,
+            ],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("halt 审计写入失败: {e}")))?;
+        tx.commit()
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("clear_halt COMMIT 失败: {e}")))?;
+
+        Ok(ClearHaltResult {
+            cleared: true,
+            previous_reason,
+            previous_source,
+        })
+    }
+}
+
+fn validate_request(req: &SettlementCommitRequest<'_>) -> Result<(), SettlementRepoError> {
+    if req.account_id.trim().is_empty() {
+        return Err(SettlementRepoError::Invalid("account_id 为空".into()));
+    }
+    if req.settlement_id.trim().is_empty() {
+        return Err(SettlementRepoError::Invalid("settlement_id 为空".into()));
+    }
+    if req.token_id.trim().is_empty() {
+        return Err(SettlementRepoError::Invalid("token_id 为空".into()));
+    }
+    if !req.outcome.is_finite() || !(0.0..=1.0).contains(&req.outcome) {
+        return Err(SettlementRepoError::Invalid(format!(
+            "outcome 非法: {}",
+            req.outcome
+        )));
+    }
+    if req.settlement_ts == 0 {
+        return Err(SettlementRepoError::Invalid("settlement_ts 为 0".into()));
+    }
+    if !req.pnl_delta.is_finite() {
+        return Err(SettlementRepoError::Invalid("pnl_delta 非有限".into()));
+    }
+    for fact in req.fills {
+        if fact.account_id != req.account_id {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交账户不一致 trade_id={}",
+                fact.trade_id
+            )));
+        }
+        if fact.token_id != req.token_id {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 token 不一致 trade_id={}",
+                fact.trade_id
+            )));
+        }
+        if !matches!(fact.side.as_str(), "BUY" | "SELL") {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 side 非法 trade_id={} side={}",
+                fact.trade_id, fact.side
+            )));
+        }
+        if !fact.limit_price.is_finite() || fact.limit_price <= 0.0 {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 limit_price 非法 trade_id={} value={}",
+                fact.trade_id, fact.limit_price
+            )));
+        }
+        if !fact.filled_price.is_finite() || !(0.0..=1.0).contains(&fact.filled_price) {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 filled_price 非法 trade_id={} value={}",
+                fact.trade_id, fact.filled_price
+            )));
+        }
+        if !fact.size.is_finite() || fact.size <= 0.0 {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 size 非法 trade_id={} value={}",
+                fact.trade_id, fact.size
+            )));
+        }
+        if !fact.fee.is_finite() || fact.fee < 0.0 {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 fee 非法 trade_id={} value={}",
+                fact.trade_id, fact.fee
+            )));
+        }
+        if fact.filled_at == 0 {
+            return Err(SettlementRepoError::Invalid(format!(
+                "成交 filled_at 为 0 trade_id={}",
+                fact.trade_id
+            )));
+        }
+        if fact
+            .client_order_id
+            .as_deref()
+            .unwrap_or("")
+            .trim()
+            .is_empty()
+        {
+            return Err(SettlementRepoError::FillIdentity {
+                trade_id: fact.trade_id.clone(),
+                reason: "缺少 client_order_id".into(),
+            });
+        }
+        if !matches!(fact.direction.as_deref(), Some("BUY_YES") | Some("BUY_NO")) {
+            return Err(SettlementRepoError::FillIdentity {
+                trade_id: fact.trade_id.clone(),
+                reason: "缺少权威方向 BUY_YES/BUY_NO".into(),
+            });
+        }
+    }
+    Ok(())
+}
+
+/// `AlreadyApplied` 的完整身份校验（P0-01 / P1-08）：
+/// 1. `settlements` 行存在、`ACCOUNTED`、`accounting_effect_id` 与本次派生一致；
+/// 2. settlement 行的 token / outcome / ts / pnl 与 effect 一致；
+/// 3. **数据库已持久化的成交集合**（按 token + settled_at 关联）与本次 `req.fills`
+///    的规范化摘要完全一致。
+///
+/// 说明：`fills` 表没有 `settlement_id` 外键（Schema v3.1 冻结），因此用
+/// `(account_id, token_id, status='settled', settled_at = settlement_ts)` 关联。
+/// 二元市场每个 token 只结算一次，该关联在当前模型内唯一。
+async fn validate_already_applied<C: tokio_postgres::GenericClient + Sync>(
+    client: &C,
+    req: &SettlementCommitRequest<'_>,
+    expected_effect_id: &str,
+) -> Result<(), SettlementRepoError> {
+    let conflict = |reason: String| SettlementRepoError::Conflict {
+        settlement_id: req.settlement_id.to_string(),
+        reason,
+    };
+
+    // 1) settlement 行与 effect 关联。
+    let row = client
+        .query_opt(
+            "SELECT status,
+                    COALESCE(accounting_effect_id, '')      AS effect_id,
+                    token_id,
+                    outcome::text                            AS outcome_text,
+                    EXTRACT(EPOCH FROM settlement_ts)::bigint AS ts_epoch,
+                    COALESCE(pnl_delta, 0)::text             AS pnl_text
+               FROM settlements
+              WHERE account_id = $1 AND settlement_id = $2",
+            &[&req.account_id, &req.settlement_id],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("settlement 行校验失败: {e}")))?;
+    let Some(row) = row else {
+        return Err(conflict(
+            "accounting_effects 存在但 settlements 行缺失（关联损坏）".into(),
+        ));
+    };
+    let status: String = row.get("status");
+    if status != "ACCOUNTED" {
+        return Err(conflict(format!(
+            "accounting_effects 存在但 settlement status={status}（期望 ACCOUNTED）"
+        )));
+    }
+    let effect_id: String = row.get("effect_id");
+    if effect_id != expected_effect_id {
+        return Err(conflict(format!(
+            "settlement.accounting_effect_id 与派生 effect 不一致: db={effect_id} expected={expected_effect_id}"
+        )));
+    }
+    let token_id: String = row.get("token_id");
+    if token_id != req.token_id {
+        return Err(conflict(format!(
+            "settlement.token_id 不一致: db={token_id} req={}",
+            req.token_id
+        )));
+    }
+    let outcome_text: String = row.get("outcome_text");
+    if num_outcome_text(&outcome_text)? != num_outcome(req.outcome)? {
+        return Err(conflict(format!(
+            "settlement.outcome 不一致: db={outcome_text} req={}",
+            req.outcome
+        )));
+    }
+    let ts_epoch: i64 = row.get("ts_epoch");
+    let req_ts = i64::try_from(req.settlement_ts)
+        .map_err(|_| SettlementRepoError::Invalid("settlement_ts 超出 i64".into()))?;
+    if ts_epoch != req_ts {
+        return Err(conflict(format!(
+            "settlement.settlement_ts 不一致: db={ts_epoch} req={}",
+            req.settlement_ts
+        )));
+    }
+    let pnl_text: String = row.get("pnl_text");
+    if num_pnl_text(&pnl_text)? != num_pnl(req.pnl_delta)? {
+        return Err(conflict(format!(
+            "settlement.pnl_delta 与本次请求不一致: db={pnl_text} req={}",
+            req.pnl_delta
+        )));
+    }
+
+    // 2) 数据库已持久化的成交集合（`pnl_records` 审计关联）。
+    let rows = client
+        .query(
+            "SELECT f.trade_id,
+                    f.exchange_order_id,
+                    f.client_order_id,
+                    o.direction,
+                    f.token_id,
+                    f.side,
+                    COALESCE(f.limit_price::text, '0') AS limit_price,
+                    f.filled_price::text          AS filled_price,
+                    f.size::text                  AS size,
+                    f.fee::text                   AS fee,
+                    f.fee_rate_bps::text          AS fee_rate_bps,
+                    EXTRACT(EPOCH FROM f.filled_at)::bigint AS filled_at
+               FROM pnl_records p
+               JOIN fills f ON f.fill_id = p.fill_id
+               LEFT JOIN orders o ON o.order_id = f.order_id
+              WHERE p.platform = $1
+                AND p.account_id = $2
+                AND p.settlement_id = $3
+                AND p.pnl_type = 'realized_fill'",
+            &[&PLATFORM, &req.account_id, &req.settlement_id],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("已持久化成交集合查询失败: {e}")))?;
+
+    let mut db_fills = Vec::with_capacity(rows.len());
+    for row in &rows {
+        let client_order_id: Option<String> = row.get("client_order_id");
+        let direction: Option<String> = row.get("direction");
+        let fee_rate_bps: Option<String> = row.get("fee_rate_bps");
+        db_fills.push(
+            CanonicalFill::from_db_parts(
+                row.get("trade_id"),
+                row.get("exchange_order_id"),
+                client_order_id.as_deref(),
+                direction.as_deref(),
+                row.get("token_id"),
+                row.get("side"),
+                row.get("limit_price"),
+                row.get("filled_price"),
+                row.get("size"),
+                row.get("fee"),
+                fee_rate_bps.as_deref(),
+                row.get("filled_at"),
+            )
+            .map_err(|e| SettlementRepoError::Db(format!("DB 成交规范化失败: {e}")))?,
+        );
+    }
+    let mut req_fills = Vec::with_capacity(req.fills.len());
+    for fact in req.fills {
+        req_fills.push(CanonicalFill::from_fact(fact).map_err(SettlementRepoError::Invalid)?);
+    }
+
+    let db_digest =
+        fill_set_digest(&mut db_fills).map_err(|e| conflict(format!("DB 成交集合非法: {e}")))?;
+    let req_digest = fill_set_digest(&mut req_fills)
+        .map_err(|e| SettlementRepoError::Invalid(format!("请求成交集合非法: {e}")))?;
+
+    if db_digest != req_digest {
+        return Err(conflict(format!(
+            "持久化成交集合与本次请求不一致（{}）db={} req={}",
+            digest_hint(&db_fills, &req_fills),
+            &db_digest[..12.min(db_digest.len())],
+            &req_digest[..12.min(req_digest.len())],
+        )));
+    }
+    Ok(())
+}
+
+fn effect_identity(req: &SettlementCommitRequest<'_>) -> Result<String, SettlementRepoError> {
+    let raw = format!(
+        "{}|{}|{}|{}|{}|{}",
+        req.account_id,
+        req.settlement_id,
+        req.token_id,
+        req.outcome,
+        req.settlement_ts,
+        req.pnl_delta
+    );
+    Ok(format!("eff-{}", &sha256_hex(raw.as_bytes())[..32]))
+}
+
+async fn ensure_fill_settled(
+    tx: &Transaction<'_>,
+    account_id: &str,
+    fact: &FillFact,
+    settled_at: &DateTime<Utc>,
+) -> Result<(i64, i64), SettlementRepoError> {
+    let client_order_id = fact.client_order_id.clone().unwrap();
+    let direction = fact.direction.clone().unwrap();
+    let size = num_size(fact.size)?;
+    let limit_price = num_price(fact.limit_price)?;
+    let filled_price = num_price(fact.filled_price)?;
+    let fee = num_fee(fact.fee)?;
+    let fee_rate_bps = fact.fee_rate_bps.map(|v| v.to_string());
+    let filled_at = to_ts(fact.filled_at)?;
+
+    // 1) 保证订单行存在并与 token/side/direction 一致。
+    let order_row = tx
+        .query_opt(
+            "INSERT INTO orders (
+                 platform, account_id, client_order_id, exchange_order_id,
+                 token_id, side, direction, requested_size,
+                 filled_size, remaining_size, status, metadata
+             )
+             VALUES (
+                 'polymarket', $1, $2, $3, $4, $5, $6,
+                 $7::text::numeric, 0, $7::text::numeric, 'received',
+                 '{\"source\":\"settlement_d1\"}'::jsonb
+             )
+             ON CONFLICT (platform, client_order_id)
+             DO UPDATE SET
+                 exchange_order_id = CASE
+                     WHEN orders.exchange_order_id = '' THEN EXCLUDED.exchange_order_id
+                     ELSE orders.exchange_order_id
+                 END,
+                 updated_at = now()
+             RETURNING order_id, token_id, side, direction, exchange_order_id",
+            &[
+                &account_id,
+                &client_order_id,
+                &fact.exchange_order_id,
+                &fact.token_id,
+                &fact.side,
+                &direction,
+                &size,
+            ],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("orders upsert 失败: {e}")))?
+        .ok_or_else(|| SettlementRepoError::Db("orders upsert 未返回行".into()))?;
+
+    let order_id: i64 = order_row.get("order_id");
+    let existing_token: String = order_row.get("token_id");
+    let existing_side: String = order_row.get("side");
+    let existing_direction: String = order_row.get("direction");
+    let existing_exchange: String = order_row.get("exchange_order_id");
+    if existing_token != fact.token_id
+        || existing_side != fact.side
+        || existing_direction != direction
+    {
+        return Err(SettlementRepoError::Conflict {
+            settlement_id: fact.trade_id.clone(),
+            reason: format!("订单 {client_order_id} 的 token/side/direction 不一致"),
+        });
+    }
+    // P2-04：已有订单的交易所订单号必须一致（空值允许被本次填入）。
+    if !existing_exchange.trim().is_empty() && existing_exchange != fact.exchange_order_id {
+        return Err(SettlementRepoError::Conflict {
+            settlement_id: fact.trade_id.clone(),
+            reason: format!(
+                "订单 {client_order_id} 的 exchange_order_id 不一致: db={existing_exchange} req={}",
+                fact.exchange_order_id
+            ),
+        });
+    }
+
+    // 2) 插入 fill（幂等）；首次插入才累加订单聚合。
+    let inserted = tx
+        .query_opt(
+            "INSERT INTO fills (
+                 platform, account_id, order_id, client_order_id,
+                 exchange_order_id, trade_id, token_id, side,
+                 limit_price, filled_price, size, fee, status, filled_at,
+                 source, exchange_trade_ts, fee_rate_bps
+             )
+             VALUES (
+                 'polymarket', $1, $2, $3, $4, $5, $6, $7,
+                 $8::text::numeric, $9::text::numeric, $10::text::numeric,
+                 $11::text::numeric, 'settled', $12, 'wal_projection', $12,
+                 $13::text::numeric
+             )
+             ON CONFLICT (platform, account_id, trade_id)
+                 WHERE trade_id <> ''
+             DO NOTHING
+             RETURNING fill_id",
+            &[
+                &account_id,
+                &order_id,
+                &client_order_id,
+                &fact.exchange_order_id,
+                &fact.trade_id,
+                &fact.token_id,
+                &fact.side,
+                &limit_price,
+                &filled_price,
+                &size,
+                &fee,
+                &filled_at,
+                &fee_rate_bps,
+            ],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("fills upsert 失败: {e}")))?;
+
+    if inserted.is_some() {
+        // P2-03：结算投影首次创建订单时 `requested_size = 本笔 size`（订单原始委托量未知，
+        // 不得伪造）；随成交累计后按“已成交量是否覆盖 requested_size”推进状态。
+        tx.execute(
+            "UPDATE orders
+                SET filled_size = filled_size + $2::text::numeric,
+                    requested_size = GREATEST(requested_size, filled_size + $2::text::numeric),
+                    remaining_size = GREATEST(requested_size, filled_size + $2::text::numeric)
+                                     - (filled_size + $2::text::numeric),
+                    status = CASE
+                        WHEN status IN ('filled', 'cancelled') THEN status
+                        WHEN filled_size + $2::text::numeric >= requested_size THEN 'filled'
+                        ELSE 'partial_filled'
+                    END,
+                    updated_at = now()
+              WHERE order_id = $1",
+            &[&order_id, &size],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("orders 聚合更新失败: {e}")))?;
+    } else {
+        // 已存在 → 校验关键字段，冲突不得覆盖。
+        let row = tx
+            .query_opt(
+                "SELECT
+                     (order_id = $3)                        AS order_eq,
+                     (client_order_id = $4)                 AS client_eq,
+                     (exchange_order_id = $5)               AS exchange_eq,
+                     (side = $6)                            AS side_eq,
+                     (token_id = $7)                        AS token_eq,
+                     (filled_price = $8::text::numeric)     AS price_eq,
+                     (size = $9::text::numeric)             AS size_eq,
+                     (fee = $10::text::numeric)             AS fee_eq,
+                     (limit_price IS NOT DISTINCT FROM $11::text::numeric) AS limit_eq,
+                     (filled_at = $12)                      AS filled_at_eq,
+                     (fee_rate_bps IS NOT DISTINCT FROM $13::text::numeric) AS fee_bps_eq
+                 FROM fills
+                 WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
+                &[
+                    &account_id,
+                    &fact.trade_id,
+                    &order_id,
+                    &client_order_id,
+                    &fact.exchange_order_id,
+                    &fact.side,
+                    &fact.token_id,
+                    &filled_price,
+                    &size,
+                    &fee,
+                    &limit_price,
+                    &filled_at,
+                    &fee_rate_bps,
+                ],
+            )
+            .await
+            .map_err(|e| SettlementRepoError::Db(format!("fills 冲突校验失败: {e}")))?;
+        if let Some(row) = row {
+            let checks = [
+                ("order_id", row.get::<_, bool>("order_eq")),
+                ("client_order_id", row.get::<_, bool>("client_eq")),
+                ("exchange_order_id", row.get::<_, bool>("exchange_eq")),
+                ("side", row.get::<_, bool>("side_eq")),
+                ("token_id", row.get::<_, bool>("token_eq")),
+                ("filled_price", row.get::<_, bool>("price_eq")),
+                ("size", row.get::<_, bool>("size_eq")),
+                ("fee", row.get::<_, bool>("fee_eq")),
+                ("limit_price", row.get::<_, bool>("limit_eq")),
+                ("filled_at", row.get::<_, bool>("filled_at_eq")),
+                ("fee_rate_bps", row.get::<_, bool>("fee_bps_eq")),
+            ];
+            let mismatched: Vec<&str> = checks
+                .iter()
+                .filter(|(_, ok)| !ok)
+                .map(|(name, _)| *name)
+                .collect();
+            if !mismatched.is_empty() {
+                return Err(SettlementRepoError::Conflict {
+                    settlement_id: fact.trade_id.clone(),
+                    reason: format!("成交字段与既有 fill 不一致: {}", mismatched.join(", ")),
+                });
+            }
+        }
+    }
+
+    // 3) 结算状态与时间（幂等更新）。
+    tx.execute(
+        "UPDATE fills
+            SET status = 'settled', settled_at = $3
+          WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
+        &[&account_id, &fact.trade_id, settled_at],
+    )
+    .await
+    .map_err(|e| SettlementRepoError::Db(format!("fills 结算更新失败: {e}")))?;
+
+    let fill_id: i64 = tx
+        .query_one(
+            "SELECT fill_id FROM fills
+              WHERE platform = 'polymarket' AND account_id = $1 AND trade_id = $2",
+            &[&account_id, &fact.trade_id],
+        )
+        .await
+        .map_err(|e| SettlementRepoError::Db(format!("读取 fill_id 失败: {e}")))?
+        .get(0);
+
+    Ok((fill_id, order_id))
+}
+
+async fn commit(
+    tx: Transaction<'_>,
+    policy: &std::sync::Mutex<CommitPolicy>,
+) -> Result<(), SettlementRepoError> {
+    let ambiguous = {
+        let mut p = policy.lock().unwrap();
+        if *p == CommitPolicy::AmbiguousOnce {
+            *p = CommitPolicy::Os;
+            true
+        } else {
+            false
+        }
+    };
+    tx.commit().await.map_err(|e| {
+        // COMMIT 阶段失败可能是“服务端已提交、客户端收到错误”，
+        // 不得归类为确定失败；必须由调用方按 (account_id, settlement_id) 查询判定。
+        SettlementRepoError::Ambiguous(format!("COMMIT 结果不确定: {e}"))
+    })?;
+    if ambiguous {
+        return Err(SettlementRepoError::Ambiguous(
+            "模拟：COMMIT 已成功但客户端收到错误".into(),
+        ));
+    }
+    Ok(())
+}
+
+fn num_price(v: f64) -> Result<String, SettlementRepoError> {
+    quantize(v, PRICE_SCALE, "price").map_err(SettlementRepoError::Invalid)
+}
+
+fn num_size(v: f64) -> Result<String, SettlementRepoError> {
+    quantize(v, SIZE_SCALE, "size").map_err(SettlementRepoError::Invalid)
+}
+
+fn num_fee(v: f64) -> Result<String, SettlementRepoError> {
+    quantize(v, FEE_SCALE, "fee").map_err(SettlementRepoError::Invalid)
+}
+
+fn num_outcome(v: f64) -> Result<String, SettlementRepoError> {
+    quantize(v, OUTCOME_SCALE, "outcome").map_err(SettlementRepoError::Invalid)
+}
+
+fn num_pnl(v: f64) -> Result<String, SettlementRepoError> {
+    quantize(v, PNL_SCALE, "pnl").map_err(SettlementRepoError::Invalid)
+}
+
+fn num_outcome_text(text: &str) -> Result<String, SettlementRepoError> {
+    crate::fast::fill_identity::quantize_text(text, OUTCOME_SCALE, "outcome")
+        .map_err(SettlementRepoError::Invalid)
+}
+
+fn num_pnl_text(text: &str) -> Result<String, SettlementRepoError> {
+    crate::fast::fill_identity::quantize_text(text, PNL_SCALE, "pnl")
+        .map_err(SettlementRepoError::Invalid)
+}
+
+fn to_ts(secs: u64) -> Result<DateTime<Utc>, SettlementRepoError> {
+    let secs_i64 = i64::try_from(secs)
+        .map_err(|_| SettlementRepoError::Invalid(format!("时间戳超出 i64 范围: {secs}")))?;
+    Utc.timestamp_opt(secs_i64, 0)
+        .single()
+        .ok_or_else(|| SettlementRepoError::Invalid(format!("非法时间戳: {secs}")))
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+    use crate::fast::pg_test_support::{dsn, ensure_schema};
+
+    async fn test_repo() -> Option<SettlementRepo> {
+        let dsn = dsn()?;
+        let repo = SettlementRepo::from_conn_str(&dsn, 4).ok()?;
+        ensure_schema(&repo.pool).await;
+        Some(repo)
+    }
+
+    fn fact(
+        account: &str,
+        trade: &str,
+        client: &str,
+        token: &str,
+        price: f64,
+        size: f64,
+    ) -> FillFact {
+        FillFact {
+            account_id: account.into(),
+            trade_id: trade.into(),
+            exchange_order_id: format!("ex-{trade}"),
+            client_order_id: Some(client.into()),
+            direction: Some("BUY_YES".into()),
+            token_id: token.into(),
+            side: "BUY".into(),
+            limit_price: price,
+            filled_price: price,
+            size,
+            fee: 0.0,
+            fee_rate_bps: Some(0),
+            filled_at: 1_700_001_000,
+        }
+    }
+
+    fn request<'a>(
+        account: &'a str,
+        sid: &'a str,
+        token: &'a str,
+        ts: u64,
+        pnl: f64,
+        fills: &'a [FillFact],
+    ) -> SettlementCommitRequest<'a> {
+        SettlementCommitRequest {
+            account_id: account,
+            settlement_id: sid,
+            token_id: token,
+            outcome: 1.0,
+            settlement_ts: ts,
+            pnl_delta: pnl,
+            fills,
+        }
+    }
+
+    async fn scalar_i64(
+        repo: &SettlementRepo,
+        sql: &str,
+        params: &[&(dyn tokio_postgres::types::ToSql + Sync)],
+    ) -> i64 {
+        let c = repo.pool.get().await.unwrap();
+        c.query_one(sql, params).await.unwrap().get(0)
+    }
+
+    #[tokio::test]
+    async fn test_first_settlement_writes_effect_settlement_and_fill() {
+        let Some(repo) = test_repo().await else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        let account = "acct-d1-first";
+        let mut facts = vec![
+            fact(account, "tr-d1-1", "cli-d1-1", "tok-d1", 0.5, 10.0),
+            fact(account, "tr-d1-2", "cli-d1-1", "tok-d1", 0.5, 2.0),
+        ];
+        // 同一 client_order_id 的多笔 partial fill 共享同一个 exchange_order_id。
+        facts[1].exchange_order_id = facts[0].exchange_order_id.clone();
+        let out = repo
+            .commit_settlement(&request(
+                account,
+                "stl-d1-first",
+                "tok-d1",
+                1_700_001_100,
+                12.0,
+                &facts,
+            ))
+            .await
+            .unwrap();
+        assert!(matches!(
+            out,
+            CommitOutcome::Applied {
+                fills_updated: 2,
+                ..
+            }
+        ));
+
+        let c = repo.pool.get().await.unwrap();
+        let row = c
+            .query_one(
+                "SELECT status, COALESCE(pnl_delta,0)::text AS pnl
+                   FROM settlements WHERE account_id=$1 AND settlement_id='stl-d1-first'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        let status: String = row.get("status");
+        let pnl: String = row.get("pnl");
+        assert_eq!(status, "ACCOUNTED");
+        assert_eq!(pnl.parse::<f64>().unwrap(), 12.0);
+
+        let settled: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM fills WHERE account_id=$1 AND token_id='tok-d1' AND status='settled'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(settled, 2);
+    }
+
+    #[tokio::test]
+    async fn test_duplicate_settlement_is_idempotent_and_conflict_rejected() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-idem";
+        let facts = vec![fact(account, "tr-idem", "cli-idem", "tok-idem", 0.4, 5.0)];
+        let ts = 1_700_001_200;
+        let first = repo
+            .commit_settlement(&request(account, "stl-idem", "tok-idem", ts, 5.0, &facts))
+            .await
+            .unwrap();
+        assert!(matches!(first, CommitOutcome::Applied { .. }));
+
+        let second = repo
+            .commit_settlement(&request(account, "stl-idem", "tok-idem", ts, 5.0, &facts))
+            .await
+            .unwrap();
+        assert!(matches!(second, CommitOutcome::AlreadyApplied { .. }));
+
+        let effects: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-idem'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(effects, 1, "重复结算不得产生第二笔 effect");
+
+        // 相同身份、不同 pnl → 冲突，不得覆盖
+        let err = repo
+            .commit_settlement(&request(account, "stl-idem", "tok-idem", ts, 9.0, &facts))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+
+        let pnl: String = repo
+            .pool
+            .get()
+            .await
+            .unwrap()
+            .query_one(
+                "SELECT pnl_delta::text FROM accounting_effects
+                  WHERE account_id=$1 AND settlement_id='stl-idem'",
+                &[&account],
+            )
+            .await
+            .unwrap()
+            .get(0);
+        assert_eq!(pnl.parse::<f64>().unwrap(), 5.0, "冲突不得覆盖既有 effect");
+    }
+
+    #[tokio::test]
+    async fn test_concurrent_duplicate_settlement_exactly_one_effect() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let dsn = dsn().unwrap();
+        let other = SettlementRepo::from_conn_str(&dsn, 4).unwrap();
+        let account = "acct-d1-conc";
+        let facts = vec![fact(account, "tr-conc", "cli-conc", "tok-conc", 0.5, 4.0)];
+        let ts = 1_700_001_300;
+
+        let req1 = request(account, "stl-conc", "tok-conc", ts, 4.0, &facts);
+        let req2 = request(account, "stl-conc", "tok-conc", ts, 4.0, &facts);
+        let r1 = repo.commit_settlement(&req1);
+        let r2 = other.commit_settlement(&req2);
+        let (a, b) = tokio::join!(r1, r2);
+        assert!(a.is_ok(), "{a:?}");
+        assert!(b.is_ok(), "{b:?}");
+        let applied = usize::from(matches!(a.unwrap(), CommitOutcome::Applied { .. }))
+            + usize::from(matches!(b.unwrap(), CommitOutcome::Applied { .. }));
+        assert_eq!(applied, 1, "并发重复结算只能有一次真正写入");
+
+        let effects: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-conc'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(effects, 1);
+    }
+
+    #[tokio::test]
+    async fn test_mid_transaction_failure_rolls_back_everything() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-rollback";
+        // 先占用 client_order_id，且 token 与本次不同 → 事务中途冲突
+        let existing = vec![fact(
+            account,
+            "tr-existing",
+            "cli-conflict",
+            "tok-other",
+            0.5,
+            1.0,
+        )];
+        repo.commit_settlement(&request(
+            account,
+            "stl-existing",
+            "tok-other",
+            1_700_001_400,
+            0.0,
+            &existing,
+        ))
+        .await
+        .unwrap();
+
+        let conflicting = vec![fact(
+            account,
+            "tr-conflict",
+            "cli-conflict",
+            "tok-rb",
+            0.5,
+            1.0,
+        )];
+        let err = repo
+            .commit_settlement(&request(
+                account,
+                "stl-rb",
+                "tok-rb",
+                1_700_001_500,
+                1.0,
+                &conflicting,
+            ))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+
+        let effects: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-rb'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(effects, 0, "事务失败不得留下 effect");
+        let settlements: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM settlements WHERE account_id=$1 AND settlement_id='stl-rb'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(settlements, 0, "事务失败不得留下 settlement 行");
+    }
+
+    #[tokio::test]
+    async fn test_ambiguous_commit_is_recoverable_by_query() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-ambig";
+        let facts = vec![fact(
+            account,
+            "tr-ambig",
+            "cli-ambig",
+            "tok-ambig",
+            0.5,
+            3.0,
+        )];
+        let ts = 1_700_001_600;
+
+        repo.set_commit_policy(CommitPolicy::AmbiguousOnce);
+        let err = repo
+            .commit_settlement(&request(account, "stl-ambig", "tok-ambig", ts, 3.0, &facts))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Ambiguous(_)), "{err}");
+
+        // COMMIT 实际已成功 → 查询应确认 ACCOUNTED
+        assert_eq!(
+            repo.query_state(account, "stl-ambig").await.unwrap(),
+            SettlementStatus::Accounted {
+                pnl_delta: "3.000000".into()
+            }
+        );
+
+        // 重试 → 幂等，不产生第二笔 effect
+        let retry = repo
+            .commit_settlement(&request(account, "stl-ambig", "tok-ambig", ts, 3.0, &facts))
+            .await
+            .unwrap();
+        assert!(matches!(retry, CommitOutcome::AlreadyApplied { .. }));
+        let effects: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-ambig'",
+            &[&account],
+        )
+        .await;
+        assert_eq!(effects, 1);
+    }
+
+    #[tokio::test]
+    async fn test_daily_pnl_uses_accounting_effects_only() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-daily";
+        let f1 = vec![fact(account, "tr-day1", "cli-day1", "tok-day1", 0.5, 1.0)];
+        let f2 = vec![fact(account, "tr-day2", "cli-day2", "tok-day2", 0.5, 1.0)];
+        // 2026-01-01 UTC 与 2026-01-02 UTC（不同 token：每个市场仅结算一次）
+        repo.commit_settlement(&request(
+            account,
+            "stl-day1",
+            "tok-day1",
+            1_767_225_600,
+            -10.0,
+            &f1,
+        ))
+        .await
+        .unwrap();
+        repo.commit_settlement(&request(
+            account,
+            "stl-day2",
+            "tok-day2",
+            1_767_225_600 + 86400,
+            3.0,
+            &f2,
+        ))
+        .await
+        .unwrap();
+
+        let d1 = repo.daily_pnl_utc(account, "2026-01-01").await.unwrap();
+        let d2 = repo.daily_pnl_utc(account, "2026-01-02").await.unwrap();
+        assert_eq!(d1, -10.0);
+        assert_eq!(d2, 3.0);
+    }
+
+    #[tokio::test]
+    async fn test_retryable_and_failed_are_persisted() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-retry";
+        let facts = vec![fact(
+            account,
+            "tr-retry",
+            "cli-retry",
+            "tok-retry",
+            0.5,
+            1.0,
+        )];
+        repo.commit_settlement(&request(
+            account,
+            "stl-retry",
+            "tok-retry",
+            1_700_001_700,
+            1.0,
+            &facts,
+        ))
+        .await
+        .unwrap();
+
+        repo.mark_retryable(account, "stl-retry", "simulated pg error", None)
+            .await
+            .unwrap();
+        assert_eq!(
+            repo.query_state(account, "stl-retry").await.unwrap(),
+            SettlementStatus::Accounted {
+                pnl_delta: "1.000000".into()
+            },
+            "ACCOUNTED 不得被 RETRYABLE 覆盖"
+        );
+
+        // 对未 ACCOUNTED 的结算执行 mark_failed → FAILED + system_events(critical)
+        let mut pending = fact(account, "tr-fail", "cli-fail", "tok-fail", 0.5, 1.0);
+        pending.trade_id = "tr-fail".into();
+        repo.commit_settlement(&request(
+            account,
+            "stl-fail",
+            "tok-fail",
+            1_700_001_800,
+            1.0,
+            &[pending],
+        ))
+        .await
+        .unwrap();
+        // 人为回退状态以验证 FAILED 路径（模拟尚未 ACCOUNTED 的失败）。
+        // 必须同时删除 effect：已有 effect 的结算禁止标 FAILED（P1-08）。
+        repo.pool
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "DELETE FROM accounting_effects
+                  WHERE account_id=$1 AND settlement_id='stl-fail'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        repo.pool
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "UPDATE settlements SET status='PENDING', pnl_delta=NULL,
+                        accounting_effect_id=NULL
+                  WHERE account_id=$1 AND settlement_id='stl-fail'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        repo.mark_failed(account, "stl-fail", "unrecoverable")
+            .await
+            .unwrap();
+        assert_eq!(
+            repo.query_state(account, "stl-fail").await.unwrap(),
+            SettlementStatus::Failed
+        );
+        let crit: i64 = scalar_i64(
+            &repo,
+            "SELECT count(*) FROM system_events
+              WHERE component='settlement' AND severity='critical' AND event_type='dead_letter'",
+            &[],
+        )
+        .await;
+        assert!(crit >= 1);
+    }
+
+    #[tokio::test]
+    async fn test_persisted_halt_restore_and_controlled_clear() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-gate";
+        assert!(repo.load_gate_state(account).await.unwrap().is_none());
+
+        repo.persist_halt(account, "test halt", "unit")
+            .await
+            .unwrap();
+        let st = repo.load_gate_state(account).await.unwrap().unwrap();
+        assert!(st.halted);
+        assert_eq!(st.reason, "test halt");
+        assert!(st.halted_at.is_some());
+
+        // 空操作者 / 空依据 / 未确认恢复 → 拒绝清除
+        assert!(matches!(
+            repo.clear_halt(account, "  ", "fixed", true).await,
+            Err(SettlementRepoError::Invalid(_))
+        ));
+        assert!(matches!(
+            repo.clear_halt(account, "operator-a", "  ", true).await,
+            Err(SettlementRepoError::Invalid(_))
+        ));
+        assert!(matches!(
+            repo.clear_halt(account, "operator-a", "fixed", false).await,
+            Err(SettlementRepoError::Invalid(_))
+        ));
+        assert!(repo.load_gate_state(account).await.unwrap().unwrap().halted);
+
+        // 授权清除：返回清除前状态 + 记录 cleared_by + 审计行
+        let result = repo
+            .clear_halt(account, "operator-a", "root cause fixed", true)
+            .await
+            .unwrap();
+        assert!(result.cleared);
+        assert_eq!(result.previous_reason, "test halt");
+        let cleared = repo.load_gate_state(account).await.unwrap().unwrap();
+        assert!(!cleared.halted);
+        assert_eq!(cleared.cleared_by, "operator-a");
+        let audit: i64 = repo
+            .pool()
+            .get()
+            .await
+            .unwrap()
+            .query_one(
+                "SELECT count(*) FROM system_events
+                  WHERE component='settlement' AND event_type='halt_cleared'
+                    AND payload->>'account_id' = $1",
+                &[&account],
+            )
+            .await
+            .unwrap()
+            .get(0);
+        assert_eq!(audit, 1, "clear_halt 必须写入审计记录");
+
+        // 已清除后再次调用 → cleared=false，不伪造成功
+        let again = repo
+            .clear_halt(account, "operator-a", "idempotent check", true)
+            .await
+            .unwrap();
+        assert!(!again.cleared);
+    }
+
+    /// P1-03：mark_retryable / mark_failed 必须在 0 行时返回 NotFound（不得静默成功）。
+    #[tokio::test]
+    async fn test_mark_retryable_and_failed_check_affected_rows() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-affected";
+
+        assert!(matches!(
+            repo.mark_retryable(account, "stl-missing-retry", "x", None)
+                .await,
+            Err(SettlementRepoError::NotFound { .. })
+        ));
+        // invoice：mark_failed 对不存在记录同样必须 NotFound
+        assert!(matches!(
+            repo.mark_failed(account, "stl-missing-fail", "x").await,
+            Err(SettlementRepoError::NotFound { .. })
+        ));
+
+        // 已有 accounting_effect 的结算禁止标 FAILED
+        let facts = vec![fact(account, "tr-af", "cli-af", "tok-af", 0.5, 1.0)];
+        repo.commit_settlement(&request(
+            account,
+            "stl-af",
+            "tok-af",
+            1_700_006_000,
+            5.0,
+            &facts,
+        ))
+        .await
+        .unwrap();
+        assert!(matches!(
+            repo.mark_failed(account, "stl-af", "should not happen")
+                .await,
+            Err(SettlementRepoError::Conflict { .. })
+        ));
+        assert_eq!(
+            repo.query_state(account, "stl-af").await.unwrap(),
+            SettlementStatus::Accounted {
+                pnl_delta: "5.000000".into()
+            }
+        );
+    }
+
+    #[tokio::test]
+    async fn test_missing_direction_rejected_before_db_write() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-nodir";
+        let mut f = fact(account, "tr-nodir", "cli-nodir", "tok-nodir", 0.5, 1.0);
+        f.direction = None;
+        let err = repo
+            .commit_settlement(&request(
+                account,
+                "stl-nodir",
+                "tok-nodir",
+                1_700_001_900,
+                1.0,
+                &[f],
+            ))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::FillIdentity { .. }),
+            "{err}"
+        );
+
+        assert_eq!(
+            repo.query_state(account, "stl-nodir").await.unwrap(),
+            SettlementStatus::Missing
+        );
+    }
+
+    #[tokio::test]
+    async fn test_pg_unavailable_is_reported() {
+        let repo = SettlementRepo::from_conn_str(
+            "host=127.0.0.1 port=1 user=postgres dbname=postgres connect_timeout=1",
+            1,
+        )
+        .unwrap();
+        let facts = [fact(
+            "acct-down",
+            "tr-down",
+            "cli-down",
+            "tok-down",
+            0.5,
+            1.0,
+        )];
+        let err = repo
+            .commit_settlement(&request(
+                "acct-down",
+                "stl-down",
+                "tok-down",
+                1_700_002_000,
+                1.0,
+                &facts,
+            ))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Unavailable(_)), "{err}");
+    }
+
+    /// SR-001：COMMIT 之前的确定失败不得被归类为 ambiguity。
+    #[tokio::test]
+    async fn test_commit_failure_before_commit_is_definite_not_ambiguous() {
+        let Some(repo) = test_repo().await else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        let account = "acct-d1-precommit";
+        let mut f = fact(account, "tr-pre", "cli-pre", "tok-pre", 0.5, 1.0);
+        // NUMERIC(10,4) 溢出 → 事务内 DB 错误（COMMIT 之前）→ 确定失败 + 回滚。
+        f.fee_rate_bps = Some(1_000_000_000);
+        let err = repo
+            .commit_settlement(&request(
+                account,
+                "stl-pre",
+                "tok-pre",
+                1_700_003_000,
+                1.0,
+                &[f],
+            ))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::Db(_)),
+            "COMMIT 前失败必须是确定失败，实际: {err}"
+        );
+        assert_eq!(
+            repo.query_state(account, "stl-pre").await.unwrap(),
+            SettlementStatus::Missing,
+            "事务必须整笔回滚"
+        );
+    }
+
+    /// P0-01：`AlreadyApplied` 必须比较完整成交集合，而不是只比较数量/总 PnL。
+    #[tokio::test]
+    async fn test_already_applied_requires_identical_fill_set() {
+        let Some(repo) = test_repo().await else {
+            eprintln!("SKIP: TRADING_DATABASE_URL 未设置");
+            return;
+        };
+        let account = "acct-d1-fillset";
+        let sid = "stl-fillset";
+        let ts = 1_700_005_000;
+        // outcome=1.0；price 0.5 × size 10 → pnl 5.0
+        let base = vec![fact(account, "tr-fs-1", "cli-fs", "tok-fs", 0.5, 10.0)];
+        repo.commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &base))
+            .await
+            .unwrap();
+
+        // 相同集合重试 → AlreadyApplied
+        repo.commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &base))
+            .await
+            .unwrap();
+
+        // 同 trade_id、不同 price/size，但总 PnL 相同（12.5 × (1−0.6) = 5.0）
+        let mut changed = base.clone();
+        changed[0].filled_price = 0.6;
+        changed[0].size = 12.5;
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &changed))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::Conflict { .. }),
+            "字段不同但 PnL 相同必须 Conflict: {err}"
+        );
+
+        // filled_at 不同
+        let mut time_changed = base.clone();
+        time_changed[0].filled_at += 1;
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &time_changed))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+
+        // 不同 trade_id 集合、总 PnL 相同
+        let mut other_trade = base.clone();
+        other_trade[0].trade_id = "tr-fs-other".into();
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &other_trade))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+
+        // DB 缺失成交
+        repo.pool()
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "DELETE FROM fills WHERE account_id=$1 AND trade_id='tr-fs-1'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-fs", ts, 5.0, &base))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::Conflict { .. }),
+            "DB 缺失成交必须 Conflict: {err}"
+        );
+    }
+
+    /// P0-01：DB 多出成交记录时也不得判定为同一结算。
+    #[tokio::test]
+    async fn test_already_applied_rejects_extra_db_fill() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-extra";
+        let sid = "stl-extra";
+        let ts = 1_700_005_100;
+        let base = vec![fact(account, "tr-ex-1", "cli-ex", "tok-ex", 0.5, 10.0)];
+        repo.commit_settlement(&request(account, sid, "tok-ex", ts, 5.0, &base))
+            .await
+            .unwrap();
+
+        // 复制一条同 token/settled_at 的成交，trade_id 不同；并写入 settlement 关联
+        // （模拟 DB 确实多出一条属于本次结算的成交）。
+        repo.pool()
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "INSERT INTO fills (
+                     platform, account_id, order_id, client_order_id,
+                     exchange_order_id, trade_id, token_id, side,
+                     filled_price, size, fee, status, filled_at, settled_at
+                 )
+                 SELECT platform, account_id, order_id, client_order_id,
+                        exchange_order_id, 'tr-ex-extra', token_id, side,
+                        filled_price, size, fee, 'settled', filled_at, settled_at
+                   FROM fills
+                  WHERE account_id=$1 AND trade_id='tr-ex-1'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        repo.pool()
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "INSERT INTO pnl_records (
+                     platform, account_id, pnl_type, amount, fill_id, order_id,
+                     settlement_id, token_id, accounting_day
+                 )
+                 SELECT 'polymarket', account_id, 'realized_fill', 0, fill_id, order_id,
+                        $2, token_id, (settled_at AT TIME ZONE 'UTC')::date
+                   FROM fills
+                  WHERE account_id=$1 AND trade_id='tr-ex-extra'",
+                &[&account, &sid],
+            )
+            .await
+            .unwrap();
+
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-ex", ts, 5.0, &base))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::Conflict { .. }),
+            "DB 多出成交必须 Conflict: {err}"
+        );
+    }
+
+    /// P2-01：u64→i64 必须显式检查范围。
+    #[test]
+    fn test_to_ts_rejects_out_of_range() {
+        assert!(matches!(
+            to_ts(u64::MAX),
+            Err(SettlementRepoError::Invalid(_))
+        ));
+        assert!(to_ts(1_700_000_000).is_ok());
+    }
+
+    /// P2-03 / P2-04：结算投影的订单字段与状态语义。
+    #[tokio::test]
+    async fn test_projected_order_status_and_exchange_id() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-orderproj";
+        let facts = vec![fact(account, "tr-op", "cli-op", "tok-op", 0.5, 10.0)];
+        repo.commit_settlement(&request(
+            account,
+            "stl-op",
+            "tok-op",
+            1_700_007_000,
+            5.0,
+            &facts,
+        ))
+        .await
+        .unwrap();
+
+        let row = repo
+            .pool()
+            .get()
+            .await
+            .unwrap()
+            .query_one(
+                "SELECT status, requested_size::text AS r, filled_size::text AS f,
+                        remaining_size::text AS rem, exchange_order_id
+                   FROM orders WHERE platform='polymarket' AND client_order_id='cli-op'",
+                &[],
+            )
+            .await
+            .unwrap();
+        assert_eq!(row.get::<_, String>("status"), "filled");
+        assert_eq!(row.get::<_, String>("r"), "10.000000");
+        assert_eq!(row.get::<_, String>("f"), "10.000000");
+        assert_eq!(row.get::<_, String>("rem"), "0.000000");
+        assert_eq!(row.get::<_, String>("exchange_order_id"), "ex-tr-op");
+
+        // 同 client_order_id 但 exchange_order_id 不同 → Conflict（P2-04）。
+        let mut second = fact(account, "tr-op-2", "cli-op", "tok-op", 0.5, 10.0);
+        second.exchange_order_id = "ex-other".into();
+        let err = repo
+            .commit_settlement(&request(
+                account,
+                "stl-op-2",
+                "tok-op",
+                1_700_007_001,
+                5.0,
+                &[second],
+            ))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+        assert_eq!(
+            repo.query_state(account, "stl-op-2").await.unwrap(),
+            SettlementStatus::Missing
+        );
+    }
+
+    /// P0-01：同 token 不同 settlement_id 必须 fail-closed。
+    #[tokio::test]
+    async fn test_different_settlement_same_token_is_rejected() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-r6-token";
+        let ts = 1_700_008_000;
+        let f1 = vec![fact(account, "tr-tok-1", "cli-tok-1", "tok-r6", 0.5, 10.0)];
+        repo.commit_settlement(&request(account, "stl-r6-a", "tok-r6", ts, 5.0, &f1))
+            .await
+            .unwrap();
+
+        // 同一 token、不同 settlement_id、不同 fill 集合。
+        let f2 = vec![fact(account, "tr-tok-2", "cli-tok-2", "tok-r6", 0.5, 2.0)];
+        let err = repo
+            .commit_settlement(&request(account, "stl-r6-b", "tok-r6", ts + 1, 1.0, &f2))
+            .await
+            .unwrap_err();
+        assert!(matches!(err, SettlementRepoError::Conflict { .. }), "{err}");
+        assert_eq!(
+            repo.query_state(account, "stl-r6-b").await.unwrap(),
+            SettlementStatus::Missing
+        );
+    }
+
+    /// P1-08：effect 与 settlement 的关联被破坏时必须 Conflict。
+    #[tokio::test]
+    async fn test_already_applied_rejects_effect_link_mismatch() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-link";
+        let sid = "stl-link";
+        let ts = 1_700_005_200;
+        let base = vec![fact(account, "tr-link", "cli-link", "tok-link", 0.5, 10.0)];
+        repo.commit_settlement(&request(account, sid, "tok-link", ts, 5.0, &base))
+            .await
+            .unwrap();
+
+        repo.pool()
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "UPDATE settlements SET accounting_effect_id='eff-bogus'
+                  WHERE account_id=$1 AND settlement_id=$2",
+                &[&account, &sid],
+            )
+            .await
+            .unwrap();
+
+        let err = repo
+            .commit_settlement(&request(account, sid, "tok-link", ts, 5.0, &base))
+            .await
+            .unwrap_err();
+        assert!(
+            matches!(err, SettlementRepoError::Conflict { .. }),
+            "effect 关联损坏必须 Conflict: {err}"
+        );
+    }
+
+    /// P1-14：DB 数值按字段精度（6 位小数）落库，舍入稳定。
+    #[tokio::test]
+    async fn test_numeric_precision_is_field_scaled_in_db() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-precision";
+        let mut f = fact(
+            account, "tr-prec", "cli-prec", "tok-prec", 0.1234567, 1.23456789,
+        );
+        f.limit_price = 0.1234567;
+        f.fee = 0.0000004;
+        repo.commit_settlement(&request(
+            account,
+            "stl-prec",
+            "tok-prec",
+            1_700_005_300,
+            0.111111111,
+            &[f],
+        ))
+        .await
+        .unwrap();
+
+        let client = repo.pool().get().await.unwrap();
+        let fill = client
+            .query_one(
+                "SELECT filled_price::text AS p, size::text AS s, fee::text AS f,
+                        limit_price::text AS l
+                   FROM fills WHERE account_id=$1 AND trade_id='tr-prec'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        assert_eq!(fill.get::<_, String>("p"), "0.123457");
+        assert_eq!(fill.get::<_, String>("s"), "1.234568");
+        assert_eq!(fill.get::<_, String>("f"), "0.000000");
+        assert_eq!(fill.get::<_, String>("l"), "0.123457");
+
+        let effect = client
+            .query_one(
+                "SELECT pnl_delta::text AS pnl, outcome::text AS o
+                   FROM accounting_effects WHERE account_id=$1 AND settlement_id='stl-prec'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+        assert_eq!(effect.get::<_, String>("pnl"), "0.111111");
+        assert_eq!(effect.get::<_, String>("o"), "1.0000");
+    }
+
+    /// P1-09：重复 `trade_id` 的冲突比较必须覆盖 limit_price / filled_at / fee_rate_bps。
+    #[tokio::test]
+    async fn test_duplicate_trade_conflict_covers_limit_price() {
+        let Some(repo) = test_repo().await else {
+            return;
+        };
+        let account = "acct-d1-dupfields";
+        let ts = 1_700_005_400;
+        let base = vec![fact(
+            account,
+            "tr-dup-f",
+            "cli-dup-f",
+            "tok-dup-f",
+            0.5,
+            10.0,
+        )];
+        repo.commit_settlement(&request(account, "stl-dup-a", "tok-dup-f", ts, 5.0, &base))
+            .await
+            .unwrap();
+
+        // 删除首笔 effect，隔离“同 token 多 settlement_id”守卫，专测 fill 字段冲突。
+        repo.pool()
+            .get()
+            .await
+            .unwrap()
+            .execute(
+                "DELETE FROM accounting_effects
+                  WHERE account_id=$1 AND settlement_id='stl-dup-a'",
+                &[&account],
+            )
+            .await
+            .unwrap();
+
+        // 同 trade_id、不同 limit_price（唯一索引命中既有 fill → 字段冲突）。
+        let mut changed = base.clone();
+        changed[0].limit_price = 0.6;
+        changed[0].filled_at = 1_700_001_999;
+        let err = repo
+            .commit_settlement(&request(
+                account,
+                "stl-dup-b",
+                "tok-dup-f",
+                ts + 1,
+                5.0,
+                &changed,
+            ))
+            .await
+            .unwrap_err();
+        match err {
+            SettlementRepoError::Conflict { reason, .. } => {
+                assert!(
+                    reason.contains("limit_price") || reason.contains("filled_at"),
+                    "冲突原因必须指出关键字段: {reason}"
+                );
+            }
+            other => panic!("应返回 Conflict，实际: {other}"),
+        }
+        assert_eq!(
+            repo.query_state(account, "stl-dup-b").await.unwrap(),
+            SettlementStatus::Missing,
+            "冲突必须整笔回滚"
+        );
+    }
+}
````

#### 2.4.4 `src/fast/startup_gate.rs` —— Early / Recovery Gate 拆分与 `halted`

````diff
diff --git a/polymarket-rust/polymarket-rust/src/fast/startup_gate.rs b/polymarket-rust/polymarket-rust/src/fast/startup_gate.rs
new file mode 100644
index 0000000..498b9ff
--- /dev/null
+++ b/polymarket-rust/polymarket-rust/src/fast/startup_gate.rs
@@ -0,0 +1,663 @@
+//! 生产启动门禁（MT-P3 Batch 1 / SRV-001、SRV-002）
+//!
+//! 目标：**production 不得带病进入 READY**。
+//!
+//! - 显式部署环境（`TRADING_ENV`），不以 `TRADING_DATABASE_URL` 是否存在隐式推断；
+//! - production 下 DB 缺失、仓储不可用、持久化 Halt 不可读、任一恢复步骤
+//!   失败或未实现，均返回 [`StartupError`]，调用方**不得**继续进入 READY；
+//! - paper / test 保留内存模式，但 production 绝不静默退化。
+//!
+//! 本模块只做**决策**，不做恢复；恢复链的真实执行仍属 MT-P3-04。未实现的步骤
+//! 以 [`StepStatus::Unavailable`] 显式登记，从而使 production fail-closed，而不是
+//! 以“未检查”冒充“已恢复”。
+
+use std::collections::BTreeMap;
+use std::fmt;
+use std::path::Path;
+use std::sync::Arc;
+
+use crate::fast::fill_wal::{FillWal, WalReplayReport};
+
+/// production READY 前必须具备的恢复步骤（不得缺失/重复/未知）。
+pub const REQUIRED_STEPS: [&str; 5] = [
+    "fill_wal_replay",
+    "fill_projection_recovery",
+    "runtime_pnl_recovery",
+    "settlement_recovery",
+    "state_sync",
+];
+
+/// 部署环境。默认 [`DeploymentEnv::Production`]（fail-closed）。
+#[derive(Debug, Clone, Copy, PartialEq, Eq)]
+pub enum DeploymentEnv {
+    Production,
+    Paper,
+    Test,
+}
+
+impl DeploymentEnv {
+    /// 解析 `TRADING_ENV`：`production|prod`、`paper`、`test`；
+    /// 未设置 → `Production`；其它值 → 错误（不得猜测）。
+    pub fn parse(raw: Option<&str>) -> Result<Self, StartupError> {
+        match raw.map(str::trim).filter(|s| !s.is_empty()) {
+            None => Ok(Self::Production),
+            Some(v) if v.eq_ignore_ascii_case("production") || v.eq_ignore_ascii_case("prod") => {
+                Ok(Self::Production)
+            }
+            Some(v) if v.eq_ignore_ascii_case("paper") => Ok(Self::Paper),
+            Some(v) if v.eq_ignore_ascii_case("test") => Ok(Self::Test),
+            Some(other) => Err(StartupError::InvalidEnvironment(other.to_string())),
+        }
+    }
+
+    pub fn is_production(self) -> bool {
+        matches!(self, Self::Production)
+    }
+}
+
+/// 单个启动/恢复步骤的结果。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum StepStatus {
+    Ok,
+    Failed(String),
+    /// 步骤尚未实现或未接线（**不等于**通过）。
+    Unavailable(String),
+}
+
+impl StepStatus {
+    fn blocker(&self, name: &'static str) -> Option<String> {
+        match self {
+            Self::Ok => None,
+            Self::Failed(e) => Some(format!("{name}: failed: {e}")),
+            Self::Unavailable(e) => Some(format!("{name}: unavailable: {e}")),
+        }
+    }
+}
+
+/// 启动恢复步骤（名称用于审计/日志）。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub struct RecoveryStep {
+    pub name: &'static str,
+    pub status: StepStatus,
+}
+
+impl RecoveryStep {
+    pub fn ok(name: &'static str) -> Self {
+        Self {
+            name,
+            status: StepStatus::Ok,
+        }
+    }
+
+    pub fn failed(name: &'static str, reason: impl Into<String>) -> Self {
+        Self {
+            name,
+            status: StepStatus::Failed(reason.into()),
+        }
+    }
+
+    pub fn unavailable(name: &'static str, reason: impl Into<String>) -> Self {
+        Self {
+            name,
+            status: StepStatus::Unavailable(reason.into()),
+        }
+    }
+}
+
+/// 启动门禁错误。
+#[derive(Debug, Clone, PartialEq, Eq)]
+pub enum StartupError {
+    InvalidEnvironment(String),
+    MissingDatabaseUrl,
+    RepositoryUnavailable(String),
+    GateStateUnreadable(String),
+    WalUnavailable(String),
+    InvalidSteps { reason: String },
+    RecoveryIncomplete { blockers: Vec<String> },
+}
+
+impl fmt::Display for StartupError {
+    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
+        match self {
+            Self::InvalidEnvironment(v) => write!(
+                f,
+                "TRADING_ENV 非法: {v}（仅允许 production/paper/test；不得猜测）"
+            ),
+            Self::MissingDatabaseUrl => write!(
+                f,
+                "production 缺少 TRADING_DATABASE_URL：禁止静默退化为内存结算"
+            ),
+            Self::RepositoryUnavailable(e) => {
+                write!(f, "production 结算仓储不可用（禁止进入 READY）: {e}")
+            }
+            Self::GateStateUnreadable(e) => write!(
+                f,
+                "production 无法读取持久化 Halt 状态（禁止进入 READY）: {e}"
+            ),
+            Self::WalUnavailable(e) => {
+                write!(f, "production FillWal 不可用（禁止进入 READY）: {e}")
+            }
+            Self::InvalidSteps { reason } => {
+                write!(f, "启动恢复步骤配置非法（禁止进入 READY）: {reason}")
+            }
+            Self::RecoveryIncomplete { blockers } => {
+                write!(f, "production 启动恢复未完成（禁止进入 READY）: ")?;
+                write!(f, "{}", blockers.join(" | "))
+            }
+        }
+    }
+}
+
+impl std::error::Error for StartupError {}
+
+/// 早期门禁输入（只检查恢复所需基础设施）。
+#[derive(Debug, Clone)]
+pub struct EarlyStartupInputs {
+    pub env: DeploymentEnv,
+    pub db_url_configured: bool,
+    pub repository_ready: bool,
+    pub gate_state_readable: bool,
+}
+
+/// Early Gate（P1-05）：只验证恢复所需基础设施；**不要求**恢复步骤已完成。
+///
+/// 通过 Early Gate **不代表**允许 READY；Recovery Gate 仍必须通过。
+pub fn evaluate_early_startup(input: &EarlyStartupInputs) -> Result<(), StartupError> {
+    if !input.env.is_production() {
+        return Ok(());
+    }
+    if !input.db_url_configured {
+        return Err(StartupError::MissingDatabaseUrl);
+    }
+    if !input.repository_ready {
+        return Err(StartupError::RepositoryUnavailable(
+            "SettlementRepo 初始化失败".into(),
+        ));
+    }
+    if !input.gate_state_readable {
+        return Err(StartupError::GateStateUnreadable(
+            "settlement_gate_state 不可读（连接/schema/Halt 记录）".into(),
+        ));
+    }
+    Ok(())
+}
+
+/// 门禁输入（Recovery Gate）。
+#[derive(Debug, Clone)]
+pub struct StartupInputs {
+    pub env: DeploymentEnv,
+    pub db_url_configured: bool,
+    pub repository_ready: bool,
+    pub gate_state_readable: bool,
+    /// 持久化 Halt 是否处于激活状态（激活时禁止 READY）。
+    pub halted: bool,
+    pub steps: Vec<RecoveryStep>,
+}
+
+/// 决策：production 必须全部满足；paper/test 不做强制。
+pub fn evaluate_startup(input: &StartupInputs) -> Result<(), StartupError> {
+    if !input.env.is_production() {
+        return Ok(());
+    }
+    if !input.db_url_configured {
+        return Err(StartupError::MissingDatabaseUrl);
+    }
+    if !input.repository_ready {
+        return Err(StartupError::RepositoryUnavailable(
+            "SettlementRepo 初始化失败".into(),
+        ));
+    }
+    if !input.gate_state_readable {
+        return Err(StartupError::GateStateUnreadable(
+            "settlement_gate_state 不可读（连接/schema/Halt 记录）".into(),
+        ));
+    }
+    // P1-05：必需步骤内置；缺失视为 Unavailable，重复/未知直接拒绝。
+    let mut blockers = validate_step_set(&input.steps)?;
+    if input.halted {
+        blockers.push("halt_active: 持久化 Halt 仍处于激活状态（禁止 READY）".into());
+    }
+    for step in &input.steps {
+        if let Some(b) = step.status.blocker(step.name) {
+            blockers.push(b);
+        }
+    }
+    if blockers.is_empty() {
+        Ok(())
+    } else {
+        Err(StartupError::RecoveryIncomplete { blockers })
+    }
+}
+
+fn validate_step_set(steps: &[RecoveryStep]) -> Result<Vec<String>, StartupError> {
+    let unknown: Vec<&str> = steps
+        .iter()
+        .map(|s| s.name)
+        .filter(|name| !REQUIRED_STEPS.contains(name))
+        .collect();
+    if !unknown.is_empty() {
+        return Err(StartupError::InvalidSteps {
+            reason: format!("未知步骤: {}", unknown.join(", ")),
+        });
+    }
+    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
+    for step in steps {
+        *counts.entry(step.name).or_insert(0) += 1;
+    }
+    let duplicated: Vec<&str> = counts
+        .iter()
+        .filter(|(_, n)| **n > 1)
+        .map(|(name, _)| *name)
+        .collect();
+    if !duplicated.is_empty() {
+        return Err(StartupError::InvalidSteps {
+            reason: format!("重复步骤: {}", duplicated.join(", ")),
+        });
+    }
+    let mut blockers = Vec::new();
+    for required in REQUIRED_STEPS {
+        if !counts.contains_key(required) {
+            blockers.push(format!("{required}: unavailable: 必需步骤缺失"));
+        }
+    }
+    Ok(blockers)
+}
+
+/// 当前仓库真实具备的恢复能力清单。
+///
+/// - `state_sync_ok` 由启动对账结果驱动；
+/// - 其余步骤在 MT-P3-04 完成前**显式**为 `Unavailable`，因此 production 必然
+///   fail-closed（这是预期行为，不得以“未检查”放行）。
+pub fn recovery_steps(
+    state_sync_ok: bool,
+    state_sync_detail: &str,
+    wal_replay: StepStatus,
+) -> Vec<RecoveryStep> {
+    vec![
+        RecoveryStep {
+            name: "fill_wal_replay",
+            status: wal_replay,
+        },
+        RecoveryStep::unavailable(
+            "fill_projection_recovery",
+            "MT-P3-04 未实现：FillProjectionRepo 未接线、fill_ingest_state 缺失",
+        ),
+        RecoveryStep::unavailable(
+            "runtime_pnl_recovery",
+            "MT-P3-04 未实现：accounting_effects 驱动的运行期 PnL 恢复未接入",
+        ),
+        RecoveryStep::unavailable(
+            "settlement_recovery",
+            "MT-P3-04 未实现：未完成 settlement 扫描/恢复未接入",
+        ),
+        if state_sync_ok {
+            RecoveryStep::ok("state_sync")
+        } else {
+            RecoveryStep::failed("state_sync", state_sync_detail)
+        },
+    ]
+}
+
+/// FillWal 启动装配结果（P0-02）。
+pub struct WalBootstrap {
+    pub wal: Arc<FillWal>,
+    pub report: WalReplayReport,
+}
+
+/// 打开 WAL → 全量 replay + 校验 → 返回可挂载实例。
+///
+/// 失败必须由调用方阻止 READY；不得以空 WAL 或内存模式替代。
+pub fn open_and_replay_fill_wal(path: impl AsRef<Path>) -> Result<WalBootstrap, StartupError> {
+    let path = path.as_ref();
+    let wal = FillWal::open(path).map_err(|e| {
+        StartupError::WalUnavailable(format!("打开/校验失败 {}: {e}", path.display()))
+    })?;
+    let report = wal.replay_all().map_err(|e| {
+        StartupError::WalUnavailable(format!("replay 失败 {}: {e}", path.display()))
+    })?;
+    Ok(WalBootstrap {
+        wal: Arc::new(wal),
+        report,
+    })
+}
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    fn steps_ok() -> Vec<RecoveryStep> {
+        vec![
+            RecoveryStep::ok("fill_wal_replay"),
+            RecoveryStep::ok("fill_projection_recovery"),
+            RecoveryStep::ok("runtime_pnl_recovery"),
+            RecoveryStep::ok("settlement_recovery"),
+            RecoveryStep::ok("state_sync"),
+        ]
+    }
+
+    fn prod_input() -> StartupInputs {
+        StartupInputs {
+            env: DeploymentEnv::Production,
+            db_url_configured: true,
+            repository_ready: true,
+            gate_state_readable: true,
+            halted: false,
+            steps: steps_ok(),
+        }
+    }
+
+    fn early_ok() -> EarlyStartupInputs {
+        EarlyStartupInputs {
+            env: DeploymentEnv::Production,
+            db_url_configured: true,
+            repository_ready: true,
+            gate_state_readable: true,
+        }
+    }
+
+    #[test]
+    fn default_env_is_production() {
+        assert_eq!(
+            DeploymentEnv::parse(None).unwrap(),
+            DeploymentEnv::Production
+        );
+        assert_eq!(
+            DeploymentEnv::parse(Some("  ")).unwrap(),
+            DeploymentEnv::Production
+        );
+        assert!(DeploymentEnv::parse(None).unwrap().is_production());
+    }
+
+    #[test]
+    fn invalid_env_is_rejected() {
+        assert!(matches!(
+            DeploymentEnv::parse(Some("prod-ish")),
+            Err(StartupError::InvalidEnvironment(_))
+        ));
+    }
+
+    #[test]
+    fn production_all_steps_ok_passes() {
+        assert_eq!(evaluate_startup(&prod_input()), Ok(()));
+    }
+
+    #[test]
+    fn production_without_db_blocks() {
+        let mut i = prod_input();
+        i.db_url_configured = false;
+        assert_eq!(evaluate_startup(&i), Err(StartupError::MissingDatabaseUrl));
+    }
+
+    #[test]
+    fn production_repo_unavailable_blocks() {
+        let mut i = prod_input();
+        i.repository_ready = false;
+        assert!(matches!(
+            evaluate_startup(&i),
+            Err(StartupError::RepositoryUnavailable(_))
+        ));
+    }
+
+    #[test]
+    fn production_gate_state_unreadable_blocks() {
+        let mut i = prod_input();
+        i.gate_state_readable = false;
+        assert!(matches!(
+            evaluate_startup(&i),
+            Err(StartupError::GateStateUnreadable(_))
+        ));
+    }
+
+    // ── P1-05：Early Gate 与 Recovery Gate 分离 ──────────────────────────
+
+    #[test]
+    fn early_gate_passes_without_recovery_steps() {
+        // Early Gate 不接收 steps；基础设施正常即通过（不代表 READY）。
+        assert_eq!(evaluate_early_startup(&early_ok()), Ok(()));
+
+        // Recovery Gate 仍然拒绝：步骤缺失 / 恢复未执行。
+        let mut recovery = prod_input();
+        recovery.steps.clear();
+        assert!(matches!(
+            evaluate_startup(&recovery),
+            Err(StartupError::RecoveryIncomplete { .. })
+        ));
+    }
+
+    #[test]
+    fn early_gate_rejects_missing_infrastructure() {
+        let mut no_db = early_ok();
+        no_db.db_url_configured = false;
+        assert_eq!(
+            evaluate_early_startup(&no_db),
+            Err(StartupError::MissingDatabaseUrl)
+        );
+
+        let mut no_repo = early_ok();
+        no_repo.repository_ready = false;
+        assert!(matches!(
+            evaluate_early_startup(&no_repo),
+            Err(StartupError::RepositoryUnavailable(_))
+        ));
+
+        let mut no_gate = early_ok();
+        no_gate.gate_state_readable = false;
+        assert!(matches!(
+            evaluate_early_startup(&no_gate),
+            Err(StartupError::GateStateUnreadable(_))
+        ));
+    }
+
+    #[test]
+    fn early_gate_does_not_apply_to_paper_or_test() {
+        for env in [DeploymentEnv::Paper, DeploymentEnv::Test] {
+            let i = EarlyStartupInputs {
+                env,
+                db_url_configured: false,
+                repository_ready: false,
+                gate_state_readable: false,
+            };
+            assert_eq!(evaluate_early_startup(&i), Ok(()));
+        }
+    }
+
+    #[test]
+    fn active_persisted_halt_blocks_recovery_gate() {
+        let mut i = prod_input();
+        i.halted = true;
+        match evaluate_startup(&i) {
+            Err(StartupError::RecoveryIncomplete { blockers }) => {
+                assert!(
+                    blockers.iter().any(|b| b.contains("halt_active")),
+                    "blockers={blockers:?}"
+                );
+            }
+            other => panic!("持久化 Halt 必须阻止 READY，实际 {other:?}"),
+        }
+    }
+
+    #[test]
+    fn production_failed_step_blocks_with_name() {
+        let mut i = prod_input();
+        i.steps[0] = RecoveryStep::failed("fill_wal_replay", "checksum mismatch");
+        match evaluate_startup(&i) {
+            Err(StartupError::RecoveryIncomplete { blockers }) => {
+                assert!(blockers[0].contains("fill_wal_replay: failed"));
+                assert!(blockers[0].contains("checksum mismatch"));
+            }
+            other => panic!("expected RecoveryIncomplete, got {other:?}"),
+        }
+    }
+
+    #[test]
+    fn production_unavailable_step_blocks() {
+        let mut i = prod_input();
+        i.steps[3] = RecoveryStep::unavailable("settlement_recovery", "not implemented");
+        match evaluate_startup(&i) {
+            Err(StartupError::RecoveryIncomplete { blockers }) => {
+                assert!(blockers[0].contains("settlement_recovery: unavailable"));
+            }
+            other => panic!("expected RecoveryIncomplete, got {other:?}"),
+        }
+    }
+
+    #[test]
+    fn current_recovery_steps_block_production() {
+        let i = StartupInputs {
+            env: DeploymentEnv::Production,
+            db_url_configured: true,
+            repository_ready: true,
+            gate_state_readable: true,
+            halted: false,
+            steps: recovery_steps(true, "", StepStatus::Ok),
+        };
+        match evaluate_startup(&i) {
+            Err(StartupError::RecoveryIncomplete { blockers }) => {
+                assert_eq!(blockers.len(), 3, "3 项 MT-P3-04 恢复未实现: {blockers:?}");
+                assert!(blockers.iter().all(|b| b.contains("unavailable")));
+            }
+            other => panic!("production 必须 fail-closed，实际 {other:?}"),
+        }
+    }
+
+    #[test]
+    fn required_steps_must_be_complete() {
+        // 空 steps → 全部缺失，production 拒绝
+        let mut i = prod_input();
+        i.steps.clear();
+        match evaluate_startup(&i) {
+            Err(StartupError::RecoveryIncomplete { blockers }) => {
+                assert_eq!(blockers.len(), REQUIRED_STEPS.len());
+                assert!(blockers.iter().all(|b| b.contains("必需步骤缺失")));
+            }
+            other => panic!("空 steps 必须拒绝，实际 {other:?}"),
+        }
+
+        // 缺少任意必需步骤 → 拒绝
+        for name in REQUIRED_STEPS {
+            let mut missing = prod_input();
+            missing.steps.retain(|s| s.name != name);
+            assert!(evaluate_startup(&missing).is_err(), "缺少 {name} 必须拒绝");
+        }
+    }
+
+    #[test]
+    fn duplicate_or_unknown_steps_are_rejected() {
+        let mut dup = prod_input();
+        dup.steps.push(RecoveryStep::ok("fill_wal_replay"));
+        assert!(matches!(
+            evaluate_startup(&dup),
+            Err(StartupError::InvalidSteps { .. })
+        ));
+
+        let mut unknown = prod_input();
+        unknown.steps.push(RecoveryStep::ok("made_up_step"));
+        assert!(matches!(
+            evaluate_startup(&unknown),
+            Err(StartupError::InvalidSteps { .. })
+        ));
+    }
+
+    #[test]
+    fn paper_and_test_are_not_forced() {
+        for env in [DeploymentEnv::Paper, DeploymentEnv::Test] {
+            let i = StartupInputs {
+                env,
+                db_url_configured: false,
+                repository_ready: false,
+                gate_state_readable: false,
+                halted: false,
+                steps: recovery_steps(false, "not in sync", StepStatus::Ok),
+            };
+            assert_eq!(evaluate_startup(&i), Ok(()), "{env:?} 不应被生产门禁阻断");
+        }
+    }
+
+    // ── P0-02：WAL 装配 ──────────────────────────────────────────────────
+
+    fn tmp_wal_path(tag: &str) -> std::path::PathBuf {
+        let nanos = std::time::SystemTime::now()
+            .duration_since(std::time::UNIX_EPOCH)
+            .unwrap()
+            .as_nanos();
+        std::env::temp_dir().join(format!("p3-wal-{tag}-{}-{nanos}.wal", std::process::id()))
+    }
+
+    fn wal_fact(trade_id: &str) -> crate::fast::fill_wal::FillFact {
+        crate::fast::fill_wal::FillFact {
+            account_id: "acct".into(),
+            trade_id: trade_id.into(),
+            exchange_order_id: format!("ex-{trade_id}"),
+            client_order_id: Some("cli".into()),
+            direction: Some("BUY_YES".into()),
+            token_id: "tok".into(),
+            side: "BUY".into(),
+            limit_price: 0.5,
+            filled_price: 0.5,
+            size: 1.0,
+            fee: 0.0,
+            fee_rate_bps: None,
+            filled_at: 1_700_000_000,
+        }
+    }
+
+    #[test]
+    fn wal_bootstrap_replays_existing_facts() {
+        let path = tmp_wal_path("replay");
+        {
+            let wal = FillWal::open(&path).unwrap();
+            wal.append_fill(&wal_fact("tr-1")).unwrap();
+            wal.append_fill(&wal_fact("tr-2")).unwrap();
+        }
+        let boot = open_and_replay_fill_wal(&path).expect("replay 应成功");
+        assert_eq!(boot.report.facts.len(), 2);
+        assert_eq!(boot.wal.path(), path.as_path());
+        let _ = std::fs::remove_file(&path);
+    }
+
+    #[test]
+    fn wal_bootstrap_rejects_corrupt_file() {
+        let path = tmp_wal_path("corrupt");
+        std::fs::write(&path, b"this-is-not-a-wal-record\n").unwrap();
+        let err = match open_and_replay_fill_wal(&path) {
+            Ok(_) => panic!("损坏 WAL 必须拒绝"),
+            Err(e) => e,
+        };
+        assert!(matches!(err, StartupError::WalUnavailable(_)), "{err}");
+        let _ = std::fs::remove_file(&path);
+    }
+
+    #[test]
+    fn wal_bootstrap_rejects_corrupt_archive() {
+        let path = tmp_wal_path("archive");
+        {
+            let wal = FillWal::open(&path).unwrap();
+            wal.append_fill(&wal_fact("tr-archive")).unwrap();
+        }
+        let archive = crate::fast::fill_wal::archive_path(&path, 1);
+        std::fs::write(&archive, b"corrupt-archive\n").unwrap();
+
+        match open_and_replay_fill_wal(&path) {
+            Ok(_) => panic!("任一存档损坏必须整体失败（不得部分成功）"),
+            Err(e) => assert!(matches!(e, StartupError::WalUnavailable(_)), "{e}"),
+        }
+        let _ = std::fs::remove_file(&path);
+        let _ = std::fs::remove_file(&archive);
+    }
+
+    #[test]
+    fn wal_bootstrap_creates_missing_parent_dir() {
+        let dir = std::env::temp_dir().join(format!(
+            "p3-wal-dir-{}-{}",
+            std::process::id(),
+            std::time::SystemTime::now()
+                .duration_since(std::time::UNIX_EPOCH)
+                .unwrap()
+                .as_nanos()
+        ));
+        let path = dir.join("nested").join("fills.wal");
+        let boot = open_and_replay_fill_wal(&path).expect("应自动创建目录");
+        assert!(boot.report.facts.is_empty());
+        let _ = std::fs::remove_dir_all(&dir);
+    }
+}
````

---

## 3. 工作区其余变更（前序轮次，未在本文展开）

### 3.1 已跟踪修改（排除本文 §2 的 3 个文件）

```text
 BUG_TRACKER.md                                     | 806 ++++++++++++++++++++-
 MASTER_TASKS.md                                    | 703 ++++++++++++++++++
 db/migrations/CHECKSUMS.txt                        |   4 +
 db/tests/test_trading_schema.py                    |  95 ++-
 docs/design/DCR-001-B2-durable-persistence.md      |   9 +
 docs/design/trading_database_integration_plan.md   |  28 +-
 polymarket-rust/polymarket-rust/Cargo.lock         | 389 ++++++++--
 polymarket-rust/polymarket-rust/Cargo.toml         |   2 +
 .../polymarket-rust/src/fast/executor.rs           |  45 +-
 .../polymarket-rust/src/fast/market_events.rs      | 491 +++++++++++--
 polymarket-rust/polymarket-rust/src/fast/mod.rs    |   7 +
 .../polymarket-rust/src/fast/order_state.rs        | 103 +++
 .../polymarket-rust/src/fast/state_sync.rs         |   2 +-
 13 files changed, 2529 insertions(+), 155 deletions(-)
```

### 3.2 未跟踪文件（含本轮 4 个新文件）

```text
db/migrations/0002_m2_settlement_d1.down.sql
db/migrations/0002_m2_settlement_d1.up.sql
db/migrations/0003_m3_fill_projection.down.sql
db/migrations/0003_m3_fill_projection.up.sql
docs/PHASE3_BATCH_CODE_DIFF_2026-11-09.md
docs/PHASE3_CODE_REVIEW_2026-10-30.md
docs/PHASE3_FILL_FACT_SOURCE_REVIEW_2026-10-20.md
docs/PHASE3_FILL_SET_DIGEST_AND_FILLFACT_2026-11-09.md
docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md
docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md
docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md
docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md
docs/PHASE3_P0-01_DIFF_2026-11-09.md
docs/PHASE3_P0-01_TESTS_2026-11-09.md
docs/PHASE3_ROUND06_REPORT_2026-11-12.md
docs/PHASE3_ROUND07_BLOCKED_ITEMS_2026-11-17.md
docs/PHASE3_ROUND07_FINANCIAL_INTEGRITY_IMPACT_2026-11-17.md
docs/PHASE3_ROUND07_IMPLEMENTATION_REPORT_2026-11-17.md
docs/PHASE3_ROUND07_TEST_REPORT_2026-11-17.md
docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md
docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md
docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md
docs/PHASE3_SIX_FILE_SUBMISSION_HANDOFF_2026-11-09.md
polymarket-rust/polymarket-rust/src/fast/fill_identity.rs
polymarket-rust/polymarket-rust/src/fast/fill_projection.rs
polymarket-rust/polymarket-rust/src/fast/fill_wal.rs
polymarket-rust/polymarket-rust/src/fast/pg_test_support.rs
polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs
polymarket-rust/polymarket-rust/src/fast/startup_gate.rs
```

---

## 4. 说明

1. 本文为**证据归档**，不代表复审通过；`FIXED_PENDING_REVIEW` 仍需独立逐项核对。
2. 未包含 `BUG_TRACKER.md` / `MASTER_TASKS.md` / `docs/*` 的 diff（文档与台账不计入代码审查范围，且体量大）。
3. 未包含 `db/migrations/0002_*`、`0003_*`（前序未跟踪迁移文件，本轮未修改）。
4. 未提交、未推送；无 commit hash 可引用。
