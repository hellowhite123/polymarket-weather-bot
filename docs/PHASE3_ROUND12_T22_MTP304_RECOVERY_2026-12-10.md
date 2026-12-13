# T-22 指令 — MT-P3-04 授权实施：启动恢复门禁三项（2026-12-10）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **授权来源**：Human 2026-12-10 批准 MT-P3-04 实施（PG 17.9 便携环境已就绪并经审计方验证；P0-01/02[R10] 已 VERIFIED）。
> **依据**：`startup_gate.rs:281-292` 三项 `RecoveryStep::unavailable`（fill_projection_recovery / runtime_pnl_recovery / settlement_recovery）→ production 恒 `RecoveryIncomplete`。本指令授权把三项从 `Unavailable` 变为**真实接线**。
> **这是 G1 账务门最后一块代码拼图。**

---

## 0. 授权边界

| 项 | 规定 |
|---|---|
| **允许** | `src/fast/startup_gate.rs`（三步接线 + 新增测试）、`src/bin/server.rs`（装配调用）、`src/fast/fill_projection.rs`（如需 recovery 复用接口）、`src/fast/settlement_repo.rs`（如需未完成扫描查询）、`src/grpc/service.rs`（如需 runtime PnL 恢复入口）、`db/migrations/`（**仅新增** `0007_fill_ingest_state.up/down.sql`）、`pg_test_support.rs`、测试文件 |
| **禁止** | 不改 `.proto` / RiskConfig 语义 / 既有迁移（0001~0006 只读）/ `fill_wal.rs` 数学逻辑 / Python 侧一切 / `weather_data_ingestion/` / `market_discovery/`；**禁止改 settlements/fills/accounting_effects 既有表结构**（0007 只能新增表）；禁止把 recovery 做成"静默修复数据"——**发现不一致必须 fail-closed（Halt/拒绝 READY），禁止自动改写账务数据**；禁止改 `reconcile_token_completeness` 与 digest 数学逻辑 |
| **核心红线** | **recovery 是"验证并报告"，不是"自动修复"**。三项 recovery 的职责：① 证明恢复后账务状态与持久化一致；② 发现任何不一致/缺口 → production **Halt + 拒绝 READY**，交人工处置。任何"顺手补数/自动对齐"行为即整批退回 |
| 状态 | 只标 `FIXED_PENDING_REVIEW` |
| 总闸 | `LIVE = NO-GO` |

---

## 1. T22-01（P0）fill_projection_recovery 接线

**现状**（已核验）：`FillProjectionRepo::project()`（`fill_projection.rs:120`）具备幂等投影能力（单事务 UPSERT `orders`/`fills`），但启动路径未调用；`fill_ingest_state` 水位表**不存在于任何迁移**。

**要求**：

1. **新增迁移 `0007_fill_ingest_state`**（up/down 成对）：
   - 表：`(account_id TEXT, token_id TEXT, last_ingested_source_seq BIGINT / 或 last_ingested_trade_id TEXT, updated_at)`，主键 `(account_id, token_id)`；
   - 用途：记录「WAL 已投影到哪个水位」，启动时对比 WAL replay 的最大序列，判断是否需要补投影。
2. **接线**：`bootstrap_fill_wal`（或后续装配函数）在 `verify_matches_wal` 与 completeness 之后：读取 `fill_ingest_state` 水位 → 对超出水位的 WAL facts 调 `project()` → 投影成功后推进水位。
3. **fail-closed**：投影报错 / ProjectionReport 含冲突 → production Halt 拒 READY（不得跳过继续）。
4. `RecoveryStep::ok/failed("fill_projection_recovery", ...)` 替换 `unavailable`。

---

## 2. T22-02（P0）runtime_pnl_recovery 接线

**现状**（已核验）：`accounting_effects` 表在 0001 已有（复合主键 `(account_id, settlement_id)`，pnl_delta NUMERIC）；`service.rs:943-950` 注释明示「权威归属交 PG accounting_effects / 依赖 M2」——即运行期 DailyLossLimit 的 PG 权威源已建但启动恢复未接。

**要求**：

1. **启动时**从 `accounting_effects` 重建当日（UTC）PnL：`SELECT COALESCE(SUM(pnl_delta),0) FROM accounting_effects WHERE account_id=$1 AND settlement_ts >= 今日 UTC 起点`（含跨日迟到结算的权威归属规则，与 `service.rs:943` 注释一致）。
2. 重建值喂入 DailyLossLimit 累加器（替换进程重启后日亏从零开始的缺陷）。
3. **一致性校验**：`settlements` 表中 `status='ACCOUNTED'` 的行必须有对应 `accounting_effects` 行（复合键对齐）；缺失 → **Halt（账务不确定）**，不得静默补建。
4. `RecoveryStep` 替换同 T22-01。

