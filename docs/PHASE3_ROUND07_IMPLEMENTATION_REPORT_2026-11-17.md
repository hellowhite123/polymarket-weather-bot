# Phase 3 — 实盘前资金安全整改（Round 07）实施报告

- **日期**：2026-11-17
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **范围**：`P0-01`、`P0-02`、`P0-03`、`P1-01`、`P1-02`、`P1-05`
- **提交**：未提交（工作区累计差异）
- **结论**：`LIVE = NO-GO`（不因本轮改变）

**配套文档**（均为 2026-11-17）

1. `docs/PHASE3_ROUND07_TEST_REPORT_2026-11-17.md` —— 命令、环境、退出码、定向/全量结果、未执行项
2. `docs/PHASE3_ROUND07_FINANCIAL_INTEGRITY_IMPACT_2026-11-17.md` —— 逐项资金正确性影响与未验证假设
3. `docs/PHASE3_ROUND07_BLOCKED_ITEMS_2026-11-17.md` —— `P0-03` / `P1-02` / `P0-02` 证据与解除条件
4. `docs/PHASE3_ROUND07_COMPLETE_GIT_DIFF_2026-11-17.md` —— 本轮 7 个源码文件完整 diff
5. `BUG_TRACKER.md` §二-M §14、`MASTER_TASKS.md` §7.11.15 —— 台账记录

---

## 1. 开工前基线

