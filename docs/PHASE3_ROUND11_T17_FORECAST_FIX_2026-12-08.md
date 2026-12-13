# T-17 指令 — P0-FORECAST-001 真缺陷修复 + BUYNO 验证 + T-16 遗留 P3（2026-12-08）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **重要更正**：`docs/PHASE3_ROUND11_P0_FACTCHECK_2026-12-08.md` §3.3 曾判 P0-FORECAST-001「已修复」——**该判断错误**。本轮深查调用链后发现：`probability.py` 只是**提供了工具但未被大多数策略使用**，真正的缺陷在 `forecast_utils.py`。详见 §1。

---

## 0. 授权边界

> 🔴 **2026-12-08 修订（裁决 OpenCode 阻塞报告后）**：OpenCode 报告 T17-01 因「阈值来源缺失」无法实现，经审计方核验**阻塞成立**。裁决采用**方案 D**，允许文件清单相应扩充。详见 `docs/PHASE3_ROUND11_T17_BLOCKER_RULING_2026-12-08.md`。

| 项 | 规定 |
|---|---|
| 允许 | `strategy_engine/strategies/forecast_utils.py`、`strategy_engine/strategies/*.py`（仅调用侧适配）、`test_*.py`、`gui/dashboard.py`（**仅注释**）、`market_discovery/main.py`（**仅错误提示**）、**`strategy_engine/models.py`（仅加 `question` 字段）**、**`market_discovery/models.py`（仅 `to_market_snapshot` 透传 question）** |
| **禁止** | 不改 `.rs` / proto / RiskConfig / 迁移 / `weather_data_ingestion/`；不改 Finding 状态；**不得改变任何策略的阈值/权重/交易语义**（只做概率化契约修正）；**禁止用 `setattr` 把 question 挂到 `WeatherForecast`**；**禁止修改 `to_market_snapshot()` 既有 key**（只能新增 `question`） |
| 状态 | 只标 `FIXED_PENDING_REVIEW`，不得自证 `VERIFIED` |
| 总闸 | `LIVE = NO-GO` |

### 0.1 方案 D — question 传递通道（替代原「从 forecast 读」的设计）

**关键事实**（已核验）：`forecast_deviation._evaluate_one` 签名含 `market: MarketSnapshot`，且 `evaluate_batch:86-94` 保证 `forecasts`/`markets`/`event_types` 按 index 一一对应。**策略本来就同时持有 forecast 和 market**，只是 `MarketSnapshot` 缺 `question`、`to_market_snapshot()` 丢弃了它。

**三处最小改动**：

1. `strategy_engine/models.py` — `MarketSnapshot` 新增 `question: str = ""`（**带默认值**）。
2. `market_discovery/models.py:151-170` — `to_market_snapshot()` 返回 dict 加 `"question": self.question`。
3. `strategy_engine/strategies/forecast_utils.py` — `extract_probability` 新增**可选**参数 `market_question: str = ""`；各策略调用时传 `market.question`。

**零破坏已核验**：`MarketSnapshot` 全部 5 处构造点（`backtest/engine.py:281`、`pipeline.py:914/937/961`、`mock_market.py:72`）**均使用关键字参数**，带默认值新字段零破坏。

---

## 1. T17-01（P0）`extract_probability` 违反自身契约 — P0-FORECAST-001 真缺陷

**位置**：`strategy_engine/strategies/forecast_utils.py:14-110`

**契约**（docstring `:26-27`）：

```
Returns:
    概率值 (0.0~1.0)，或 None（无数据）
```

**实际返回**（`event_type_str` 分支）：

| 事件类型 | 行 | 实际返回 | 量纲 |
|---|---|---|---|
| `rain` | `:54-64` | `max(precip_probability)` | ✅ 概率 0~1（正确） |
| **`temperature`** | `:66-75` | `sum(temps)/len(temps)` | ❌ **均值 °C**（如 23.5） |
| **`wind`** | `:77-86` | `max(speed_kph)` | ❌ **最大风速 KPH**（如 45.0） |
| `humidity` | `:88-99` | `sum(humidities)/len(humidities)` | ⚠️ 已 `/100.0` 归一到 0~1，但语义是**均值湿度比例**，非「事件概率」 |
| 默认 | `:101+` | `max(precip_probability)` | ✅ 同 rain |

**影响链**：
1. `forecast_deviation.py` / `multi_source.py` 等策略调用 `extract_probability` 拿到 `23.5`（温度均值）
2. 与 `market_price`（0~1）比较：`ensemble_prob > market_price` 之类判断 → **23.5 恒大于任何市场价** → 方向恒定 → **必然错误下单**
3. 与 `probability.py` 的 `probability_above/below` 无关——那套工具只有 `nowcast_correction.py` 一处在用（已核实）