---

## 3. T22-03（P0）settlement_recovery 接线

**现状**（已核验）：`settlements.status` 枚举含 `PENDING/RETRYABLE`（0002 已建 `idx_settlements_retry_due` 部分索引）；`settlement_gate_state` 持久化 Halt 表已存在（0002，MT-P3-04 前置）；`settlement_repo` 具备 `query_state`/`mark_retryable` 能力。

**要求**：

1. **启动扫描**：查 `status IN ('PENDING','RETRYABLE') AND next_attempt_at <= now()` 的未完成 settlement。
2. **处置（fail-closed，不自动修复账务）**：
   - 有未完成项 → `RecoveryStep::failed("settlement_recovery", "未完成 settlement N 笔: ...")` → **production Halt 拒 READY**（人工确认后经既有 retry 管道处理）；
   - 无 → `RecoveryStep::ok`。
3. **不自动重试**：启动路径只扫描+报告；重试仍由运行期既有管道（`mark_retryable`/`next_attempt_at`）驱动——**禁止在启动路径发起结算重试**。
4. `load_gate_state`（持久化 Halt 闩锁）已实现且 `active_persisted_halt_blocks_recovery_gate` 测试已绿——**只确认接线不动逻辑**。

---

## 4. T22-04（P0）测试（真实 PG，禁止静默 skip）

| # | 场景 | 期望 |
|---|---|---|
| 1 | 三项 recovery 全绿（无缺口） | `recovery_steps` 全 Ok → production 可进 READY 判定 |
| 2 | WAL 有未投影 facts | 投影执行 + 水位推进 + step Ok |
| 3 | 投影冲突（ProjectionError） | production Halt 拒 READY |
| 4 | accounting_effects 与当日一致 | runtime_pnl 恢复值正确喂入 |
| 5 | settlements ACCOUNTED 缺 effect | **Halt**（账务不确定），无自动补建 |
| 6 | 存在 PENDING/RETRYABLE settlement | step failed + production 拒 READY，且**未发起重试** |
| 7 | 全量回归 | 有 env：全量 `cargo test` 0 failed（568+新增）；无 env：failed 数符合 T21-03 方案 A（如实报告） |

**PG 测试纪律**：沿用 T-21 标准——缺 env 显式 panic，禁止静默 skip。

---

## 5. 交付要求

1. 两个 commit：`feat(mt-p304): T-22 启动恢复三项接线（fill_projection/runtime_pnl/settlement）+ 0007 水位表` + `test(mt-p304): T-22 恢复场景测试（真实 PG）`。
2. 附：逐条对照表、新旧 `recovery_steps` 输出对照（三项从 Unavailable → Ok/failed）、全量测试输出（有 env / 无 env）、`git show --name-only`（含 0007 up/down）。
3. 自检红线：0001~0006 迁移零改动（`git diff 9d9126d..HEAD -- db/migrations/` 只允许新增 0007 两个文件）；无任何"自动补数"逻辑（grep 确认无 UPDATE settlements SET status=... 的启动路径调用）。
4. 标 `FIXED_PENDING_REVIEW`。

---

## 6. 复审重点（供 WorkBuddy）

1. **迁移红线**：0001~0006 零改动；0007 只新增表。
2. **fail-closed 三处**：投影冲突 Halt、effect 缺失 Halt、未完成 settlement Halt——无一处"自动修复"。
3. **三项 Unavailable 归零**：`recovery_steps` 不再有 MT-P3-04 unavailable 字符串；全量测试无回归。
4. **水位表正确性**：0007 结构 + 投影后推进 + 重启幂等（重复启动不重复投影）。
5. **PnL 恢复口径**：UTC 当日 + 跨日迟到归属规则与 `service.rs:943` 注释一致。
6. **不自动重试**：启动路径 settlement 扫描只报告；grep 确认无启动期 retry 调用。
7. 全量：有 env 0 failed；无 env failed 数如实。

---

## 7. 终态

`LIVE = NO-GO`；MT-P3-04 实施 `FIXED_PENDING_REVIEW`（复审通过后 `MASTER_TASKS` MT-P3-04 → FIXED，`startup_gate` 三项 unavailable 归零 → production 启动门禁具备真实通过路径 → G1 账务门代码侧 100% 清除）；其余 Finding 不变。P0-RISK-001 的「跨重启持久化」子项随之解除 BLOCKED（生产结算源部分仍卡 UMA）。
