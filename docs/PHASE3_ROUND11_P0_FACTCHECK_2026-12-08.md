# 历史 P0 事实核查（三项）— 2026-12-08

- **核查方**：WorkBuddy（独立审计）
- **目的**：台账三项 OPEN 登记于 2026-10-14，已近两个月，代码可能早已变化。**先核实是否仍存在，再决定是否下指令**，避免让 OpenCode 修已修好的代码。
- **方法**：读源码 + 独立复现（不改任何代码）

---

## 结论速览

| 项 | 台账状态 | **实测结论** | 严重度 |
|---|---|---|---|
| **P0-GAMMA-001** | OPEN | 🔴 **仍然存在，已实证复现**；且存在**第二个未登记缺陷**（静默 mock 降级） | **P0，实盘资金风险** |
| **P0-BUYNO-001** | OPEN | 🟢 **已修复**（含 R2-P0-01 / P0-02 / P0-08 三次修复痕迹） | 可申请 VERIFIED 复审 |
| **P0-FORECAST-001** | OPEN | 🟢 **已修复**（P0-07，`probability.py` 专门做概率化） | 可申请 VERIFIED 复审 |

**净结论**：三项里**只有 1 项真还坏着**（GAMMA），另两项台账已过期。若照台账直接派活，OpenCode 会白改两处代码。

---

## 一、P0-GAMMA-001 — 🔴 仍然存在（实证复现）

### 1.1 原始缺陷：Gamma 字段 JSON 字符串解析失败

**位置**：`market_discovery/models.py:29-41`（`_parse_prices`）→ 被 `:195` `from_gamma` 调用

```python
def _parse_prices(raw) -> List[float]:
    if not raw:
        return []
    out = []
    for p in raw:            # ← 假定 raw 是 list
        try:
            v = float(p)
            if v > 1.0:
                v /= 100.0
            out.append(max(0.0, min(1.0, v)))
        except (ValueError, TypeError):
            out.append(0.5)   # ← 静默兜底 0.5
    return out
```

**根因**：Gamma API 的 `outcomePrices` 实际返回 **JSON 字符串** `'["0.55", "0.45"]'`，不是 list。`for p in raw` 会**逐字符遍历字符串**，每个字符 `float()` 失败 → 全部填 0.5。

### 1.2 实测复现（独立函数复刻，未改源码）

```text
list 形式              → [0.55, 0.45]                                    ✅ 正常
Gamma 真实 JSON 字符串 → [0.5, 0.5, 0.0, 0.5, 0.05, 0.05, 0.5, 0.5,
                          0.5, 0.5, 0.0, 0.5, 0.04, 0.05, 0.5, 0.5]     ❌ 16 个垃圾值
```

**应有 2 个价格，实际产出 16 个**（字符串长度）。这些垃圾值会被下游当真实概率使用。

### 1.3 影响链（为什么是 P0）

1. `from_gamma` 拿到错误 `outcome_prices` → `MarketInfo.market_price` 错误
2. 策略引擎 `ensemble_fusion.py:658` 用 `market_price` 判方向（`ensemble_prob > market_price`）
3. 错误的 market_price → **方向判反** → 买错 token → 直接资金损失
4. 因 `_parse_prices` 有 `except → 0.5` 静默兜底，**不抛异常、不告警**，只在 debug 日志留痕

### 1.4 第二个缺陷（台账未登记，本轮新发现）

**位置**：`market_discovery/gamma_client.py:61-74`

```python
async def fetch_weather_markets(self):
    if self.force_mock:
        return self.fetch_mock_markets()
    try:
        markets = await self._fetch_from_gamma()
        if not markets:
            logger.warning("Gamma API 返回空列表，降级 mock 数据")
            return self.fetch_mock_markets()      # ← 静默降级
        return markets
    except Exception as e:
        logger.warning("Gamma API 请求失败 (%s)，降级 mock 数据", e)
        return self.fetch_mock_markets()          # ← 静默降级
```

**问题**：
- API 失败 → **返回模拟盘**（`condition_id="mock-rain-new-york-1"`、`yes_token_id="mock-yes-token-1"`）
- 只有 `logger.warning`，无异常、无 Halt、无门禁
- 模拟盘 `liquidity` 随机 2000~30000 → 能通过 IG-09 的「流动性 ≥500」校验
- 下游若接执行层 → **拿假 token 下单真钱**

**为何此前未暴露**：只在网络异常/返回空时触发，日常测试（有网）永远走不到该分支。

### 1.5 修复要求（建议下指令）

| # | 要求 | 验收 |
|---|---|---|
| 1 | `_parse_prices` 支持 JSON 字符串：先 `json.loads` 再遍历；解析失败 **必须抛错**，不得填 0.5 | 单测：`'["0.55","0.45"]'` → `[0.55,0.45]`；`'bad'` → raise |
| 2 | 移除静默 `0.5` 兜底，改为返回 `None`/抛错，由调用方决定 fail-closed | 单测覆盖 |
| 3 | mock 降级加开关：`ALLOW_MOCK_FALLBACK`（默认 false）；`ENV=production` 时失败 **必须 raise**，不降级 | 单测：production + API 失败 → raise |
| 4 | mock 数据打显式标记（如 `is_mock=True`），执行层见 `is_mock` 一律拒单 | 单测 |
| 5 | 现有 `test_market_discovery.py:88` 的 `from_gamma` 测试补充 JSON 字符串用例 | 测试通过 |

⚠️ 修复必须由 OpenCode 执行，审计方只出指令 + 复审。

---

## 二、P0-BUYNO-001 — 🟢 已修复（台账过期）

### 2.1 台账原始描述
「BUY_NO 概率/市价二次取反 + 限价错位」

