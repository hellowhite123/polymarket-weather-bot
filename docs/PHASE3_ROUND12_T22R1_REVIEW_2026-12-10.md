# T-22-R1 独立复审报告 — 未完成 settlement 扫描 NULL 口径补齐

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-10
- **被审**：OpenCode T-22-R1 交付（HEAD `97a964d`，单 commit）
- **方法**：git diff 逐行 + 用例断言核验 + 审计方亲跑（新用例 / startup_gate 全量 / 有 env 全量）

---

## 0. 结论

**✅ APPROVE — T-22-R1 闭合。T-22 复审说明点 2 整改完成；MT-P3-04 的 FIXED 状态扫尾干净。**

---

## 1. 核验明细

| 复审重点 | 实测 | 结果 |
|---|---|---|
| 文件数恰好 2 | `settlement_repo.rs`（谓词）+ `startup_gate.rs`（测试模块） | ✅ |
| 谓词精确符合 §1 | diff：`IS NOT NULL AND <= now()` → `(IS NULL OR <= now())`，逐字一致 | ✅ |
| 未动 mark_retryable / 写入逻辑 / 0002 索引 | diff 过滤零命中 | ✅ |
| 新用例含「不自动重试」对照断言 | 断言三连：扫描报告 total≥1 + 样本含该 settlement_id + **扫描后 status 仍 PENDING / attempt_count=0** | ✅ |
| 新用例真实执行 | 亲跑 `t22_r1` → **1 passed（0.30s）** | ✅ |
| startup_gate 无回归 | 亲跑 → **29 passed**（28+1） | ✅ |
| 有 env 全量 | 报告 575/1/0 → 亲跑 **合计 575 / 0 failed**（545+0+11+18+1） | ✅ |
| 无 env（方案 A） | 报告 58 failed / 0 SKIP | ✅（57+1 新用例，数字自洽） |

**范围说明（合规确认）**：指令写「测试文件」，交付把用例放进 `startup_gate.rs` 测试模块而非独立文件——**文件数仍是 2、改动只在测试模块内**，符合「仅补 1~2 条用例」的意图，接受。flake 披露（resolution_producer PG 并发竞态）与 T-22 交付时同源，一次性既有问题，接受。

---

## 2. 状态变更

| 项 | 结果 |
|---|---|
| T-22 说明点 2 整改 | ✅ **完成**（NULL 口径 + 测试） |
| MT-P3-04 | FIXED 维持（扫尾干净） |
| RUST-SKIP-001 | 已闭合维持（无 env 58 failed 全显式，0 SKIP） |

**不变**：`LIVE=NO-GO`；其余 Finding 不变。

---

## 3. 全局现状（Round 12 收口）

```text
历史 P0          8/12 已清（RISK-003[Gas]/RISK-004/EXEC-004/005/GAMMA/FORECAST/BUYNO/P0-01+02[R10]）
G1 账务门        代码侧 100% 清除（本轮 R1 扫尾完成）
剩余 P0          RISK-001（UMA）/ RISK-002 / RISK-003[Intraday]（需授权）/ P0-03[R10]（B5+D2）
剩余外部输入     B5 L2 凭据、D2 WS 拍板、C 线 UMA 专项
治理债           T17-FC-001（None→0.5）待排期
本轮任务链       T-16→T-17→T-18→T-19→T-20→T-21→T-22→T-22-R1，全部 APPROVE，零退回
```
