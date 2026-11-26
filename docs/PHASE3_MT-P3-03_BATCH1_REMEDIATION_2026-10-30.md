# Phase 3 / MT-P3 Batch 1（P0）修复报告

- **报告日期**：2026-10-30
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（**未提交**）
- **执行依据**：`C:\Users\32389\Downloads\OPENCODE_INSTRUCTIONS_P3_FOUR_FILE_REMEDIATION.md` §3（仅 Batch 1）
- **性质**：实施者自证，**非独立复审**；未标记 `VERIFIED` / `CLOSED`
- **整体状态**：🔴 **`LIVE NO-GO` 不变**

> **范围声明**：本报告只覆盖 Batch 1 的 9 个 P0（`SR-001`、`SVC-01`、`SVC-02`、`FR-001`、`FR-003`、`FR-004`、`FR-002`、`FR-008`、`SRV-001`、`SRV-002`）。
> Batch 2 / Batch 3 **未执行**。未改动 `0001_init.up.sql`、`RiskConfig`、aggregator、proto、交易语义。

---

## 1. Finding 与最终状态

| Finding | 级别 | 状态 | 说明 |
|---|---|---|---|
| `SR-001` | P0 | 🔧 FIXED — 待独立复审 | COMMIT 阶段错误一律归为 `Ambiguous`；COMMIT 前失败保持 `Db`/`Conflict` 等确定分类 |
| `SVC-01` | P0 | 🔧 FIXED — 待独立复审 | `AlreadyApplied` 内存 commit 失败 → Halt + `Err(LedgerCommit)`，不再 `warn` 后成功 |
| `SVC-02` | P0 | 🔧 FIXED — 待独立复审 | Ambiguous → `Accounted` 后内存 commit 失败同样 Halt + `Err` |
| `FR-001` | P0 | 🔧 FIXED — 待独立复审 | 空 `trade_id` 拒绝；同 ID 同事实 `Duplicate`；同 ID 异事实 `Conflict`；订单聚合不重复累计 |
| `FR-003` | P0 | 🔧 FIXED — 待独立复审 | 移除 `claim_trade` 两步流程；`rebuild_from_wal_facts` 单次原子 `record`，返回 `Result` |
| `FR-004` | P0 | 🔧 FIXED — 待独立复审 | `fills` / `orders` / `seen` 合并为单一 `RwLock<LedgerInner>`，所有写路径单锁原子 |
| `FR-002` | P0 | 🔧 FIXED — 待独立复审 | Preview 生成稳定快照 + 摘要；Commit 校验集合身份、关键字段、顺序与总额 |
| `FR-008` | P0 | 🔧 FIXED — 待独立复审 | 按 `trade_id` 稳定排序累加；bit 级摘要比较，无 epsilon |
| `SRV-001` | P0 | 🔧 FIXED — 待独立复审 | 显式 `TRADING_ENV`；production 缺 DB / 仓储失败 / Halt 不可读 → 启动失败 |
| `SRV-002` | P0 | ⚠️ **部分**：门禁已实现，恢复链未实现 | production 因 WAL/Projection/PnL/settlement 恢复缺失而**必然 fail-closed**；恢复本体属 MT-P3-04 |

---

## 2. 修复前根因

| Finding | 根因 |
|---|---|
| `SR-001` | `commit()` 把 COMMIT 错误统一映射为 `Db`，未区分“确定回滚”与“服务端可能已提交” |
| `SVC-01/02` | `AlreadyApplied` 分支 `warn!` 后返回 `Ok`；Ambiguous→Accounted 分支 `let _ = commit_settlement(...)` 丢弃错误 |
| `FR-001` | `record()` 以 `order_id` 作为空 `trade_id` 的回退 key，覆盖明细后再 `accumulate()` → 订单聚合重复累计 |
| `FR-003` | `rebuild_from_wal_facts` 先 `claim_trade` 再 `record`，两步之间失败会导致“已 claim、未写入、重放跳过” |
| `FR-004` | `fills` / `orders` / `seen_trade_ids` 为三把独立锁，多锁更新非原子 |
| `FR-002` | Commit 只比较 `count` 与 `Σ PnL`，数量与总额相同但集合不同可被接受 |
| `FR-008` | `HashMap` 遍历顺序参与浮点累加；仅 `to_bits` 比较总额，无法定位集合差异 |
| `SRV-001` | 以 `TRADING_DATABASE_URL` 是否存在隐式决定模式；缺失时仅 `warn` 并继续 |
| `SRV-002` | 启动仅做 StateSync 对账，WAL/Projection/PnL/settlement 恢复未纳入 Ready 门禁 |

---

## 3. 修改文件与函数

### 3.1 `src/fast/fill_records.rs`

