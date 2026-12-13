# T-21 指令 — P0-02[R10] FillWal 完整接线 + 进程级启动测试（2026-12-10）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **依据**：PG 17.9 便携环境已就绪并经审计方独立复跑确认（`docs/PHASE3_ROUND12_PG_EVIDENCE_CONFIRM_2026-12-10.md`）；P0-01[R10] 已 VERIFIED；P0-02[R10] 剩余两项子任务现在具备执行条件。
> **事实核验（2026-12-10，审计方）**：`reconcile_token_completeness` 在 `fill_wal.rs` 已实现且有单测，但**全仓零调用**——Server 启动路径只有 `verify_matches_wal`（集合一致），completeness 完全没接线；`server.rs` bin 仅有 6 个 secret 配置测试，无进程级启动测试；`startup_gate.rs` 门禁 20 单测全绿（逻辑完备）。

---

## 0. 授权边界

| 项 | 规定 |
|---|---|
| **允许** | `polymarket-rust/polymarket-rust/src/bin/server.rs`（completeness 接线 + 启动测试）、`polymarket-rust/polymarket-rust/src/grpc/service.rs`（如需暴露 completeness 入口）、`polymarket-rust/polymarket-rust/src/fast/startup_gate.rs`（如需新增步骤枚举/测试）、新增测试文件（`tests/` 或模块内） |
| **禁止** | 不改 `.proto` / RiskConfig 语义 / 迁移文件 / `weather_data_ingestion/` / `market_discovery/` / Python 侧一切；**禁止把 B5 真实凭据硬编码**（交易所数据一律 mock/注入，见 §2）；**禁止降低门禁标准**——`startup_gate.rs` 的 fail-closed 语义与 REQUIRED_STEPS 集不得放宽；禁止改 `fill_wal.rs` 的 `reconcile_token_completeness` 数学逻辑（已有单测锁定，本轮只接线） |
| 状态 | 只标 `FIXED_PENDING_REVIEW` |
| 总闸 | `LIVE = NO-GO`（本任务是**验证闭环**，不代表可以上线） |
| 兜底 | 发现 `reconcile_token_completeness` 纯函数逻辑本身有缺陷 → 停下报告，另立指令 |

---

## 1. T21-01（P0）completeness reconciliation 接线

**位置**：`src/bin/server.rs` FillWal 装配段（`verify_matches_wal` 之后、`set_fill_wal` 附近，约 `:173-194`）

**现状**：`verify_matches_wal` 通过后直接挂载，`wal_step` 写死为 `Unavailable("...completeness reconciliation BLOCKED（缺交易所成交数据源）")`——`reconcile_token_completeness` 从未被调用。

**修复要求**：

1. 在 `verify_matches_wal` 通过后，按 WAL facts 中出现的 `(account_id, token_id)` 分组，逐组调用 `reconcile_token_completeness`。
2. **数据源注入而非硬编码**：交易所成交查询做成 trait 或闭包注入（如 `ExchangeTradesProvider`），生产实现后续接 L2 API（B5 凭据到位后）；本轮测试用 mock 实现。
3. **结果落 `wal_step`**（替换写死的 `Unavailable`）：
   - 全部 `Complete` → `StepStatus::Ok(...)`（附各组明细计数）
   - 任一 `Gap` → **production：Halt + 拒绝 READY**；paper/test：记 Failed 继续
   - 任一 `Unknown`（查询失败/窗口不完整）→ 同 Gap 处理（fail-closed）
4. **production 语义不变**：门禁仍走 `evaluate_startup`，completeness 不通过 → blocker → 不 READY。**这是本任务的验收核心：接完线后，`current_recovery_steps_block_production` 类测试必须仍绿，且新增「completeness Gap → 不 READY」测试。**
5. `account_id` 来源：`CanonicalFill` 已有；WAL facts 分组即可，不引入新配置。

---

## 2. T21-02（P0）进程级启动集成测试（PG 环境真实执行）

**位置**：`src/bin/server.rs` 的 `#[cfg(test)]` 或 `tests/` 新集成测试文件

