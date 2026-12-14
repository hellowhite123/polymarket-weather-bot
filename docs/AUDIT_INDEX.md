# 审计记录索引（Round 10–12）

> **用途**：这批审计文档是逐轮取证产物，多数结论已被后续提交推进或修正。本索引只干一件事——**告诉你「当前有效的结论在哪一份」**，避免读者拿一份过期复审当现行依据。
>
> **范围**：`docs/` 下 28 份归档审计件，提交 `d7db78e`（Round 11 / 13 份）、`9d470c4`（Round 12 / 14 份）、`f5f8921`（2026-12-06 工业级 / 1 份）。
> **生成**：2026-12-13，审计方（WorkBuddy）。**本索引不修改任何原文一字。**

## 0. 怎么用

1. 先在本索引定位你要查的对象（按 Finding 编号或任务号）。
2. 再打开原文核对原始证据。
3. **索引不能替代原文**：状态列是「现在还算不算数」的判断，证据仍在原文里，引用时必须回原文取码点/diff/实测值。

## 1. 状态图例

| 状态 | 含义 |
|---|---|
| **生效** | 结论仍有效，可作为当前台账依据 |
| **已闭环** | 其要求的整改已由后续提交完成并经复审，原文仅作历史依据 |
| **部分被取代** | 文中某段结论已被后续文档推翻，其余部分仍有效（见 §5） |
| **已被取代** | 整份结论不再适用，须看取代方 |

## 2. Round 11（13 份，2026-12-08）

| 文件 | 性质 | 判定 | 当前状态 |
|---|---|---|---|
| `PHASE3_ROUND11_P0_FACTCHECK_2026-12-08.md` | 事实核查 | P0-BUYNO/GAMMA 实测存在 | **部分被取代**：§3.3 判 `P0-FORECAST-001`「已修复」**错误**，已被 T-17 更正 |
| `PHASE3_ROUND11_T15_DOC_REVISION_2026-12-08.md` | 指令 | 文档修订 + DEC-0013 三层草案 | **已闭环**：经 `T15_REVIEW` APPROVE |
| `PHASE3_ROUND11_T15_REVIEW_2026-12-08.md` | 复审 | **APPROVE**（文档修订层面）+1 P3 | **生效** |
| `PHASE3_ROUND11_T16_GAMMA_FIX_2026-12-08.md` | 指令 | P0-GAMMA-001 修复 | **已闭环**：经 `T16_REVIEW` APPROVE |
| `PHASE3_ROUND11_T16_REVIEW_2026-12-08.md` | 复审 | **APPROVE**，`P0-GAMMA-001 → VERIFIED` | **生效** |
| `PHASE3_ROUND11_T17_BLOCKER_RULING_2026-12-08.md` | 裁定 | 阻塞成立；提出方案 D | **生效**（已落为 T-17 指令） |
| `PHASE3_ROUND11_T17_FORECAST_FIX_2026-12-08.md` | 指令 + 纠错 | 更正 `P0_FACTCHECK` §3.3 误判 | **已闭环**，但**纠错记录须保留** |
| `PHASE3_ROUND11_T17_REVIEW_2026-12-08.md` | 复审 | **APPROVE**，`P0-FORECAST-001 → VERIFIED`；发现 BUYNO MISMATCH | **生效** |
| `PHASE3_ROUND11_T18_BUYNO_FIX_2026-12-08.md` | 指令 | P0-BUYNO-001 定价链修复 | **已闭环**：经 T-18 复审 + T-19 补齐 |
| `PHASE3_ROUND11_T18_REVIEW_2026-12-08.md` | 复审 | **APPROVE**（范围内），但**不判** P0-BUYNO-001 VERIFIED（查出 T18-FC-002） | **生效**（T18-FC-002 发现记录） |
| `PHASE3_ROUND11_T19_FC002_FIX_2026-12-08.md` | 指令 | T18-FC-002 残留补齐 | **已闭环**：经 `T19_REVIEW` APPROVE |
| `PHASE3_ROUND11_T19_REVIEW_2026-12-08.md` | 复审 | **APPROVE**，`P0-BUYNO-001 → VERIFIED`，历史 P0 清至 **7/12** | **生效** |
| `PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md` | 独立验证 | 4 项全判 **VERIFIED** | **生效**，但须同读§5 环境限制 |

## 3. Round 12（14 份，2026-12-10 ~ 12-13）

