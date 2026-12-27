# T-17 独立复审报告 — P0-FORECAST-001 概率化 + BUYNO MISMATCH 发现

> **编号勘误（2026-12-27）**：本文为历史记录；其中指代「Gas 费保护被硬编码 0 绕过」的 `P0-RISK-003` 现编号为 `P0-GAS-001`（历史别名 P0-RISK-003(Gas)）；`P0-RISK-003` 现仅指「盘中平仓 SELL Realized PnL 缺失」。
- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-08
- **被审**：OpenCode T-17 交付（HEAD `cbd2246`，提交 `3819350` + `cbd2246`）
- **方法**：git 核验 + 源码逐行 + **实测运行 + 独立复现属性断言与概率语义**

---

## 0. 结论

**APPROVE — P0-FORECAST-001 判 `VERIFIED`**

四项任务（T17-01/02/03/04）全部落地且守住全部硬边界；属性断言经本审计**独立复现**通过；temperature 概率语义经数学抽查一致；T17-02 的 **BUYNO MISMATCH 发现属实**且严格守住「只报告不修」。附 **1 处 P3 + 1 项新登记 Finding**。

⚠️ `LIVE = NO-GO` 不变；`P0-BUYNO-001` 维持 `OPEN`（MISMATCH 需另立修复指令 + Human 授权）。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `cbd2246f8688a25fd6784284ece9e8bb8879d772` ✅ |
| `3819350` 文件 | 9 个：`market_discovery/models.py`、`strategy_engine/models.py`、4 个策略文件、`forecast_utils.py`、`test_grpc.py`、`test_p0_fixes.py` — **全部在允许清单内** ✅ |
| `cbd2246` 文件 | `gui/dashboard.py`（仅注释）、`market_discovery/main.py`（仅错误处理）✅ |
| **禁止路径** | `.rs` / `.proto` / `.sql` / `weather_data_ingestion/` → **零命中** ✅（T17-02 零 Rust 改动的最硬约束守住） |

---

## 2. 实测证据（本审计独立执行，非引用交付报告）

### 2.1 属性断言（独立构造 fixture 复现）

| event_type | 实测返回 | 判定 |
|---|---|---|
| `rain` | `0.7` | ✅ ∈ [0,1] |
| `temperature`（均值 24.25°C，question "exceed 30°C"） | `6.32e-05` | ✅ ∈ [0,1] |
| `wind`（均值 37.5 kph，question "exceed 25 mph"） | `0.2923` | ✅ ∈ [0,1]（mph→kph 换算生效） |
| `humidity` | `None` | ✅ fail-closed（std 未裁定） |
| `snow` / `unknown` | `0.7` | ✅ 走 rain 默认分支 |

**无一越界。** 属性断言 `∈ [0,1] ∪ {None}` 全绿。

### 2.2 temperature 概率语义抽查（防「形式合规、数学错误」）

均值 24.25°C、std 1.5、阈值 30°C：

```text
实际   = 0.0001
期望   = probability_above(24.25, 1.5, 30.0) ≈ 0.0001
一致   = True
```

确认不是「返回了 [0,1] 的数但数学错了」——是真概率。

### 2.3 全量测试复跑

| 文件 | 结果 |
|---|---|
| `test_p0_fixes.py` | 41 通过 / 0 失败 ✅ |
| `test_grpc.py` | 全部通过 ✅ |
| `test_market_discovery.py` | 76 通过 / 0 失败 ✅ |
| `test_aggregator.py` | 16 通过 / 0 失败 ✅ |

与交付报告一致。

---

## 3. 硬边界逐条核验（全部守住）

| 边界 | 核验方式 | 结果 |
|---|---|---|
| 零 `setattr` 挂 `WeatherForecast` | `grep -rn "setattr" strategy_engine/ market_discovery/` → 空 | ✅ |
| `to_market_snapshot()` 既有 key 未改 | 逐 key 比对：condition_id/token_id/yes_token_id/no_token_id/yes_price/no_price/market_volume/spread **全部原样**，仅追加 `question` | ✅ |
| 无 `AGG_*` / `min_confidence` / Kelly 变更 | `git diff b81d64d..cbd2246 -- strategy_engine/` 过滤 → 空 | ✅ |
| `probability.py` 数学实现未改 | 仅 `from ..probability import probability_above`（`forecast_utils.py:15`） | ✅ |
| `weather_data_ingestion/` 零改动 | git 文件清单 | ✅ |
| `humidity` 未偷偷自定 std | `forecast_utils.py:166-172` 返回 `None` + warning，注释明确「待 Human 裁定」 | ✅ |
| 签名兼容 | `market_question: str = ""` 追加末尾带默认值，原参数顺序不变 | ✅ |
| std 来源注释 | `:21-22` 逐字含「沿用 nowcast_correction.py:362/374；经验常量，待模型 sigma 替换；不得视为科学依据」 | ✅ |
| T17-02 零 `.rs` | git 文件清单 | ✅ |
| MISMATCH 只报告不修 | BUYNO 相关代码零改动 | ✅ |