**修复要求**：

> 🔴 **T17-01 硬边界（Human 2026-12-08 确认，违反即整批退回）**
> 本任务**只做概率化契约修正**，不是策略调优。下列行为一律禁止：
> 1. **禁止**调整任何策略阈值、权重、`min_confidence`、`AGG_*` 默认值、Kelly 系数；
> 2. **禁止**改变 `forecast_deviation` / `multi_source` / `historical_statistical` 的**判方向逻辑**（只允许改它们取概率的入口）；
> 3. **禁止**改变买入/卖出方向的语义，或新增/删除策略；
> 4. **禁止**为「让测试通过」而放宽阈值解析的 fail-closed 行为；
> 5. **禁止**修改 `probability.py` 的数学实现（`normal_cdf` / `probability_above` / `probability_below` 保持原样，只允许**调用**它）；
> 6. **禁止**改 `weather_data_ingestion/` 的数据产出（预报数据格式不变）。
>
> 若修复过程中发现「必须改阈值才能正确工作」→ **停下来报告**，不得自行调整。

1. **`temperature` / `wind` / `humidity` 必须走概率化**，复用已有 `strategy_engine/probability.py`：
   - `temperature`：需从**市场问题文本**解析阈值（如 "exceed 30°C" → 30.0），再 `probability_above(mean=均值, std=?, threshold=阈值)`。
   - `wind`：同理（"wind speed exceed 25 mph"）。
   - `humidity`：同理。
2. **`std` 取值**：不得魔法数字。若预报模型无 std，用 `forecast_utils` 内明确常量并**注释来源**。
   - 温度 `std=1.5°C`：**暂准**，注释须写「沿用 `nowcast_correction.py:362` 现有值，经验常量，待模型 sigma 接入后替换」。**不得**声称有科学依据。
   - 风速 `std=5 km/h`：**暂准**，注释写「沿用 `nowcast_correction.py:374`」。
   - 🔴 **湿度 `std`：暂不准自行定义**。本轮湿度分支先返回 `None` + `logger.warning`，待 Human 单独裁定后再启用。
3. **阈值解析失败 → 返回 `None`**（fail-closed），不得回退成物理量或 0.5。
4. **签名兼容（按方案 D 修订）**：`extract_probability` 允许**新增可选参数** `market_question: str = ""`（带默认值），以保持既有调用点不破；**不得**删除或重命名现有参数 `forecast` / `event_type_str` / `target_hours_ahead`。位置参数顺序不变，新参数追加在末尾。
5. 若某事件类型确实无法概率化（如无阈值信息）→ 返回 `None` + `logger.warning` 说明原因，**不得返回物理量**。
6. **阈值来源说明**：市场问题文本解析需覆盖常见表述（`exceed / above / over / higher than / at least`，单位 `°C / °F / mph / kph / %`）。解析不到即 `None`，并把原始 question 写进 warning 便于排查。

**验收测试**（新增到现有测试文件）：

| 用例 | 期望 |
|---|---|
| temperature 均值 23.5°C + 问题 "exceed 30°C" | `0.0 <= x <= 1.0`，且约 `probability_above(23.5, std, 30.0)` |
| temperature 无阈值信息 | `None` |
| wind 45 kph + "exceed 25 mph" | `0.0 <= x <= 1.0` |
| rain 保持不变 | 与旧值一致（回归） |
| **任何 event_type 返回值都满足 `0.0 <= x <= 1.0` 或 `None`** | 属性测试，覆盖全部类型 |

---

## 2. T17-02（P1）BUYNO-001 限价错位 — 验证并补测

**位置**：`polymarket-rust/polymarket-rust/src/grpc/service.rs:491,1080,1274-1288,1355-1364`

**现状**：Rust 侧 `limit_price` 来源已定位（`st.limit_price`、`canonical.limit_price`、`existing_order.limit_price`）。Python 侧无独立 `limit_price` 计算（已核实，grep 零结果）。

**本任务只做验证，不做重构**：

> 🔴 **T17-02 硬边界（Human 2026-12-08 确认，违反即整批退回）**
> 本任务是**只读验证**，产出是「证据 + 结论」，不是代码修改。下列行为一律禁止：
> 1. **禁止**修改 `polymarket-rust/` 下任何 `.rs` 文件（本任务零 Rust 改动）；
> 2. **禁止**修改 `proto/` 任何文件，禁止改 gRPC 契约字段；
> 3. **禁止**修改 Python 侧新增 `limit_price` 计算逻辑（当前不存在，不得为了「对齐」而发明一套）；
> 4. **禁止**为「让测试通过」而调整 `target_price`、`price_for()`、`token_for()` 或任何价格换算；
> 5. **禁止**修改 `RiskConfig`、保证金/预留计算（`service.rs:1355-1364` 的 `limit_price × quantity` 预留逻辑）；
> 6. **禁止**改变 BUY_YES / BUY_NO 的方向语义。
>
> 若发现「限价确实错位」→ **只写报告，不改代码**。修复须另立指令并经 Human 授权。
> 若发现「现有实现与预期不一致但可能是设计意图」→ **如实记录双方证据，不下结论**，交审计方与 Human 裁决。

