# Phase 3 — 六文件整改：Batch A 执行报告

- **日期**：2026-11-07
- **依据**：`OPENCODE_INSTRUCTIONS_P3_SIX_FILE_REMEDIATION`（六文件整改）§二 Batch A
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（**未提交**）
- **状态**：`FIXED_PENDING_REVIEW`（实施者声明，**非独立复审**）
- **整体**：🔴 **`LIVE NO-GO`**（不因本批次改变）

> **范围**：仅 Batch A。Batch B / C **未开始**。
> 未修改 `0001_init.up.sql`、Schema v3.1、`RiskConfig`、aggregator、proto 或交易语义。

---

## 1. 执行报告（规定格式）

| 项目 | 结果 |
|---|---|
| 修改文件 | `fast/fill_identity.rs`（新增）、`fast/fill_records.rs`、`fast/settlement_repo.rs`、`fast/mod.rs`、`grpc/service.rs` |
| 修复 Bug ID | `P0-01`、`P1-01`、`P1-06`、`P1-07`、`P1-08`、`P1-09`、`P1-14`；`P1-02` = **BLOCKED** |
| 新增测试 | `fill_identity` 6 项；`settlement_repo` +5；`fill_records` +2；`service` +1（共 14 项） |
| 定向测试 | `settlement_repo` 16 passed；`fill_identity` 6 passed；`fill_records` 29 passed；`service` 全部通过 |
| `cargo test` | **491 passed / 1 ignored / 0 failed**（lib 468 + bin 4 + p0 18 + doctest 1），exit 0 |
| `clippy` | `--all-targets` exit 0（lib 21 + lib test 19 duplicates，**基线，无新增**）；`-D warnings` exit 101（**仅 21 项既有 warning**，无新增；计数 23 含 2 行 “could not compile” 汇总） |
| `fmt` | exit 1，**72 hunk**（与 Batch 1 结束态一致，**无新增**；逐文件见 §6.2） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED / ERROR**：`testing.postgresql` 的 `initdb` 在本机失败（中文 locale + 临时目录），全部 fixture ERROR；**未报告为 PASS** |
| Git commit | **无**（未提交；复审以工作区为准） |
| 未解决问题 | `P1-02`（手续费来源）BLOCKED；`P0-01` 依赖 `settled_at` 关联（无 `fills.settlement_id` 列）；Batch B/C 未开始 |
| 风险说明 | 见 §7 |

---

## 2. 修复前根因（源码证据）

| ID | 根因 |
|---|---|
| `P0-01` | `settlement_repo::commit_settlement` 的 `AlreadyApplied` 分支只比较 `accounting_effects` 的 `token_id/outcome/settlement_ts/pnl_delta`，**未查询 `fills`**（`settlement_repo.rs:209-249`） |
| `P1-01` | `service::on_market_trade` 构造 `FillRecord` 时用 `trade.price` / `mark_filled()`（本机时间），而 WAL `FillFact` 用 OrderStore 限价 / 交易所时间 → 同一成交两套事实（`service.rs:1003-1079`） |
| `P1-06` | `known_trade_matches` 显式忽略 `filled_at`，而 `record` 比较 `filled_at` → 预检与最终裁决口径不一致 |
| `P1-07` | `FillLedger::record` 不校验 side / size / price / fee / filled_at；订单聚合混单不拒绝 |
| `P1-08` | `AlreadyApplied` 未读取 `settlements` 行，未校验 `accounting_effect_id` 关联 |
| `P1-09` | 重复 `trade_id` 的冲突查询只比较 8 个字段，缺 `limit_price`、`filled_at`、`fee_rate_bps` |
| `P1-14` | `num()` 对所有金额统一 `format!("{v:.6}")`；实际上 `outcome` 列是 `NUMERIC(6,4)`，统一 6 位与 schema 不符 |
| `P1-02` | `fee` 在 service 固定 0、`fee_rate_bps` 未透传；API 结构体字段存在但语义无权威证据 |

---

## 3. 修改文件与关键变更

### 3.1 新增 `src/fast/fill_identity.rs`

