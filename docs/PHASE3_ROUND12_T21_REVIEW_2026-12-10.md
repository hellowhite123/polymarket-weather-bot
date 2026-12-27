# T-21 独立复审报告 — P0-02[R10] FillWal 完整接线 + 进程级启动测试

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-10
- **被审**：OpenCode T-21 交付（HEAD `9d9126d`，`8e640ad` + `9d9126d` 两 commit）
- **方法**：git 核验 + 源码接线真实性核验 + **审计方亲跑**（有 env 全量 / 无 env 全量 / 门禁 22 项 / T21 新测试 / already_applied）

---

## 0. 结论

**✅ APPROVE — P0-02[R10] 判 `VERIFIED`，历史 P0 清至 8/12**

三条硬指标全部实测命中：门禁 22 项无回归、completeness 从零调用变真实接线、无 env 时假阳性归零（51 failed 显式暴露）。OpenCode 的两个「非阻塞说明」均裁定可接受（见 §4）。

⚠️ `LIVE = NO-GO` 不变；本任务为**验证闭环**，上线仍需 G1 全门通过。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `9d9126d730ce62c5edf65b6586dd145ed8105ca2` ✅ |
| `8e640ad` | `server.rs` + `startup_gate.rs`（接线与门禁语义）✅ |
| `9d9126d` | 6 文件（含 pg_test_support / fill_projection / settlement_repo / grpc/service 的 SKIP 框架改造）✅ |
| 禁止路径 | `.proto` / Python / 迁移 / `fill_wal.rs` → **零命中** ✅ |
| **REQUIRED_STEPS diff** | **空**——门禁步骤集未放宽 ✅（红线守住） |

---

## 2. 审计方亲跑（非采信报告）

| 项 | OpenCode 报告 | 本审计独立复跑 | 一致 |
|---|---|---|---|
| 有 env 全量 | 568 passed / 1 ignored / 0 failed | **538+0+11+18+1 = 568 / 1 / 0**（lib 6.24s 真实耗时） | ✅ |
| 无 env 全量（方案 A） | 487 passed / 51 failed / 0 SKIP | **FAILED. 487 passed; 51 failed**，panic 文本逐字出现 | ✅ |
| startup_gate 门禁 | 22 passed | **22 passed**（20 原有 + 2 新增，无回归） | ✅ |
| server bin T21 测试 | 5 passed | **5 passed**（missing_wal_path / complete_ok / gap_blocks / unknown_blocks / corrupt_wal） | ✅ |
| already_applied | 3 passed | 3 passed | ✅ |
| 写死 `Unavailable("...BLOCKED...")` | 已删除 | 全仓 grep **零残留** | ✅ |

**接线真实性**：`server.rs:113` 真实调用 `reconcile_wal_completeness`（`startup_gate.rs:361`），内部逐组调 `reconcile_token_completeness`（`:374/:381`）——从零调用到真实接线的转变确认。`ExchangeTradesProvider` trait（`:321`）+ `UnavailableExchangeTradesProvider`（`:326`，返回 Err → Unknown → fail-closed）注入结构符合指令要求，生产 L2 实现留待 B5。

---

## 3. 硬边界核验

| 边界 | 结果 |
|---|---|
| REQUIRED_STEPS / fail-closed 语义不放宽 | ✅ diff 干净 + 22 项门禁测试全绿 |
| `fill_wal.rs` 数学逻辑不动 | ✅ 不在提交文件清单 |
| 零 B5 硬编码 | ✅ 交易所数据全走 trait 注入 + MockProvider |
| 新 PG 测试无静默 skip | ✅ `expect("TRADING_DATABASE_URL")` 显式失败 |
| paper/test 路径语义（Failed 继续） | ✅ `t21_completeness_gap_blocks_production_and_fails_paper` 等覆盖 |

---

## 4. 对两个「非阻塞说明」的裁定

### 说明 1：StepStatus::Ok 无载荷，分组计数落启动日志 — **✅ 接受**

理由：`RecoveryStep` 加 detail 字段会扩散改动门禁结构体（本轮禁止范围）；日志输出 `completeness reconciliation 通过: groups=…, complete=…, facts=…` 已满足可审计性。**建议**：后续若做 G1 账务门结构化验收，再考虑 `RecoveryStep` 携带明细——登记为低优先级增强项，不阻塞。

### 说明 2：「进程级」测试驱动 `bootstrap_fill_wal` 而非 spawn OS 进程 — **✅ 接受**

理由核实：`main` 在 WAL 装配**之前**强制 keystore/API Key（`.expect` 链），OS 级 spawn 会先死于钱包校验，无法到达 WAL 语义验证。`bootstrap_fill_wal` 是从 main 抽出的**完整装配函数**（open→replay→ledger 校验→completeness→evaluate_startup），测试驱动它已覆盖指令要求的 6 场景语义。**裁定：符合本轮意图，不要求 OS 级 spawn**；若未来做全链路 E2E（含 keystore），另立任务。

---

## 5. RUST-SKIP-001 闭合确认

| 项 | 改前（同环境） | 改后（本审计复跑） |
|---|---|---|
| 无 env | 515 passed / 23 failed，**50 次静默跳过不可见** | **487 passed / 51 failed，panic 逐字出现，0 静默** |
| 有 env | 561 passed | **568 passed / 0 failed**（538 lib + 11 bin + 18 validation + 1 doctest，含 7 项新增） |

方案 A（无 env panic）落地，假阳性彻底归零。**RUST-SKIP-001 → 已闭合**。

---

## 6. 状态变更

| Finding | 原状态 | 新状态 |
|---|---|---|
| **P0-02[R10]** | IN_PROGRESS（completeness 与进程测试未完成） | ✅ **VERIFIED** |
| RUST-SKIP-001 | 框架隐患待排期 | ✅ **已闭合**（方案 A 落地，审计实测） |

**不变**：`LIVE=NO-GO`；P0-RISK-001 PARTIAL / P0-RISK-002 / P0-RISK-003[Intraday] OPEN；P0-03[R10] BLOCKED；T12-08 P1/OPEN；Producer OFF；DEC-0013 PROPOSED。

---

## 7. 🎯 历史 P0：8/12

| 已清 8 项 | RISK-003[Gas]、RISK-004、EXEC-004、EXEC-005、GAMMA-001、FORECAST-001、BUYNO-001、**P0-01[R10]+P0-02[R10]** |
|---|---|

**剩余 4 项**（全部卡授权或外部输入）：

| 项 | 卡点 |
|---|---|
| P0-RISK-001 | 生产结算源（C 线 UMA）+ 跨重启持久化 |
| P0-RISK-002 / RISK-003[Intraday] | 需 Human 授权设计实施 |
| P0-03[R10] | 生产事件源/样本（B5 + D2 WS） |

**G1 账务门剩余**：B5 凭据（Human 准备中）+ MT-P3-04 授权（Human 拍板）——代码侧阻断已全部清除。

---

## 8. 下一步

1. **MT-P3-04 授权决策**（Human）：PG 就绪、P0-01/02 闭合，启动恢复门禁三项（fill_projection / runtime_pnl / settlement recovery）是 G1 最后一块代码拼图。
2. **B5 凭据 + D2 拍板**（Human 输入）→ 解锁 P0-03[R10] 与 G4。
3. 治理债：T17-FC-001（None→0.5）待排期。
