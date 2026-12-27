# 4 项 FIXED 待验证项 — 独立验证报告（2026-12-08）

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **复审方**：WorkBuddy（独立审计）
- **对象**：P0-RISK-003[Gas]、P0-RISK-004、P0-EXEC-004、P0-EXEC-005
- **基线**：`feature/trading-database`，代码基线 `1250970`
- **方法**：git 提交证据 + 源码事实 + **实测 cargo test**（非只看 diff）

> **状态勘误（2026-12-27）**：本文为 2026-12-08 历史复审记录；其中 `P0-03[R10]` 的 `BLOCKED` 表述已被 2026-12-27 伯森先生裁定取代为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human；仍无生产事件源/样本）。原文不作改写。

---

## 0. 结论

**4 项全部判 `VERIFIED`**（三项证据齐备：git diff + 实测测试 + 调用链/源码结构）。这是三线作战 §7.14.5 修正后的第 1 优先项，已闭环。

⚠️ 但**必须同时记录环境限制**：本机全量 `cargo test --lib` 为 **514 passed / 22 failed / 1 ignored**，22 项失败**全部为「需要真实 PostgreSQL」的环境性失败**（已逐项验证根因），**不是代码回退**。`VERIFIED` 判定不依赖这 22 项。

---

## 1. 逐项验证

### P0-RISK-003[Gas] — Gas 保护硬编码 `0` 绕过 → ✅ VERIFIED

| 证据类 | 内容 |
|---|---|
| **git diff** | `cb6d768`「G1-003 P0-RISK-003 接入实时 gas 价 + 取价失败 fail-closed + 4 测试」；`service.rs` +161 行 |
| **实测** | `cargo test --lib gas` → **9 passed / 0 failed** |
| **调用链/关键测试** | `test_gas_protection_rejects_high_gwei`（高 gwei 拒绝）；`test_place_order_fails_closed_when_gas_fetch_fails`（取价失败 fail-closed）；`test_parse_gas_price_invalid_returns_err`（解析失败返回 Err，不静默 0） |

**判定**：`VERIFIED`。原缺陷「Gas 保护被硬编码 `0` 绕过」已消除，且取价失败走 fail-closed 而非放行。

### P0-EXEC-004 — 实时成交链不生效 → ✅ VERIFIED

| 证据类 | 内容 |
|---|---|
| **git diff** | `97adf69`「G2 P0-EXEC-004 实时成交链可用性（L2 认证 + token 列表 + fail-closed）」；`server.rs` +44、`market_events.rs` +408 |
| **实测** | `cargo test --lib market_events` → **31 passed / 0 failed** |
| **关键测试** | `test_poll_trades_attaches_l2_headers`（L2 认证生效）；`test_tick_uses_configured_token_ids`（token 列表非恒空）；`test_tick_reports_errors_and_degrades_on_poll_failure`（错误不静默吞没）；`test_poll_trades_cursor_not_advancing_and_interrupted_page_fail_closed`（分页异常 fail-closed） |

**判定**：`VERIFIED`。三个原始症状（无 L2 认证 / token 列表恒空 / 错误吞没）均有对应测试证明已修。

### P0-EXEC-005 — Maker 成交未按 `trader_side`/`maker_orders` 归属本方方向 → ✅ VERIFIED

| 证据类 | 内容 |
|---|---|
| **git diff** | `e02d26f`「G3 P0-EXEC-005 Maker 成交方向归一到本方视角」；`market_events.rs` +74、`state_sync.rs` +77 |
| **实测** | 同上 `market_events` 31 passed |
| **关键测试** | `test_own_side_maker_inverts`（maker 方向反转正确）；`test_poll_trades_maker_side_inverted`；`test_attribute_order_maker_multi_no_match_returns_none`（多单无匹配不误判）；`test_own_side_taker_unchanged`（taker 不受影响，防止修复过度） |

**判定**：`VERIFIED`。maker/taker 方向归属已分离，且有「不误伤 taker」的反向测试。

### P0-RISK-004 — Settlement Poller 预结算绕过 PnL 风控 → ✅ VERIFIED（代码级旁路）

