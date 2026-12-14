# POC-3 §7.4 第一条 — Fill 耐久事实源与完整性检查（2026-12-14）

- **状态**：`FIXED_PENDING_REVIEW`（不判 `VERIFIED` / `CLOSED`）
- **总闸**：`LIVE = NO-GO`（不变）
- **环境**：Windows + 真实 PostgreSQL 16.16（`127.0.0.1:5432`，库 `aiweather_fill_test`）
- **链上请求**：`0`

## 1. 链路清单（只读结论）

### 1.1 Fill 事实的耐久写入点

| 项 | 证据 |
|---|---|
| 生产调用链 | `server.rs:868` 启动 `consume_trade_events` → `service.rs:1697` 调 `on_market_trade` → `service.rs:1298` 调 `wal.append_fill`，成功后才 `service.rs:1335` 写内存 `FillLedger` |
| WAL 追加 + fsync | `fill_wal.rs:503-580`；默认 `SyncPolicy::Os` 在 `:559-560` 执行 `file.sync_all()`；失败回滚文件长度（`:569-575`） |
| WAL 存储形态 | **不是 PG 表**，是 JSONL 文件：`:172-179`（`v` / `seq` / `sha256` / `payload`）；路径由 `TRADING_FILL_WAL_PATH` 注入（`server.rs:248-251`） |
| WAL 关键字段 | `fill_wal.rs:31-45`：`account_id` / `trade_id` / `exchange_order_id` / `client_order_id` / `direction` / `token_id` / `side` / `limit_price` / `filled_price` / `size` / `fee` / `fee_rate_bps` / `filled_at` |
| WAL 唯一键 | `(account_id, trade_id)`：`fill_wal.rs:434`、`:508-518`；同键同事实幂等，异事实 `Conflict` fail-closed |

### 1.2 WAL → PG 投影 UPSERT / 幂等键

| 项 | 证据 |
|---|---|
| `orders` UPSERT | `fill_projection.rs:188-213`；冲突键 `(platform, account_id, client_order_id)`（`:198-200`） |
| `fills` UPSERT | `fill_projection.rs:236-268`；`ON CONFLICT (platform, account_id, trade_id) WHERE trade_id <> '' DO NOTHING`（`:247-249`） |
| PG 唯一索引 | `0001_init.up.sql:270-272` `uq_fills_platform_account_trade` |
| 幂等键 | `(platform='polymarket', account_id, trade_id)`；WAL 侧为 `(account_id, trade_id)` |
| 首次插入才聚合 | `fill_projection.rs:270-292`；重复投影不再累加 `filled_size` |
| 冲突校验 | `fill_projection.rs:295-352` 逐字段比对；不一致返回 `ConflictingFill`，不覆盖 |

### 1.3 启动时从耐久源重建逐笔 Fill

```text
server.rs:83   open_and_replay_fill_wal
  → startup_gate.rs:827-839  FillWal::open + replay_all
  → fill_wal.rs:288-418      逐行校验 v/seq/sha256/身份冲突，产出 facts + watermarks
server.rs:97   ledger.rebuild_from_wal_facts
  → fill_records.rs:527-541  逐笔 FillLedger::record
server.rs:109  ledger.verify_matches_wal
  → fill_records.rs:752-779  集合摘要比对
server.rs:557  run_startup_recovery
  → startup_gate.rs:605      recover_fill_projection
  → startup_gate.rs:705      repo.project(facts)
  → fill_projection.rs:134   orders / fills 幂等 UPSERT
```

production 任一步失败即 `Err`（`server.rs:86-126`），调用方 `trading_gate.halt`（`:278-282`）。

### 1.4 完整性检查的全部调用点

- `reconcile_token_completeness` 定义：`fill_wal.rs:716-780`，比较 **WAL facts vs 交易所 RemoteTrade**（不是 PG）。
- 调用点：`startup_gate.rs:383` / `:390`（位于 `reconcile_wal_completeness` `:370-411`）；`server.rs:121`（启动门禁）；其余为测试。
- **明确结论**：不是零调用，已接到启动门禁；**但生产 provider 是桩**——`server.rs:252` 用 `UnavailableExchangeTradesProvider`，`startup_gate.rs:335-341` 永远返回 `Err("B5 L2 凭据未配置")` → `Unknown` → `Failed` → production Halt。
- **PG↔WAL 双向检查**：本轮新增 `reconcile_fill_completeness`（`startup_gate.rs:509`），由 `recover_fill_projection`（`:605`）在启动时 pre/post 两次调用。此前为 **零实现**。