### 2.2 实测核验

| 子问题 | 位置 | 实测结果 |
|---|---|---|
| BUY_NO → SELL_YES 误解 | `grpc/service.rs:48` | ✅ `BuyNo → Side::Buy`；`:41` 注释「BUY_NO 绝不等同于 SELL YES」；`:2483` 有专门测试 `test_direction_to_side_buy_no_is_buy`，**实测 passed** |
| token 取错 | `strategy_engine/models.py:108-114` | ✅ `token_for()` 按方向返回 `yes_token_id`/`no_token_id`，标注「R2-P0-01 核心」 |
| 价格取错 | `models.py:116-122` | ✅ `price_for()`：YES 用 `yes_price`，NO 用 `no_price` |
| 单位成本二次取反 | `aggregator.py:309-312` | ✅ `BUY_NO` 成本 = `1.0 - market_price`，**这是正确公式**（NO token 成本=1-P(YES)），非缺陷 |
| Kelly 赔率 | `position_sizer.py:98-103` | ✅ 买 YES `b=(1-p)/p`；买 NO `b=p/(1-p)`；标注「R2-P1-12 修复：BUY_NO 单位成本是 (1-price)，不能都用 YES price」 |
| 概率二次取反 | `aggregator.py:299-303` | ✅ 标注「P0-08 修复：Kelly 使用 model_probability（= target_price），confidence 仅作缩放因子」 |

### 2.3 判定

**已修复**，共三处修复痕迹（R2-P0-01、P0-02、P0-08、R2-P1-12）。台账 `BUG_TRACKER:14` 的 OPEN 状态**已过期**。

⚠️ 未核验项：「限价错位」在 Python 侧未找到独立 `limit_price` 计算（grep 无结果），可能由 Rust 侧 `place_order` 内部处理。若需彻底闭环，建议 OpenCode 补一次端到端信号→下单的限价一致性测试。

---

## 三、P0-FORECAST-001 — 🔴 仍然存在（**本节结论已于 2026-12-08 晚间更正**）

> 🔴 **更正声明**：本节初版判「已修复」**错误**。初版只看到 `strategy_engine/probability.py` 存在（P0-07 标注），未核查**调用链**。深查后发现 `probability.py` 仅被 `nowcast_correction.py` 一处使用，真正的缺陷在 `forecast_utils.py`。**P0-FORECAST-001 实为仍存在。** 详见下方 3.4 与 `PHASE3_ROUND11_T17_FORECAST_FIX_2026-12-08.md`。

### 3.1 台账原始描述
「非降水指标返回物理量而非 [0,1] 概率」

### 3.2 初版（错误）结论保留存档
`strategy_engine/probability.py` 全文标注「P0-07 修复」，提供 `normal_cdf` / `probability_above` / `probability_below`，docstring 明示「避免上层把原始值误当概率」。——**工具确实存在，但未被普及使用**。

### 3.3 为什么初版判断是错的
只验证「工具有没有」，未验证「工具用没用」。`grep` 调用点结果：

```text
strategy_engine/probability.py          ← 定义
strategy_engine/strategies/nowcast_correction.py:37,362,374  ← 唯一调用方
```

**其余全部策略（`forecast_deviation`、`multi_source`、`historical_statistical` 等）都不走它**，而走 `forecast_utils.extract_probability`。

### 3.4 真缺陷位置（本轮发现）

**位置**：`strategy_engine/strategies/forecast_utils.py:14-110`

该函数名为 `extract_probability`，docstring 承诺：

```
Returns:
    概率值 (0.0~1.0)，或 None（无数据）
```

但实际实现：

| 事件类型 | 行 | 实际返回 | 量纲 |
|---|---|---|---|
| `rain` | `:54-64` | `max(precip_probability)` | ✅ 概率（正确） |
| **`temperature`** | `:66-75` | `sum(temps)/len(temps)` | ❌ **均值 °C**（如 23.5） |
| **`wind`** | `:77-86` | `max(speed_kph)` | ❌ **最大风速 KPH**（如 45.0） |
| `humidity` | `:88-99` | 均值湿度比例 | ⚠️ 已归一但非事件概率 |
| 默认 | `:101+` | `max(precip_probability)` | ✅ 同 rain |

**影响链**：策略拿到 `23.5` 当概率 → 与 `market_price`（0~1）比较 → **23.5 恒大于任何市场价** → 方向判定恒定错误 → 必然错误下单。

**判定**：🔴 **P0-FORECAST-001 仍存在，且是契约违反（函数名/docstring 承诺概率，实际返回物理量）**。修复指令见 `PHASE3_ROUND11_T17_FORECAST_FIX_2026-12-08.md` T17-01。

### 3.5 教训
「有工具」≠「已修复」。三次核查的判据应是**契约是否在所有调用路径上成立**，而非「是否存在修好的模块」。本审计初版在此犯了这个错，已更正并登记。

---

## 四、建议动作

| 优先级 | 动作 | 责任方 |
|---|---|---|
| **P0 立即** | GAMMA-001 五项修复（§1.5） | OpenCode 实施 → WorkBuddy 复审 |
| P1 | BUYNO-001 / FORECAST-001 补调用链核查后申请 VERIFIED | OpenCode 补测 → WorkBuddy 复审 |
| P1 | 更新 `BUG_TRACKER:14/16` 的过期 OPEN 状态 | 审计方（复审通过后） |

**不改台账当前状态**——BUYNO/FORECAST 需 OpenCode 补齐 §2.3/§3.3 的未核验项，方可判 VERIFIED；GAMMA 待修复。

> 本次核查未修改任何代码，未改变任何 Finding 状态，`LIVE = NO-GO` 不变。