| 变更 | 说明 |
|---|---|
| `LedgerInner` + `FillLedger { inner: RwLock<LedgerInner> }` | 三集合单锁（`FR-004`） |
| `RecordOutcome` / `RecordError` | `Inserted` / `Duplicate` / `EmptyTradeId` / `Conflict{fields}` |
| `record()` → `Result<RecordOutcome, RecordError>` | 原子去重、明细、聚合（`FR-001`） |
| `known_trade_matches()` | 供事件层在 WAL 前判重/判冲突；**忽略 `filled_at`**（见 §7） |
| `rebuild_from_wal_facts()` → `Result<usize, RecordError>` | 去掉 claim 两步（`FR-003`） |
| `SettlementPreview` / `PreviewFill` | 稳定快照（按 `trade_id` 排序）+ `total_pnl` + `digest` |
| `preview_settlement()` / `commit_settlement(&preview, ts)` | Commit 校验 Preview 自洽 + 当前状态与快照一致（`FR-002`/`FR-008`） |
| `settle_by_token_with_pnl()` / `settle()` / `cancel()` / `stats()` | 单锁 + 稳定顺序（`FR-004`/`FR-008`） |
| 删除 `claim_trade()` | 消除“先占位后写入”的 API 面 |

### 3.2 `src/grpc/service.rs`

| 变更 | 说明 |
|---|---|
| `apply_settlement_pg` | 改用 `preview_settlement` 快照；Commit 使用 `preview.total_pnl` |
| `SettlementRepoError::Ambiguous` 分支 | 逐状态处理 `Accounted` / `Pending|Retryable` / `Failed` / `Missing` / 查询失败 |
| `commit_memory_or_halt()` | 所有 `Accounted` 路径统一：失败 → Halt + `LedgerCommit`（`SVC-01/02`） |
| `settle_without_pending_fills()` | `count==0` 时只有 `Accounted` / `Missing` 算成功；`Pending/Retryable/Failed` 不得 noop（SVC-03 提前覆盖） |
| `on_market_trade` | 入口拒绝空 `trade_id`；先构造事实 → `known_trade_matches` → WAL → 原子 `record` → 风控/订单；同 ID 异内容 Halt |
| paper 下单路径 | 纸面成交使用确定性 `trade_id = paper_{order_id}`，失败 Halt + `failed_precondition` |

### 3.3 `src/fast/settlement_repo.rs`

- `commit()`：COMMIT 错误 → `SettlementRepoError::Ambiguous`；COMMIT 前错误保持原分类。
- 新增测试：`test_commit_failure_before_commit_is_definite_not_ambiguous`。

### 3.4 `src/fast/startup_gate.rs`（新增，约 330 行）

- `DeploymentEnv`（`TRADING_ENV`，默认 `Production`，非法值报错）；
- `StepStatus::{Ok, Failed, Unavailable}`、`RecoveryStep`；
- `StartupError::{InvalidEnvironment, MissingDatabaseUrl, RepositoryUnavailable, GateStateUnreadable, RecoveryIncomplete}`；
- `evaluate_startup()`：production 全量校验，paper/test 不强制；
- `recovery_steps(state_sync_ok, detail)`：WAL / Projection / runtime PnL / settlement 明确标 `Unavailable`（MT-P3-04），StateSync 由真实对账结果驱动。

### 3.5 `src/bin/server.rs`

- 解析 `TRADING_ENV`；production 早期门禁（DB URL / 仓储 / `settlement_gate_state` 可读）；
- StateSync 之后、`serve` 之前执行完整门禁；失败 → Halt + 返回错误（进程不进入 READY）；
- 非 production 打印未完成步骤告警，保留内存模式。

### 3.6 `src/fast/executor.rs`（连带修正）

- 删除“下单占位即成交”的 `FillLedger::record` 写入（原型为空 `trade_id`，现在会被拒绝）。
- 保留 debug 日志；占位语义留待 `FR-005`（Batch 2）裁决。

### 3.7 `src/fast/mod.rs`

- 导出 `startup_gate`。

---

## 4. 关键 Diff 摘要

| 文件 | +/−（本次 Batch 1 新增，未含此前工作区草稿） | 要点 |
|---|---|---|
| `fill_records.rs` | 约 +260 / −120 | 单锁、原子 `record`、快照与摘要、稳定累加 |
| `service.rs` | 约 +180 / −90 | 错误分支、Halt、快照接入、事件幂等 |
| `startup_gate.rs` | 新增 ~330 | 部署环境与恢复门禁 |
| `server.rs` | 约 +55 / −25 | 显式环境 + 早期/恢复门禁 |
| `settlement_repo.rs` | +25 | COMMIT 歧义分类 + 测试 |
| `executor.rs` | −20 | 移除空 `trade_id` 占位入账 |

