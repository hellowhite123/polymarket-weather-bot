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

- `fill_projection.rs`：新增 `ProjectedFill` 与 `load_account_fills`（`:452`），只读加载账户 PG `fills`（含 `orders.direction`，以及 P2-1 / P2-2 补齐的 `limit_price::text`、`fee_rate_bps::text` 与 `FLOOR(EXTRACT(EPOCH FROM filled_at))::bigint`）。
- `startup_gate.rs`：新增 `FillReconciliation`、`reconcile_fill_completeness`（`:531`），比较 WAL facts 与 PG rows（`fee_rate_bps` 列由 `0003` 补入、投影已写入；完整性检查已纳入，覆盖字段为 **12 个**（9 原字段 + `limit_price` + `filled_at` + `fee_rate_bps`）；`slippage` / `slippage_pct` 在 PG 有列但投影恒 0、WAL 无对应字段，不参与比对）：
  - WAL 有、PG 无 → `missing_in_pg`，记录 `tracing::warn!` 后由幂等投影补齐；
  - PG 有、WAL 无 → `extra_in_pg`，`Failed` / Halt，不删除；
  - 同身份金额/方向/费用/限价/费率/时间等不符 → `field_mismatches`，`Failed` / Halt，不覆盖。
- `recover_fill_projection`（`:654`）在投影前做 pre-check、投影后做 post-check（按组做全量幂等 `project()`，复杂度 `O(账户事实数)`）；空 WAL 但 PG 有行也会被检出。
- 未修改 `db/migrations/0001_init.up.sql`，未新增迁移，未改 proto。

### 3.1 P2-1 复审整改：补齐 `limit_price` / `filled_at` 完整性比对

- **为什么必须比对这两个字段**：
  - `filled_at` 错位会导致成交归错 UTC 日，直接影响 `§8.1` 日亏 `$20` 口径与日切 PnL；
  - `limit_price` 不符则事后无法审计是否按限价成交。
- **`limit_price` 比对口径**：
  - 走 `quantize(fact.limit_price, PRICE_SCALE, "limit_price")` 与 PG `f.limit_price::text` 比对；
  - **PG 为 `NULL` 而 WAL 有值 → 记 `limit_price` 不符（硬失败 Halt）**，绝不当作“未设置即跳过”。
- **`filled_at` 精度与容差选择（禁止直接字符串比较）**：
  - **精度选择**：统一到 **UTC 秒级精度**（`i64` epoch seconds；PG 侧使用 `FLOOR(EXTRACT(EPOCH FROM f.filled_at))::bigint` 截断到秒，同秒内亚秒/微秒偏移在容差内不误报，跨秒 `>= 1s` 偏移必报 `filled_at` 不符）。
  - **选择精确到秒的理由**：WAL 耐久模型 `FillFact.filled_at` 定义为 `u64`（UTC Unix 秒），投影写入 PG `TIMESTAMPTZ` 时亦以 `Utc.timestamp_opt(fact.filled_at as i64, 0)` 秒级写入，且 `§8.1` UTC 日切边界（`00:00:00Z`）为整秒边界；秒级截断既与 WAL 权威源无损对齐、不会改变 UTC 归属日，又能避免 PG `TIMESTAMPTZ` 亚秒/微秒表示差异在同秒内误触发启动 Halt。
- **P2-1 新增三条单测实测结果（`startup_gate.rs`）**：
  1. `t22_fill_completeness_detects_filled_at_mismatch_1s`：PG `filled_at` 偏移 `+1 second` → `field_mismatches` 含 `"filled_at"`，`recover_fill_projection` 返回 `StepStatus::Failed`，PG 原值 `1_700_000_001` 保留未覆盖（`ok`）。
  2. `t22_fill_completeness_detects_limit_price_mismatch_and_null`：PG `limit_price` 改为 `0.75` 或置 `NULL` → `field_mismatches` 均含 `"limit_price"`，`recover_fill_projection` 返回 `StepStatus::Failed`，PG 原值 `Some("0.750000")` / `None` 保留未覆盖（`ok`）。
  3. `t22_fill_completeness_tolerates_subsecond_filled_at_within_same_second`（容差边界）：PG `filled_at` 在同秒内偏移 `+999999 microseconds`（相邻精度位）→ `field_mismatches` 为空，不误报，`recover_fill_projection` 返回 `StepStatus::Ok`（`ok`）。

### 3.2 P2-2 复审整改：`fee_rate_bps` 纳入完整性比对 + 12 字段口径与真实建模限制

- **结论**：`fee_rate_bps` 列由 `0003` 补入、投影已写入；完整性检查已纳入，覆盖字段为 **12 个**（9 原字段 `trade_id`、`token_id`、`side`、`direction`、`client_order_id`、`exchange_order_id`、`filled_price`、`size`、`fee` + `limit_price` + `filled_at` + `fee_rate_bps`）。
- **标度与四象限规则**：
  - `FEE_SCALE`（=6）对应 `fills.fee`（`NUMERIC(20,6)`），`FEE_RATE_SCALE`（=4）对应 `fills.fee_rate_bps`（`NUMERIC(10,4)`），两者单位同为 bps，仅小数标度不同，**无换算系数**；比对时调用 `quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps")` 与 PG `f.fee_rate_bps::text` 比较。
  - `None` / `NULL` 四象限：`(None, NULL)` 通过（合法未提供）；`(Some(v), Some(pg_v))` 且量化后相等通过；`(Some(_), NULL)` / `(None, Some(_))` / 值不等 → 记 `fee_rate_bps` 不符。