| 证据类 | 内容 |
|---|---|
| **git diff** | Phase 1 提交（2026-10-19，见 BUG_TRACKER §二-F）；`market_events.rs` mark_settled 路径 |
| **实测** | `test_mark_settled_emits_only_never_settles_ledger` **passed**；`test_mark_settled_idempotent_single_event`、`test_mark_settled_concurrent_calls_no_duplicate_event`、`test_mark_settled_send_failure_can_retry` 均 passed |
| **调用链/源码结构** | Poller 类型不持有 `FillLedger`，无账本访问能力（源码结构核实） |

**判定**：`VERIFIED`（**仅限「代码级预结算旁路」**）。⚠️ 注意：测试注释明确声明「Poller 无账本访问能力由源码结构核实，**不应把此断言描述成能捕获重新接线 FillLedger 的 mutation 测试**」——此自我约束准确，本审计采纳，不夸大证据强度。

**残余**：生产结算源仍未接通（依赖 C 线 UMA + B 线 C2/C3），属 P0-RISK-004 的 **BLOCKED 部分，不随本判定解除**。

---

## 2. 环境限制（必须记录，不得静默）

```text
$ cargo test --lib
test result: FAILED. 514 passed; 22 failed; 1 ignored
```

**22 项失败根因（逐项验证，非推测）**：

| 类别 | 代表测试 | 实测 panic 原文 |
|---|---|---|
| PG 身份/结算仓储 | `settlement_repo::tests::test_identity_created_then_existing` | `T-11 身份测试需要真实 PostgreSQL`（`settlement_repo.rs:3007`） |
| WAL durable halt | `grpc::service::tests::test_wal_append_failure_persists_durable_halt` | `T-02 需要真实 PostgreSQL（TRADING_DATABASE_URL）`（`service.rs:4873`） |
| 其余同类 | `fill_projection` / `condition_resolution` / `resolution_producer` / `pg_test_support::t11_schema_tests` | 同类环境前置缺失 |

**结论**：22 项为**本机无 PostgreSQL 的环境性失败**，与代码回退无关。`BUG_TRACKER:31` 记载的 `419 passed` 系有 PG 环境的基线，两者不矛盾。

🔴 **红线**：不得把这 22 项写成「已通过」，也不得因环境缺失而声称账务链路已验证——G1 账务门的 PG 相关验证**必须在有真实 PostgreSQL 的环境执行**。

---

## 3. 对 §7.14.5 优先级的印证

本轮实测**证实了 2026-12-08 对 §7.14.5 的修正**：

- 初版「G1 账务门最优先」→ 源码实证 `startup_gate.rs:281-292` 三项 recovery 硬编码 `Unavailable`，修复即 `MT-P3-04`（台账明载「未批准/待授权」）；`server.rs:178-182` completeness 缺交易所数据源。**G1 非可直接推进项**。
- 修正后「4 项已 FIXED 补验证」→ **本轮结算，确为唯一零前置、可立即闭环项**。

---

## 4. 状态变更（本轮唯一变更）

| Finding | 原状态 | 新状态 | 依据 |
|---|---|---|---|
| P0-RISK-003[Gas] | FIXED（待独立判 VERIFIED） | **VERIFIED** | 本报告 §1 |
| P0-EXEC-004 | FIXED（待独立判 VERIFIED） | **VERIFIED** | 本报告 §1 |
| P0-EXEC-005 | FIXED（待独立判 VERIFIED） | **VERIFIED** | 本报告 §1 |
| P0-RISK-004 | FIXED（待独立审查定级） | **VERIFIED（仅代码级旁路）** | 本报告 §1；生产源仍 BLOCKED |

**不变项**：`LIVE = NO-GO`；P0-RISK-001 仍 PARTIAL；P0-RISK-002/RISK-003[Intraday]/BUYNO/GAMMA/FORECAST 仍 OPEN；P0-01[R10] FIXED_PENDING_REVIEW；P0-02[R10] IN_PROGRESS；P0-03[R10] BLOCKED；T12-08 P1/OPEN；Producer OFF；DEC-0013 PROPOSED。

---

## 5. 下一步

1. **OpenCode 或 Human 提供真实 PostgreSQL 环境**，重跑 `cargo test --lib` 使 22 项通过——G1 账务门前置。
2. **Human 授权 `MT-P3-04`**（启动恢复门禁），否则 P0-02[R10] 无法闭环。
3. **B 线 Human 拍板**（D1-A/D1-B/D2/B5），解锁 P0-03[R10]/P1-02/T12-08。
4. **P0-01[R10] 复审**（FIXED_PENDING_REVIEW，可立即出复审）。
