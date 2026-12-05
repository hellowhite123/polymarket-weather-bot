# Phase 3 — 六文件整改：Batch C 执行报告

- **日期**：2026-11-07
- **依据**：六文件整改指令 §四 / §五
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（**未提交**）
- **状态**：可修复项 `FIXED_PENDING_REVIEW`；`P0-03`、`P1-13` = **BLOCKED**（证据见 §5）
- **整体**：🔴 **`LIVE NO-GO`**

---

## 1. 执行报告（规定格式）

| 项目 | 结果 |
|---|---|
| 修改文件 | `fill_records.rs`、`settlement_repo.rs`、`service.rs`、`executor.rs`、`startup_gate.rs` |
| 修复 Bug ID | `P1-15`、`P2-01`、`P2-03`、`P2-04`、`P2-05`、`P2-06`、`P2-07`、`P2-08`；`P0-03` / `P1-13` = BLOCKED |
| 新增测试 | `fill_records` +4；`settlement_repo` +3；`startup_gate` +1；`service` 恢复报告断言更新 |
| 定向测试 | `fill_records` 33；`settlement_repo` 21（真实 PG）；`startup_gate` 15；`service` 全通过 |
| `cargo test` | **508 passed / 1 ignored / 0 failed**（lib 484 + bin 5 + p0 18 + doctest 1），exit 0 |
| `clippy` | exit 0（21 lib + 19 duplicates，基线，无新增） |
| `fmt` | exit 1，**72 hunk**（与 Batch B 一致，**无新增**） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED / ERROR**（`initdb` 环境；未记为 PASS） |
| Git commit | **无**（未提交） |
| 未解决问题 | `P0-03`、`P1-13` BLOCKED；`P0-02` completeness；Batch B/C 已交付待复审 |
| 风险说明 | 见 §6 |

---

## 2. 修复内容

### 2.1 `P1-15` — `cancel()` 状态语义

- `FillLedger::cancel` 只把**订单聚合**置 `Cancelled`；**已成交 fill 保持 `Filled`**（Settlement Preview 仍包含）。
- `Settled` / `Cancelled` 为终态：重复取消返回 `false`。
- `settle()` 只结算 `Filled` fill；终态订单返回 `false`（禁止非法终态转换）。
- 测试：已成交后取消 → 订单 Cancelled、fill Filled、Preview 仍含该笔；重复取消/取消后结算均拒绝。

### 2.2 `P2-01` — `u64 → i64`

- `to_ts` 使用 `i64::try_from(secs)`；越界 → `Invalid`。
- `AlreadyApplied` 的 ts 比较同样使用 `try_from`，不再 `unwrap_or(MIN)`。
- 测试：`to_ts(u64::MAX)` 返回 `Invalid`。

### 2.3 `P2-03` / `P2-04` — 订单投影字段

- 新建订单：`requested_size = 本笔 size`（原始委托量未知，不伪造）；成交后按已成交量推进状态：
  - `filled_size + 本笔 >= requested_size` → `filled`；
  - 否则 `partial_filled`；`filled/cancelled` 终态不倒退。
- 已有订单：校验 `exchange_order_id`；空值允许本次填入，非空且不一致 → `Conflict` + 回滚。
- 测试：投影后 `status=filled`、`requested=filled=10`、`remaining=0`、`exchange_order_id` 正确；不同 exchange id → Conflict。

### 2.4 `P2-05` — 未知 side 显式错误

- `compute_pnl` 返回 `Result<f64, PnlError>`；未知 side → `PnlError::UnknownSide`。
- `settle_by_token_with_pnl` / `preview_settlement` 改为 `Result`，**两阶段**（先算全部 PnL，再写回），避免部分结算。
- Service 两条路径遇到该错误 → Halt + `LedgerCommit`。
- 测试：未知/空 side 返回 `Err`；正常路径 `unwrap()` 后数值不变。

### 2.5 `P2-06` — WAL replay 部分失败

- 语义确认：任一存档/活动文件损坏 → 整体 `WalUnavailable`，不返回部分事实。
- 新增测试 `wal_bootstrap_rejects_corrupt_archive`（活动文件有效 + `.1` 存档损坏 → 拒绝）。

### 2.6 `P2-07` — `apply_recovery` 逐项结果

- 返回 `RecoveryApplyReport { items, applied, skipped, failed }`；每项为 `Applied / Skipped(reason) / Failed(reason)`。
- Server：启动恢复失败 → Halt；`applied=0` 且无失败 → 告警并继续对账复核；后台恢复失败 → `rebuild_failed=true`（保持非 READY）。
- 测试：空 `trade_id` → `skipped=1`；正常计划 `applied` 计数不变。