### 1.5 崩溃丢失窗口

- `FillLedger` 为内存：`fill_records.rs:389-398`；`OrderStore` / RiskEngine 同为内存态。
- 生产先 WAL 后内存：`service.rs:1298` 成功后才 `:1335`；WAL fsync 失败 → durable Halt 且不写内存（`:1310-1329`）。
- 生产未挂 WAL 时拒绝处理：`service.rs:1239-1245`；`server.rs:284` 设置 `require_fill_wal`。
- 真实窗口：**交易所事件到达 → WAL fsync 完成之前**；该窗口内崩溃，事实从未耐久，须靠交易所对账补。WAL fsync 之后、内存入账之前崩溃，启动 replay 可恢复。
- PG `fills` 只在启动恢复时投影；运行期 PG 可落后于 WAL，WAL 是耐久权威。

## 2. 缺口判定

| Finding | 判定 | 证据 |
|---|---|---|
| `OBS-FILL-01` | **已实现待验证**（非真未实现） | `server.rs:868 → service.rs:1697 → service.rs:1298 → fill_wal.rs:503-580`；生产链路存在，WAL fsync 在 `:559-560` |
| `OBS-FILL-02` 冷启动重建 | **已实现待验证** | `server.rs:83/97/109`；`fill_records.rs:527-541`；`startup_gate.rs:827-839` |
| 7.4「完整性检查」 | **原为真未实现；本轮已补 WAL↔PG** | `reconcile_fill_completeness`（`startup_gate.rs:509`）pre/post 接入 `recover_fill_projection`（`:605`）；三种失效路径见 §5 |
| 交易所对账 | **未验证** | 生产 provider 仍为 `UnavailableExchangeTradesProvider`（`startup_gate.rs:335-341` / `server.rs:252`）；需要 B5 L2 凭据，未在本轮伪造通过 |

**台账更正**：`ebdf5ab` 的 `BUG_TRACKER.md:590` 曾写「全仓生产路径零调用 `append_fill` / `project()`」，与代码不符——实际生产链为 `server.rs:868 → service.rs:1697 → service.rs:1298`，`project()` 也在 production 启动恢复 `startup_gate.rs:705` 调用。本轮已在台账行 590/591 改为 `FIXED_PENDING_REVIEW` 并写明交易所对账未验证。

**样本口径**：按确认，部分成交按「同一订单、不同 `trade_id`」构造。当前 WAL/PG 唯一键均为 `(account_id, trade_id)`，同一 `trade_id` 多笔 fill 不可表示；本轮未改 `0001`，也未改 proto。

## 3. 补缺实现

- `fill_projection.rs`：新增 `ProjectedFill` 与 `load_account_fills`（`:440`），只读加载账户 PG `fills`（含 `orders.direction`）。
- `startup_gate.rs`：新增 `FillReconciliation`、`reconcile_fill_completeness`（`:509`），比较 WAL facts 与 PG rows：
  - WAL 有、PG 无 → `missing_in_pg`，记录 `tracing::warn!` 后由幂等投影补齐；
  - PG 有、WAL 无 → `extra_in_pg`，`Failed` / Halt，不删除；
  - 同身份金额/方向/费用等不符 → `field_mismatches`，`Failed` / Halt，不覆盖。
- `recover_fill_projection`（`:605`）在投影前做 pre-check、投影后做 post-check；空 WAL 但 PG 有行也会被检出。
- 未修改 `db/migrations/0001_init.up.sql`，未新增迁移，未改 proto。

## 4. 崩溃恢复实证

