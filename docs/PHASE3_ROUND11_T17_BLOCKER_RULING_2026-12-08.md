# T-17 阻塞报告裁决 — T17-01 阈值来源（2026-12-08）

- **裁决方**：WorkBuddy（独立审计）
- **对象**：OpenCode「T-17 执行阻塞报告 — T17-01 阈值来源缺失」
- **当前 HEAD**：`b81d64d`（未改代码，符合授权）

---

## 0. 裁决

| 问题 | 裁决 |
|---|---|
| ① 阻塞是否真实（非偷懒）？ | ✅ **成立**。证据逐条核验准确 |
| ② 是否批准方案 A？ | ❌ **不批准**（有更优方案） |
| ③ 选 B 还是 C？ | **不选 B/C，改用方案 D**（见 §3） |
| ④ T17-02 源码级验证可接受？ | ✅ **同意** |
| ⑤ std 常量与单位转换规则？ | ⚠️ **有条件同意**（见 §5） |

**结论：阻塞成立，但三个候选方案都不是最优。本审计发现方案 D 更干净，且改动面比 A 更小、比 B 更安全。**

---

## 1. 阻塞事实核验（逐条复核，全部准确）

| OpenCode 声称 | 独立核验 | 结果 |
|---|---|---|
| `extract_probability` 无 question 参数 | `forecast_utils.py:14-18` 签名只有 `forecast, event_type_str, target_hours_ahead` | ✅ 准确 |
| `WeatherForecast` 无 question | `weather_data_ingestion/models.py:164-182` 字段仅 location/lat/lon/timezone/source/periods/minutely_* | ✅ 准确 |
| `ForecastPeriod` 无阈值 | `models.py:101-121` 仅物理量 | ✅ 准确 |
| `MarketSnapshot` 无 question | `strategy_engine/models.py:73-94` 仅 token/价格/成交量/spread/condition_id/买卖价 | ✅ 准确 |
| `to_market_snapshot()` 丢弃 question | `market_discovery/models.py:151-170` 返回 dict 只含 condition_id/token/价格/volume/spread | ✅ 准确 |
| 4 处策略调用均无 question | `forecast_deviation.py:238-240`、`multi_source.py:165-167`、`historical_statistical.py:160-162`、`nowcast_correction.py:126-128` | ✅ 准确 |
| pipeline 4 处调用均无 question | `pipeline.py:801/841/1018/1105` | ✅ 准确 |

**判定**：阻塞是**真实的指令内缺陷**，OpenCode 未偷懒。它在 §0 边界内确实无法实现 T17-01 的验收用例。这点必须认可。

---

## 2. 为何方案 A / B / C 都不是最优

| 方案 | 问题 |
|---|---|
| **A**（`setattr(forecast, "market_question", ...)` 动态属性） | ① 动态属性无类型约束，后续维护者看不到契约；② 需改 `pipeline.py` 两个函数（`_registry_market_for` + `_load_registry_markets_multi`）；③ mock 模式下仍无 question；④ **绕过了已有的 `MarketSnapshot` 通道**——数据本来就在，只是被丢在 `to_market_snapshot()` |
| **B**（改 `MarketSnapshot` + `MarketInfo` + `pipeline`） | 改动面最大，但**方向是对的**（显式字段） |
| **C**（非 rain 全 `None`） | 等于关闭三个事件类型，**不是修复**，只是把错误信号变成无信号。OpenCode 自己也标了"不推荐" |

**A 的核心问题**：它把 question 塞进 `forecast`，但 `forecast` 是**数据接入层的产物**（`weather_data_ingestion`），把「市场问题」这种交易域信息挂到气象数据对象上，属于**层次污染**。

---

## 3. 方案 D（本审计推荐）— 复用已有 MarketSnapshot 通道

### 3.1 关键发现

`forecast_deviation._evaluate_one` 的签名是：

```python
def _evaluate_one(
    self,
    forecast,
    market: MarketSnapshot,     # ← 市场对象本来就在手里
    event_type: EventType,
    target_hours_ahead: int,
    record_deviation: bool,
) -> Optional[TradingSignal]:
```

且 `evaluate_batch`（`:86-94`）有长度校验，保证 `forecasts` / `markets` / `event_types` **按 index 一一对应**。

**结论**：策略层**同时持有** forecast 和 market，只是 `MarketSnapshot` 少了 `question` 字段，`to_market_snapshot()` 把它丢了。**不需要把 question 挂到 forecast 上**——应该让 `MarketSnapshot` 正常携带它。

### 3.2 方案 D 改动（3 处，全部最小）

| # | 文件 | 改动 | 行数 |
|---|---|---|---|
| 1 | `strategy_engine/models.py` | `MarketSnapshot` 新增 `question: str = ""`（**带默认值**） | +1 行 |
| 2 | `market_discovery/models.py` | `to_market_snapshot()` 返回 dict 加 `"question": self.question` | +1 行 |
| 3 | `strategy_engine/strategies/forecast_utils.py` | `extract_probability` 新增**可选** `market_question: str = ""` 参数；策略侧调用时传 `market.question` | 改签名 + 各策略调用点 |

### 3.3 零破坏证明（已核验）

`MarketSnapshot` 全部 5 处构造点**均使用关键字参数**：

| 位置 | 形态 |
|---|---|
| `strategy_engine/backtest/engine.py:281` | `MarketSnapshot(token_id=..., yes_price=..., ...)` |
| `strategy_engine/pipeline.py:914` | `MarketSnapshot(**best.to_market_snapshot())` ← dict 展开，加 key 自动兼容 |
| `strategy_engine/pipeline.py:937/961` | `MarketSnapshot(token_id=..., yes_price=..., no_price=...)` |
| `strategy_engine/strategies/mock_market.py:72` | `MarketSnapshot(token_id=..., ...)` |