**要求**：覆盖以下场景（每个一条测试，名称自定但语义清晰）：

| # | 场景 | 期望 |
|---|---|---|
| 1 | WAL 正常 + Ledger 一致 + completeness Complete | `wal_step = Ok`，门禁允许进入后续 READY 判定 |
| 2 | WAL 正常但 completeness Gap（mock 返回缺笔） | production → Halt/不 READY；错误信息含缺失 trade_id |
| 3 | WAL 正常但交易所查询失败（Unknown） | 同场景 2 的 fail-closed |
| 4 | WAL 文件损坏（checksum 错） | 启动失败，production 拒绝 READY（已有行为，补测试锁定） |
| 5 | `TRADING_FILL_WAL_PATH` 未配置 + production | 启动失败（已有行为，补测试锁定） |
| 6 | **真实 PG**：WAL replay facts 与 `fills` 表投影一致（用 `TRADING_DATABASE_URL`） | verify_matches_wal 通过；投影不一致 → Conflict |

**执行环境**：`TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55433/trading`（便携 PG 已就绪；测试自建 schema）。**测试输出必须无 `SKIP: TRADING_DATABASE_URL`**——涉及 PG 的用例若环境缺失应显式失败（panic/返回错误），**不得复刻 RUST-SKIP-001 的静默跳过模式**。

---

## 3. T21-03（P1）RUST-SKIP-001 框架显式化（捎带任务）

**范围**：仅改测试框架的 SKIP 行为，不改业务代码。

1. 涉及 `else { eprintln!("SKIP..."); return; }` 模式的 PG 测试：改为「无 `TRADING_DATABASE_URL` 时 `panic!("PG 环境缺失：TRADING_DATABASE_URL 未设置")`」。
2. 改完后：**无 env 全量 `cargo test --lib` 应出现 failed**（这是预期行为，如实报告数量）；**有 env 全量应 561 passed / 0 failed**。
3. 如担心影响其他工作流，可折中：新增 feature flag `pg-tests`（`cargo test --features pg-tests` 时无 env 即 panic；默认保持 skip 但**打印 `[SKIPPED-N]` 汇总行**到输出末尾，使假阳性可见）。两种方案选一，报告里说明选择理由。

---

## 4. 交付要求

1. 两个 commit：`fix(p002): T-21 completeness reconciliation 接线 + 门禁语义` + `test(p002): T-21 进程级启动集成测试（真实 PG）`（T21-03 可并入第二个或单独第三个）。
2. 附：逐条对照表、`cargo test --lib already_applied`、`cargo test --lib startup_gate`（20 项不回归）、新增测试的完整输出（含 `--nocapture`）、**有 env 与无 env 两次全量 `cargo test` 的对照输出**。
3. 自检：`git show --name-only` 确认无 `.proto`/Python/迁移；确认 `startup_gate.rs` 的 REQUIRED_STEPS 与 fail-closed 语义 diff 干净（只许新增，不许放宽）。
4. 标 `FIXED_PENDING_REVIEW`。

---

## 5. 复审重点（供 WorkBuddy）

1. **门禁不放宽**：`startup_gate.rs` diff 只增不改；`current_recovery_steps_block_production` 等 20 项不回归。
2. **completeness 真接线**：`reconcile_token_completeness` 从零调用 → Server 路径真实调用；`wal_step` 不再有写死的 `Unavailable` 字符串。
3. **fail-closed 三态**：Complete→Ok、Gap→production 拒 READY、Unknown→同 Gap——三条测试逐一验。
4. **无 SKIP 新模式**：新增 PG 测试无静默跳过；T21-03 的方案 A/B 落地且输出可审计。
5. **零 B5 硬编码**：交易所数据全部 mock/注入，仓库内不出现真实凭据。
6. 有 env 全量回到 **561+新增 / 0 failed**；无 env 全量的 failed/汇总行符合所选方案。

---

## 6. 终态

`LIVE = NO-GO`；P0-02[R10] 实施 `FIXED_PENDING_REVIEW`（复审通过后视 completeness 与进程测试证据判 VERIFIED → 历史向 8/12 推进）；其余 Finding 不变。
