# T-19 独立复审报告 — T18-FC-002 残留补齐

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-08
- **被审**：OpenCode T-19 交付（HEAD `c3a5a6e`，单 commit，3 文件 +208/-2）
- **方法**：git 核验 + 源码逐行 + 实测运行 + 语义独立抽查

---

## 0. 结论

**APPROVE — P0-BUYNO-001 判 `VERIFIED`，历史 P0 清至 7/12**

指令四个复审重点全部通过：文件数恰好 3、换算写法语义一致、`market_price` 零改动、用例真实走策略路径可捕获错位。`test_t19_buyno_target_price.py` 17 通过 / 0 失败，T-18 的 34 项无回归。

⚠️ `LIVE = NO-GO` 不变。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `c3a5a6eedad17994cbf73c23d99c17121b3354d7` ✅ |
| **文件数** | **恰好 3 个**（2 策略 + 1 测试）——复审第一条硬约束通过 ✅ |
| 禁止路径 | `.rs` / proto / `weather_data_ingestion` / `market_discovery` / `probability.py` / `forecast_utils` / `position_sizer` / `backtest/` → **零命中** ✅ |
| `market_price` 差分 | **空**（两处 `price_for(direction)` 原样未动）✅ |
| 参数值改动 | `kelly_fraction` / `base_capital` / `max_position_size` / `min_confidence` / `AGG_*` → **零命中** ✅ |

---

## 2. 换算代码核验

两处均正确落地，注释标注「T-18 统一语义」：

- `historical_statistical.py:240-243`：BUY_NO → `round(1.0 - blended_prob, 4)` ✅
- `nowcast_correction.py:177-180`：BUY_NO → `round(1.0 - corrected_prob, 4)` ✅
- `market_price=round(market.price_for(direction), 4)` 两处原样 ✅

**风格说明（不构成问题）**：`forecast_deviation`（T-18）用三元表达式，T-19 两处用 if/else 块——语义完全一致，且 if/else 块正是 T-19 指令 §1 给出的示例写法。记录备查，不要求统一。

---

## 3. 实测证据

### 3.1 新测试套件复跑

`test_t19_buyno_target_price.py` → **17 通过 / 0 失败**。

### 3.2 用例捕获力核验（防「永远绿」的假测试）

OpenCode 的用例**走策略真实 `evaluate_sync` / `evaluate` 路径**（monkeypatch 固定 `blended_prob`/`corrected_prob=0.35`），非源码字符串断言——修复前这套用例会真实失败。覆盖：

- BUY_NO target=0.65 ✅（换算生效）
- BUY_YES target=0.35 ✅（不误伤）
- 两处 `market_price` 原值 ✅（未误改）

### 3.3 全量无回归

13 个 `test_*.py` 全绿，**T-18 的 `test_buyno_pricing.py` 34 项无回归** ✅。

---

## 4. 状态变更（本轮）

| Finding | 原状态 | 新状态 |
|---|---|---|
| **P0-BUYNO-001** | OPEN（T-18 主体 + T-19 残留补齐） | ✅ **VERIFIED** |
| T18-FC-002 | 残留 | ✅ 闭合（随主 Finding VERIFIED） |

**不变**：P0-RISK-001 PARTIAL / P0-RISK-002 / P0-RISK-003[Intraday] OPEN；P0-01[R10] FIXED_PENDING_REVIEW；P0-02[R10] IN_PROGRESS；P0-03[R10] BLOCKED；T12-08 P1/OPEN；Producer OFF；DEC-0013 PROPOSED；`LIVE = NO-GO`。

---

## 5. 🎯 历史 P0 清算：6/12 → 7/12

| # | 项 | 判定来源 |
|---|---|---|
| 1 | P0-RISK-003[Gas] | Round 11 独立验证 |
| 2 | P0-RISK-004 | Round 11（仅代码级旁路） |
| 3 | P0-EXEC-004 | Round 11 |
| 4 | P0-EXEC-005 | Round 11 |
| 5 | P0-GAMMA-001 | T-16 |
| 6 | P0-FORECAST-001 | T-17 |
| **7** | **P0-BUYNO-001** | **T-18 + T-19（本轮）** |

**剩余 5 项**（全部卡在外部输入或大额授权，无纯代码可独立清零项）：

| 项 | 卡点 |
|---|---|
| P0-RISK-001 | PARTIAL，生产结算源依赖 C 线 UMA 调查 + 跨重启持久化依赖 MT-P3-04 |
| P0-RISK-002 | 结算窗口 fail-closed，需授权实施 |
| P0-RISK-003[Intraday] | 盘中 PnL，需授权设计 |
| P0-01[R10] | FIXED_PENDING_REVIEW，待审计复审（可立即做） |
| P0-02[R10] / P0-03[R10] | IN_PROGRESS / BLOCKED，待 MT-P3-04 授权 + B 线外部输入 |

---

## 6. 下一步建议

1. **P0-01[R10] 复审**（FIXED_PENDING_REVIEW，唯一可立即推进项）。
2. **Human 输入四件套**：湿度 std 裁定、D1-A/D1-B proxy wallet、D2 WS 挂机拍板、B5 L2 凭据。
3. **MT-P3-04 授权 + PG 环境**：G1 账务门前置。
4. **C 线 UMA 专项**：并行启动，产出接入条件清单。
5. 治理债排期：T17-FC-001（None→0.5）、T18-FC-001（realized_pnl 恒 0）。
