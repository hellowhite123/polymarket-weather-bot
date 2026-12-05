# Phase 3 — 六文件整改：Batch B 执行报告

- **日期**：2026-11-07
- **依据**：六文件整改指令 §三 Batch B
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（**未提交**）
- **状态**：Batch B 部分项 `FIXED_PENDING_REVIEW`；`P0-02` = **IN_PROGRESS（装配已实现，completeness 未接线）**
- **整体**：🔴 **`LIVE NO-GO`**

---

## 1. 执行报告（规定格式）

| 项目 | 结果 |
|---|---|
| 修改文件 | `src/fast/settlement_repo.rs`、`src/fast/startup_gate.rs`、`src/grpc/service.rs`、`src/bin/server.rs` |
| 修复 Bug ID | `P1-03`、`P1-04`、`P1-05`、`P1-10`、`P1-11`、`P1-12`、`P2-02`；`P0-02` = **部分** |
| 新增测试 | `startup_gate` +4（required steps / WAL 装配 3）；`settlement_repo` +2；`service` +5；`server` 密码测试改写为 5 项 |
| 定向测试 | `startup_gate` 14 passed；`settlement_repo` 18 passed（真实 PG）；`service` 全部通过；bin 5 passed |
| `cargo test` | **503 passed / 1 ignored / 0 failed**（lib 479 + bin 5 + p0 18 + doctest 1），exit 0 |
| `clippy` | `--all-targets` exit 0（21 lib + 19 duplicates，基线）；`-D warnings` 仅既有 warning（未新增） |
| `fmt` | exit 1，**72 hunk**（与 Batch A 结束态逐文件一致，**无新增**） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED / ERROR**（同 Batch A：`initdb` 环境失败；未记为 PASS） |
| Git commit | **无**（未提交） |
| 未解决问题 | `P0-02` completeness reconciliation 未接线；进程级 Server 启动测试缺失；Batch C 未开始 |
| 风险说明 | 见 §6 |

---

## 2. 各项修复

### 2.1 `P1-03` / `P2-02` — affected rows

- `mark_retryable`：
  - 先查询状态；`Missing` → `NotFound`；
  - `ACCOUNTED` → 幂等 no-op（终态不可降级；**不是**静默失败）；
  - 其余执行 UPDATE；`affected_rows == 0` → `NotFound`。
- `mark_failed`：
  - 同一事务内先查 `accounting_effects`；已存在 → `Conflict`（禁止死信覆盖账务事实）；
  - UPDATE 0 行 → `NotFound`（事务回滚）。
- 新增 `SettlementRepoError::NotFound`。

### 2.2 `P1-04` — Halt 持久化结果

- `halt_persisted` 返回 `HaltDurability`：
  - `MemoryAndDurable`：内存闸门关闭 + `settlement_gate_state` 已写入；
  - `MemoryOnly(reason)`：内存已关闭，但 durable 写入失败或未配置。
- 语义：**内存闸门永远先关闭**；持久化失败不再伪装成功，调用方可判别。
- 测试：无仓储 / DB 不可达 / DB 正常三种路径。

### 2.3 `P1-10` — `clear_halt` 恢复条件与审计

- 新签名：`clear_halt(account, actor, reason, recovery_confirmed)`。
- 拒绝：actor 为空、reason 为空、`recovery_confirmed=false`。
- 同一事务：`SELECT ... FOR UPDATE` → 未 Halt 返回 `cleared=false`（不伪造成功）→ UPDATE → 写 `system_events('halt_cleared','warning')` 审计（含 previous reason/source）。
- 返回 `ClearHaltResult { cleared, previous_reason, previous_source }`。

### 2.4 `P1-05` — Startup Gate 必需步骤

- 内置 `REQUIRED_STEPS`（5 项）。
- 缺失 → `Unavailable: 必需步骤缺失`；
- 重复 → `InvalidSteps`；
- 未知 → `InvalidSteps`；
- **空 steps 不再可能通过** production。
- 测试覆盖：空、逐项缺失、重复、未知、全通过。

### 2.5 `P1-11` / `P1-12` — Secret 与 Registry

- 密码：
  - 文件**已配置**但读取失败 → 启动失败；
  - 文件已配置但内容为空 → 启动失败；
  - 仅未配置时回退 `WALLET_PASSWORD`。
- Poller：
  - Registry 读取失败 → 启动失败（不再空列表继续）；
  - 最终 token 列表为空 → 启动失败。

### 2.6 `P0-02` — Server 接入 FillWal（**部分完成**）

已实现（真实代码路径 `src/bin/server.rs` → `startup_gate::open_and_replay_fill_wal`）：

1. 新增 `TRADING_FILL_WAL_PATH`；
2. production 缺失该配置 → 启动失败；
3. `FillWal::open`（含存档 + 活动文件校验）→ `replay_all()`；
4. replay 事实通过 `FillLedger::rebuild_from_wal_facts` 恢复到内存（冲突 → 失败）；
5. `service.set_fill_wal(...)` 挂载；
6. production 下 `set_require_fill_wal(true)`；未挂载时 `on_market_trade` Halt 且不入账；
7. WAL 步骤纳入 `recovery_steps`；失败 → production 拒绝 READY。