- **P2-2 新增两条单测实测结果（`startup_gate.rs`）**：
  1. `t22_fill_completeness_detects_fee_rate_bps_mismatch`：覆盖值不等（`Some(10)` vs PG `25.0000`）、`Some(10)` vs PG `NULL`、`None` vs PG `Some("25.0000")` → `field_mismatches` 均含 `"fee_rate_bps"`，`recover_fill_projection` 返回 `StepStatus::Failed`，PG 原值保留未覆盖（`ok`）。
  2. `t22_fill_completeness_accepts_symmetric_none_null_fee_rate_bps`：WAL `fee_rate_bps: None` 与 PG `NULL` 对称 → `field_mismatches` 为空，不误报，`recover_fill_projection` 返回 `StepStatus::Ok`（`ok`）。
- **真实建模限制说明**：`slippage` / `slippage_pct` 在 PG 有列但投影恒 0、WAL 无对应字段，**不参与比对**（此类才是真正的建模限制，与 `fee_rate_bps` 性质不同）。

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

- `docs/samples/fill/00_harness_invocation.txt`（P3-5 新增：固定命令、账户 ID、24 笔参数、token 列表、kill 时机与 PG 16.16 `aiweather_fill_test` 复现说明）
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

### 5.1 待裁定：完整性 WARN 的告警归类（P3-4 留痕）

- **现状**：`recover_fill_projection` 在检出 `missing_in_pg`（WAL 有、PG 无）时仅记录本地日志 `tracing::warn!("fill completeness: WAL 有 {} 笔 PG 无（告警后投影补齐）: {:?}", ...)`，随后自动执行幂等 `project()` 补齐。但系统对外告警最小集（D-09）只有四类通道：`signal` / `order` / `risk_halt` / `daily_summary`，因此该 `tracing::warn!` **实际不会送达飞书告警通道**，客观上属于“PG 落后/缺失被静默修复”。
- **候选方案（需 Human 按 D-09 裁定，本轮不自行决定）**：
  - **方案 A（归入 `risk_halt` / 启动异常即时告警）**：将启动期 `missing_in_pg` 视为耐久投影滞后异常，复用 `risk_halt`（或同级高优即时通道）在启动恢复时立即推送一条带 `[RECOVERY_BACKFILL]` 标记的飞书通知（注明补齐笔数与 `token_id/trade_id` 列表，但不触发停机 Halt）；优点是第一时间暴露运行期未投影或异常崩溃后的补齐事件，缺点是每次非空 WAL 冷启动都会触发一次即时飞书通知。
  - **方案 B（并入 `daily_summary` 计数汇总）**：启动恢复时不发即时告警，而是将 `missing_in_pg` 检出次数与补齐笔数记入当日恢复审计计数器，在 `daily_summary` 日报中固定汇报 `startup_wal_backfill_count`；优点是不打扰正常重启、严格维持即时告警最小集信噪比，缺点是潜在的 PG 写入丢失/回滚事件要等到日报时点才会被人工感知。

## 6. 测试

```text
cargo test
→ 581 passed; 0 failed; 1 ignored（551 lib + 0 init_wallet + 11 server + 18 p0_production_validation + 1 doc-test）
```

- 忽略项：`grpc::service::tests::test_b2_durable_restart_recovery_deferred`（DEFERRED per DCR-001 方案 A；非本轮引入）。
- 定向基线：`fast::fill` 58/58、`fast::startup_gate` 35/35（含 `4e98a0a` 的 `t22_fill_completeness_detects_missing_extra_and_mismatch`、P2-1 新增 3 条用例及 P2-2 新增 2 条 `fee_rate_bps` 用例）。
- 日志：`docs/samples/fill/07_cargo_test.log`（`4e98a0a` 原入档日志，576 passed）、`docs/samples/fill/08_p2_1_cargo_test.log`（`02c5305` P2-1 日志，579 passed）、`docs/samples/fill/09_p2_2_cargo_test.log`（本轮 P2-2 补齐后全量日志，581 passed / 0 failed / 1 ignored）。

## 7. 边界与未验证

- **交易所对账未验证**：`reconcile_token_completeness` 的 production provider 仍为 `UnavailableExchangeTradesProvider`，需 B5 L2 凭据；本轮只证明 **WAL↔PG** 完整性，不把交易所对账写成已覆盖。
- **POC-3 整体门槛**：`MASTER_TASKS.md §7.4` 第一条的 WAL↔PG 部分已实证；交易所对账单独保持未验证，7.4 不整体打勾。
- **同 `trade_id` 多 fill（待验收项）**：按确认样本使用「同一订单、不同 `trade_id`」，本轮不动 `(account_id, trade_id)` 唯一键模型；已知风险：若真实 `/data/trades` 存在「同一 `trade_id` 对应多笔 fill」，该键会丢数据——需 B5 凭据到位后用真实分页样本验证，当前列为**待验收项**，不得声称已验证。
- **WAL 重扫复杂度（P3-2 边界）**：`FillFact` 不带 `source_seq`，精确切片需修改 WAL schema（破坏性变更，未授权）；`recover_fill_projection` 维持按组全量幂等 `project()`（复杂度 `O(账户事实数)`）。
- **PG 运行期投影**：仍只在启动恢复执行，运行中 PG 可滞后；WAL 是耐久事实源。
- 无链上请求；无交易/签名/私钥；`LIVE = NO-GO` 不变；状态 `FIXED_PENDING_REVIEW`，不判 `VERIFIED` / `CLOSED`。