（完整 diff：`git diff` + 未跟踪新文件；本报告不复制全量 diff。）

---

## 5. 测试名称与覆盖场景

### 5.1 `fill_records`（27 passed）

| 测试 | 覆盖 |
|---|---|
| `test_record_rejects_empty_trade_id` | 空 ID 拒绝，账本不写入 |
| `test_record_duplicate_does_not_double_count_order` | Duplicate 不重复累计订单 |
| `test_record_conflict_does_not_overwrite` | 同 ID 异价 → Conflict，原值保留 |
| `test_record_concurrent_duplicate_inserts_once` | 8 线程并发仅 1 次插入 |
| `test_rebuild_from_wal_facts_conflict_is_reported_and_replay_safe` | 重放冲突上抛；中断后重放不重复累计 |
| `test_preview_settlement_is_read_only_and_commit_checks_snapshot` | Preview 只读；篡改身份/总额被拒 |
| `test_preview_commit_rejects_same_count_and_pnl_but_different_set` | 数量、总额相同但集合不同 → 拒绝 |
| `test_preview_commit_rejects_after_concurrent_fill` | Preview 后并发新增成交 → 拒绝且不改状态 |
| `test_preview_digest_is_order_independent` | 不同插入顺序 → 相同摘要与总额 |

### 5.2 `startup_gate`（10 passed）

默认 production；非法 env；全通过；缺 DB；仓储不可用；Halt 不可读；步骤失败；步骤 Unavailable；`recovery_steps` 阻断 production（4 项）；paper/test 不强制。

### 5.3 `settlement_repo`（11 passed，真实 PG）

新增 `test_commit_failure_before_commit_is_definite_not_ambiguous`（`NUMERIC(10,4)` 溢出 → `Db` + 全量回滚 + `Missing`）；
原有 10 项（首笔写入、幂等、冲突、并发、回滚、COMMIT 歧义恢复、日 PnL、重试/死信、Halt、PG 不可达）全部保持通过。

### 5.4 `service` Batch 1（5 passed，含真实 PG）

| 测试 | 覆盖 |
|---|---|
| `test_batch1_empty_trade_id_fails_closed_without_recording` | 空 ID → Halt，不入账 |
| `test_batch1_duplicate_trade_is_idempotent_for_ledger_and_order` | 重复事件不重复累计 |
| `test_batch1_conflicting_trade_id_halts_without_overwrite` | 同 ID 异价 → Halt，不覆盖 |
| `test_batch1_memory_commit_failure_halts_and_returns_error` | 内存 commit 失败 → `LedgerCommit` + Halt（SVC-01/02） |
| `test_batch1_pending_without_pending_fills_is_not_success_noop` | DB `PENDING` + 内存无成交 → 错误 + Halt（SVC-03） |

原有 `mt_p3_03` 6 项仍全通过。

---

## 6. 实际命令与结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc` | **0** | lib **454 passed** / 1 ignored；bin 4；`p0_production_validation` 18；doctest 1 → **477 passed / 1 ignored / 0 failed** |
| `cargo test ... fill_records` | 0 | 27 passed |
| `cargo test ... startup_gate` | 0 | 10 passed |
| `cargo test ... settlement_repo` | 0 | 11 passed（真实 PG 17.11） |
| `cargo test ... batch1` | 0 | 5 passed |
| `cargo test ... mt_p3_03` | 0 | 6 passed |
| `cargo clippy --all-targets` | **0** | lib 21 warnings、lib test 19（全部为既有基线）；**无新增** |
| `cargo clippy --all-targets -- -D warnings` | **101** | **基线失败**：21 项既有 warning 被提升为 error，**无本次新增** |
| `cargo fmt --check` | **1** | **72 hunk**（2026-10-29 基线 73，净 −1，无新增）；明细见 §6.1 |
| `git diff --check` | **0** | 无空白错误 |
| `python -m pytest -q` | **未执行成功** | 既有 `testing.postgresql` `initdb` 环境失败（中文 locale + 临时目录），**不得记为通过** |

环境：Windows / `x86_64-pc-windows-msvc`；PostgreSQL 17.11 `127.0.0.1:55433`（`TRADING_DATABASE_URL` 注入）。

### 6.1 `cargo fmt --check` 明细（72 hunk，按文件）

```
enums.rs=1                 fast_executor_init.rs=1    fill_records.rs=6
market_events.rs=6         mempool.rs=4               mod.rs=1
nonce_manager.rs=1         order_dedup.rs=1           order_state.rs=9
p0_production_validation.rs=2  risk_engine.rs=2      server.rs=5
service.rs=21              state_sync.rs=10           state_sync_startup.rs=2
```

