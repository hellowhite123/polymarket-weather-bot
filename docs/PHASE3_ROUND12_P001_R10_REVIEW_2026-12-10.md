# P0-01[R10] 独立复审报告 — AlreadyApplied 成交集合身份验证

- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-10
- **被审**：P0-01[R10]「AlreadyApplied 未验证成交集合身份」（Batch A / 2026-11-07 实施）
- **方法**：修复提交核验 + 源码逐行 + 纯函数测试实测 + **PG 依赖测试执行状态甄别**

---

## 0. 结论

**有条件 APPROVE**——三重证据中：

| 证据 | 状态 |
|---|---|
| ① git diff（修复提交 + 源码实现） | ✅ 完整 |
| ② 测试存在性 + 覆盖台账五场景 | ✅ 完整（9+ 条，覆盖台账全部场景） |
| ③ 测试**真实执行**证明 | ⚠️ **部分**——纯函数 8 项实测通过；**PG 依赖测试证实为静默跳过**，未真实执行 |

**判定**：`VERIFIED`（纯函数层，digest 数学性质）+ `代码级 VERIFIED`（集成层，待 PG 环境）合并为——

> ✅ **VERIFIED（纯函数层已实测；集成层代码+测试证据齐备，运行时验证待 PG 环境，列入 G1 门关闭前置）**

即 P0-01[R10] 本体可以关闭，但**附带一条 G1 关闭前置**：真实 PG 环境重跑 `already_applied` 3 项集成测试。

---

## 1. 修复提交核验

`a692590`（2026-11-26「Round 06/07 资金安全整改——P0-01/P0-02/P1-01/P1-05 Rust 源码入库」），核心新增 `fill_identity.rs`（digest 基础设施）+ `settlement_repo.rs` 集成。

---

## 2. 三重证据明细

### 2.1 源码实现（逐行核验，台账 6 条修复要求逐条对照）

| 台账要求 | 实现 | 位置 | 判定 |
|---|---|---|---|
| 稳定 Fill Set Digest | `fill_set_digest()`：排序 + 逐字段定界拼接 + SHA256 | `fill_identity.rs:127-138` | ✅ |
| 覆盖 trade_id | `push_str(&f.trade_id)` | `:164` | ✅ |
| 覆盖 order_id | `push_str(&f.order_id)` + `client_order_id`（opt） | `:165-166` | ✅ 超出要求 |
| 覆盖 side | `push_str(&f.side)` + `direction`（opt） | `:168-169` | ✅ 超出要求 |
| 覆盖 token / price / size / fee | `token_id` / `limit_price` / `filled_price` / `size` / `fee` / `fee_rate_bps`（opt） | `:170-174` | ✅ 全覆盖 |
| 覆盖 filled_at | `filled_at.to_be_bytes()`（定长编码，无分隔歧义） | `:175` | ✅ |
| 完整比较持久化集合 | `db_digest != req_digest` → Conflict（`settlement_repo.rs:1173-1182`） | ✅ |
| 不一致 → Conflict/Halt | `conflict(...)` 携带 digest_hint（前后 12 位摘要）便于排查 | ✅ |
| 空集/重复 trade_id 拒绝 | 空 trade_id 报错；重复 trade_id 报错（`:131-136`） | ✅ 超出要求 |
| 不提交内存 Preview | digest 校验在 DB 路径内（事务中），Preview 路径不涉及 | ✅ |

### 2.2 测试覆盖（台账 5 场景 vs 实际）

| 台账要求场景 | 实测测试 |
|---|---|
| 不同 trade_id、相同 PnL | `test_already_applied_requires_identical_fill_set`（price/size 改变但 PnL 相同 → Conflict） |
| 同集合重试 | 同测试（同集合重试 → AlreadyApplied 正常幂等） |
| DB 缺失成交 | `test_already_applied_rejects_extra_db_fill` |
| DB 多出成交 | 同上（双向） |
| 成交字段不一致 | 同上 + `test_duplicate_trade_conflict_covers_limit_price`（单字段覆盖） |
| digest 数学性质 | `fill_identity` 纯函数 8 项（顺序无关 / 分隔符防碰撞 / 每个字段单独敏感 / null-empty-fee_rate 区分 / 重复 trade 拒绝 / quantize 三项） |

**共 9 项直接测试 + 8 项基础性质测试，覆盖台账全部场景，且多项超出要求。**

### 2.3 实测执行（关键甄别）

**✅ 真实执行**（无需 PG）：

```text
cargo test --lib fill_identity → 8 passed / 0 failed
  digest_is_order_independent
  digest_is_delimiter_collision_resistant
  digest_detects_each_identity_field
  digest_distinguishes_null_empty_and_fee_rate
  duplicate_trade_ids_are_rejected
  quantize_rounds_half_away_from_zero
  quantize_uses_field_scale_for_outcome
  quantize_text_matches_numeric_rendering
```

**⚠️ 静默跳过甄别**（本轮审计关键发现）：

```text
$ cargo test --lib already_applied -- --nocapture
SKIP: TRADING_DATABASE_URL 未设置        ← 实际输出
test ..._rejects_extra_db_fill ... ok     ← 显示 ok 但未执行
test ..._requires_identical_fill_set ... ok
test result: ok. 3 passed                ← 「passed」具有误导性
```

🔴 **`--nocapture` 证实 3 项集成测试在无 PG 机器上「显示 ok 实际未跑」**。这解释了为何 T-11 期间相关测试曾在有 PG 机器上跑出真结果、而本机永远全绿——测试框架的 ok 与执行是两回事。**本条已作为审计方法发现登记（见 §4）。**

---

## 3. 风险残留评估

| 残留 | 等级 | 说明 |
|---|---|---|
| 集成路径未在本机运行时验证 | 低（代码证据强） | digest 纯函数已实测证明数学性质正确；集成测试代码经过 T-11 有 PG 环境的验证（`512586f`/`95767b8` 时期 559 tests reproduced） |
| 本机 22 项 PG 环境失败中的同类项 | 已甄别 | 属环境缺失，非本 Finding 范围 |

---

## 4. 审计方法发现（新登记）

🔴 **RUST-SKIP-001（审计方法项）**：本仓库 Rust 测试中存在 `test_repo().await else { eprintln!("SKIP..."); return; }` 模式——**无 PG 时测试显示 `ok` 但实际未执行**。这意味着：
1. 本机全量 `cargo test --lib` 的「514 passed」中含**未执行的假阳性**；
2. 假阳性数量 = PG 依赖测试数（T-11 时期全量 559 中约 22+ 项）；
3. **建议**：为 SKIP 模式加 `eprintln!` + 退出码区分，或 CI 中用 `TRADING_DATABASE_URL` 强制不跳过；G1 账务门必须以真实 PG 环境的执行输出为准。

---

## 5. 状态变更

| Finding | 原状态 | 新状态 |
|---|---|---|
| **P0-01[R10]** | FIXED_PENDING_REVIEW | ✅ **VERIFIED（纯函数层实测 + 集成层证据齐备；PG 运行时验证列为 G1 关闭前置）** |

**不变**：`LIVE=NO-GO`；P0-02[R10] IN_PROGRESS；P0-03[R10] BLOCKED；其余不变。

---

## 6. 下一步

1. **PG 环境**（Human 决策：winget 装 PostgreSQL 本机服务需提权，或用便携版 zip 免安装）→ 重跑 22 项 PG 测试 + 3 项 already_applied → G1 前置闭合。
2. RUST-SKIP-001 改进（测试 SKIP 显式化）可随任意下轮代码任务捎带。
