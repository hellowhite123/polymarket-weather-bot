# T-18 独立复审报告 — P0-BUYNO-001 定价链修复 + 回测对齐

- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-08
- **被审**：OpenCode T-18 交付（HEAD `aa74cd3`，`081ad6a` + `aa74cd3`）
- **方法**：git 核验 + 源码逐行 + **Kelly 解析解独立手算复现 + 黄金样本逐字节比对 + 全量测试复跑**

---

## 0. 结论

**APPROVE（T-18 范围内全部通过）— 但 P0-BUYNO-001 本轮不判 VERIFIED**

实施质量极高：Kelly 解析解精确命中、BUY_YES 黄金样本逐字节一致、全部硬边界守住、回测对照如实报告。**但 OpenCode 自我披露的 T18-FC-002 经本审计核验属实**——`historical_statistical.py:257` 与 `nowcast_correction.py:196` 仍存在同款 BUY_NO 未换算，属同一 Finding 的残留路径。**P0-BUYNO-001 维持 `OPEN`（修复进行中），待 T-19 小补丁闭合后方可 VERIFIED。**

本审计同时确认：**T18-FC-002 的责任在指令侧**——T-18 §1 只点名了 `forecast_deviation` / `multi_source` 两处换算点（基于 T17-02 时点的证据），未要求全量排查 BUY_NO 产出点。OpenCode 按指令边界执行并在交付时主动披露残留，属合规操作。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `aa74cd37d38f8b76465286b6c01026461293e272` ✅ |
| `081ad6a` 文件 | 7 个，全部在允许清单内 ✅ |
| `aa74cd3` 文件 | 10 个，均为 `data/backtest/` 归档/重跑产物 ✅ |
| **禁止路径** | `.rs` / proto / `weather_data_ingestion` / `market_discovery` / `forecast_utils` / `probability.py` / `market_simulator` / `portfolio` / `metrics` → **零命中** ✅ |
| **参数值改动** | `kelly_fraction` / `base_capital` / `max_position_size` / `min_confidence` / `AGG_*` 赋值 → **零命中**（仅 docstring `/price`→`/cost`）✅ |

---

## 2. 实测证据（本审计独立执行）

### 2.1 Kelly BUY_NO 解析解独立手算复现

| 场景 | 本审计手算 | 实测 | 一致 |
|---|---|---|---|
| p=0.35, no_price=0.50（有优势） | b=1.0, f*=0.30, qty=**150** | qty=150.0000000000, f*=0.3000 | ✅ 精确 |
| p=0.35, no_price=0.65（公平价） | b=0.53846, f*=0, qty=**0** | qty=0.0, f*=0.000000 | ✅ 精确 |

推导核验：BUY_NO 时 `p_win=1-p=0.65`、`cost=no_price`、`b=(1-cost)/cost`、`f*=(b·p_win−(1−p_win))/b`——与 commit body 推导一致。

### 2.2 BUY_YES 黄金样本逐字节

| 用例 | 报告值 | 本审计复算 | 一致 |
|---|---|---|---|
| A: p=0.65, price=0.50, conf=0.8 | `120.00000000000003` | `120.00000000000003` | ✅ 逐字节 |
| B: p=0.70, price=0.55, conf=0.9 | `136.36363636363626` | `136.36363636363626` | ✅ 逐字节 |

**BUY_YES 新旧公式代数等价性独立验证**：旧公式（`b=(1-price)/price, q=1-p, cost=price`）与新公式在 BUY_YES 下产出**完全相同**的 qty（150.00000000000003）→ BUY_YES 零变化有数学保证，非巧合。

### 2.3 全量测试复跑

| 文件 | 结果 |
|---|---|
| `test_buyno_pricing.py`（新增） | 34 通过 / 0 失败 ✅ |
| `test_aggregator.py` | 16 通过 / 0 失败 ✅ |
| `test_p0_fixes.py` | 41 通过 / 0 失败 ✅ |
| `test_backtest.py` | EXIT=0 ✅ |