| 文件 | 性质 | 判定 | 当前状态 |
|---|---|---|---|
| `PHASE3_ROUND12_E1_REVIEW_2026-12-13.md` | 复审 | **APPROVE**（12/12 双端点一致）+3 P3 | **生效**；§P3-1 已于 §6 **自行撤回** |
| `PHASE3_ROUND12_P001_R10_REVIEW_2026-12-10.md` | 复审 | **有条件 APPROVE**（P0-01[R10]） | **生效**：G1 前置已由 `PG_EVIDENCE_CONFIRM` 闭合 |
| `PHASE3_ROUND12_PG_EVIDENCE_CONFIRM_2026-12-10.md` | 证据确认 | P0-01[R10] VERIFIED 维持；G1 前置闭合 | **生效** |
| `PHASE3_ROUND12_POC1_B_GAMMA_CITATION_2026-12-13.md` | 归档证据 | 样本 B Gamma 引用与链上 MATCH | **生效** |
| `PHASE3_ROUND12_POC2_REVIEW_2026-12-13.md` | 复审 | **APPROVE** +1 P2 +4 P3 | **生效，已签发**（2026-12-13）；§6 的 `negRisk=false` 已在 §6.2 更正 |
| `PHASE3_ROUND12_POC3_REVIEW_2026-12-13.md` | 复审 | **APPROVE** +2 P2 +3 P3 | **生效，已签发**（DEC-0014）；§6.1 第 3 条已自我修正 |
| `PHASE3_ROUND12_T21_P002_WIRING_2026-12-10.md` | 指令 | P0-02[R10] FillWal 完整接线 | **已闭环**：经 `T21_REVIEW` APPROVE |
| `PHASE3_ROUND12_T21_REVIEW_2026-12-10.md` | 复审 | **APPROVE**，`P0-02[R10] → VERIFIED`，历史 P0 清至 **8/12** | **生效** |
| `PHASE3_ROUND12_T22R1_NULL_SCOPE_2026-12-10.md` | 指令 | NULL 口径补齐（T-22 复审点 2 整改） | **已闭环**：经 `T22R1_REVIEW` APPROVE |
| `PHASE3_ROUND12_T22R1_REVIEW_2026-12-10.md` | 复审 | **APPROVE**，T-22-R1 闭合 | **生效** |
| `PHASE3_ROUND12_T22_MTP304_RECOVERY_2026-12-10.md` | 指令 | MT-P3-04 启动恢复三项 | **已闭环**：经 `T22_REVIEW` APPROVE |
| `PHASE3_ROUND12_T22_REVIEW_2026-12-10.md` | 复审 | **APPROVE**，`MT-P3-04 → FIXED`，startup_gate 门禁三项 unavailable 归零 | **生效** |
| `PHASE3_ROUND12_T23_HUMAN_RULINGS_DEC0013_2026-12-12.md` | 交付报告 | `FIXED_PENDING_REVIEW`；DEC-0013 `PROPOSED → APPROVED` | **已闭环**：经 `T23_REVIEW` APPROVE |
| `PHASE3_ROUND12_T23_REVIEW_2026-12-12.md` | 复审 | **APPROVE**（文档修订层面）；三条硬红线守住 | **生效** |

## 4. 2026-12-06 工业级复审（1 份）

| 文件 | 性质 | 判定 | 当前状态 |
|---|---|---|---|
| `PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md` | 基线复审 | **CHANGES_REQUESTED**；F-3/F-4 Human 已裁定，F-1（P1）待修 | **已闭环**：F-1 由 `T15_DOC_REVISION` 修正并经 `T15_REVIEW` APPROVE；其 §10/§11 仍为 DEC-0013 依据 |

## 5. 已知瑕疵（读原文前必看）

这些是文档或台账里**已知不成立、已自我修正、或导航失真**的位置。原文按「证据不可改写」原则保留原样，以本表为准。

| # | 文档 · 位置 | 问题 | 以谁为准 |
|---|---|---|---|
| 1 | `P0_FACTCHECK` §3.3 | 判 `P0-FORECAST-001`「已修复」——**误判** | `T17_FORECAST_FIX` 开头「重要更正」段 |
| 2 | `POC2_REVIEW` §6 样本表 | `negRisk=false` ——**错误**，实测 `true` | 同文 §6.2 更正 + `P3-6` |
| 3 | `POC3_REVIEW` §6.1 第 3 条 | 原文「样本需改」与同日指令「不得改动任何字段」**自相矛盾**，系审计方错误 | 同节修正行「样本不改，由 04b 侧车承担」 |
| 4 | `E1_REVIEW` §P3-1 | 请求数计数错误（把 `headers` 按每样本 1 个数成 12） | 同文 §6「追补复审 `ea2485a`——并撤回本复审方 P3-1」 |
| 5 | `VERIFIED4_REVIEW` 环境段 | `cargo test --lib` 514 passed / **22 failed**，全部为需真实 PostgreSQL 的用例 | **非缺陷**（环境缺失所致）。这 22 项在真实 PG 环境下的现况，**本索引未核实**，需另取证据，不得默认「已随环境就绪自动解决」 |
| 6 | `BUG_TRACKER.md` 章节顺序（2026-12-14 核对） | 三处**排版位置**异常：`二-G`~`二-M` 共 7 个顶层章节位于 `## 六、下一步` 之后（L493 起）；`### 12. Batch C`（L1249）在 `### 11. Batch B`（L1287）之前；`### 40. T-20`（L2009）在 `### 48. T-22-R1`（L2002）之后。无重复、无跳号 | **导航问题，不涉及内容或判定**。引用时**以标题文字为准**，不以行号或相邻顺序推断；前两处为历史遗留，第三处由审计方 12-14 追加时置于文件尾部造成 |
| 7 | 审计方 2026-12-14 台账判断（`BUG_TRACKER.md` §二-H 注记） | 曾判 `OBS-FILL-01/02`「生产零接线」，**全称结论错误**：`grpc/service.rs:1299` 与 `startup_gate.rs:540` 均有生产调用。错因是核验命令带 `head -8`，命中被路径字典序截掉 | 以 `4e98a0a` 更正后的表行为准；**全称判断禁止基于 `head`/`tail`/分页等截断输出** |

## 6. 维护规则

1. **新增审计文档必须同批更新本索引**。索引不更新，就等于把「哪份还算数」的判断题重新丢回给读者。
2. 状态列变化须注明依据（commit 哈希或复审判定），不得只写「已更新」。
3. **本索引不改变任何原文**。发现原文错误时，只在 §5 登记 + 指明取代方，不回改原文。
4. 本索引不产生 `VERIFIED` / `CLOSED`，不改变 `LIVE = NO-GO`，不构成任何放行依据。
