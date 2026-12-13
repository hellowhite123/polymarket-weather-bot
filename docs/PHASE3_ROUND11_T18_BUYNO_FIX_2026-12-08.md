# T-18 指令 — P0-BUYNO-001 定价链修复 + 回测对齐（2026-12-08）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **依据**：T-17 复审报告（`docs/PHASE3_ROUND11_T17_REVIEW_2026-12-08.md`）§4 确认 BUYNO MISMATCH 实锤；Human 2026-12-08 三项拍板：①语义统一为「目标 token 价格」②本轮继续零 `.rs` ③回测归档重跑、旧数据留对照。
> **🔴 本轮解除 Python 策略域冻结**：允许文件扩至 `aggregator/`、`backtest/engine.py`（**仍零 `.rs`**）。这是 T-16 以来首次授权改策略数学，边界条款必须逐条遵守。

---

## 0. 授权边界

| 项 | 规定 |
|---|---|
| **允许（本轮新增）** | `strategy_engine/strategies/forecast_deviation.py`、`multi_source.py`（仅 target_price 换算）、`strategy_engine/aggregator/position_sizer.py`（统一 price 语义）、`strategy_engine/aggregator/confidence_fuser.py`（如需加方向感知注释/校验）、`strategy_engine/backtest/engine.py`（仅信号构造段价格语义对齐）、`data/backtest/`（仅归档重命名）、`test_*.py` |
| **仍禁止** | 不改 `.rs` / proto / RiskConfig / 迁移 / `weather_data_ingestion/` / `market_discovery/`（T-16/17 已定稿部分） / `probability.py` 数学实现 / `forecast_utils.py`（T-17 刚定稿，本轮不动） |
| **硬边界（违反即整批退回）** | ① 只做**定价语义修正**，禁止调 Kelly 系数、`kelly_fraction`、`base_capital`、`max_position_size`、`min_confidence` 等任何参数值；② 禁止改变 BUY_YES 行为——**BUY_YES 全链结果必须逐字节不变**（有反向测试锁定）；③ 禁止改 `market_simulator.py` / `portfolio.py` / `metrics.py`（入场/结算/盈亏公式已核验正确，不动）；④ 禁止"顺手"修 `realized_pnl` 恒 0 问题（已另立 T18-FC-001 观察，见 §6）；⑤ 发现必须改参数才能工作 → 停下报告 |
| 状态 | 只标 `FIXED_PENDING_REVIEW` |
| 总闸 | `LIVE = NO-GO` |

### 0.1 统一语义（本轮定稿，全链必须一致）

> **`target_price` = 目标 token 的目标价格；`market_price`（信号与 sizer 入参）= 目标 token 的当前市价。**
>
> 即 BUY_YES 时两者是 YES 价，**BUY_NO 时两者是 NO 价（1 − P(YES) / no_price）**。

现有正确范例（本轮对齐基准）：`models.py:116-122 price_for()` 已按方向取价；`aggregator.py:309-312` `cost_per_share` 已按方向取反——这两处**不动**，其他环节向它们看齐。

---

## 1. T18-01（P0）信号层：BUY_NO 时 target_price 换算

**位置**：`strategy_engine/strategies/forecast_deviation.py:204`、`strategy_engine/strategies/multi_source.py:307`

**现状**（已实锤）：`target_price=round(model_prob, 4)` —— BUY_NO 时传 P(YES)，下游限价因此错。

**修复**：

```python
if direction == SignalDirection.BUY_NO:
    target_price = round(1.0 - model_prob, 4)   # P(NO) = NO token 目标价
else:
    target_price = round(model_prob, 4)
```

**联动**：同函数内 `market_price` 已是 `price_for(direction)`（NO 价），**本轮统一后两者语义一致**，docstring 同步注明「target_price / market_price 均为目标 token 价格」。

**多源融合注意**：`multi_source.py` 若存在多信号融合，融合的必须是**同一 token 的目标价**（BUY_NO 组内全部已换算为 NO 价）——融合前先换算，禁止「先融合 P(YES) 再对融合结果取反」。

---

## 2. T18-02（P0）position_sizer：消除双重取反

**位置**：`strategy_engine/aggregator/position_sizer.py:89-126`（`_kelly`）、`:128-153`（`_fixed`）、`:50-55`（`size` docstring）

**现状缺陷**（已核验）：
- `size()` 入参 `market_price` docstring 写「YES token 价格」（`:60`），但 `aggregator.py:303` 实际传入的是 fuser 的 `market_price` = `price_for(direction)`（BUY_NO 时是 **NO 价**）；
- `_kelly:108` `q = 1.0 - p`（p=P(YES)）与 `:119` `cost = price if BUY_YES else (1.0 - price)`——当 `price` 已是 NO 价时再取反 → **用 YES 成本算 NO 仓位**，双重取反。

**修复**（统一语义）：

1. `size()` docstring 改为：`market_price: 目标 token 当前市价（BUY_YES→yes_price；BUY_NO→no_price）`；`model_probability` 保持 P(YES) 语义**不变**（它不是价格，是概率）。
2. `_kelly` 重写为按「目标 token」表达，消除方向分支歧义：