- 样本：`N = 24` 笔；2 个 token（`tok-fill-yes` / `tok-fill-no`），各 3 个订单 × 4 笔 partial fill；同一订单不同 `trade_id`；BUY_YES 12 笔、BUY_NO 12 笔；含 fee。
- kill：`Child::kill()`（Windows `TerminateProcess`，非优雅 SIGTERM），子进程在 WAL fsync 后 sleep 时被杀。
- 重启路径：`open_and_replay_fill_wal` → `FillLedger::rebuild_from_wal_facts` → `verify_matches_wal` → `run_startup_recovery` → `recover_fill_projection`。

### 4.1 kill 前快照（`01_before_kill.json`）

| 指标 | 值 |
|---|---|
| 笔数 | 24 |
| 总数量 | 108.0 |
| 总 fee | 0.6 |
| 加权均价 | 0.522778 |
| `pnl_at_outcome_1` | 50.94 |
| 方向 | BUY_YES 12 / BUY_NO 12 |

### 4.2 重启结果

| 运行 | PG 笔数 | 快照全等 | PnL@1 | 结论 |
|---|---|---|---|---|
| 首次重启（`02_after_restart.json`） | 24 | true | 50.94 | 24/24 逐笔一致 |
| 第 2 次（`03_restart_3x.json`） | 24 | true | 50.94 | 不重复 |
| 第 3 次 | 24 | true | 50.94 | 不重复 |
| 第 4 次 | 24 | true | 50.94 | 不重复 |

`03_restart_3x.json` 的 `runs` 为第 2–4 次（3 次连续重启），`first_restart` 单列；`no_duplicates=true`、`pnl_not_double_counted=true`、`all_snapshots_equal=true`。

### 4.3 产物

- `docs/samples/fill/01_before_kill.json`
- `docs/samples/fill/02_after_restart.json`
- `docs/samples/fill/03_restart_3x.json`
- `docs/samples/fill/04_crash_test.log`（原始测试日志）

## 5. 完整性失效路径（真实 PG 实测）

| 场景 | 实测 | 结论 |
|---|---|---|
| WAL 有一笔、PG 无 | `missing_in_pg=["tok-fill-failure/tr-fail-missing"]`；日志有 `WARN fill completeness`；投影后 PG=1 | 检出 + 告警，非静默 |
| PG 有一笔、WAL 无 | `extra_in_pg=["tok-fill-failure/tr-fail-extra-2"]`；`recover_fill_projection` 返回 `Failed`；PG 仍为 2 行 | 检出 + Halt，不删除 |
| 笔数一致但金额不符 | `field_mismatches=["tok-fill-failure/tr-fail-mismatch: filled_price"]`；`Failed`；PG 原值 `0.900000` 保留 | 检出 + 留证，不覆盖 |

产物：`docs/samples/fill/05_completeness_failures.json`、`06_completeness_failures.log`。

## 6. 测试

```text
cargo test
→ 576 passed; 0 failed; 1 ignored
```

- 忽略项：`grpc::service::tests::test_b2_durable_restart_recovery_deferred`（DEFERRED per DCR-001 方案 A；非本轮引入）。
- 定向基线：`fast::fill` 58/58、`fast::startup_gate` 30/30（含本轮新增 `t22_fill_completeness_detects_missing_extra_and_mismatch`）。
- 日志：`docs/samples/fill/07_cargo_test.log`。

## 7. 边界与未验证

- **交易所对账未验证**：`reconcile_token_completeness` 的 production provider 仍为 `UnavailableExchangeTradesProvider`，需 B5 L2 凭据；本轮只证明 **WAL↔PG** 完整性，不把交易所对账写成已覆盖。
- **POC-3 整体门槛**：`MASTER_TASKS.md §7.4` 第一条的 WAL↔PG 部分已实证；交易所对账单独保持未验证，7.4 不整体打勾。
- **同 `trade_id` 多 fill**：按确认使用「同一订单、不同 `trade_id`」；未授权修改唯一键模型。
- **PG 运行期投影**：仍只在启动恢复执行，运行中 PG 可滞后；WAL 是耐久事实源。
- 无链上请求；无交易/签名/私钥；`LIVE = NO-GO` 不变；状态 `FIXED_PENDING_REVIEW`，不判 `VERIFIED` / `CLOSED`。
