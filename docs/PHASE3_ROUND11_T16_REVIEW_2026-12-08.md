# T-16 独立复审报告 — P0-GAMMA-001 修复

- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-08
- **被审**：OpenCode T-16 交付（HEAD `b81d64d`）
- **方法**：git 核验 + 源码逐行 + **实测运行 + 7 项针对性断言**（不只信交付报告）

---

## 0. 结论

**APPROVE — P0-GAMMA-001 判 `VERIFIED`**

5 个任务全部落地，7 项针对性断言实测全绿，两个原始缺陷（JSON 字符串逐字符解析、静默 mock 降级）均已封死，兼容性未破。附 **2 处 P3 提示**（不阻断）。

⚠️ 本判定仅覆盖「GAMMA 解析与降级缺陷」。`LIVE = NO-GO` 不变；其余 Finding 状态不变。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `b81d64da3a979653035c23c32e828ac65902f553` ✅ 与报告一致 |
| 提交文件 | `market_discovery/gamma_client.py`、`market_discovery/models.py`、`test_market_discovery.py` — **仅 3 个 Python 文件** ✅ |
| 禁止路径 | `*.rs` / `*.proto` / `*.sql` / `strategy_engine/` / `weather_data_ingestion/` → **零命中** ✅ |
| diff 规模 | +276 / -27 ✅ 与报告一致 |

---

## 2. 实测证据（7 项针对性断言）

| # | 断言 | 实测结果 |
|---|---|---|
| 1 | `_parse_prices('["0.55","0.45"]')` 恰好 2 值 | ✅ `[0.55, 0.45]`，长度 2 |
| 2 | 16 个垃圾值路径被长度校验封死 | ✅ `ValueError: outcomePrices 数量 16 != outcomes 数量 2` |
| 3 | 真实 Gamma 全 JSON 字符串形状可构造 | ✅ `yes=YES123 no=NO456 prices=[0.55,0.45] is_mock=False` |
| 4 | 无 `0.5` 静默兜底 | ✅ `['abc']` 与 `'bad json'` **均抛 ValueError** |
| 5 | 默认构造 + API 异常 → 必须 raise | ✅ `GammaUnavailableError: Gamma API 请求失败...` |
| 6 | `force_mock=True` 直接 mock（不触网） | ✅ 返回 6 个，`is_mock` 全 True |
| 7 | `ALLOW_MOCK_FALLBACK=1` 降级 + 日志 | ✅ 返回 6 个 mock；**stderr 实测捕获** `logger.error("...返回 mock 假数据")` |

**全量测试套件**：`python test_market_discovery.py` → **76 通过 / 0 失败**，与交付报告完全一致（基线 53 + 新增 23）。

---

## 3. 逐任务核验

| 任务 | 代码位置 | 核验结论 |
|---|---|---|
| **T16-01** `_parse_prices` | `models.py:31-71` | ✅ 新增 `_decode_json_list`（`:31-47`）先 `json.loads`；`:59-70` 逐项失败/非有限抛 `ValueError`（含索引与原值）；**`except → 0.5` 已彻底删除**（全文件 grep 无残留）；`>1.0 → /100` 与 clamp 保留 |
| **T16-02** `from_gamma` fail-closed | `models.py:206-236` | ✅ 空 prices → raise（`:230-231`，含 condition_id）；数量不等 → raise（`:232-236`）；`outcomes`/`clobTokenIds` 也走 JSON 解码（`:207-221`） |
| **T16-03** 禁静默降级 | `gamma_client.py:83-107` | ✅ 默认 `allow_mock_fallback=False`；异常→`raise GammaUnavailableError`（`:99`）；空列表→raise（`:105`）；仅显式允许时 mock + `logger.error`（`:97,103`） |
| **T16-04** `is_mock` 标记 | `models.py:116,182`；`gamma_client.py:215` | ✅ `is_mock: bool = False` 带默认值；mock 盘传 `is_mock=True`；`to_dict`/`from_dict` 保留该字段 |
| **T16-05** 回归测试 | `test_market_discovery.py:146-297` | ✅ 新增 23 项；保留 `check()` 风格未改框架；覆盖 JSON 字符串/百分比/None/空/bad json/16 值/is_mock 往返/降级行为 |

**额外核验——扩展项（报告 §2 说明）**：`outcomes` 与 `clobTokenIds` 同为 JSON 字符串的情况一并解析。实测证明**必要**：若只改 `outcomePrices`，真实 Gamma 盘会因 `outcomes` 逐字符遍历得 `len != 2` 被拒。此扩展正确且未越界（仍在 P0-GAMMA-001 原始范围）。

---

## 4. Findings（2 处 P3）

| ID | 级别 | 位置 | 问题 | 要求 |
|---|---|---|---|---|
| T16-REV-001 | P3 | `gui/dashboard.py:1036` | 注释仍写「真实 API，失败自动降级 mock」，与默认 fail-closed 不符。该文件不在 T-16 授权范围（OpenCode 已诚实披露） | 另下小指令同步注释；本地 GUI 调试需 `ALLOW_MOCK_FALLBACK=1` 或 `force_mock=True` |
| T16-REV-002 | P3 | `market_discovery/main.py` | `--mock` 外的路径现在会抛 `GammaUnavailableError`，CLI 若无捕获会打印 traceback（功能正确但体验差） | 确认 CLI 是否有友好错误提示；无则另下指令补 |

> 两处均**不影响** P0-GAMMA-001 判 VERIFIED——它们属「行为变化的连带影响」，非缺陷。

---

## 5. 一处诚实性加分

OpenCode 主动披露了两件本可不说的事：
1. `gui/dashboard.py` 注释过期（§7.1）；
2. `main.py` 行为变化（§7.2）；
3. 测试中 `r1.stderr[:200]` → `(r1.stderr or "")[:200]` 的顺手修正（§8，防 stderr 为 None 时测试自身崩溃，不改语义）。

**这些披露准确**，本审计核实无误。实施者主动暴露边界比隐藏更利于治理。

---

## 6. 状态变更（本轮唯一）

| Finding | 原状态 | 新状态 |
|---|---|---|
| **P0-GAMMA-001** | OPEN | ✅ **VERIFIED** |

**未变更**：P0-BUYNO-001 / P0-FORECAST-001 仍 OPEN（§30 核查认为已修，但仍需 OpenCode 补调用链核查）；P0-RISK-001 PARTIAL / 002 / 003[Intraday] OPEN；P0-01[R10] FIXED_PENDING_REVIEW；P0-02 IN_PROGRESS；P0-03 BLOCKED；T12-08 P1/OPEN；Producer OFF；DEC-0013 PROPOSED；`LIVE = NO-GO`。

---

## 7. 下一步

1. **BUYNO-001 / FORECAST-001 补调用链核查**（§30 §2.3/§3.3 的两个未核验点）→ 若通过则判 VERIFIED，历史 P0 再清两项。
2. **T16-REV-001/002 小指令**（注释同步 + CLI 错误提示），可与上述合并为一个提交。
3. **B 线 Human 拍板**（D1-A/D1-B/D2/B5）——解锁面最大。
4. `MT-P3-04` 授权仍需 Human 决定。