**带默认值的新字段对上述全部零破坏。**

### 3.4 方案 D vs A 对比

| 维度 | A | **D** |
|---|---|---|
| 层次正确性 | ❌ 市场信息挂在气象对象上 | ✅ 市场信息留在市场对象 |
| 类型安全 | ❌ `setattr` 动态属性 | ✅ dataclass 显式字段 |
| 改动文件数 | 2（pipeline + forecast_utils） | 3（models + market_discovery + forecast_utils） |
| 改动行数 | 约 8 行（含两处 setattr 循环） | 约 3 行 + 调用点传参 |
| 可测试性 | 弱（动态属性难断言） | 强（字段可直接断言） |
| 对 mock 模式 | 无 question，非 rain 仍 None | 同（mock 构造点可传 question="" ） |

**行数略多 1 个文件，但正确性显著更高。** 代价可接受。

---

## 4. 授权决定

**批准方案 D**，并更新 T-17 §0 允许文件清单：

```text
原：strategy_engine/strategies/forecast_utils.py、strategies/*.py、test_*.py、
    gui/dashboard.py（仅注释）、market_discovery/main.py（仅错误提示）

新增允许：strategy_engine/models.py        （仅加 question 字段）
         market_discovery/models.py       （仅 to_market_snapshot 透传）

仍然禁止：.rs / proto / RiskConfig / 迁移 / weather_data_ingestion/
         改阈值 / 权重 / 方向语义 / probability.py 数学实现
```

**硬边界照旧全部生效**（T17-01 六条 + 兜底），另加：

7. **禁止**把 question 挂到 `WeatherForecast`（不得用 `setattr` 动态属性，必须显式字段在 `MarketSnapshot`）。
8. **禁止**修改 `to_market_snapshot()` 的既有 key（只能新增 `question`）。

---

## 5. 对 std 常量与单位转换的裁决（有条件同意）

| 项 | 裁决 |
|---|---|
| 温度 std = 1.5°C | ⚠️ **暂准，但必须标注**「沿用 `nowcast_correction.py:362` 现有值，经验常量，待 ECMWF/模型 sigma 接入后替换」。**不得**声称有科学依据 |
| 风速 std = 5 km/h | ⚠️ **同上**，标注来源 `nowcast_correction.py:374` |
| **湿度 std** | 🔴 **暂不准**。OpenCode 说「需另定」——**不许它自己定**。湿度在 T-17 交付时先返回 `None` + warning，待后续单独裁定 |
| 单位转换 `°F→°C` / `mph→kph` | ✅ 同意。但**必须**有测试用例覆盖，且转换公式写注释 |
| 阈值解析失败 → `None` | ✅ 同意（原指令已定） |

**理由**：std 是概率输出的核心参数，随手定会系统性偏移所有信号。温度/风速沿用**已有代码里的现有值**属「不改语义」，可以接受；湿度没有现成值，就是「新造参数」，必须 Human 裁定。

---

## 6. T17-02 裁决

✅ **同意**以「读源码 + 断言预期」的源码级一致性测试交付，零 `.rs` 改动。

**但要补一条**：报告中必须明确说明「这是**源码级静态断言**，不是运行时 E2E」，且三个必答问题（BUY_NO 限价来源、补单路径风险、预留金额正确性）必须逐条回答。**不得**用「测试通过」替代对三个风险问题的回答。

---

## 7. mock 模式行为确认

OpenCode §6 说「mock 模式非 rain 返回 `None`，pipeline 会回退 0.5（既有行为）」。

**本审计核验**：`pipeline.py:804-805`、`:842-845`、`:1021-1022`、`:1102-1103` **确实存在 `None → 0.5` 回退**。

🔴 **但这本身是个隐藏风险**：`None`（无数据）被回退成 `0.5`（中性概率），等于**把"不知道"伪装成"五五开"**，会让策略在缺数据时仍然下单。这是既有行为、不在 T-17 范围，**但必须登记**：见 §8 新增 Finding。

---

## 8. 新增 Finding（本审计发现，不属 T-17 范围）

| ID | 级别 | 位置 | 问题 | 建议 |
|---|---|---|---|---|
| **T17-FC-001** | **P1** | `strategy_engine/pipeline.py:804-805, 842-845, 1021-1022, 1102-1103` | `extract_probability` 返回 `None`（无数据）被静默回退为 `0.5`（中性概率）→ 缺数据时策略仍会产信号下单，与「账务不确定 → Halt」原则冲突 | 另立任务：`None` 应导致**该 event_type 跳过**（不产信号），而非填 0.5。**本轮不改**，登记待排期 |

> 这条与 P0-GAMMA-001 的「静默 mock 降级」同属一类问题：**用假数据填补缺失**。建议合并为一个治理主题。

---

## 9. 下一步

1. OpenCode 按**方案 D** 执行 T17-01（含 §4 新增允许文件），std 按 §5 约束。
2. T17-02/03/04 可并行执行（各有独立边界）。
3. `T17-FC-001` 登记入 `BUG_TRACKER`，不纳入本轮。
4. 交付后 WorkBuddy 复审：重点验属性测试 + 零 `.rs` + 三问回答 + std 注释来源。

---

## 10. 终态

```text
LIVE               NO-GO
P0-FORECAST-001    OPEN（阻塞解除，待方案 D 实施）
P0-BUYNO-001       OPEN（T17-02 待执行）
P0-GAMMA-001       VERIFIED（不变）
本轮代码改动        0（OpenCode 未改，符合授权）
Finding 状态改动    0
新增登记           T17-FC-001（P1，本轮不修）
```
