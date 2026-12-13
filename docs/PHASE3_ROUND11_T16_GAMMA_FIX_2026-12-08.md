# T-16 指令 — P0-GAMMA-001 修复（2026-12-08）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **依据**：`docs/PHASE3_ROUND11_P0_FACTCHECK_2026-12-08.md` 第一节（已实证复现）。
> **背景**：P0-GAMMA-001 登记于 2026-10-14，本轮实测**确认仍存在**，并发现**第二个台账未登记缺陷**（静默 mock 降级）。两项合并为本指令 5 个任务。

---

## 0. 授权边界（先读，违反即整批退回）

| 项 | 规定 |
|---|---|
| 允许 | 仅改 `market_discovery/models.py`、`market_discovery/gamma_client.py`、`test_market_discovery.py` |
| **禁止** | 不改 `.rs` / proto / RiskConfig / 迁移 / `strategy_engine/` / `weather_data_ingestion/`；不改任何 Finding 状态；不删除 `force_mock` 参数（保留测试用途） |
| 状态 | 实施者只标 `FIXED_PENDING_REVIEW`，**不得自证 `VERIFIED` / `CLOSED`** |
| 总闸 | `LIVE = NO-GO` 不变 |
| 兼容性 | **必须保留** `force_mock=True` 的既有行为（本地调试/回放依赖）；`fetch_mock_markets()` 公开签名不得改 |

---

## 1. T16-01（P0）`_parse_prices` 支持 JSON 字符串 — 核心缺陷

**位置**：`market_discovery/models.py:29-41`

**现状**（已实证）：

```python
def _parse_prices(raw) -> List[float]:
    if not raw:
        return []
    out = []
    for p in raw:            # ← 假定 list
        try:
            v = float(p)
            if v > 1.0:
                v /= 100.0
            out.append(max(0.0, min(1.0, v)))
        except (ValueError, TypeError):
            out.append(0.5)   # ← 静默兜底
    return out
```

**根因**：Gamma `outcomePrices` 实际为 JSON 字符串 `'["0.55", "0.45"]'`，`for p in raw` 逐**字符**遍历 → 全解析失败 → 填 0.5。

**实测证据**（独立复现）：

```text
list 形式              → [0.55, 0.45]                          ✅
Gamma 真实 JSON 字符串 → [0.5,0.5,0.0,0.5,0.05,0.05,0.5,...]  ❌ 16 个垃圾值
```

**修复要求**：

1. `raw` 为 `str` 时先 `json.loads`；解析失败 **抛 `ValueError`**（含原始字符串片段便于排查）。
2. `raw` 为 `list`/`tuple` 时保持现有逐项解析。
3. `raw` 为 `None`/空 → 返回 `[]`（保持现状，由调用方决定后续）。
4. **删除 `except → append(0.5)` 静默兜底**：单项解析失败改为抛 `ValueError`，附带该元素原值与索引。
5. 百分比兼容保留：`v > 1.0` 时 `/= 100.0`；结果仍 clamp 到 `[0.0, 1.0]`。

**验收测试**（加入 `test_market_discovery.py`）：

| 输入 | 期望 |
|---|---|
| `['0.55','0.45']` | `[0.55, 0.45]` |
| `'["0.55", "0.45"]'` | `[0.55, 0.45]` ← **本次核心** |
| `'["55","45"]'` | `[0.55, 0.45]`（百分比） |
| `'bad json'` | 抛 `ValueError` |
| `['abc']` | 抛 `ValueError`（不得返回 0.5） |
| `None` / `[]` | `[]` |

---

## 2. T16-02（P0）`from_gamma` 缺价格时 fail-closed

**位置**：`market_discovery/models.py:168-204`

**问题**：`from_gamma` 用 `_parse_prices(raw.get("outcomePrices"))`，缺 `outcomePrices` 时得 `[]`，`MarketInfo` 仍能构造成功 → 下游拿到无价格市场。

**修复要求**：

1. `from_gamma` 中 `outcome_prices` 为空 → 抛 `ValueError`，消息含 `condition_id`。
2. 长度校验：`len(outcome_prices) != len(outcomes)`（正常为 2）→ 抛 `ValueError`，防止 16 个垃圾值这种畸形通过。
3. 不改 `MarketInfo.__post_init__` 的既有校验（`end_date_utc` 必填、YES/NO token 必填）。

**验收**：缺 `outcomePrices` → raise；给 16 个元素 → raise；正常 2 个 → 通过。

---

## 3. T16-03（P0）禁止静默 mock 降级 — 台账未登记缺陷