1. 写一个**端到端一致性测试**：Python 信号 `target_price` → gRPC `limit_price` → Rust 解析后，验证：
   - BUY_YES：`limit_price` 应等于 `target_price`（YES 价格）
   - BUY_NO：`limit_price` 应等于 `1 - target_price` 或 `no_price`（**按实际实现确定，测试注释写清依据**）
2. 若发现确实「错位」（如 BUY_NO 传了 YES 价格）→ **只报告，不修**（修需另立指令 + Human 授权）。
3. 若一致 → 在报告中给出证据，供审计方判 P0-BUYNO-001 VERIFIED。
4. **测试形态**：优先纯 Rust 单测（`#[cfg(test)]`）或纯 Python 单测，**不得新增生产代码路径、不得新增依赖**。若必须跨语言验证，用「读源码 + 断言预期」方式在报告中说明，而非改造工程结构。
5. **必须回答的三个问题**（写入报告）：
   - BUY_NO 的 `limit_price` 在 Python 侧由谁计算？若无人计算，Rust 侧收到的是什么值？
   - `service.rs:1274-1288` 的 `existing_order.limit_price` 路径与 `:491` 的 `st.limit_price` 路径，**在补单/重试时是否可能取到错方向的价格**？
   - `:1355-1364` 的预留释放用 `limit_price × quantity`，若 BUY_NO 的 limit_price 语义是 NO 价格，预留金额是否仍正确？

---

## 3. T17-03（P3）`gui/dashboard.py:1036` 注释过期

**位置**：`gui/dashboard.py:1036`

现状：「真实 API，失败自动降级 mock」。T-16 后默认已 fail-closed。

**修复**：改为「真实 API；默认 fail-closed（抛 `GammaUnavailableError`）；本地调试需 `ALLOW_MOCK_FALLBACK=1` 或 `force_mock=True`」。**只改注释，不改逻辑。**

---

## 4. T17-04（P3）`market_discovery/main.py` CLI 错误提示

**位置**：`market_discovery/main.py`

现状：不带 `--mock` 时 Gamma 失败抛 `GammaUnavailableError`，CLI 若无捕获会打 traceback。

**修复**：捕获 `GammaUnavailableError`，输出友好提示（如「Gamma API 不可用；本地调试请加 `--mock` 或设 `ALLOW_MOCK_FALLBACK=1`」），**退出码非 0**。不改其他逻辑。

---

## 5. 交付要求

1. 建议拆 2 个 commit：`fix(forecast)`（T17-01/02）+ `chore(cleanup)`（T17-03/04）。
2. 附逐条对照表 + 实际测试输出（`python test_*.py` 全量）。
3. 自检：`git show --name-only`，确认无 `.rs`（除非 T17-02 需要 Rust 侧只读测试则说明）/proto/`weather_data_ingestion/`。
4. 标 `FIXED_PENDING_REVIEW`。

---

## 6. 复审重点（供 WorkBuddy）

**T17-01**：
1. **属性测试**：全部 event_type 返回值必须 ∈ [0,1] ∪ {None}——这是一条就能证伪的硬断言。
2. `probability.py` 是否真被 `forecast_utils` 复用（而非另写一套）。
3. `std` 常量是否有来源注释，不得魔法数字。
4. 交易语义（阈值/权重）零改动——`git diff` 逐行确认无 `AGG_*`、`min_confidence`、Kelly 变更。

**T17-02**：
5. **`git show --name-only` 确认零 `.rs` 改动**（这是本轮最硬的一条：任务只读验证，任何 Rust 改动即违规）。
6. 三个必答问题是否能给出明确答案（BUY_NO 限价来源、补单路径风险、预留金额正确性）。
7. 若报告称「一致」→ 核对测试是否真能捕获错位（正向 + 反向用例；只有正向不能证明）。
8. 若报告称「错位」→ 检查是否**只报告未修改**。

**T17-03 / T17-04**：
9. 只改注释 / 只改 CLI 错误处理，逻辑零变更。

---

## 7. 终态

`LIVE = NO-GO`；P0-FORECAST-001 维持 `OPEN`（T17-01 交付后 → `FIXED_PENDING_REVIEW`）；P0-BUYNO-001 视 T17-02 结果决定；P0-GAMMA-001 已 `VERIFIED` 不变。