---

## 4. T17-02 BUYNO MISMATCH — 本审计独立确认属实

OpenCode 报告「BUY_NO 的 `limit_price` 当前为 P(YES)，应为 `1 - P(YES)`」。本审计复核证据链：

| 环节 | 实测 | 结论 |
|---|---|---|
| `forecast_deviation.py:204` | `target_price=round(model_prob, 4)`，且 `:50` `direction` 由 `deviation` 决定、`:69` `target_price` **不随方向换算** | ✅ BUY_NO 时传的就是 P(YES) |
| `converter.py:73` | `target_price=order.target_price` 原样进 proto | ✅ |
| `service.rs:1817` | `set_limit_price(&order.order_id, order.target_price)` 直接存 | ✅ |

**MISMATCH 成立**。且 OpenCode 的三条必答问题回答质量高：
1. BUY_NO 限价无人计算，Rust 收到的是 P(YES)；
2. 补单/重试继承原值，无方向重算 → 错误会持续；
3. 预留按 P(YES)×qty 而非 NO 成本×qty，金额系统性偏差。

**另外它主动发现了 §3.4 关联观察**：`position_sizer.py` 的 docstring 声明 `market_price` 是 YES 价格，但策略传的是 `price_for(direction)`（BUY_NO 时是 NO 价格），`_kelly` 的 `q=1-p` / `cost=1-price` 在 BUY_NO 下会**双重取反**。这与限价错位同源，属同一 BUY_NO 定价链问题。**本审计核实属实**——这条比我指令要求的还多挖了一层。

**裁决**：`P0-BUYNO-001` 维持 `OPEN`；修复需另立 T-18 指令 + Human 授权（涉及定价语义，属策略域变更）。

---

## 5. Findings

| ID | 级别 | 位置 | 问题 | 处置 |
|---|---|---|---|---|
| T17-REV-001 | P3 | `forecast_utils.py:29-32` | wind 正则只匹配 `mph|kph|km/h|kmh`，未覆盖真实盘常见的纯数字单位缺失（如 "exceed 25"）——但该情况解析不到返回 None（fail-closed），不产生错误概率 | 接受现状；真实盘样本积累后再扩 |
| — | 新登记 | `pipeline.py:804-805/842-845/1021-1022/1102-1103` | `None → 0.5` 静默回退（见 §34/T17-FC-001），本轮未修 | 已登记，另行排期 |

---

## 6. 状态变更（本轮唯一）

| Finding | 原状态 | 新状态 |
|---|---|---|
| **P0-FORECAST-001** | OPEN | ✅ **VERIFIED** |

**不变**：P0-BUYNO-001 OPEN（MISMATCH 待修）；P0-RISK-001 PARTIAL；P0-RISK-002 / RISK-003[Intraday] OPEN；P0-01[R10] FIXED_PENDING_REVIEW；P0-02[R10] IN_PROGRESS；P0-03[R10] BLOCKED；T12-08 P1/OPEN；Producer OFF；DEC-0013 PROPOSED；`LIVE = NO-GO`。

---

## 7. 历史 P0 清算总进度

| 项 | 状态 |
|---|---|
| P0-RISK-003[Gas]、P0-RISK-004、P0-EXEC-004、P0-EXEC-005 | ✅ VERIFIED（Round 11） |
| P0-GAMMA-001 | ✅ VERIFIED（T-16） |
| **P0-FORECAST-001** | ✅ **VERIFIED（本轮）** |
| P0-BUYNO-001 | 🔴 OPEN → **T-18 修复指令待出**（MISMATCH 已定位到行） |
| P0-RISK-001 / 002 / 003[Intraday] | 🔴 需授权实施 |
| P0-01[R10] / P0-02[R10] / P0-03[R10] | 各自状态（复审/授权/外部依赖） |

**已清 6 项，剩 6 项**（1 项 BUYNO 待修 + 3 项需授权 + 2 项 R10 待外部输入）。

---

## 8. 下一步

1. **T-18 修复指令**：BUYNO 定价链（limit_price + position_sizer 双重取反，OpenCode §3.4 已给出完整证据链）——需 Human 授权后出指令。
2. **湿度 std**：Human 裁定后补启用（小改动）。
3. **B 线 Human 拍板**（D1-A/D1-B/D2/B5）——解锁面最大，仍在您手上。
4. `MT-P3-04` 授权 + PG 环境——G1 账务门前置。