- 以上均为**本轮之前已存在**的格式差异；本次仅对新增文件 `startup_gate.rs` 运行 `rustfmt`，并对本次新增代码块按 rustfmt 预期做了局部对齐，**未整文件重排**。
- 净 −1 来自 `service.rs` 的一处 import 行（33→34 hunks 变化中的一项），非批量格式化。

---

## 7. 关键设计取舍（需复审确认）

1. **COMMIT 错误一律视为歧义**：任何 `COMMIT` 返回错误都可能是“服务端已提交、客户端未知”，因此不能归类为确定失败；确定失败只来自 COMMIT 之前的错误。
2. **`known_trade_matches` 不比较 `filled_at`**：交易所时间缺失时事件层以本机时间回退，重复轮询的到达时间会变化；若比较会导致误判冲突并 Halt。`record()`（WAL 重放/真实入账）仍比较 `filled_at`。
3. **事件层先判重、再 WAL、再原子入账**：重复事件不写 WAL；并发窗口由 `record()` 裁决。
4. **内存 PnL 与 DB PnL**：`Accounted` 恢复时以 DB 的 `pnl_delta` 作为返回/审计值；内存逐笔 PnL 由 Preview 按 `outcome` 重算（DB 只存总额，无法还原逐笔）。两者内容一致性由 DB 端 canonical 冲突检查保证。
5. **production 默认**：`TRADING_ENV` 未设置即 production；因此本地直接运行 server 需要显式 `TRADING_ENV=paper`（或完成 MT-P3-04 恢复链）。
6. **executor 下单占位不再写 FillLedger**：原路径没有 `trade_id`，继续写入只能靠伪造身份或回退 key；真实成交统一走 `on_market_trade`。

---

## 8. 未解决风险与依赖

| 编号 | 事项 | 影响 | 归属 |
|---|---|---|---|
| R1 | `SRV-002` 恢复链本体未实现（WAL replay/completeness、FillProjection、runtime PnL、未完成 settlement） | production **无法进入 READY**（预期 fail-closed），启动链路未闭环 | **MT-P3-04**（未批准） |
| R2 | 生产 `settlement_id` 未定（POC-3） | 生产 D1 结算仍 fail-closed | Human / POC-3 |
| R3 | `SR-002`（精度）在执行指令 §3 的 Batch 1 中**未列出**，但审查文档 §F 将其列为 Batch 1 | 本次**未**修改 `num()` 精度策略；需确认归属（建议 Batch 1 补充或 Batch 2） | **待裁决** |
| R4 | `SVC-03/SVC-04` 仅部分覆盖（`count==0` 状态分类已改；consumer 全路径与 Halt 持久化失败审计仍待 Batch 2） | 剩余风险 | Batch 2 |
| R5 | `mark_retryable` 仍未检查 affected rows；`mark_failed` 仍仅按 status 守卫 | 数据完整性 | Batch 2（SR-007/008） |
| R6 | `FillProjectionRepo` 未接线、`fill_ingest_state` 缺失 | 投影未运行 | MT-P3-04 |
| R7 | 真实进程崩溃/重启恢复未验证（仅 COMMIT 歧义 + 快照/重放测试） | 恢复证据不足 | MT-P3-04 |
| R8 | `python -m pytest -q` 环境失败 | 无 Python 证据 | 环境/测试基建 |
| R9 | 未提交（无 commit hash） | 复审需以工作区为准 | Human |

---

## 9. 仍 OPEN / NEEDS-VERIFICATION 清单

- **SRV-002**：门禁已实现，但恢复链未实现 → **仍 OPEN（依赖 MT-P3-04）**。
- **SR-002 / SR-003 ~ SR-013、FR-005 ~ FR-007、FR-009 ~ FR-012、SVC-03/04、SRV-003 ~ SRV-010**：未修复（Batch 2/3）。
- 所有 Batch 1 项：实施者状态 `FIXED — 待独立复审`，**不得**由本报告升级为 `VERIFIED`/`CLOSED`。

---

## 10. 复审建议

1. 重点复核 `commit_memory_or_halt` 是否覆盖**所有** `Accounted` 路径（含 Ambiguous）。
2. 复核 `known_trade_matches` 忽略 `filled_at` 的取舍是否可接受。
3. 复核 production 门禁是否可能被任何路径绕过（`set_state(Ready)`、后台 reconcile）。
4. 复核 `executor.rs` 占位入账删除是否影响其它调用方（当前 `with_fill_ledger` 无调用方）。
5. 决定 `SR-002` 的批次归属，并确认是否需要在 Batch 1 内追加精度策略。
6. 在真实 PG 上复跑 §6 命令，并对 `SRV-002` 给出“延后至 MT-P3-04”的书面裁决。