- `CanonicalFill`：`trade_id / order_id / client_order_id / direction / token_id / side / limit_price / filled_price / size / fee / filled_at`。
- 字段级精度：`PRICE_SCALE=6`、`SIZE_SCALE=6`、`FEE_SCALE=6`、`PNL_SCALE=6`、**`OUTCOME_SCALE=4`**（与 `NUMERIC(6,4)` 一致）。
- `quantize` / `quantize_text`：half-away-from-zero 定点渲染，拒绝 NaN/Inf/超范围；非二进制格式化。
- `fill_set_digest`：先按全部规范字段排序，再 SHA-256；拒绝空/重复 `trade_id`。
- `digest_hint`：Conflict 日志给出缺失/多余 trade_id 摘要。

### 3.2 `settlement_repo.rs`

| 变更 | 说明 |
|---|---|
| `validate_already_applied()`（新增） | ① `settlements` 行存在且 `ACCOUNTED`；② `accounting_effect_id` 与派生 `effect_identity` 一致；③ token/outcome/ts/pnl 与 effect 一致；④ **DB 已持久化成交集合摘要 == 请求集合摘要** |
| DB 成交集合查询 | `(platform, account_id, token_id, status='settled', settled_at=settlement_ts)` + `LEFT JOIN orders` 取 `direction` |
| 冲突返回 | 集合差异 → `Conflict`（含 `digest_hint` + digest 前缀）；Service 已统一 Halt |
| 精度 | `num()` → `num_price / num_size / num_fee / num_outcome / num_pnl`（字段级 scale） |
| 重复成交冲突 | 增加 `limit_price`、`filled_at`、`fee_rate_bps`（`IS NOT DISTINCT FROM`） |
| 请求校验 | `side ∈ {BUY,SELL}`、`limit_price>0`、`filled_price∈(0,1]`、`size>0`、`fee>=0`、`filled_at>0` |

### 3.3 `fill_records.rs`

| 变更 | 说明 |
|---|---|
| `FillRecord::from_fact()` | WAL 与内存同源；保留限价、成交时间、fee；滑点按限价计算 |
| `existing_filled_at()` | 交易所时间缺失时复用首次登记值 |
| `known_trade_matches()` | 与 `record()` 同一字段集合（**含 `filled_at`**） |
| `record()` | 字段合法性校验（side/size/price/fee/filled_at）+ 订单聚合 token/side 一致性 |
| `RecordError::Invalid` | 新增显式字段错误 |

### 3.4 `grpc/service.rs`

- `on_market_trade`：构造**唯一** `FillFact` → `FillRecord::from_fact` → 判重 → WAL append → 原子 `record`。
- `filled_at`：交易所时间优先；缺失时取已登记值，否则本机时间（跨秒重复不再误判）。

### 3.5 `fast/mod.rs`

- 导出 `fill_identity`。

---

## 4. 测试清单

### 4.1 `settlement_repo`（真实 PG 17.11，16 passed）

| 测试 | 覆盖 |
|---|---|
| `test_already_applied_requires_identical_fill_set` | 同集合重试；price/size 不同但 PnL 相同；`filled_at` 不同；`trade_id` 不同；DB 缺失成交 → 全部 Conflict |
| `test_already_applied_rejects_extra_db_fill` | DB 多出成交 → Conflict |
| `test_already_applied_rejects_effect_link_mismatch` | `accounting_effect_id` 被篡改 → Conflict |
| `test_numeric_precision_is_field_scaled_in_db` | price/size/fee/limit 6dp、outcome 4dp、pnl 6dp 落库 |
| `test_duplicate_trade_conflict_covers_limit_price` | 重复 `trade_id` 的 limit_price/filled_at 冲突 → Conflict + 回滚 |
| 其余 11 项 | 既有 P0 回归（幂等、并发、回滚、COMMIT 歧义、日 PnL、Halt、PG 不可达、事务前失败分类） |

### 4.2 `fill_identity`（6 passed）

量化舍入/文本规范化/顺序无关/逐字段差异/重复 ID 拒绝/outcome 4dp。

### 4.3 `fill_records`（29 passed）

新增：`test_fill_record_from_fact_preserves_identity_fields`、`test_record_rejects_invalid_fields_and_mixed_order`。

### 4.4 `service`

新增：`test_batch_a_duplicate_without_exchange_time_reuses_filled_at`（跨秒重复不误判 Conflict、`filled_at` 不变、Gate 不 Halt）。

---

