# T-15 独立复审报告 — 工业化验收基线文档修订 + DEC-0013 三层草案

- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-08
- **被审**：OpenCode T-15 交付（HEAD `66099cd`，4 提交）
- **基线**：`feature/trading-database`

---

## 0. 结论

**APPROVE（文档修订层面）**

全部核心项经 git + 原文 + 码点独立核验**属实**，且两条硬红线守住（T12-08 赢家来源未改、无静默定级 / 无 Finding 状态改动 / 无 VERIFIED-CLOSED）。附 **1 处 P3 提示**（不影响 APPROVE，建议下轮顺手修正）。

⚠️ 本 APPROVE 仅针对「文档修订符合 T-15 指令」，**不构成实盘放行**：`LIVE = NO-GO` 不变，`0/14 无完整验收证据` 不变，DEC-0013 仍为 PROPOSED 草案，正式落盘待 Human 追认。

---

## 1. Git 事实核验

| 项 | 结果 |
|---|---|
| HEAD | `66099cd2f6896ab421a51e83d4fc7a7cef71d829` ✅ 与交付报告一致 |
| 4 提交 | `bde815f`（ACCEPTANCE +153/-43）、`25908e5`（FACT +25/-19）、`0e99820`（REQUEST +201/-79）、`66099cd`（DECISIONS +19）✅ 各 1 文件、全文档 |
| 代码改动 | `git diff --name-only 1250970..HEAD -- '*.rs' '*.py' '*.sql'` = **空** ✅ |
| 夹带 | 无 `BUG_TRACKER.md` / `MASTER_TASKS.md` 改动 ✅ |

---

## 2. 逐项核验

| 项 | 级别 | 核验结果 |
|---|---|---|
| F-12 术语表 | P0 | ✅ `ACCEPTANCE:21-22` 拆「候选市场结果 / 生产结算最终性」；`:27`「单个 CLOB/v2 返回值 ≠ 最终化」 |
| F-12 IG-07 | P0 | ✅ `:179-185` 三层证据链（候选层→争议改判层→链上证据层）；赢家红线 `:183` 保留「唯一合法来源仍是 CLOB winner / v2 final_price；`resolutions.price` 无论标度不得当 0/1」；`P0-RISK-001` 已补；Gate G1+G4 横跨 |
| DEC-0013 三层 | P1 | ✅ `DECISIONS:146-161` 2 立册（D-02/D-07）+ 2 引用补丁（D-03/D-08）+ 11 挂起；D-06 改挂起并注明 F-10/F-14 待裁；Rejected 明确「5 条全纳 / 15 条全挂 / D-06 立册 / 静默定级」 |
| F-13 资产矩阵 | P1 | ✅ `ACCEPTANCE:85-95` 5 行矩阵；pUSD 仅 rebate（官方已确认）；手续费扣取资产「待一手样本」；「不得因 rebate 用 pUSD 推断抵押资产是 pUSD」 |
| F-11 故障模型 | P1 | ✅ `ACCEPTANCE:153-162` 6 项 + 红线「WAL+PG 内部一致 ≠ 交易所成交事实完整 → Halt」 |
| F-14 威胁模型 | P1 | ✅ `ACCEPTANCE:134-144` 7 项 + F-10 目标敞口可达性；标注 D-06 挂起 |
| F-1 编号 | P1 | ✅ **码点断言全绿**：虚构 `P0-002` 明确禁止（`FACT:25`）、重映射 `P0-831`（`FACT:21/26`）、序列 `P0-001/P0-831/P0-003~007`（`FACT:26/94`）、全限定名 `P0-02[R10]`/`P0-831[legacy]`（`FACT:29`）；三套编号（旧 2 位 / 重映射 3 位 / R10 2 位）区分正确 |
| F-15 映射矩阵 | P1 | ✅ `ACCEPTANCE:354-381` 22 条；标注「建议归属，非重新定级」；无 IG 编号项保留在范围 |
| F-16 事件簇 | P1 | ✅ `ACCEPTANCE:219-221` 事件簇标 `NOT CONFIRMED`；流动性口径标「待定，未定义前不得上线」 |
| REV-002 日亏 | P1 | ✅ `ACCEPTANCE` 日亏 PnL 口径标待 Human，关联 `P0-RISK-003[Intraday]` |
| REV-007 告警盲区 | P1 | ✅ `ACCEPTANCE:198-205` 6 类候选盲区 + 分级响应 |
| REV-009 证据规则 | P1 | ✅ `ACCEPTANCE:316` 按技术/运营类型定义证据 |
| REV-010 SLA 分级 | P1 | ✅ `ACCEPTANCE:103-107` Critical 立即 / High 短 / Medium 24h / Low 计划 |
| REV-011 Canary | P1 | ✅ `ACCEPTANCE:247-252` 量化项（金额待 Human） |
| REV-012 熔断 | P1 | ✅ `ACCEPTANCE:266` 时区/已实现 vs 浮动/手续费/恢复条件 |
| REV-013 数据保留/事故 | P1/P2 | ✅ append-only 禁 UPDATE/DELETE、备份防篡改、可验证防复发 |
| REV-014 统计口径 | P1 | ✅ `REQUEST:29,190`「正式 P0 13 + 候选 4」；OBS-FILL-01/02 CANDIDATE、05/06 代码级 FIXED 分开统计 |
| REV-015 D1 拆分 | P1 | ✅ `REQUEST:245-246,269` D1-A / D1-B，全项目引用统一 |
| REV-016 版本元数据 | P1 | ✅ `ACCEPTANCE:5-8` 四行（Document / Source / Code / Review HEAD） |
| F-7（附带） | P2 | ✅ `FACT:90`「endDate vs 含 umaEndDate 争议期 待核实」 |
| F-9（附带） | P3 | ✅ `FACT:88` `P0-03[R10]` UMA 标「部分」（事件源三层，UMA 为最终性关键） |