**未完成（阻塞关闭）**：

- **completeness reconciliation 未接线**：需要交易所成交查询（`reconcile_token_completeness` 依赖 `RemoteTrade` 与历史完整性），当前启动流程无该数据源；因此 `fill_wal_replay` 步骤仍为 `Unavailable`（提示 “replay 通过；completeness 未接线”），production 继续 fail-closed。
- **进程级 Server 装配测试缺失**：`main` 需要钱包、CLOB 网络与 L1/L2 凭证，无法在本环境全链路启动；当前测试覆盖的是 `main` 调用的**同一装配函数**（open/replay/恢复/挂载），**不等于**进程级集成测试。
- `FillProjectionRepo` 仍未接线，`fill_ingest_state` 仍缺失（MT-P3-04）。

---

## 3. 新增测试

### `startup_gate`（14 passed）

- `required_steps_must_be_complete`（空 steps / 逐项缺失）
- `duplicate_or_unknown_steps_are_rejected`
- `wal_bootstrap_replays_existing_facts`
- `wal_bootstrap_rejects_corrupt_file`
- `wal_bootstrap_creates_missing_parent_dir`
- 既有：默认 production、非法 env、DB/仓储/Halt、状态失败/Unavailable、paper/test 不强制

### `settlement_repo`（18 passed，真实 PG）

- `test_mark_retryable_and_failed_check_affected_rows`（Missing → NotFound；已有 effect → Conflict）
- `test_persisted_halt_restore_and_controlled_clear`（actor/reason/recovery_confirmed 校验、审计行、二次清除 no-op）
- 既有 16 项全部保持通过

### `service`（Batch B 5 项）

- `test_batch_b_production_requires_fill_wal`（无 WAL → Halt + 不入账）
- `test_batch_b_halt_persisted_reports_memory_only_without_repo`
- `test_batch_b_halt_persisted_memory_only_on_db_failure`
- `test_batch_b_halt_persisted_durable_with_repo`（真实 PG）
- `test_batch_b_service_uses_mounted_wal`（挂载后成交入 WAL，可 replay 验证）

### `server`（bin，5 passed）

密码解析：文件优先、未配置回退、读取失败失败、内容为空失败、双空由上层 fail-closed。

---

## 4. 命令与退出码

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc`（真实 PG） | **0** | 479 + 5 + 18 + 1 = **503 passed / 1 ignored** |
| `cargo test ... startup_gate` | 0 | 14 passed |
| `cargo test ... settlement_repo` | 0 | 18 passed |
| `cargo clippy --all-targets` | 0 | 21 + 19 duplicates（基线，无新增） |
| `cargo fmt --check` | 1 | 72 hunk（与 Batch A 一致，无新增） |
| `git diff --check` | 0 | 通过 |
| `python -m pytest -q` | 1 | **BLOCKED**（`initdb` locale/临时目录） |

---

## 5. 未解决 / 阻塞

| 项 | 状态 |
|---|---|
| `P0-02` completeness reconciliation | **未实现**：缺交易所成交查询数据源；`fill_wal_replay` 步骤保持 `Unavailable` |
| `P0-02` 进程级装配测试 | **未提供**：`main` 依赖钱包/网络/凭证；已提供同一装配函数的集成测试 |
| Fill Projection / `fill_ingest_state` | MT-P3-04 |
| `P0-03` settlement_id | 依赖 POC-3 |
| Batch C | 未开始 |
| 独立复审 | 待办 |

---

## 6. 风险说明

1. **production 仍不可启动**：WAL completeness、Projection、PnL、Settlement 恢复未实现 → 门禁按设计拒绝 READY。不得弱化。
2. **WAL 恢复范围**：仅恢复 FillLedger 成交事实，不恢复 RiskEngine/OrderStore 仓位/订单（由 StateSync 负责）；两者组合仍未独立验证。
3. **Secret 行为变更**：已配置但空白/不可读的 secret 现在直接失败；部署需确保 Docker secret 存在且非空。
4. **Poller 行为变更**：启用但无有效 token 现在直接失败；sandbox 需显式关闭 `MARKET_EVENTS_ENABLED`。
5. **`mark_retryable` 对 ACCOUNTED 为 no-op**：这是终态幂等，不是“0 行静默成功”；Missing 与并发 0 行仍返回 `NotFound`。

---

## 7. 状态

- `P1-03`、`P1-04`、`P1-05`、`P1-10`、`P1-11`、`P1-12`、`P2-02`：`FIXED_PENDING_REVIEW`
- `P0-02`：`IN_PROGRESS`（装配完成；completeness 与进程级测试未完成）
- 未声明 `VERIFIED`、未声明 `LIVE GO`