| 项 | 实测 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c` |
| 已修改（跟踪） | 16 |
| 未跟踪 | 25 |
| `git diff --check` | 0 |

与 2026-11-12 工作区一致；未回退/覆盖任何用户改动。

---

## 2. P0-01 — Digest、关联与空 Preview

### 2.1 Digest（已完成，Round 06 基础上复核）

- 长度前缀编码：`"FILLS" | version:u16 | count:u32 | 每笔字段(len+bytes/tag+bytes/i64 BE)`。
- 覆盖：`trade_id`、`order_id`、`client_order_id`(Option)、`direction`(Option)、`token_id`、`side`、`limit_price`、`filled_price`、`size`、`fee`、`fee_rate_bps`(Option)、`filled_at`。
- NULL 与空串/0 严格区分；集合稳定排序；空/重复 `trade_id` 拒绝。
- 碰撞测试：分隔符（`|`、`;`）、NULL vs 空串、fee_rate 差异。

### 2.2 Settlement ↔ 成交集合关联（方案 A，按批准）

- 在 D1 同一事务内写 `pnl_records(pnl_type='realized_fill', settlement_id, fill_id, order_id, token_id, accounting_day)`。
- `AlreadyApplied` 通过 `pnl_records` → `fill_id` → `fills` 取集合，与请求 digest 全量比较。
- `pnl_records` 仍只作审计；daily PnL 仍只聚合 `accounting_effects`。
- 同 token 仅允许一个 `ACCOUNTED settlement_id`；否则 `Conflict`。
- 关联缺失（0 行）→ `Conflict`；额外/缺失/字段差异 → `Conflict`。

### 2.3 空 Preview

- `preview.fills.is_empty()` → `preview_settled(token, outcome, settlement_ts)` 取内存已结算集合；
- 非空 → `repo.verify_already_applied()`（只读校验，不写状态）；
- 仍为空 + DB `ACCOUNTED` → `Conflict` + Halt（不再直接成功）；
- `Missing` → noop；`Pending/Retryable/Failed` 保持 fail-closed。

---

## 3. P0-02 — WAL / FillLedger / Recovery

已实现：

1. WAL 打开时 replay + 校验；`append_fill` 内建事实索引，同身份同事实 → Duplicate（不追加），异事实 → `WalAppendError::Conflict`。
2. 服务层顺序：构造唯一 `FillFact` → WAL append（含冲突判定）→ `FillLedger.record` → 风控/订单；WAL 失败不更新内存。
3. `FillRecord::from_fact` 保留完整身份（client/direction/fee_rate_bps），`rebuild_from_wal_facts` 也统一改用它。
4. 新增 `FillLedger::verify_matches_wal(facts)`：启动恢复后比较 WAL 事实集合与 Ledger 集合 digest；不一致 → Halt，production 拒绝启动。
5. `RecoveryApplyReport` 区分 Applied/Skipped/Failed；同 `trade_id` 异事实 → Failed + Halt（不再标成 Duplicate）。

未完成（BLOCKED）：

- 与交易所成交流水的 **completeness reconciliation**（无真实数据源）。
- 真实进程 kill 注入（当前用“写后直接退出/重启 + 故障注入策略”模拟，未做 OS 级 kill 测试）。
- `FillProjectionRepo` 运行期接线 / `fill_ingest_state`（MT-P3-04）。

---

## 4. P0-03 — settlement_id 来源

**BLOCKED**。证据与建议见 `PHASE3_ROUND07_BLOCKED_ITEMS_2026-11-17.md`。

---

## 5. P1-01 — FillFact 身份贯穿

- `FillRecord` 新增并保留 `client_order_id` / `direction` / `fee_rate_bps`（serde default）。
- `fact_mismatches`、WAL `conflicts_with`、`known_trade_matches` 使用同一字段集合与严格比较（bit 级价格，非 epsilon）。
- 判重顺序：WAL 先于 Ledger；不再在 WAL 之前把消息判为 Duplicate 丢弃。
- 冲突一律 `Conflict` + Halt，不降级为 Duplicate。
- `apply_recovery` 的 MarkOrderFilled 在冲突时记 `Failed` 并 Halt。

字段核实：

| 字段 | 是否参与身份 | 说明 |
|---|---|---|
| `trade_id` / `exchange_order_id` / `client_order_id` | 是 | 成交/订单身份 |
| `token_id` / `side` / `direction` | 是 | 市场与方向 |
| `limit_price` / `filled_price` / `size` / `fee` / `fee_rate_bps` / `filled_at` | 是 | 账务事实 |
| `market_id` | 否 | 当前 `FillFact` 无此字段；由 token 映射，不参与成交身份 |
| `outcome` / `pnl` | 否（结算结果） | 结算输入/派生值，不属于逐笔成交身份 |

---

## 6. P1-02 — 手续费与净 PnL

**BLOCKED**。当前 `fee` 仍为 0、`fee_rate_bps` 未从 API 接线；净 PnL 可能高估。
未擅自改语义；调查与建议见 BLOCKED_ITEMS。

---

## 7. P1-05 — Early / Recovery Gate

- `evaluate_early_startup(EarlyStartupInputs)`：仅 env / DB URL / Repository / Gate 可读；
- `evaluate_startup(StartupInputs)`：保留 5 项 `REQUIRED_STEPS`；`halted=true` 追加 `halt_active`；
- `server.rs` 启动顺序：Early Gate → 仓储 → 持久 Halt → 恢复 → Recovery Gate → READY；
- 恢复失败或持久 Halt 激活时不得 READY。

---

## 8. 调用链核对

| 链路 | 结果 |
|---|---|
| TradeEvent → FillFact → WAL → FillLedger → Projection → PG | WAL 先写；Projection 运行期未接线（MT-P3-04） |
| Preview → PG COMMIT → 内存 commit → report_pnl | 保持；空 Preview 走只读复核 |
| AlreadyApplied → pnl_records → fills → digest | 已实现 |
| server → Early Gate → Recovery → READY | 已拆分；reconciliation 未完成 → production 仍拒绝 READY |

---

## 9. 状态

| ID | 状态 |
|---|---|
| `P0-01` | **FIXED_PENDING_REVIEW**（方案 A 关联设计需复审确认） |
| `P0-02` | **IN_PROGRESS**（replay/ledger 一致性已完成；reconciliation 与进程级 kill 测试 BLOCKED） |
| `P0-03` | **BLOCKED** |
| `P1-01` | **FIXED_PENDING_REVIEW** |
| `P1-02` | **BLOCKED** |
| `P1-05` | **FIXED_PENDING_REVIEW** |

未标记 `VERIFIED` / `CLOSED`；`LIVE NO-GO` 不变。