**位置**：`market_discovery/gamma_client.py:61-74`

**现状**：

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

**风险**：生产环境 API 抖动 → 返回假盘（`mock-*` token），mock `liquidity` 2000~30000 能通过 IG-09「≥500」校验 → 下游可能拿假 token 下单真钱。

**修复要求**：

1. `GammaClient.__init__` 新增参数 `allow_mock_fallback: bool = False`（**默认 False**）。
   - 由环境变量 `ALLOW_MOCK_FALLBACK` 控制：`"1"/"true"/"yes"`（不区分大小写）= True，其余 = False。
   - ⚠️ 现状：Python 侧**无统一 `ENV`/`production` 判定**（已核实，仅有散落 `os.getenv`）。**不得**自行发明 `ENV=production` 语义，只用 `ALLOW_MOCK_FALLBACK` 这一个开关。
2. `allow_mock_fallback=False`（默认）：API 异常或空列表 → **抛异常**（`GammaUnavailableError`，新增异常类，继承 `RuntimeError`），不降级。
3. `allow_mock_fallback=True`：保持现有降级行为，但日志升级为 `logger.error`，并明确写出「返回 mock 假数据」。
4. `force_mock=True` 路径**行为不变**（显式指定，属测试/本地用途）。

**验收**：
- 默认构造（无环境变量）+ `_fetch_from_gamma` 抛错 → `GammaUnavailableError`
- 默认构造 + 空列表 → `GammaUnavailableError`
- `ALLOW_MOCK_FALLBACK=1` + 抛错 → 返回 mock 列表，日志含「mock 假数据」
- `force_mock=True` → 直接 mock，不触网

---

## 4. T16-04（P1）mock 数据显式标记

**位置**：`market_discovery/models.py`（`MarketInfo`）、`gamma_client.py:141-205`（`fetch_mock_markets`）

**现状**：`MarketInfo` 无 `is_mock` 字段，下游无法区分真假盘。

**修复要求**：

1. `MarketInfo` 新增字段 `is_mock: bool = False`（**带默认值，保证既有构造不破**）。
2. `fetch_mock_markets()` 生成的所有 `MarketInfo` 传 `is_mock=True`。
3. `from_gamma` 构造保持 `is_mock=False`（默认）。
4. ⚠️ **本次不改执行层**（Rust 侧 + `strategy_engine/` 均禁改）。只要求在 Python 侧标记可用，供后续独立任务在网关处校验；本任务**不声称**「执行层已拒单」。

**验收**：mock 盘 `is_mock is True`；真实盘 `is_mock is False`。

---

## 5. T16-05（P1）回归测试补齐

**位置**：`test_market_discovery.py`

**要求**：

1. 保留现有 `check()` 风格（该文件非 pytest 风格，已核实），不改造测试框架。
2. 补齐 §1/§2/§3/§4 全部验收用例。
3. 重点回归：
   - **16 个垃圾值必须被拒**（`len(outcome_prices) != 2` → raise），这是本次缺陷的直接防线。
   - **默认不降级 mock**（防止未来有人把默认值改回 True）。
4. 运行 `python test_market_discovery.py` 全绿。

---

## 6. 交付要求

1. 一个 commit：`fix(gamma): T-16 P0-GAMMA-001 JSON 字符串解析 + 禁静默 mock 降级 + 5 测试`。
2. 附「逐条对照表」：任务 ID → 文件:行 → 旧行为 → 新行为。
3. 附实际运行输出：`python test_market_discovery.py`（全部用例结果）。
4. 自检：确认未触碰 `.rs` / proto / `strategy_engine/` / `weather_data_ingestion/`；`git status --short` 只含上述 3 个 Python 文件。
5. 标 `FIXED_PENDING_REVIEW`，等 WorkBuddy 独立复审。

---

## 7. 复审重点（供 WorkBuddy）

1. `_parse_prices` 对 `'["0.55","0.45"]'` 返回恰好 2 个值；16 垃圾值路径已封死。
2. 无任何 `except → 0.5` 残留。
3. 默认构造下 API 失败**必须 raise**，不得有任何隐式降级。
4. `force_mock=True` 行为未破。
5. `is_mock` 默认值不破坏既有 `MarketInfo(...)` 调用点。

---

## 8. 终态（本轮不变）

`LIVE = NO-GO`；P0-GAMMA-001 由 `OPEN` → `FIXED_PENDING_REVIEW`（复审通过后方可 VERIFIED）；其余 Finding 状态不变；无 VERIFIED / CLOSED。