```python
# 语义：price = 目标 token 市价；p_win = 该 token 获胜概率
# BUY_YES: p_win = p,       cost = price
# BUY_NO : p_win = 1 - p,   cost = price（此时 price 已是 no_price）
```

   即 `:119` 的 `else (1.0 - price)` 分支**删除**，`cost` 恒为 `price`；`p_win` 按 direction 从 `p` 或 `1-p` 取。赔率 `b = (1 - cost) / cost`。**数学结果必须与「BUY_NO + 正确成本」的解析解一致**——附推导进 commit message。
3. `_fixed` 同样对齐（若其内部也有取反分支）。
4. `aggregator.py:303` 传入的 `market_price` **不需要改**（fuser 来的已是方向价）——但需在 `confidence_fuser.py` 加注释说明「fuser 的 market_price/target_price 均为目标 token 价格（T-18 起）」。

---

## 3. T18-03（P1）回测引擎信号段对齐

**位置**：`strategy_engine/backtest/engine.py:301-322`

**现状**（同款病）：`target_price=max(0.01,min(0.99,model_prob))` 恒 P(YES)；`market_price=yes_price` 恒 YES 价。BUY_NO 信号两字段语义互相矛盾。

**修复**：与 T18-01 同规则——BUY_NO 时 `target_price = 1 - model_prob`、`market_price = no_price`。

**范围红线**：只改 `:301-322` 信号构造段。`market_simulator.py`（入场/结算/PnL 公式已核验正确）、`portfolio.py`、`metrics.py` **禁止改动**。

---

## 4. T18-04（P1）回测数据归档 + 重跑对照

**动作**：

1. `data/backtest/backtest_result.json` → 重命名 `backtest_result_pre_t18.json`（**归档不删除**，留作修复前后对照）。
2. 同目录其他生成结果文件（`test_result.json` 等）同样处理；`raw/`、`tracker/`、`equity_history.json` 原样不动。
3. 用相同参数（`seed=42`、`use_aggregator=false`）**重跑**回测，生成新 `backtest_result.json`。
4. 报告附**新旧对照表**：`total_trades` / BUY_NO 占比 / `final_equity` / `total_pnl` / 最大回撤。预期：BUY_NO 数量变大（p=0.35 时约 ×1.86），equity 变化需如实报告——**不得**为了让数字好看而调任何参数。

**说明**：旧回测 BUY_NO qty 分母误用 YES 价 → 系统性买少（~×0.54）；入场/结算公式本就正确，故旧 equity「方向未错、幅度虚低」。新回测才是有效基线。

---

## 5. T18-05（P1）回归测试（防修复过度）

**必须新增**：

| 用例 | 锁定什么 |
|---|---|
| BUY_NO 全链一致性 | 信号 target_price=NO 价 → AggregatedOrder.target_price → （模拟）proto limit_price，三点相等 |
| **BUY_YES 逐字节不变** | 修复前后 BUY_YES 的 qty/target_price/limit_price 输出完全一致（黄金样本锁定） |
| Kelly BUY_NO 解析解 | p=0.35、no_price=0.65 时，`f*` 与 `quantity` 等于手算解析解（附推导） |
| 融合方向感知 | multi_source 组内 BUY_NO 融合的是 NO 价（先换算后融合） |
| 回测 BUY_NO | 重跑后 BUY_NO trade 的 entry_price 仍是 no_price+滑点（确认未误改 simulator） |

**全量**：`python test_*.py` 全绿，EXIT=0。

---

## 6. 附带登记（本轮不修）

- **T18-FC-001**：`portfolio.py` 的 `realized_pnl` 全程 0.0（66 笔交易 18 赢，realized 却恒 0）疑似盈亏统计缺陷——本审计标记待查，**本轮禁止顺手修**（不在授权范围）。
- **T17-FC-001**（既有）：pipeline `None → 0.5` 静默回退，仍待排期。

---

## 7. 交付要求

1. 两个 commit：`fix(buyno): T-18 P0-BUYNO-001 定价链统一（信号+sizer+回测）` + `chore(backtest): T-18 归档 pre_t18 数据并重跑对照`。
2. commit message 附 Kelly BUY_NO 解析推导。
3. 附：逐条对照表、新旧回测对照表、全量测试输出、`git show --name-only` 自检（**零 `.rs`**、无禁止路径）。
4. 标 `FIXED_PENDING_REVIEW`。

---

## 8. 复审重点（供 WorkBuddy）

1. **BUY_YES 黄金样本**：修复前后 BUY_YES 输出逐字节一致——这是本轮最硬一条，任何 BUY_YES 变化即退回。
2. Kelly BUY_NO 解析解验证（独立手算复现）。
3. 全链三点一致性（信号→订单→限价）。
4. 零 `.rs`、零参数改动（kelly_fraction/base_capital/max_position_size 的 git diff 为空）。
5. 回测对照表数字合理（BUY_NO qty ↑、equity 变化如实），simulator 未被误改。
6. 归档文件存在且未删旧数据。

---

## 9. 终态

`LIVE = NO-GO`；P0-BUYNO-001 实施 `FIXED_PENDING_REVIEW`（复审通过方 VERIFIED）；其余 Finding 不变；本轮若复审通过，**历史 P0 清至 7/12**。