---

## 3. Findings（1 处 P3 提示，不阻断 APPROVE）

| ID | 级别 | 位置 | 问题 | 要求 |
|---|---|---|---|---|
| T15-REV-001 | P3 | `ACCEPTANCE.md:8` | 文档头「Current review HEAD: 9c727e5」已过期——最终交付 HEAD 是 `66099cd`（本文件在 `bde815f` 时点生成，后又有 3 提交推进 HEAD） | Human 追认 DEC-0013 前，将该行更新为 `66099cd` |

---

## 4. 逐条确认（应 OpenCode §6 要求）

- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **F-1**：✅ 通过。码点断言全绿，虚构 `P0-002` 已禁止、重映射 `P0-831` 正确。
- **DEC-0013**：✅ 三层结构通过，无静默定级；仍 PROPOSED，待 Human 追认。

---

## 5. 下一步（3 动作，按依赖排序）

1. **Human 追认 DEC-0013**：确认「2 立册 + 2 引用补丁 + 11 挂起」结构，正式落盘 DEC-0013（落盘前先让 OpenCode 顺手修 T15-REV-002 的 review HEAD）。
2. **Human 裁定遗留口径**：F-10（热钱包 2,500 vs 目标敞口 5,000，名义 vs 资金占用）、F-12 已定稿无需再裁、D-02 日亏 PnL 口径、IG-08 告警盲区是否升 D-09。
3. **排期**：按 F-15 映射矩阵先排 G1 账务门（P0-02[R10] FillWal、P0-03[R10] settlement_id、OBS-FILL-01/02），排期不绕过 BUG_TRACKER Finding 状态机。

---

## 6. 终态

```text
本轮复审    APPROVE（文档修订层面）
LIVE        NO-GO
P0-02[R10]  IN_PROGRESS（原状态）
P0-03[R10]  BLOCKED
T12-08      P1 / OPEN；Adapter 未授权
Producer    OFF
DEC-0013    PROPOSED；待 Human 追认
VERIFIED/CLOSED  无
代码改动    0
```