## 5. 命令与退出码

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc`（`TRADING_DATABASE_URL` 指向真实 PG） | **0** | 468 + 4 + 18 + 1 = **491 passed / 1 ignored** |
| `cargo test ... settlement_repo` | 0 | 16 passed |
| `cargo test ... fill_identity` | 0 | 6 passed |
| `cargo test ... fill_records` | 0 | 29 passed |
| `cargo clippy --all-targets` | 0 | 21 lib + 19 duplicates（基线） |
| `cargo clippy --all-targets -- -D warnings` | **101** | 基线失败：21 项既有 warning（无新增） |
| `cargo fmt --check` | 1 | 72 hunk（Batch 1 结束态 72，**无新增**） |
| `git diff --check` | 0 | 通过 |
| `python -m pytest -q` | 1 | **BLOCKED**：`initdb` 环境失败，全部 fixture ERROR |

环境：Windows / `x86_64-pc-windows-msvc`；PostgreSQL 17.11 `127.0.0.1:55433`。

### 5.1 pytest 原始错误（节选）

```text
RuntimeError: initdb failed: b'initdb: could not find suitable text search
configuration for locale "Chinese (Simplified)_China.936"
initdb: error: could not create directory "...\tmpXXXX\data": File exists'
  at testing/postgresql.py:86
```

结论：环境阻塞，**不记为通过**；未修改 Python fixture。

### 5.2 `fmt` 基线对比（按文件）

```
enums.rs=1  fast_executor_init.rs=1  fill_records.rs=6  market_events.rs=6
mempool.rs=4  mod.rs=1  nonce_manager.rs=1  order_dedup.rs=1  order_state.rs=9
p0_production_validation.rs=2  risk_engine.rs=2  server.rs=5  service.rs=21
state_sync.rs=10  state_sync_startup.rs=2   →  合计 72
```

- 对比 Batch 1 结束态：**逐文件完全一致**。
- 本次仅对新增文件 `fill_identity.rs` 与 `settlement_repo.rs`（全部为本轮/上轮新增代码）执行 `rustfmt`；对既有文件仅局部对齐新增代码，**未整文件重排**。

---

## 6. 未解决 / BLOCKED

| 项 | 状态 | 说明 |
|---|---|---|
| `P1-02` 手续费来源 | **BLOCKED** | API 结构体有 `fee_rate_bps` 字段但未透传；无真实样本/权威口径证明 `fee=0` 或计算方式。**未改 fee 语义**；需上游提供样本或书面口径 |
| `P0-01` 关联方式 | 实现限制 | `fills` 表**没有** `settlement_id` 列（Schema v3.1 冻结），只能按 `(account, token, status='settled', settled_at=结算时间)` 关联；二元市场每 token 仅结算一次。若需强 FK 关联，需新 migration 审批 |
| `P1-07` 残余 | 部分 | `compute_pnl` 对未知 side 仍返回 0（`P2-05`）；实际入账路径已被 `record()`/repo 校验拦截 |
| `P0-02` / `P0-03` / Batch B/C | OPEN | 未开始；`P0-03` 依赖 POC-3 |
| 独立复审 | 待办 | 本报告为实施者自证 |

---

## 7. 风险说明

1. **关联假设**：`settled_at` 作为成交归属依据依赖“每 token 只结算一次”；若未来支持同一 token 多周期结算，必须引入 `fills.settlement_id`（需批准）。
2. **精度**：`quantize` 使用 f64→定点，金额上限 1e12；当前 DB 列宽更小，安全。`outcome` 已按 4dp 修正，避免与 `NUMERIC(6,4)` 冲突。
3. **手续费未知**：在 `P1-02` 关闭前，净 PnL 仍可能高估；生产结算不得据此宣称 PnL 精确。
4. **filled_at 回退**：交易所时间缺失时以首次接收时间入账，已通过稳定继承避免重复误判；该字段语义为“成交时间”，回退值本质是本地接收时间，需在 P1-02/P1-01 后续收口。
5. **未提交**：复审与回滚均以工作区为准。

---

## 8. 状态

- Batch A：`FIXED_PENDING_REVIEW`（`P0-01`、`P1-01`、`P1-06`、`P1-07`、`P1-08`、`P1-09`、`P1-14`）。
- `P1-02`：`BLOCKED`。
- 未声明 `VERIFIED`、未声明 `LIVE GO`。