### 2.7 `P2-08` — warmup 结果

- `init_api_key` 中 warmup 失败不再静默：记录 `warn!`（host/detail/elapsed），明确“降级：首单可能多 1-3 RTT”。
- 策略：**可降级但必须可观测**；不将其伪装为成功。

---

## 3. `P0-03`（settlement_id）— BLOCKED，源码证据

全仓库检索结果：

| 位置 | 结论 |
|---|---|
| `market_events.rs::SettlementEvent.settlement_id` | 字段存在，默认 `None` |
| `MarketEventPoller::mark_settled_with_identity` | **无调用方**（`mark_settled` 仅测试调用，且传 `None`） |
| `market_events.rs` 轮询 | **无结算事件数据源**（无 UMA/结算字段解析、无 `/markets` 结算状态抓取） |
| `service.rs::apply_settlement_with_id` | 仅是**消费端**；`None` → `IdentityUnavailable` + Halt（符合 fail-closed） |
| DB `settlements.settlement_id` | 注释明确“POC-3 待验证” |

**结论**：生产 `settlement_id` 的**来源、唯一性范围、重放稳定性**均无源码/样本证据。
按指令：**不得猜测字段、不得用随机 UUID 伪造重放稳定性** → 保持 `LIVE NO-GO`，需要上游提供：
1. 结算事件真实样本（含 ID 字段）；
2. ID 的唯一性范围（market/condition/event）；
3. 同一事件重放时 ID 稳定的保证；
4. 不同结算周期 ID 不同的保证。

---

## 4. `P1-13`（PostgreSQL TLS）— BLOCKED，部署证据

- `docker-compose.yml` 仅定义 `app` 与 `polymorph`，**没有 PostgreSQL 服务**；数据库网络拓扑未定义。
- 代码使用 `tokio_postgres::NoTls`；仓库无 TLS 依赖/证书配置。
- 结论：**无法确认**生产是否跨不可信网络。若跨网，必须引入 TLS（如 `tokio-postgres-rustls`）与证书校验；当前环境无法新增依赖/证书，且不得关闭证书验证。
- 需决策：生产 DB 是否同机/同可信内网；若否，提供 CA/证书与依赖引入批准。
- 状态：`BLOCKED`（未改代码）。

---

## 5. 测试与命令

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --target x86_64-pc-windows-msvc`（真实 PG） | **0** | 484 + 5 + 18 + 1 = **508 passed / 1 ignored** |
| `cargo test ... fill_records` | 0 | 33 passed |
| `cargo test ... settlement_repo` | 0 | 21 passed |
| `cargo test ... startup_gate` | 0 | 15 passed |
| `cargo clippy --all-targets` | 0 | 21 + 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk（无新增） |
| `git diff --check` | 0 | 通过 |
| `python -m pytest -q` | 1 | BLOCKED（`initdb` 环境） |

新增/更新测试：

- `test_compute_pnl_unknown_side_is_error`
- `test_cancel_keeps_filled_fills_and_is_terminal`
- `test_to_ts_rejects_out_of_range`
- `test_projected_order_status_and_exchange_id`
- `wal_bootstrap_rejects_corrupt_archive`
- `test_apply_recovery_rejects_empty_trade_id`（断言 `skipped=1`）
- 既有 recovery 测试改为 `report.applied`

---

## 6. 风险说明

1. **`P0-03` BLOCKED**：生产结算身份未定，D1 结算在生产继续 fail-closed。
2. **`P1-13` BLOCKED**：若生产 DB 跨不可信网络，当前 `NoTls` 不可接受。
3. **订单投影语义**：`requested_size` 在结算投影场景等于本笔成交量（原始委托量不可得）；若与真实委托量不符，需由订单主链路补写，不能在本层伪造。
4. **`compute_pnl` 签名变更**：内部调用点全部改为 `Result`；未知 side 不再静默 0。
5. **`apply_recovery` 失败**：server 启动恢复失败会 Halt；后台恢复失败置 `rebuild_failed`，保持非 READY。
6. **`P0-02`**：completeness/进程级测试仍未完成（Batch B 遗留）。
7. 未提交；复审以工作区为准。

---

## 7. 状态

- `P1-15`、`P2-01`、`P2-03`、`P2-04`、`P2-05`、`P2-06`、`P2-07`、`P2-08`：`FIXED_PENDING_REVIEW`
- `P0-03`、`P1-13`：`BLOCKED`
- `P0-02`：`IN_PROGRESS`
- 未声明 `VERIFIED`、未声明 `LIVE GO`