### 2.4 T18-FC-002 独立核验

| 位置 | 实测 | 结论 |
|---|---|---|
| `historical_statistical.py:257` | `target_price=round(blended_prob, 4)`，BUY_NO 未换算 | ✅ 残留属实 |
| `nowcast_correction.py:196` | `target_price=round(corrected_prob, 4)`，BUY_NO 未换算 | ✅ 残留属实 |

两处的 `market_price` 均已是 `price_for(direction)`（方向价）→ **同一信号内两价格语义不一致**，与修复前主链病症完全相同。**P0-BUYNO-001 的定义覆盖「BUY_NO 定价链」，这两处属同一 Finding 范围，未清零。**

### 2.5 回测对照核验

- 归档文件 `backtest_result_pre_t18.json` / `equity_curve_pre_t18.csv` / `trades_pre_t18.csv` **存在**，旧数据未删 ✅
- OpenCode 诚实指出：历史对照（pre_t18 vs 新）**不可直接归因**（synthetic 事件以 `now()` 为锚，两窗不同）；**受控 A/B**（同代码 `cbd2246` vs 新代码，同当前窗口）才是有效对照 ✅
- 受控 A/B 结果：BUY_NO 数量 19→27、平均 qty ×0.881（该样本多数 `no_price > yes_price`，修正后按 NO 成本收缩）、equity −7252→−3367、profit_factor 0.48→0.72——**如实报告，新回测仍为负收益，未调参数美化** ✅
- 本审计特别认可：OpenCode 主动纠正了指令 §4 里「预期 ×1.86」的先入预期（那只是 `yes>no` 场景的解析特例），用真实数据说话。

---

## 3. 硬边界核验（全部守住）

BUY_YES 逐字节 ✅ / 零参数值改动 ✅ / 零 `.rs` ✅ / simulator-portfolio-metrics 零改动 ✅ / 归档不删旧数据 ✅ / 湿度、T18-FC-001、T17-FC-001 均未顺手修 ✅。

---

## 4. 裁决

| 项 | 裁决 |
|---|---|
| T-18 五任务 | ✅ 全部通过 |
| **P0-BUYNO-001** | 🔴 **维持 OPEN**（T18-FC-002 残留两处，属同一 Finding 范围） |
| T18-FC-002 | 需 **T-19 小补丁**：`historical_statistical.py:257`、`nowcast_correction.py:196` 同规则换算 + 各补一条 BUY_NO 用例。闭合后 P0-BUYNO-001 方可 VERIFIED |
| **历史 P0 进度** | **6/12**（T-18 本身不清零第 7 项；T-19 闭合后才到 7/12） |
| 审计方责任 | T-18 §1 未列全 BUY_NO 产出点（指令疏漏），本审计已记录 |

---

## 5. 下一步

1. **T-19 小补丁指令**（待 Human 批准）：仅改 2 文件各 1 处换算 + 补 2 条 BUY_NO 用例，预计单 commit。
2. T-19 闭合并复审通过后：P0-BUYNO-001 → VERIFIED，历史 P0 清至 **7/12**。
3. 之后历史 P0 剩 5 项：RISK-001（卡 UMA）/ RISK-002 / RISK-003[Intraday]（需授权设计）/ P0-01[R10]（待复审）/ P0-02/03[R10]（待授权 + 外部输入）。
4. 湿度 std、B 线账户、MT-P3-04 + PG 环境：均待 Human 输入。

---

## 6. 终态

```text
LIVE               NO-GO
P0-BUYNO-001       OPEN（T-18 主体修复完成，T18-FC-002 两处残留待 T-19）
P0-FORECAST-001    FIXED_PENDING_REVIEW→VERIFIED（T-17 已判，不变）
P0-GAMMA-001       VERIFIED（不变）
本轮 .rs 改动       0
参数值改动          0
VERIFIED/CLOSED    无新增（实施者不自证）
```
