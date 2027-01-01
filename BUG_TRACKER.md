# BUG_TRACKER.md — 现有 BUG 清单

**数据源**：GPT 修复进度清单（2026-08-26，16 项）＋ 8/25 第一版 P0 清单（14 项）＋ `docs/CODE_REVIEW_STANDARD.md` ＋ `MASTER_TASKS.md` ＋ **Round 05 完整源码审查与整改方案（2026-10-13）** ＋ **Round 05 独立终审裁决与 Round 06 双 AI 交叉核验清单（2026-10-14）** ＋ **最新登记条目「§49」（2026-12-18～12-27）与「§50」（2026-12-27）**（当前 HEAD `ad29436`，2026-12-27 文档对齐更新）
**状态口径**：按六态状态机，GPT 的「✅已修 / 基本完成」仅等于 `FIXED`（代码已改、未验证），须补三重证据（git diff + 测试 + 调用链）才 `VERIFIED`。

---

> **编号勘误（2026-12-27）**：`P0-RISK-003` 历史上同时指代**两个不同 Finding** ——「盘中平仓（SELL Fill）Realized PnL 缺失」（顶部条目，🔴 **OPEN**，**仍用 `P0-RISK-003`**）与「Gas 费保护被硬编码 `0` 绕过」（✅ **VERIFIED**，**现更正为 `P0-GAS-001`**，历史别名 `P0-RISK-003(Gas)`）。二者**同号不同义**；本勘误仅统一 Gas 条目编号，**不改动任何 Finding 的状态与级别**。

## 〇、当前总体裁决（2026-12-27 快照）

> 📌 **快照日期：2026-12-27**（基线 HEAD `0d4e75f`，分支 `feature/trading-database`；📌 2026-12-27 文档对齐：当前 HEAD 已推进至 `ad29436`，`0d4e75f..ad29436` = 6 commits 文档为主，唯一 `.rs` 改动为 `f13ce2c` 对 `polymarket-rust/polymarket-rust/src/grpc/service.rs` 的注释级 Finding ID 改名，无逻辑变更）。本块仅为**导航摘要**：**各 Finding 的权威状态以其条目正文为准**；本块与正文冲突时**以正文为准**。
> 🔴 **LIVE = NO-GO** ｜ 最新登记条目见「§49」（2026-12-18～12-27）与「§50」（2026-12-27）

| 阻塞类别 | 编号 | 状态 |
|---------|------|------|
| **P0 硬阻塞（新增）** | **P0-BUYNO-001** BUY_NO 概率/市价二次取反 + 限价错位 | ✅ **VERIFIED（2026-12-08，T-18 主体 + T-19 残留补齐 + 独立复审；Kelly 解析解精确命中、BUY_YES 黄金样本逐字节、四策略产出点全部换算）** |
| **P0 硬阻塞（新增）** | **P0-GAMMA-001** Gamma 字段 JSON 字符串解析失败 + 静默 Mock 回退 | ✅ **VERIFIED（2026-12-08，T-16 修复 + 独立复审；76 测试 + 7 项针对断言实测通过）** |
| **P0 硬阻塞（新增）** | **P0-FORECAST-001** 非降水指标返回物理量而非 [0,1] 概率 | ✅ **VERIFIED（2026-12-08，T-17 方案 D 修复 + 独立复审；属性断言独立复现全绿、概率语义数学抽查一致）** |
| P0 硬阻塞（延续） | **P0-RISK-001** 日亏熔断生产零调用 | 🔴 **PARTIAL — M1 进程内接线 IMPLEMENTED（2026-10-17）**；**跨重启持久化子项已解除 BLOCKED**（2026-12-10，MT-P3-04 判 FIXED，见 §46）；**生产结算源（UMA）仍 BLOCKED**（见二-F、§46） |
| P0 硬阻塞（延续） | **P0-RISK-002** 结算窗口未注册 + 未知即放行 | 🔴 OPEN（见二-F） |
| P0 硬阻塞（新登记） | **P0-RISK-003[Intraday]** 盘中平仓（SELL Fill）Realized PnL 缺失 | 🔴 OPEN（2026-10-17 新登记；先设计，**不混入 M1**）｜⚠️ 同号不同义：Gas 费硬编码绕过为 **`P0-GAS-001`**（✅ **VERIFIED**，2026-12-08），见顶部编号勘误 |
| P0 硬阻塞（新登记） | **P0-RISK-004** Settlement Poller Pre-settlement Bypasses PnL Risk Accounting | ✅ **VERIFIED（仅代码级预结算旁路，2026-12-08 独立判定）**；**生产结算源仍未接通（依赖 C 线 UMA + B 线 C2/C3），该部分仍 BLOCKED**（见二-F、§29、报告 `PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`） |
| P0 硬阻塞（R10 批次） | **P0-01[R10]** `AlreadyApplied` 未验证成交集合身份 | ✅ **VERIFIED（2026-12-10，独立复审；G1 前置「真实 PG 重跑 already_applied 3 项」已由 §42 闭合）**（见 §41/§42） |
| P0 硬阻塞（R10 批次） | **P0-02[R10]** Server 未证明接入 FillWal | ✅ **VERIFIED（2026-12-10，T-21 交付独立复审 APPROVE；G1 账务门代码侧阻断清除）**（见 §43/§44） |
| P0 硬阻塞（R10 批次） | **P0-03[R10]** 生产 `settlement_id` 来源未证明 | 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human；仍无生产事件源/样本）（历史表述：⛔ **BLOCKED**，2026-12-08 §29／§44 口径；已被 2026-12-27 Human 裁定取代；实质未变）（见 §44、§29） |
| P0 账务门（R10 批次） | **MT-P3-04** 启动恢复三项（fill_projection_recovery / runtime_pnl_recovery / settlement_recovery） | 🔧 **FIXED（2026-12-10，T-22 交付独立复审 APPROVE；三项 unavailable 归零；T-22-R1 NULL 口径扫尾 §48）**（见 §45/§46/§48） |
| P0（Round 07 审查） | **R7-REV-001** 同 token 不同 sid 并发竞争（无 DB 串行化、无并发测试） | 🔧 **FIXED_PENDING_REVIEW**（advisory lock + 唯一索引 + 3 个真实 PG 并发用例）（见 §15） |
| P0 治理（Round 07 审查） | **R7-REV-006** DACL 损坏 + 整改未入库 | ✅ **VERIFIED**（审计方 2026-11-26；4 文件终验一致，Round 06/07 已 commit）（见 §15） |
| P0 候选（Round 07b 审查） | **MT-P3-RV-001** Settlement COMMIT ambiguity 与恢复 | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30、`a692590` 首次入库；已被 2026-12-27 独立复审取代）（见二-K §1） |
| P0 候选（Round 07b 审查） | **MT-P3-RV-002** `FillLedger::record()` 原子幂等 | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30、`a692590` 首次入库；已被 2026-12-27 独立复审取代）（见二-K §1） |
| P0 候选（Round 07b 审查） | **MT-P3-RV-003** Preview / Commit 必须绑定相同成交快照 | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30、`a692590` 首次入库；已被 2026-12-27 独立复审取代）（见二-K §1） |
| P0 候选（Round 07b 审查） | **MT-P3-RV-004** 生产启动必须强制 PG 与完整账务恢复 | ⚠ **任务级整体不标 VERIFIED**：`SRV-001` 已单独 ✅ **VERIFIED（2026-12-27；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**；`SRV-002` 仍 OPEN，任务级整体待 SRV-002 口径裁定（原登记「门禁已实现；恢复链由 MT-P3-04（`b631f1c`）交付；RV-004 本身无独立复审」，已被 2026-12-27 独立复审取代）（见二-K §1） |
| P0/P1 候选（Round 06 登记） | **OBS-FILL-01** Fill 事实持久化 | 🟡 **FIXED_PENDING_REVIEW（2026-12-14 实证；WAL↔PG 12 字段通过；交易所对账 provider 仍为桩、未验证）**（见二-H §3） |
| P0/P1 候选（Round 06 登记） | **OBS-FILL-02** 启动恢复 / 冷启动重建 | 🟡 **FIXED_PENDING_REVIEW（WAL↔PG 双向完整性通过；交易所对账未验证）**（见二-H §3） |
| P1 候选（Round 06 登记） | **OBS-FILL-03** 成交摄取完整性（分页 / 包装 / 500 条边界） | 🔧 **FIXED（代码级；待独立验证；禁止仅凭 WireMock 关闭）**（见二-H §3） |
| P1 候选（Round 06 登记） | **OBS-FILL-04** 费用口径（成交 fee 固定 0、`feeRateBps` 未使用） | ⬜ **TODO（候选；费用来源待验证）**（见二-H §3） |
| P0/P1 候选（Round 06 登记） | **OBS-FILL-05** 结算错误传播（`apply_settlement` 无错误返回） | 🔧 **FIXED（代码级；待独立验证；RV-001 / RV-005 残留缺陷 → 不得关闭）**（见二-H §3、二-K §4） |
| P0/P1 候选（Round 06 登记） | **OBS-FILL-06** 订单方向权威源 | 🔧 **FIXED（代码级；待独立验证）**（见二-H §3） |
| P0 阻塞（既有） | **OBS-FILL-07** `SettlementEvent` 缺生产级 `settlement_id` | ⛔ **未解决 / 阻塞**（POC-3 前禁止硬编码或未经验证派生；＝ `P0-03[R10]`）（见二-H §3、二-J §9） | 📌 关联说明（2026-12-27）：`P0-03[R10]` 经 Human 裁定已改为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human）；`OBS-FILL-07` 自身「未解决 / 阻塞」状态未获裁定，维持原状，二者措辞差异待 Human 另行裁决。
| P1 开放 | P1-RISK-UNIT-001（＝B3）风险单位不一致 | 🟠 不能关闭（R6-G1，须 proto 变更授权） |
| P1 开放（新增） | **P1-RISK-015** 撤单后迟到成交 → 预留二次释放 + 终态倒退 | 🟠 **PARTIAL**（2026-12-24：NEX-004 终态倒退子项经 WorkBuddy 独立 review + Human 接受并合入 `3b1131a`，✅ **VERIFIED**（不标 CLOSED）；2026-12-25：NEX-003 pending/reserved 守恒实现（提交链 `7cb1bf4` → `2a047f5` → `bdd29a4` → `d3a0e75` → `c23383e`，末提交 `c23383e` 为 D6-B FAILED 审计回放/幂等修复）经独立 review 接受并完成 D1-A～D9-A follow-up + follow-up review APPROVE WITH COMMENTS（major 审计回放项已由 `c23383e` 修复）；非实施者 2026-12-25 独立门禁：Rust `cargo check` exit 0、`cargo test` 704 passed / 0 failed / 1 ignored（lib 655 + server 14 + p0_production_validation 34 + doctest 1）、`pytest -q --ignore=db/tests` 163 passed、`pytest -q db/tests/test_migration_checksums.py` 1 passed（16/16 LF 哈希）；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql`/`initdb.exe` 路径 CRLF/换行 setup 报错（环境项，不声称通过）；Human 接受 review 并授权合入，主分支 `feature/trading-database` 已 `fc9c611..3e8bbfb` fast-forward 合入（6 commits；本状态文档提交在其后）；预留二次释放子项记 🟢 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED` 保留）；**`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`、未 CLOSED**；总体保持 PARTIAL，`LIVE = NO-GO` 不变，见 §49） |
| P1 开放（新增） | **P1-CONSIST-016** 已成交 in-doubt 永久锁死 TradingGate + 指纹时间戳过严 + cursor 未编码 | 🟠 OPEN（R6-G3） |
| P1 开放 | P1-010（＝B4）响应路径非原子 R-M-W | 🟠 **PARTIAL**（二-F §0、§三：非原子属实，「成交事件被覆盖」机制不可达，存在可达隐患）｜⚠️ 同号不同义：另有 09-10 批次 `P1-010`（Order Dedup claim 占位失败清理，已实现，见「三、P1 清单」） |
| P1 延期 | P1-009（＝B2）跨重启 in-doubt 空转 | ⏸️ PARTIAL（DCR-001 方案 A 已批准延期） |
| P1 实盘阻断（Round 07 审查） | **R7-REV-002** `feeRateBps` 已解析但被丢弃，`fee=0` 硬编码 | ⛔ **BLOCKED**（补强证据）（见 §15） |
| P1 实盘阻断（Round 07 审查） | **R7-REV-007** 交易所完整性对账未接线 | 🔴 **OPEN / IN_PROGRESS**（见 §15） |
| P1（Round 07 审查） | **R7-REV-003** WAL append/fsync 失败仅内存 Halt | 🔧 **FIXED_PENDING_REVIEW**（durable Halt + `MemoryOnly` → 生命周期层 fatal 退出 + sidecar；6 项验收）（见 §15） |
| P1（Round 07 审查） | **R7-REV-004** 轮转覆盖未投影归档；安全清理零调用 | 🔧 **FIXED_PENDING_REVIEW**（饱和 fail-closed + 用例；自动清理仍待投影水位）（见 §15） |
| P1（Round 07 审查） | **R7-REV-011** 成交摄取挂在 `MARKET_EVENTS_ENABLED` 之后 | 🔴 **OPEN**（见 §15） |
| P1 / 待验证（Round 07 审查） | **R7-REV-012** FillProjection `format!("{v:.6}")` 精度风险 | 🔧 **FIXED_PENDING_REVIEW**（`num()` → `quantize`；8 类测试）（见 §15） |
| P1 生产阻断（Round 10 采样审查） | **T12-07** `state_sync.rs` 仍调 v1 `/positions` → 410 Gone | 🔴 **OPEN（P1，CONFIRMED）**；v1 已退役，生产对账现会 410 失败（见 §16/§17/§19） |
| P1 实盘阻断（Round 10 采样审查） | **T12-08** 负风险市场 `v2/resolutions.price` 非赢家源（UMA 索引编码） | 🔴 **OPEN（P1）**；赢家只认 CLOB `winner` / v2 `final_price`（见 §16/§17） |
| P1 候选（Round 10 采样审查） | **T12-10** Positions 完整性 | 🟠 **PROPOSED（P1 候选，情况 B）**；维持 PROPOSED，不升级（见 §17.3/§19.3） |
| P1 上游数据链路 | **P1-GAMMA-002** 天气标签参数失效（`tag`/`tag_slug` 非天气标签） | 🟢 **VERIFIED（2026-12-25，独立复审 APPROVE WITH COMMENTS + 独立门禁 + Human 接受；不标 CLOSED）**（见 §49） |
| P1 认证口径（候选） | **P1-AUTH-QUERY-001** `?query` 拼入 L2 HMAC `request_path` | 🟠 **OPEN / 生产影响未验证**（2026-12-25 静态定位已确认本地签名口径与官方 SDK 不一致；服务端是否兼容未实测，裁定前不改认证代码）（见 §49） |
| P1 策略管线 | **P1-PIPELINE-001** registry 模式「未匹配城市」占位快照分支必现 `NameError` | 🟢 **VERIFIED（2026-12-27，非实施者判定 + Human 独立复核；不标 CLOSED）**（见 §50） |
| 环境阻塞 | R5-009 Docker 健康检查 | ⛔ BLOCKED（无 Docker Runtime Evidence） |

**✅ Round 05 正式晋升 `VERIFIED`（9 项，🔒 禁止回退）**：R5-001+A7、R5-002+A8、R5-003、R5-004、R5-007/R5-008、A2(P1-007)、A4(P1-012)、A5(P1-013)、A6(P1-014)。详见「二-G」§1。

**测试门禁现状**（取自主分支最近一次独立门禁记录 §49（2026-12-25）/ §50（2026-12-27），本快照未复跑）：Rust `cargo check` exit 0；`cargo test --target x86_64-pc-windows-msvc` **704 passed / 0 failed / 1 ignored**（lib 655 + server 14 + p0_production_validation 34 + doctest 1；非实施者独立门禁）；Python `pytest -q --ignore=db/tests` **173 passed / 0 failed**（§50 实施者自测口径，该条记「未独立复跑」）；`pytest -q db/tests/test_migration_checksums.py` **1 passed**（16/16 LF 哈希）；**全量 `pytest -q` 不声称通过**——本地 `db/tests` 的 `testing.postgresql` / `initdb.exe` 路径 CRLF/换行 setup 报错（环境项）；`cargo fmt --check` / `clippy -D warnings` 为**预存基线失败**，**禁止声称 PASS**（二-F §六，本快照未复跑）；Docker 未实机验证（R5-009 仍 BLOCKED）。

**详见章节**：**最新登记条目＝「§49」**（NEX-P0 排查 / allowance 预检 / 订单终态修复断点，2026-12-18～12-27）**与「§50」**（P1-PIPELINE-001 registry「未匹配城市」占位快照分支 `NameError`，2026-12-27）；「二-M」＝Round 08：六文件源码审查 Bugtracker（11-07）；「二-L」＝Round 07b：四文件静态审查 Findings 明细（10-30）；「二-K」＝Round 07：Phase 3 四文件代码审查汇总（10-30）；「二-J」＝Round 06 追加审查：MT-P3-02 登记与 MT-P3-03 验收要求（10-23）；「二-H」＝Round 06 追加审查：Fill 事实源 / D1 持久化 / 启动恢复（10-21）；「二-G」＝Round 05 独立终审裁决 + Round 06 双 AI 交叉核验清单（10-14）；「二-F」＝Round 05 完整源码审查与整改方案（10-13）。

---

## 一、总览

| 级别 | 数量 | GPT 状态分布 | 按标准的状态映射 |
|------|------|-------------|-----------------|
| P0 | 7+9 | 6 已修 + 1 基本完成 + 9 新发现 | **7 项 VERIFIED（09-09）+ 9 项实盘阻塞待修（09-13 GPT×Gemini 综合）**；**10-13 复查 2 项 P0 仍开放（P0-RISK-001/002）**；**10-14 Round 06 新增 3 项 P0（P0-BUYNO-001 / P0-GAMMA-001 / P0-FORECAST-001）** |
| P1 | 10+25 | 4 待修 + 5 待验证 + 1 遗留 + 25 新发现 | **10 项完成（09-10）+ 25 项待修（09-13 综合）**；**10-13 复查：P1-RISK-UNIT-001 / P1-010 仍开放，P1-009 部分闭环延期**；**10-14 Round 06 新增 2 项（P1-RISK-015 / P1-CONSIST-016）** |
| **合计** | **17+48** | | |

> **注（2026-10-21，Round 06 追加审查；2026-12-27 状态对齐）**：新增 **6 项候选 Finding**（`OBS-FILL-01 ~ OBS-FILL-06`，见「二-H」）。级别尚未定级（P0 候选 4 项 / P1 候选 2 项），**未计入**上表历史数量；**当前状态以「二-H」§3 候选表为准**（不再适用笼统的「未施工、未验证」表述）：`OBS-FILL-01` / `OBS-FILL-02` = 🟡 **FIXED_PENDING_REVIEW**（2026-12-14 实证）、`OBS-FILL-03` / `OBS-FILL-05` / `OBS-FILL-06` = 🔧 **FIXED（代码级；待独立验证）**、`OBS-FILL-04` = ⬜ **TODO（候选；费用来源待验证）**；以上各项**均未达 `VERIFIED`**，不得计入已验证，`OBS-FILL-04` 仍未施工。另有既有阻塞 **`OBS-FILL-07`**（`SettlementEvent` 缺生产级 `settlement_id`）＝ ⛔ **未解决 / 阻塞**（见二-H §3、二-J §9）。


**验证进展**：
- `VERIFIED`：旧 P0-07/P0-11（TradingGate）+ P0-003（RiskEngine 超仓）+ P0-004（Order Dedup 并发）+ P0-007（full_reconcile 启动）+ P0-001（FastExecutor 初始化，09-08）+ P0-005（StateSync L2 认证）+ P0-006（StateSync JSON Decode）+ **P0-002（Docker Secret，09-09）**
- **P0 全部 7 项 VERIFIED（09-09）**
- **P1-001~010 全部完成**：P1-001~009（09-07）+ P1-010 claim 占位失败清理（09-10）

---

## 二、P0 清单（7 项）

| 新编号 | 问题 | GPT 状态 | 标准映射 | 对应旧清单 | 需补证据 |
|--------|------|---------|---------|-----------|---------|
| P0-001 | FastExecutor 初始化 | ✅ 已修 | **VERIFIED** | P0-01（对应） | 调用链逐层验证 + 4 个离线 mock 测试全绿 |
| P0-002 | Docker Secret | ✅ 已修 | **VERIFIED** | P0-02 | `load_wallet_password()` 优先读 secret 文件回退 env + 4 个测试全绿 |
| P0-003 | RiskEngine pre-check | ✅ 已修 | **VERIFIED** | P0-03（对应） | 超仓拒单测试已有 + 集成测试补 3 个 |
| P0-004 | Order Dedup | ✅ 已修 | **VERIFIED** | P0-05（对应） | 并发穿透已修复（原子 claim）+ 并发测试转绿 |
| P0-005 | StateSync API Key | ✅ 已修 | **VERIFIED** | 对应 08-24/25 的 L2 认证 401 修复 | create_l2_headers→HMAC 调用链 + 官方测试向量通过 |
| P0-006 | StateSync JSON Decode | ✅ 已修 | **VERIFIED** | 对应 08-25 PaginatedResponse 修复 | PaginatedResponse 双格式解析 + 6 个测试全绿 |
| P0-007 | StateSync reconciliation | ✅ 基本完成 | **VERIFIED** | P0-09 + 旧 P0-10 | full_reconcile 启动测试已补（reconcile_complete） |

**✅ P0-007 代码 + 测试已闭环**（08-26）：
1. `full_reconcile()` 已接入启动流程（`server.rs:138-141`）；
2. 对账结果驱动 TradingGate：`in_sync` 才切 `Ready`，否则保持 `Reconciling`；
3. 决策逻辑抽为 `TradingGate::reconcile_complete()`，补 4 个单测 + 5 个集成测试全过。

**✅ P0-001 代码 + 测试已闭环**（09-08）：
1. 调用链逐层核对：`server.rs:110/112/139` → `FastExecutor::new()` → `init_api_key()`(executor.rs:292) → `create_or_derive_api_key()`(client.rs:205) → `set_api_creds()`(client.rs:87) → `prewarm_domains()`(signing_cache.rs:131) → `warmup()`(http_fast.rs:127) → `hot.prewarm()`(hot_wallet.rs:135) → `set_fast_executor()`(service.rs:309)，全部落点真实；
2. FAIL-CLOSED：`new()`/`init_api_key()`/`health_check()` 任一失败 → `halt` + `return Err`，进程在 `serve()` 前退出；下单入口 `place_order` 首行 `ensure_ready()` 兜底；
3. 补 4 个离线 mock 测试（`tests/p0_production_validation/fast_executor_init.rs`，wiremock）：400→derive 回退 / 500 传播 / 成功四步预热顺序 / 失败不预热。全绿。

**✅ P0-005 代码 + 测试已闭环**（09-09）：
1. 调用链：`state_sync.rs:337 create_l2_headers` → `auth.rs:62 build_poly_hmac_signature` → `hmac_sig.rs:21` HMAC-SHA256（secret 用 `URL_SAFE` 带 padding 解码，输出同样带 padding）；
2. 官方测试向量对齐：`test_hmac_matches_official_vector`（secret=`AAA…A=`，签名=`4gJVbox-R6XlDK4nlaicig0_ANVL1qdcahiL8CXfXLM=`）通过，`cargo test hmac` 2/2 绿。

**✅ P0-006 代码 + 测试已闭环**（09-09）：
1. 调用链：`state_sync.rs:307/358` 先按 `PaginatedResponse` 包装对象解析，失败兜底顶层数组，保留 body 前 200 字符便于诊断；
2. 6 个双格式解析测试（`state_sync.rs` tests 内 `test_paginated_*`）全绿，`cargo test state_sync` 15/15。

**✅ P0-002 代码 + 测试已闭环**（09-09，Human 授权后修复）：
1. 根因：`docker-compose.yml:81` 设 `WALLET_PASSWORD_FILE=/run/secrets/wallet_password`，但原 `server.rs:42` 只读 `WALLET_PASSWORD`，Docker 部署密码恒空 → fail-closed 起不来；
2. 修复：`server.rs` 新增 `load_wallet_password()` —— 优先读 `WALLET_PASSWORD_FILE` 文件并 trim，未配置/读失败回退 `WALLET_PASSWORD`，两者空返回空串（上层 `!password.is_empty()` 保持 fail-closed）；
3. 测试：抽纯函数 `resolve_password(file_content, env_password)`，补 4 个测试（文件优先/回退 env/空白文件回退/双空 fail-closed）全绿；
4. `MASTER_TASKS.md` P0-02 已把 `server.rs` 加入 Allowed Files。

---

## 二-B、P0 实盘阻塞清单（09-13 GPT × Gemini 综合，待修 9 项）

> 来源：GPT `POLYMARKET_WEATHER_FINAL_CODE_AUDIT.md` + Gemini《代码审查修改建议汇总》。综合见 `docs/audit_synthesis_2026-09-13.md`。

| 编号 | 问题 | 来源 | 状态 | 修复阶段 |
|------|------|------|------|---------|
| P0-013 | Trade 归属 attribution（taker_order_id ≠ 用户订单） | GPT | 🔧 FIXED（09-13） | 阶段一 |
| P0-014 | MarketEventPoller → ExecutionService 未接线 | GPT | 🔧 FIXED（09-13，默认关，`MARKET_EVENTS_ENABLED=1` 启用） | 阶段一 |
| P0-015 | Fill 幂等 / 双路重复记账 | GPT | ✅ **VERIFIED（09-16）**：`on_market_trade` 是唯一调用 `RiskEngine::on_fill` 的路径；`claim_trade` 位于其之前，单写锁内 check+insert 原子，并发下仅首个返回 `true`；未发现绕过 `claim_trade` 的第二条路径；`FillLedger::record` 已用 trade_id 为 key（P1-029）。**正常非空 trade_id 不会二次入账**。残余边界风险见 **P1-035** | 阶段一 |
| P0-007B | full_reconcile 只有检测、没有恢复 | GPT | 🔧 FIXED（09-13：`full_reconcile_with_recovery` + `build_recovery_plan` + `apply_recovery` + `sync_position`） | 阶段三 |
| P0-008 | Risk check-and-reserve 非原子 | GPT | 🔧 FIXED（09-13：`check_and_reserve` 原子预留 + `release_reserve` 回退 + `on_fill` 冲抵预留） | 阶段二 |
| P0-009 | Risk 输入校验 NaN/Inf/负值 | GPT | 🔧 FIXED（09-13：notional/qty NaN/Inf/负值全拒 + `RiskConfig::validate` fail-fast） | 阶段二 |
| P0-010 | Nonce 并发分配 | GPT + Gemini | 🔧 FIXED（09-13：`next_local` AtomicU64 原子递增游标 + 并发测试） | 阶段二 |
| P0-011 | Nonce 确认语义 | GPT | 🔧 FIXED（09-13：`NonceState` 状态机 Allocated/Pending，分配游标与确认解耦） | 阶段二 |
| P0-012 | Mempool capacity TOCTOU | GPT | 🔧 FIXED（09-13：`try_submit` 原子 check+reserve + 并发测试） | 阶段二 |
| P0-016 | OrderStore 键错配：恢复/成交路径用 exchange_order_id 查 client_order_id 键的 store，静默失效 | 旺财验收发现（09-13） | 🔧 FIXED（09-13：新增 `get_by_exchange_order_id` + 修 `on_market_trade`/`apply_recovery` 2 处 + 3 测试） | 阶段三后 |
| P0-017 | market_events JSON 入口「错误变 0」：`parse_f64`/`parse_timestamp` 静默把非法数据转 0.0/0，绕过 P0-009 数值安全；`attribute_order` 可返回空 order_id | 伯森先生点名（09-15，P0-009 数值安全的入口层延伸） | 🔧 FIXED（09-15：`parse_f64`/`parse_timestamp` 改 `Result` + `is_finite` 守卫，`attribute_order` 空 order_id 拦截，`poll_trades` 任一解析失败 warn+continue 跳过整条 TradeEvent，+5 测试） | 阶段三后 |
| P0-018 | RiskEngine 超仓拒单集成测试缺失（审核 P0-003：只读 `pre_check` 已测，但原子 `check_and_reserve` 拒单后 reserve 不泄漏未锁定；place_order 拒单未验证「不调 FastExecutor/不产生有效订单」） | 外部审核（09-15） | 🔧 FIXED（09-15：`check_and_reserve` 超仓/全局超限 reserve 不泄漏 2 测试 + service 层 `test_place_order_over_limit_rejected_before_executor` 验证风控拦截先于 FastExecutor） | 阶段三后 |
| P0-019 | StateSync 启动 reconciliation 集成测试缺失（审核 P0-007：正常同步→Ready / critical diff→不 Ready / unresolved→fail-closed 三场景无端到端接线测试） | 外部审核（09-15） | 🔧 FIXED（09-15：新增 `tests/p0_production_validation/state_sync_startup.rs`，wiremock mock CLOB 三端点复现 server.rs 启动对账决策链，3 场景全绿） | 阶段三后 |

### ✅ P0-015 Fill Idempotency / Double Accounting — VERIFIED（09-16）

**验证结果**（伯森先生复核，三重证据：git diff + 测试 + 调用链）：

1. `ExecutionServiceImpl::on_market_trade()` 是全仓**唯一**调用 `RiskEngine::on_fill()` 的路径，不存在第二条入账入口。
2. `FillLedger::claim_trade()` 位于 `RiskEngine::on_fill()` **之前**（service.rs:358 vs 367）。
3. `claim_trade()` 使用 `RwLock<HashSet>` 的**写锁**，在同一临界区内完成 check + insert（`seen.insert()` 返回语义），无 TOCTOU。
4. 相同 `trade_id` 在并发情况下**只有第一个调用能获得 `true`**；后续重复事件在进入 `RiskEngine::on_fill()` 前直接 `return`。
5. 未发现绕过 `claim_trade()` 直接调用 `RiskEngine::on_fill()` 的第二条路径。
6. `FillLedger::record()` 使用 `trade_id` 作为正常成交记录的唯一 key，不再以 `order_id` 覆盖不同 partial fills（P1-029 双索引）。
7. `claim_trade` → `on_fill` 之间**无 `.await` 让渡点**（`on_fill` 为同步函数），不存在并发窗口。

→ **结论：正常非空 `trade_id` 成交事件不会发生二次 RiskEngine 入账。**

**残余边界风险**（已单列 **P1-035**）：
`claim_trade("")` 当前返回 `true`，空 `trade_id` 不具备幂等保护。该问题是否构成 P0，取决于上游 `TradeEvent` 是否能够产生空 `trade_id`：
- 若交易所 API 的有效成交事件保证存在非空 trade ID → 属防御性校验问题；
- 若 API 异常响应可能产生空 ID → 应在 `poll_trades()` 入口 fail-closed，禁止空 `trade_id` 进入 `on_market_trade()`。

**旺财查证结论（09-16）**：上游**代码层面允许**空 trade_id 产生——`TradeApiResponse.id`（market_events.rs:121）与 `RemoteTrade.id`（state_sync.rs:61）均带 `#[serde(default)]`，API 缺字段时得到 `""` 且**反序列化不失败**；且 poller 层去重对空 id 双重失效（market_events.rs:286 不去重、360 不记录）。详见 P1-035。

> 📌 **机制口径校正（2026-12-27，只读核对；不改动 P0-015 的 VERIFIED 状态与级别）**：本节（09-16 VERIFIED）描述的实现路径已被后续提交取代，**结论「正常非空 `trade_id` 不会二次入账」仍成立**：
> - `FillLedger::claim_trade` 已于 `a692590`（2026-11-26）移除；当前幂等由 `FillLedger::record` / `record_matched` / `confirm` / `fail`（`polymarket-rust/polymarket-rust/src/fast/fill_records.rs:662/673/715/753`）与 `fast/trade_lifecycle.rs` 三态账本承担。
> - `RiskEngine::on_fill` 的**生产调用点**已于 NEX-003 `7cb1bf4` 移除；当前生产入账路径为 `on_market_trade` 三态分流 → `RiskEngine::on_trade_matched` / `on_trade_confirmed` / `on_trade_failed`（`fast/risk_engine.rs:981/1073/1168`；调用点 `grpc/service.rs:756/1717/1771/1849/1906/1990/2071/2116`）。`RiskEngine::on_fill` 仍定义于 `fast/risk_engine.rs:2155`，生产零调用（`#[cfg(test)]` 模块起于 `:2310`，其调用全在单测内）。
> - 上文「残余边界风险 P1-035：`claim_trade("")` 当前返回 `true`，空 `trade_id` 不具备幂等保护」**已不成立**：空 `trade_id` 现被 fail-closed 拒绝（`fast/fill_identity.rs:131`、`grpc/service.rs:1614/2184/5971`、`fast/fill_records.rs:521/544/754/1204`、`fast/fill_wal.rs:53/730`、`fast/market_events.rs:413`、`fast/state_sync.rs:602`、`fast/trade_lifecycle.rs:225`、`fast/risk_engine.rs:1173`；路径相对 `polymarket-rust/polymarket-rust/src/`）。
> - 本注记仅校正机制口径；**P1-035 的状态与级别不在本注记内改判**，以其条目正文与 Human 裁定为准。

**阶段一（已完成 09-13）**：P0-013 → P0-014 → P0-015（Trade 一致性链）。
**阶段二（已完成 09-13）**：P0-008（check-and-reserve 原子）+ P0-009（输入校验）+ P0-010/011（Nonce 并发分配 + 状态机）+ P0-012（Mempool capacity TOCTOU）。
**阶段三（已完成 09-13）**：P0-007B（full_reconcile 自动恢复）。

> ✅ **P0 实盘阻塞 9 项全部 FIXED（09-13）**，待三重证据（git diff + 测试 + 调用链）VERIFIED。
> ➕ **P0-016（09-13 验收新增）**：OrderStore 以 client_order_id 为键，但 `apply_recovery`/`on_market_trade` 用 exchange_order_id 查 store，恢复/成交对 OrderStore 更新静默失效。已 FIXED（新增 `get_by_exchange_order_id` + 修 2 处调用 + 3 测试），全绿 303 passed。
> 🔗 **审核编号映射（09-15 对齐）**：外部审核文件 `Polymarket_P0_P1_Current_Audit.md` 的 `P0-003`（超仓拒绝测试）＝本表 **P0-018**；审核 `P0-007`（startup reconciliation 集成测试）＝本表 **P0-019**；审核 `P0-004/P0-008/P0-015/P0-016` 与本表同编号一一对应。P1 编号见「三-B」。

---

## 二-C、Round 04 独立共识确认的 P0（09-17）

> 来源：`audits/round_04/audit_opencode_round_04.md` + 独立共识审查（`audits/round_04/CONSENSUS_ROUND_04.md`）。
> 状态口径：**CONFIRMED / P0**；已授权进入 `MASTER_TASKS.md` 对应任务组（`Status: TODO`）。总体 **LIVE = NO-GO**。

| 编号 | 问题 | 共识 | 任务组 |
|------|------|------|--------|
| P0-RISK-001 | 日亏熔断从未触发（`post_check` 生产零调用） | CONFIRMED / P0 | G1 |
| P0-RISK-002 | 结算窗口（2h 禁开 Buy）未接线，且未知即放行 | CONFIRMED / P0 | G1 |
| P0-GAS-001 | Gas 费保护被硬编码 `0` 绕过（历史别名 P0-RISK-003(Gas)，与顶部 SELL PnL 条目同号不同义） | CONFIRMED / P0 → ✅ **VERIFIED（09-17 修复，2026-12-08 独立判定；9 gas 测试实测通过）** | G1 |
| P0-EXEC-004 | 实时成交链不生效（`/data/trades` 无 L2 认证 + token 列表恒空 + 错误吞没） | CONFIRMED / P0 → ✅ **VERIFIED（09-17 修复，2026-12-08 独立判定；31 market_events 测试实测通过）** | G2 |
| P0-EXEC-005 | Maker 成交未按 `trader_side`/`maker_orders` 归属本方方向 | CONFIRMED / P0 → ✅ **VERIFIED（09-17 修复，2026-12-08 独立判定；maker/taker 方向测试通过）** | G3 |

> **2026-12-08 独立验证**：P0-GAS-001 / P0-EXEC-004 / P0-EXEC-005 / P0-RISK-004（仅代码级旁路）四项判 `VERIFIED`。详见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`。
> ⚠️ 环境限制：本机 `cargo test --lib` = 514 passed / **22 failed（全部「需要真实 PostgreSQL」环境性失败，已逐项验根因）** / 1 ignored；判定不依赖这 22 项，G1 账务门 PG 验证须在有真实 PG 环境执行。

> 独立审查方另确认：P1-035 维持 `FIXED / Verification Pending`，不得由实施者自证 VERIFIED。
>
> **Round 04 P1 实施登记（G4，09-17）**：`P1-RISK-006`（取消不释放预留）🔧 FIXED（G4，待 VERIFIED）；`P1-RISK-007`（后台不重建 open 预留）🔧 FIXED（G4，待 VERIFIED）；`P1-RISK-008`（成交价优于限价的预留残余）⬜→ 已由 Round 05 B1 覆盖（09-17 时需设计授权；2026-10-04 设计 B1 冻结、`ee839be` 实施 FIXED，待 VERIFIED）；`P1-EXEC-009`（未知结果订单被对账输入集排除）⬜→ 已由 Round 05 B2 覆盖（设计 B2 冻结 + DCR-001 方案 A 2026-10-04 批准，2026-10-07 实施 FIXED，待 VERIFIED）。

---

## 二-D、Round 05 P0 — R5-001 Sell 分支修正（09-18）

| 编号 | 问题 | 状态 | 关键点 |
|------|------|------|--------|
| R5-001（Sell 分支） | `check_and_reserve` 在引入 `already_reserved` 后对 **Sell 也传 `true`**（Buy 才预留）→ `future_total` 漏算 Sell 本单 notional，集中度门禁/比率被低估，与 `pre_check` 口径不一致 | ✅ **CONFIRMED**（09-18 独立审查） | `risk_engine.rs`：`already_reserved = matches!(side, Side::Buy)`。测试重做（只因 concentration 失败）：`test_sell_concentration_rejected_without_position_limit_breach`（Position/Global PASS + 集中度 FAIL，断言错误含「集中度限制」）、`test_sell_concentration_failure_does_not_release_existing_reserve`；mutation（改回 `true`）两测试必 FAILED。Rust `338 + 4 + 18 + 1` 全绿。⚠️ **Global `fmt --check`/`clippy -D warnings` = PRE-EXISTING BASELINE FAILURE**（非本项引入）；**R5-001 授权文件 `risk_engine.rs` = clean**；**不得声称 `clippy -D warnings` PASS** |

---

## 二-E、Round 05 P1 独立二审登记（2026-10-04，commit `7c75285`）

> 编号沿用 `round 5.md`（P1-006~014）；与既有「三、P1 清单」的 P1-006~010（09-10 批次）**同号不同义**，此处按 Round05 文档口径记录。
> 实施者仅登记 **FIXED / WAITING_AUTHORIZATION / BLOCKED**；**不写 VERIFIED/CLOSED**。
>
> **进度注记（2026-10-07）**：A1–A8 🔧 FIXED（commit `7c75285`）；B1 🔧 FIXED（commit `ee839be`，8 测试 + mutation 7 FAILED）；**B2 🔧 FIXED（2026-10-07，15 测试 + mutation 2×3 FAILED，durable-restart DEFERRED per DCR-001 方案 A，尚未提交）**；B3（P1-RISK-UNIT-001，最高优先）、B4、B5 ⛔ WAITING_AUTHORIZATION（B3 须先确认 proto `RiskState` 配置字段变更）；C1 BLOCKED（无 Docker）。全部 FIXED 项均待独立方三重证据 → VERIFIED，实施者不自证。

| 编号(round5) | 问题 | 状态 | 关键点 |
|---|---|---|---|
| P1-006 | Cancel 未释放 reserve / OrderStore 未同步 | 🔧 FIXED | `settle_cancel` 先活动态→Cancelled 成功再释放；client/exchange 两路径；`limit_price≤0` fail-closed；5 测试+mutation |
| P1-007 | Reconcile 未重建 open-order reserve | 🔧 FIXED（集成测试待 Docker） | 启动+后台重建失败**强制 fail-closed 不进入 READY**；`bin/server.rs` |
| P1-008 | on_fill 用 filled notional 抵扣 limit×qty reserve | 🔧 FIXED | 订单级释放按 `limit_price×增量`；成交暴露按执行价；身份/限价未知**保守持有**待对账；8 测试+mutation 7 FAILED（`fast/risk_engine.rs`、`grpc/service.rs`） |
| P1-009 | Unknown Result=Received 被 reconcile 排除 | 🔧 FIXED | `in_doubt_orders()`（Received 且无 exchange id）+ `resolve_in_doubt_orders` 唯一匹配（clientOrderId→唯一 fingerprint，互惠唯一，≥2 即 ambiguous 绝不自动挑）→ `bind_remote_order` Received→Submitted（幂等）；unresolved 保守持有预留、无 TTL 释放路径；`gate_after_reconcile` unresolved→非 READY；15 测试+mutation 2×3 FAILED（`fast/order_state.rs`、`fast/state_sync.rs`、`grpc/service.rs`、`bin/server.rs`；durable-restart DEFERRED per DCR-001 方案 A） |
| P1-010 | Snapshot absolute overwrite + event dual-write | ⛔ WAITING_AUTHORIZATION | 设计 B4 |
| P1-011 | Pagination 未处理 next_cursor | 🔧 FIXED | 三路径游标循环（推进/去重/页数上限/中间页错误）；5 测试 |
| P1-012 | parse_json_f64 invalid/missing→0.0 | 🔧 FIXED | 改 `Result`；非法恢复成交→`unresolved`；3 测试 |
| P1-013 | HMAC decode fallback raw ASCII | 🔧 FIXED | 删 fallback；空/非法 secret fail-closed；2 测试 |
| P1-014 | Global capacity 用 orders.len() | 🔧 FIXED | active-only 计数；terminal 释放容量；3 测试+mutation |
| P1-RISK-UNIT-001 | Python RiskGate shares/USDC 混淆 + 双权威 | ⛔ WAITING_AUTHORIZATION | 设计 B3（最高优先）；已从 R5-002 **剥离**（E4） |

> 基线→新：见 commit `7c75285`。

> 📌 **P1-009 状态口径（2026-12-27 文档对齐；不改动任何状态）**：上表 `P1-009` 行的 `🔧 FIXED` 仅指已实现子项（`in_doubt_orders()` / `resolve_in_doubt_orders` 唯一匹配 / `bind_remote_order` Received→Submitted 幂等）；Finding 整体状态以顶部汇总表与 §二-F 的 `PARTIAL` 为准（未闭环部分为 DCR-001 方案 A 已批准延期）。

---

## 二-F、Round 05 完整源码审查与整改方案（2026-10-13）

> **来源**：外部独立审查《Polymarket Weather Trading Bot — Round 05 完整源码审查与整改方案》
> **审查日期**：2026-10-13 ｜ **基线 commit**：`99a89f84caa4643779607a0fd13531a8e689c6d6`（＝当前 HEAD）
> **总体裁决**：🔴 **LIVE = NO-GO**
> **编号口径**：保留现有 Finding ID，不因重新审查而重复创建同一问题。本节的 P0-RISK-001/002、P1-RISK-UNIT-001、P1-010、P1-009/B2、B1/P1-008、B5/R5-005、R5-009 均为既有 Finding 的**再确认或状态更新**；R5-001~R5-009 为 Round 05 整改批次编号。

### 0. 审查结论摘要

| 编号 | 问题 | 严重度 | 本次裁决 | BUG_TRACKER 既有编号 |
|------|------|--------|---------|---------------------|
| P0-RISK-001 | 日亏熔断从未触发（`post_check` 生产零调用） | 🔴 P0 | **CONFIRMED（仍开放）→ M1 进程内接线 IMPLEMENTED（2026-10-17，PARTIAL；生产源 + 持久化 BLOCKED）** | 同左（二-C，G1） |
| P0-RISK-002 | 结算窗口保护未在生产注册（2h 禁开 Buy 未接线，未知即放行） | 🔴 P0 | **CONFIRMED（仍开放）** | 同左（二-C，G1） |
| P1-RISK-UNIT-001 | Python 风控混用 shares 与 USDC（双权威 1000 vs 500） | 🟠 P1 | **CONFIRMED 开放，不能关闭** | 同左（二-E，B3） |
| P1-010 | 下单响应状态覆盖风险（非原子 R-M-W） | 🟠 P1 | **PARTIAL（B4 复核：非原子属实，覆盖机制不可达，存在可达隐患）** | 同左（二-E，B4） |
| P1-009（B2） | 未知订单匹配（in-doubt） | 🟠 P1 | **PARTIAL — 未闭环部分属 DCR-001 方案 A 已批准延期** | 同左（二-E） |
| B1 / P1-008 | 预留释放口径 | 🟢 — | **已实施 FIXED，待独立 VERIFIED** | 同左（二-E，B1） |
| B5 / R5-005 | 密钥零化 | 🟢 P1 | **已实施 FIXED，待独立 VERIFIED** | R5-005（本报告 §五） |
| R5-009 | Docker 健康检查 | 🟢 P2 | **⛔ BLOCKED — ENVIRONMENT（设计通过，待 Docker Runtime Evidence）** | 同左（二-D 关联，二-E 注记） |

**裁决要点**：本次审查为 `LIVE NO-GO`。**两条 P0（日亏熔断 + 结算窗口）仍处于「代码可能存在但生产调用链未接线」状态**，是阻止上线的唯一硬阻塞；P1 层存在风险单位不一致（可能导致误拦截与过宽双向偏差）等开放项。

---

### 一、审查环境及证据限制

| 项 | 说明 |
|----|------|
| 审查对象 | 基线 `99a89f84caa4643779607a0fd13531a8e689c6d6`（分支 `p0-blockers-2026-09-13` / `release-2026-10`） |
| 证据类型 | 源码静态审查（调用链追踪）+ 既有测试清单 + 设计文档比对 |
| **限制 1** | **本机无 Docker**（`docker` 命令不存在）→ 所有涉及容器的验收**未实机执行**，R5-009 保持 `BLOCKED — ENVIRONMENT` |
| **限制 2** | **全库 `cargo fmt --check` / `cargo clippy -D warnings` = PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止**声称 clippy PASS，**禁止**借整改之名扩大范围清理 baseline lint |
| **限制 3** | 未做真实外网端到端（CLOB / RPC / Gamma API 实调用）；sandbox 环境只有 mock 降级路径 |
| 证据分级 | 三重证据（git diff + 测试 + 生产调用链）齐备方判 `VERIFIED`；仅代码可读 → `FIXED`；缺 Docker/外网 → `BLOCKED` |

---

### 二、P0 整改方案

#### P0-RISK-001 — 日亏熔断从未触发（`post_check` 生产零调用）

**源码证据**
- `RiskEngine::post_check()` 定义存在，但全仓检索**无生产调用点**——`service.rs::place_order` 路径只调 `pre_check` / `check_and_reserve`，成交路径 `on_fill` 亦不触发日亏判定。
- 结果：`daily_loss` 累计值虽可能被写入，但**没有任何门禁读取它并拒绝新单**。

**修改方案**
1. 在 `place_order` 的**风控预检阶段**（`check_and_reserve` 之前或之内）调用日亏门禁；
2. 日亏超限 → **FAIL-CLOSED 直接拒单**（返回 `failed_precondition`），并写 `tracing::error!` 告警；
3. 熔断状态**不得被后续 reconcile 覆盖**（与 `Halted` 闩锁同级，参照 `TradingGate::reconcile_complete` 不覆盖 Halted 的既有语义）；
4. 补「日亏超限 → 拒单」正向测试 + mutation 验证（去掉调用后测试必 FAILED）。

**验收标准**
- `grep -rn "post_check" src/` 显示**至少一处生产调用点**（非 `#[cfg(test)]`）；
- 新增测试断言：日亏累计超限后 `place_order` 返回错误且 **`FastExecutor` 未被调用**（与 P0-018 同款验证方式）；
- 三重证据齐备后由**非实施者**判 `VERIFIED`。

**M1 实施注记（2026-10-17，Human 指令「架构裁决校准、范围重定与 M1 受限实施」）**
- M1 = 进程内受控闭环：`MarketEvent::Settlement → ExecutionService::apply_settlement → FillLedger::settle_by_token_with_pnl（权威 (count, pnl_delta)，settled_at=权威 settlement_ts）→ RiskEngine::report_pnl → RiskStateInternal 投影同步`；`consume_trade_events` 接入 Settlement 分支；`post_check` 加 `#[deprecated]`（fill/settlement 路径禁用，防与 `on_fill` 重复累加仓位）。
- settlement_ts 内存态硬边界：仅当日 UTC 累加今日 DailyLossLimit；跨日迟到 → `warn!` + 跳过；`ts==0`/未来异常 → FAIL-CLOSED 拒绝。
- 测试：当日熔断闭环（place_order 被拒 + 投影同步）/ 跨日迟到隔离 / 进程内幂等 `(0, 0.0)` / 非法边界拦截 / mutation（断 `report_pnl` → 熔断测试必 FAILED，已执行并还原）；全量 **409 passed / 0 failed / 1 ignored**；clippy **0 error**。
- **整体状态 = PARTIAL (M1 In-Memory Wired; Production Source & Persistence BLOCKED)**：生产结算源（UMA 轮询 POC-1/2/3，HA-007）与跨重启持久化（HA-006）未实现，**严禁 VERIFIED / CLOSED**。
- 新登记 **P0-RISK-003**（盘中平仓 Realized PnL 缺失，见 MASTER_TASKS / 设计稿 §18.4）。

---

#### P0-RISK-002 — 结算窗口保护缺少生产注册

**源码证据**
- 结算窗口守卫（距截止 < 2h 禁开 Buy）逻辑存在于 `RiskEngine`，但**未在 `RiskConfig` / `server.rs` 生产装配中注册或启用**；
- 关键缺陷：当**结算时间未知**（`None` / 解析失败）时当前实现**放行**（fail-open），而非保守拒绝。

**修改方案**
1. 在 `server.rs` 生产装配（`RiskEngine::new(RiskConfig::default())` 处）显式注册结算窗口守卫；
2. 语义改为 **FAIL-CLOSED**：结算时间未知 → **拒绝开 Buy**（而非放行），并在错误文案中区分「已知窗口内」与「结算时间未知」；
3. 补测试三场景：窗口内拒单 / 窗口外放行 / **结算时间未知拒单**；
4. mutation 验证：把未知态改回放行 → 第三场景测试必 FAILED。

**验收标准**
- 生产装配路径可见守卫注册（非仅单测构造）；
- 三场景测试全绿 + mutation 有鉴别力；
- 非实施者三重证据判定 `VERIFIED`。

---

#### P0-RISK-004 — Settlement Poller Pre-settlement Bypasses PnL Risk Accounting

**严重性**：P0 **候选**；最终等级由独立审查依实际生产调用链确定。**修复前无生产调用者**，属**未接入生产的潜在旁路**，不得表述为已发生的生产事故。

**根因（修复前调用链，2026-10-19 实读核实）**
1. `MarketEventPoller::mark_settled`（`src/fast/market_events.rs`）对首次结算 token **先**调用 `fill_ledger.settle_by_token(token_id, outcome)`，把该市场全部 `Filled` 成交改写为 `Settled` 并回填 PnL；
2. **之后**才构造并发送 `SettlementEvent { settled_at: now_secs(), .. }` → `MarketEvent::Settlement`；
3. `consume_trade_events` → `ExecutionService::apply_settlement` → `FillLedger::settle_by_token_with_pnl`；因 fill 已被步骤 1 置 `Settled`，返回 `(0, 0.0)` → `apply_settlement` 在 `settled == 0` 处**提前返回**；
4. `RiskEngine::report_pnl` 仅在 `Ok(true)` 分支执行，**永不到达** → 结算 PnL 不进入 `DailyLossLimit`。

**权威时间戳问题（修复前）**：事件 `settled_at` 与 `settle_by_token` 内部 `settled_at` 均取 `now_secs()`，即用本地当前时间代替权威 `settlement_ts`，与设计稿 §9 / §18.3 冲突。

**强制设计约束（冻结）**
- `MarketEventPoller` **只允许**生成 / 发送结算事件，**严禁**提前调用 `fill_ledger.settle_by_token(...)` 或任何直接变更结算状态的接口。

**修复（Phase 1，2026-10-19；提交见本轮记录）**
- `MarketEventPoller` **移除** `fill_ledger` 字段与 `with_fill_ledger`；`mark_settled(token_id, outcome, settled_at)` 改为**纯事件生产者**：只广播 `MarketEvent::Settlement`，携带**调用方传入的权威 `settled_at`**，内部**不再**使用 `now_secs()`；
- `server.rs` **不再**向 poller 挂载 `FillLedger`（移除 `.with_fill_ledger(...)`）；
- **删除**死代码旁路入口 `service::settle_token` / `service::settle_fill`（全仓无调用者、非 RPC；不改 Proto/gRPC）；
- `apply_settlement` 保持**唯一**结算消费 / 风险入账入口。

**测试证据（Phase 1）**
- `market_events.rs`：`test_mark_settled_emits_only_never_settles_ledger`（**防旁路回归 mutation**：若重引入预结算 → fill 变 `Settled` → 测试 FAIL）；`test_mark_settled_idempotent_single_event`；
- `service.rs`：`test_phase1_mark_settled_end_to_end_unique_entry`（`mark_settled → 广播 → consume_trade_events → apply_settlement → FillLedger + report_pnl + 熔断拒单`）；`test_phase1_duplicate_settlement_event_no_double_pnl`；`test_phase1_illegal_settlement_event_no_partial_state`；
- 全量：`cargo test` **419 passed / 0 failed / 1 ignored**（lib 396 + bin 4 + p0_production_validation 18 + doctest 1；ignored = B2 durable-restart DEFERRED）。

**生产调用链状态（分开报告）**
- ✅ **测试路径闭环**：已由上述端到端单测覆盖；
- ❌ **生产调用链未接通**：`mark_settled` 仍**无生产调用者**；生产 Settlement 事件源（HA-007 UMA 轮询）仍 BLOCKED。**不得**宣称生产结算源已接通。

**状态**：🟢 **FIXED — Phase 1 代码级旁路已消除（2026-10-19）；最终状态待独立审查定级，严禁自行 `VERIFIED` / `CLOSED`**。剩余风险：生产结算源未接通 + 跨重启持久化（M2 / P0-3 / P0-4）未实现。`P0-RISK-001` 仍 PARTIAL；整体 **LIVE NO-GO**。 📌 **历史表述（2026-10-19）；已被 2026-12-08 独立审计判定取代**：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准。证据：`docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`（基线 `1250970`）；修复提交经核实为 `fe53960`（2026-10-19）。

---

### 三、P1 整改方案

| 编号 | 问题 | 修改方案要点 | 前置条件 |
|------|------|-------------|---------|
| **P1-RISK-UNIT-001**（＝B3） | Python `risk_gate` 混用 shares 与 USDC；`position_notionals` 生产**从未写入**（`converter.py` 不构造、`proto.PositionEntry` 无该字段）→ 全局暴露恒为 shares 口径；两端双权威 1000（Python）vs 500（Rust） | 方案 C：**Rust 权威**，经 proto `RiskState` 下发限额配置；Python 改为纯消费方，删除本地默认 | ⚠️ **proto `RiskState` 增配置字段属冻结契约变更，须 Human 明确授权** |
| **P1-010**（＝B4） | `service.rs:1023-1043` 响应路径「`get` → 本地改副本 → `upsert`」非原子（两次取锁） | 新增 `order_state.rs::mark_submitted_and_update_fill`（单写锁原子 + 终态守卫，语义同 `apply_fill_by_exchange_order_id`）；补跨路径并发测试 | 无（但**所述「成交事件被覆盖」机制不可达**，须按下述可达隐患重述） |
| **P1-009**（＝B2） | in-doubt 解析已实现且有测试，但 `OrderStore` 为内存实现 → 启动 `snapshot_in_doubt_orders()` **恒为空** → in-doubt 约束**仅在进程存活期内成立，跨重启恒为空转** | 无需代码修复（属 DCR-001 方案 A 已批准延期，Human 2026-10-04）；**建议补文档注记**避免被误读为已闭环 | 持久化属 R2-P2 范围 |
| **B1 / P1-008** | on_fill 用 filled notional 抵扣 limit×qty reserve | 已按 `limit_price×增量` 做订单级释放（commit `ee839be`，8 测试 + mutation 7 FAILED） | 待独立 VERIFIED |
| **B5 / R5-005** | 私钥/密码未零化 | `Zeroizing<String>` 承载 `EncryptedKey::decrypt` 返回值 + `pk_bytes`/`derived_key`/`plaintext`；`manager::unlock` 作用域清零（`Cargo.toml` + `zeroize="1"`） | 待独立 VERIFIED |

**P1-RISK-UNIT-001 量化后果**（价 0.10：Python 1000 shares ≈ 100 USDC < Rust 500 USDC → **误拦截**；价 0.90：1000 shares ≈ 900 USDC > 500 USDC → **过宽**）

---

### 四、R5-001 ~ R5-009 状态汇总（Round 05 整改批次）

> 📌 **2027-01-01 勘误（Nit-2）**：本表「状态」列为 **2026-10-14 Round 05 独立终审前**的快照 —— Round 05 的 9 项（`R5-001+A7`、`R5-002+A8`、`R5-003`、`R5-004`、`R5-007/R5-008`、`A2(P1-007)`、`A4(P1-012)`、`A5(P1-013)`、`A6(P1-014)`）已由独立终审统一升 ✅ **VERIFIED**（🔒 禁止回退）；`R5-009` 仍 ⛔ BLOCKED（环境）。现行状态见「二-G」§1。

| 编号 | 问题 | 级别 | 状态 | 落地证据 |
|------|------|------|------|---------|
| **R5-001** | 集中度检查 TOCTOU：分母漏计 pending 预留；**Sell 分支误传 `already_reserved=true`** | 🔴 P0 | ✅ **CONFIRMED 可关闭**（2026-09-18 独立审查） | `risk_engine.rs`：`already_reserved = matches!(side, Side::Buy)`；测试重做（Test A/B/C + mutation Test D：改回 `true` → A/B 必 FAILED）；Rust `338 + 4 + 18 + 1` 全绿。**冻结语义：Buy 创建 reserve 且计算不重复加；Sell 不创建 reserve 但计算必须加、失败不得释放既有 Buy reserve**。**禁止**再修改 R5-001 代码/测试（除非新 Finding） |
| R5-002 | `MultiSourceStrategyParams` 增 `kelly_fraction`/`base_capital`，`_calculate_quantity` 改 `kelly_fraction × base_capital × 价差优势系数` | 🟠 P1 | ✅ **VERIFIED**（2026-10-14 Round 05 独立终审；见「二-G」§1「`R5-002 + A8`」）｜📌 **2027-01-01 勘误**：本行原「⏸️ **未实施**（按伯森先生指示跳过）」与「价差优势系数」为 **R5-002 实施前（`a2dde81` 前）的历史口径**（当时按指示跳过），已被实际实施取代 —— 指数饱和 `edge = 1 - exp(-abs(market_dev) / dev_scale_sigma)`（残差 σ）、`advisory_notional = base_capital × kelly_fraction × edge`、**USDC 层** cap 后 `/cost` 转 shares | 实际实现见 `strategy_engine/strategies/multi_source.py:443-446`、`:476-484`；`AGG_*` 单一资本权威注入；T1–T12 + A8 突变验证全部通过；**已从 P1-RISK-UNIT-001 剥离（E4）**（两者分开追踪，不得合并） |
| **R5-003** | `clean_forecast` 原地修改输入（违反 docstring「不修改原始对象」契约） | 🟡 P1 | 🔧 FIXED | `cleaning.py` 入口 `copy.deepcopy`；新增 `test_cleaning.py`（`cleaned is not fc` + 原对象不变） |
| **R5-004** | `AdaptiveWeighter` 最小权重语义错误 | 🟡 P1 | 🔧 FIXED | `ensemble_fusion.py`：常规归一化 → `max(w,min_weight)` → 二次归一化（超量仅从高于下限源按比例扣回）；不可行退均匀；2 测试 |
| **R5-005** | 私钥/密码未零化 | 🟡 P1 | 🔧 **FIXED**（＝B5，待独立 VERIFIED） | `zeroize="1"` + `Zeroizing<String>`；wallet 13 测试全绿 |
| **R5-006** | clippy 门禁（2 个 `approx_constant` **error**） | 🟢 P2 | 🔧 FIXED | 0 error；警告 82 → 23。⚠️ **行为修正**：`daemon.rs:88` 原 `let _ = rpc.check_health_all();`（非绑定 future，启动健康检查**实际从未执行**）改为 `.await` —— 请独立方确认符合预期。⚠️ `clippy --fix` 曾误删 `service.rs` 中仅测试使用的 `RiskConfig` import，已移入 `mod tests` 修复 |
| **R5-007** | 权益曲线年化因子硬编码 | 🟢 P2 | 🔧 FIXED | `metrics.py` 新增 `_resolve_periods_per_year`：`interval = total_hours/len(curve)`；口径采伯森先生指定式（非 `/(n-1)`）；信息不足回退 `365×4`；测试断言 6h vs 1h 采样 Sharpe 之比 = √6 |
| **R5-008** | 持仓时间用 `token_id` 字典匹配（覆盖错配） | 🟢 P2 | 🔧 FIXED | `metrics.py::_calc_avg_hold_time` 改按 token 维护 OPEN 队列 **FIFO** 一一对应；测试（同 token 两次开平 → 平均 11h，旧实现得 2h） |
| **R5-009** | 假健康检查（`sys.exit(0)` 恒真） | 🟢 P2 | ⛔ **BLOCKED — ENVIRONMENT**（设计通过） | `docker-compose.yml`：`CMD-SHELL` 扫描 `/proc/*/cmdline` **精确匹配 argv 元素** `-m` + `market_discovery`（避免误匹配 healthcheck 自身与 sh 包装）+ `start_period: 20s`。**冻结语义：Container Up ≠ Business Healthy**；entrypoint 只负责「保持容器存活 + 记录 subprocess death」，healthcheck 负责业务健康判断，Docker 负责 healthy/unhealthy。**禁止**改回 `discovery death → entrypoint exit 1 → container restart`；**禁止**在 entrypoint 内自行实现「失败三次」计数。解除需在有 Docker 的主机执行 `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md` §5 五步验收并附证据 |

---

### 五、R5-009 Docker 健康检查整改（详）

```
market_discovery 正常        → container Up → health healthy
market_discovery 异常退出    → entrypoint 不立即退出 → container 继续 Up
                            → healthcheck 检查真实 market_discovery
                            → 连续失败 3 次 → health unhealthy
```

**职责划分（保持，不得回退）**
- **entrypoint**：只负责「保持容器存活 + 记录 subprocess death」
- **healthcheck**：负责「业务健康判断」
- **Docker**：负责标定 `healthy / unhealthy`

**解除 BLOCKED 的验收步骤**：在有 Docker 的主机执行 `docs/DEPLOY_HEALTHCHECK_RUNBOOK.md` §5 的 5 步实机验收，留存 `docker inspect` 健康状态证据 + 日志。

---

### 六、统一测试门禁

| 门禁 | 命令 | 期望 | 本次已知状态 |
|------|------|------|-------------|
| Rust 编译 | `cargo check --target x86_64-pc-windows-msvc` | **0 error** | ✅ 0 error |
| Rust 测试 | `cargo test --target x86_64-pc-windows-msvc` | **全绿** | ✅ **419 passed / 0 failed / 1 ignored**（lib 396 + server 4 + p0_production_validation 18 + doctest 1） |
| Rust 文档测试 | `cargo test --doc` | 全绿 | ⚠️ FAILED — `ERROR_PIPE_BUSY`(code 231) spawn `rustc.exe` 失败，**本机环境级管道耗尽，非代码缺陷**（`lib.rs:10` 不在改动范围） |
| Rust Lint | `cargo fmt --check` / `cargo clippy -D warnings` | — | ⚠️ **PRE-EXISTING BASELINE FAILURE**（非本次引入）；**禁止声称 PASS**，**禁止借整改之名扩大范围清理** |
| Python 测试 | `python -m pytest` | **全绿** | ✅ **109 passed / 0 failed / 0 error**（基线 103，+6） |
| Docker | `docker compose config` + 容器内健康探针 | 实机验收 | ⛔ **未执行**（本机无 Docker） |

> 环境：Rust `PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe` + `--target x86_64-pc-windows-msvc`；Python venv `C:\Users\32389\.workbuddy\binaries\python\envs\default\Scripts\python.exe`

---

### 七、推荐整改顺序

1. **P0-RISK-001**（日亏熔断接线）→ **P0-RISK-002**（结算窗口 FAIL-CLOSED 注册）—— 唯一硬阻塞，先闭环；
2. **P1-RISK-UNIT-001 / B3**（风险单位统一）—— **须先取得 Human 对 proto 契约变更的授权**；
3. **P1-010 / B4**（响应路径原子化 + 跨路径并发测试）；
4. **R5-009**（Docker Runtime Evidence，需有 Docker 主机）；
5. **B2 / P1-009** 补文档注记（说明启动 in-doubt 约束依赖 R2-P2 持久化、当前空转）；
6. B1/P1-008、B5/R5-005 补独立三重证据 → VERIFIED。

---

### 八、审计关闭规则

- **六态状态机**：`OPEN → FIXED → VERIFIED → CLOSED`（另 `BLOCKED` / `WAITING_AUTHORIZATION`）。**`FIXED` ≠ 修好**。
- **三重证据**：`git diff` + 测试（含 mutation 鉴别力验证）+ **生产调用链**，三者齐备且由**非实施者**判定，方可 `VERIFIED`。
- **实施者不自证**：实施者（OpenCode / 旺财）只登记 `FIXED` / `WAITING_AUTHORIZATION` / `BLOCKED`，**不写 VERIFIED / CLOSED**。
- **FAIL-CLOSED 优先**：任何「未知 / 解析失败 / 缺字段」场景一律保守拒绝，不得 fail-open。
- **冻结契约**：R5-001 代码/测试、R5-009 代码不得以任何非新 Finding 的理由改动；proto 契约变更须 Human 授权。
- **禁止以整改为名扩大范围**：不得为全库 lint 改动 `RiskConfig` 阈值 / 集中度阈值 / Position Limit / Buy-Sell 语义 / 重构 `RiskEngine` / 策略 / Kelly / 资金控制逻辑。

---

### 九、最终裁决

> 🔴 **LIVE = NO-GO**
>
> 阻塞项：**P0-RISK-001**（日亏熔断生产零调用）+ **P0-RISK-002**（结算窗口未注册且未知即放行）。
> 开放 P1：**P1-RISK-UNIT-001**（风险单位不一致，双向偏差）、**P1-010/B4**（响应路径非原子）、**P1-009/B2**（跨重启 in-doubt 空转，已批准延期）。
> 环境阻塞：**R5-009**（无 Docker Runtime Evidence）。
>
> **在 P0 两项闭环并取得独立 VERIFIED 之前，不得上线实盘。**

---

## 三、P1 清单（10 项，全部完成 09-10）

| 新编号 | 问题 | 处置 | 落地 |
|--------|------|------|------|
| P1-001 | API Key Fail Gate | ✅ 已实现 | server.rs API Key 失败 → halt + return；TradingGate halt 优先（reconcile 不覆盖） |
| P1-002 | Network Health Check | ✅ 已实现 | ClobClient.health_check()（GET /time）+ server.rs 启动健康检查 FAIL-CLOSED |
| P1-003 | Retry Backoff | ✅ 已实现 | ClobClient.get_with_retry() 指数退避（0.5s→1s→2s，5xx/网络错误重试） |
| P1-004 | API Key 流程优化 | ✅ 已实现 | create_or_derive 仅 400「已存在」时回退派生，网络/认证错误直接返回 |
| P1-005 | Order Lifecycle | ✅ 已补 | OrderState 补 mark_cancelled/rejected/expired + 4 个生命周期测试 |
| P1-006 | Fill 同步 | ✅ 已实现 | ExecutionServiceImpl.on_market_trade()：异步成交 → RiskEngine.on_fill + FillLedger + OrderStore |
| P1-007 | State 恢复机制 | ✅ 已实现 | server.rs 后台周期对账（每 30s full_reconcile）+ 差异告警 |
| P1-008 | Settlement Observation | ✅ 已补 | market_events.mark_settled 回填盈亏测试（settle_by_token 链路） |
| P1-009 | Ensemble Calibration | ✅ 已补 | test_ensemble_fusion.py 5 个测试（Brier/权重/贝叶斯收敛/CI） |
| P1-010 | Order Dedup claim 占位失败清理（P0-004 遗留） | ✅ 已实现 | OrderStore.mark_rejected + claim_or_retry；place_order 6 失败路径清理占位；4 测试全绿 |

**测试结果（09-07）**：Rust 241 单元测试 + 9 集成测试全绿；Python 5 测试全过。

> 已知限制：P1-006 的 `on_market_trade` 已实现但 `MarketEventPoller` 尚未接入启动流程（需 L2 认证的 `/data/trades` 轮询驱动），异步成交的端到端触发留待 Shadow Trading 阶段验证。

---

## 三-B、P1 待修清单（09-15 外部审核，编号对齐）

> 来源：`Polymarket_P0_P1_Current_Audit.md`（伯森先生 09-15 提供）。
> **编号口径**：沿用审核文件的 P1 编号（`P1-026` 起；审核文件 5 个未编号项按顺序续编 `P1-029`~`P1-033`）。旧 `P1-001`~`P1-010`（上方「三」）是 09-10 那批已完成的 P1，编号区间不连续但互不冲突。

| 审核编号 | BUG_TRACKER 编号 | 问题 | 状态 | 关键点 |
|---------|----------------|------|------|--------|
| P1-026 | P1-026 | Multi-partial-fill 成交量覆盖 | 🟢 FIXED（09-14） | `apply_fill(delta)` 增量累计替代绝对覆盖 `update_fill`；`on_market_trade` 改 `st.apply_fill(trade.size)`；测试 30→70→100 |
| P1-027 | P1-027 | OrderStore 并发 fill lost update | 🟢 FIXED（09-16） | 新增 `apply_fill_by_exchange_order_id()` 单写锁内完成「定位+增量+写回」，`on_market_trade` 改走该方法；+2 测试（并发 10×10=100 无 lost update + 非法增量拒绝） |
| P1-028 | P1-028 | mark_rejected 与 fill 状态竞争 | 🟢 FIXED（09-16） | `mark_rejected` 改单写锁内原子状态转换 + 终态保护（Filled/Cancelled/Rejected/Expired 不覆盖）；+2 测试（Filled 不倒退 + 并发 fill/reject 无回归） |
| P1（未编号） | P1-029 | FillLedger 多笔 fill 被覆盖 | 🟢 FIXED（09-16） | 拆双索引：`fills`（fill 级历史，key=trade_id 空则 order_id）+ `orders`（订单级聚合 `OrderFill`，累计 size/加权平均价/fee/滑点）；`record` 不再覆盖式 insert，`list/stats/to_json` 改 fill 级，`get/settle/cancel` 保持订单级；+2 测试（多笔不覆盖 + 多笔结算独立盈亏） |
| P1（未编号） | P1-030 | StateSync partial-fill recovery 只恢复第一笔 | 🟢 FIXED（09-16） | 新增 `find_trades_for_order`（返回全部 trades），`build_recovery_plan` 每笔 partial fill 生成一个 `MarkOrderFilled`（`apply_fill` 增量 + `claim_trade` 按 trade_id 去重），不再 `.find()` 只取第一笔；+2 测试（find 全部 + 多笔生成多动作） |
| P1（未编号） | P1-031 | Recovery 后 reserve 未完整重建 | 🟢 FIXED（09-16） | `risk_engine.rs` 新增 `rebuild_reserve`（skip 上限校验，恢复以远端为权威）；`service.rs` 新增 `rebuild_open_order_reserves`（用 OrderStore 的 token_id + open order price × remaining_size 按 token 聚合回填 reserved，跳过 SELL）；`server.rs` 恢复后非致命接线；+4 测试（重建计入后续检查 + 忽略非法 + SELL 跳过） |
| P1（未编号） | P1-032 | Background StateSync 不自动降级 TradingGate | 🟢 FIXED（09-16） | 后台对账发现差异/恢复动作/对账失败时，先 `reconcile_complete` 降级 Ready→Reconciling（停新单，`ensure_ready` 拦截）；恢复后重新快照 + 复核对账，一致才回 Ready，仍不一致/复核失败保持 Reconciling（FAIL-CLOSED）；halt 闩锁不被覆盖；+2 测试（降级→恢复回 Ready 全闭环 + 持续差异保持 Reconciling） |
| P1（未编号） | P1-033 | Reserve Rollback Lifecycle | 🟢 FIXED（09-16） | ① `check_and_reserve` 集中度失败后回滚预留（仅 Buy）；② HTTP 200+`success=false` 释放预留 + mark_rejected；③ 网络超时/5xx 判为「未知结果」→ `is_unknown_outcome()` 保留预留 + 返回 Pending（保守，不低估暴露），确定失败（4xx/本地）才释放；+4 测试（集中度回滚 + is_unknown_outcome 分类×2）。指纹级精确确认留待后续 |
| P1（未编号） | P1-034 | `consume_trade_events` 把 `Lagged` 当致命错误 | 🟢 FIXED（09-16） | 旧实现 `while let Ok(...)` 遇 `broadcast::RecvError::Lagged(n)` 直接退出循环且无日志 → 成交链路静默永久停摆（现场仍在交易但成交不记账）。改为 `loop + match`：`Lagged` → `tracing::error!` 告警（含丢失条数，需 StateSync 兜底）+ continue；`Closed` → 告警后 return。保留「仅消费 Trade」+「幂等由下层单点」；+3 测试（Lagged 不致命 / Closed 才退出 / 非 Trade 不记账）。**已做回归验证：还原旧实现后 `test_consume_trade_events_lagged_not_fatal` 必 FAILED**，证明测试有鉴别力 |
| P1（未编号） | P1-035 | 空 `trade_id` 绕过 fill 幂等（P0-015 残余边界风险） | 🟡 FIXED / Verification Pending（09-17 Round04 独立审查：未升 VERIFIED） | 保持 `claim_trade()` 原语义不变；`poll_trades()` 循环入口对空/空白 `t.id` 告警并丢弃；StateSync `build_recovery_plan()` 对空/空白远端 trade ID 不生成 `MarkOrderFilled`；`apply_recovery()` 再加最终 fail-closed 防线，拒绝空/空白 `trade_id` 进入 `on_market_trade`。正常成交事件必须拥有非空唯一 trade_id。全量 Rust 测试 317 + 集成 18 + 文档 1 全绿；+3 针对性测试（`test_poll_trades_drops_empty_trade_id` / `test_build_recovery_plan_skips_empty_trade_id` / `test_apply_recovery_rejects_empty_trade_id`），**已做鉴别力验证：三处守卫置否后 3 测试必 FAILED**。**Round04 结论：代码+测试在，但不得由实施者自证 → 维持 FIXED，待独立方补三重证据后升 VERIFIED** |

**P1-035 定级待伯森先生裁决**：原文判断「是否构成 P0 取决于上游能否产生空 trade_id」。查证显示代码层面**允许**空 id 产生（serde(default) 且反序列化不失败），但 API 实际是否返回无 id trade 属外部事实。鉴于后果严重（仓位无限累加）而修复成本极低（几行 fail-closed），倾向按 P0 处理；若确认 API 保证非空 id，则降为 P1 防御性校验。

**推荐修复顺序（审核给）**：
1. **OrderStore/Fill**：P1-027 → P1-028 → P1-029
2. **StateSync**：P1-030 → P1-031 → P1-032
3. **Reserve Lifecycle**：P1-033

**当前进度**：**P0-015 VERIFIED（09-16，伯森先生复核确认）**；P0 其余项已清零（09-15）；P1-026 FIXED 待伯森先生确认关闭；P1-027~033 FIXED（09-16，P1 待修批次完成）；P1-034（`consume_trade_events` Lagged 缺陷）FIXED（09-16）；**P1-035（空 trade_id 绕过幂等）🔴 待修 + 待定级**。

---

## 四、与 8/25 旧清单对照（变化追踪）

| 类型 | 项 | 说明 |
|------|-----|------|
| ✅ 对应 | P0-001/002/003/004/005/006 | 与旧 P0-01/02/03/05 等一一对应 |
| 🔻 降级 | P0-06、P0-12、P0-13、P0-14 → P1-005/006/007 | post_check、pending orders、后台循环从 P0 降到 P1 |
| ➕ 新增 | P1-001/002/003/004/008/009 | 6 项旧清单未覆盖 |
| ✅ 已验证 | 旧 P0-07（TradingGate 状态机）、P0-11（TradingGate 进 READY） | 代码闭环 + 补 7 测试全过 → **VERIFIED** |
| ✅ 已确认 | 旧 P0-10（full_reconcile 接入） | 已接入启动流程（server.rs:138-141），见 P0-007 |
| ✅ 已确认 | 旧 P0-04（FastExecutor 真实执行路径） | 已实现于 FastExecutor 15 子模块（185 tests），place_order 全链路代码闭环；真实 CLOB 下单端到端留待实盘/Shadow Trading |

---

## 五、关键风险提示 🔴

1. ~~TradingGate 相关项疑似整体消失~~ → **✅ 已验证完成**：旧 P0-07（状态机）+ P0-11（进 READY）代码闭环，补 7 个测试全过（总计 229 tests），达 VERIFIED。GPT 新清单未列是因其已判定完成，非遗漏。
2. **P0 降级到 P1 理由已记录**：post_check 成交闭环、pending orders、后台对账循环从 P0 降到 P1，理由 = 逻辑已实现且有单测，但真实成交触发依赖 L2 `/data/trades` 轮询，sandbox 无外网无法端到端验证 → 推迟到 Shadow Trading 阶段。⚠️ 资金安全相关项降级仍待 Human 显式确认归档（记录见 `MASTER_TASKS.md`「P0 → P1 降级记录」）。
3. **「已修」≠「已验证」**：P0 全部 7 项（001~007）已 VERIFIED（09-09）；P1 9 项已完成（09-07）。

---

## 六、下一步

1. 向 GPT 确认两点：P0 降级 P1 的理由、P0-04（FastExecutor 真实执行路径）去向。（TradingGate 两项已确认 VERIFIED，无需再问。）
2. 编号体系已变（P0-01 → P0-001），`MASTER_TASKS.md` 需对齐重排（待确认后执行）。
3. 授权后启动 Round 4 验证：对 16 项逐项核 git diff + 测试 + 调用链，产出 `audits/round_04/` 报告。
4. **P1 项（P1-001~009）明日进行**；P0-004 遗留「claim 占位失败清理」记 P1 一并处理。

---

## 二-G、Round 05 独立终审裁决与 Round 06 双 AI（Gemini × GPT）交叉核验清单（2026-10-14）

> **审查基线**：commit `7c75285` / `a2dde81` + 全仓代码包交叉比对。
> **状态口径**：由非实施者（独立审查 AI）完成三重证据核验，正式更新 `VERIFIED` 状态，并锁定下一阶段（Round 06）同步修复清单。
> **编号说明**：本节内容原稿标为「二-F」，因文档已存在 2026-10-13 的「二-F」章节，为**统一编号不冲突**，本节落为 **二-G**（内容未作删改）。
> **统一编号规则**：沿用既有 `<级别>-<域>-<三位序号>` 约定（如 `P0-RISK-001` / `P0-EXEC-004`）。本轮新增域：**BUYNO**（策略 / 聚合器 / Kelly 仓位）、**GAMMA**（上游市场发现）、**FORECAST**（上游气象映射）。
> ⚠️ **重要**：`B1` / `B2` **不得单独作为 Finding ID**——它们在本文档中已表示 Round 05 设计批次 B1/B2（B1＝预留释放、B2＝in-doubt 对账）。本轮两项属 B1/B2 的**二审追加发现**，已规范化为 `P1-RISK-015` / `P1-CONSIST-016`，源标签仅作别名保留。

### 1. Round 05 正式晋升 `VERIFIED` 清单（已闭环，🔒 禁止回退）

| 编号 | 模块 | 独立审查裁决 | 核验结论摘要 |
|------|------|-------------|-------------|
| **R5-001 + A7** | `fast/risk_engine.rs` | ✅ **VERIFIED** | 集中度检查分子（`market_committed`）与分母（`committed_total`）均统一为 `filled + reserved`，`Sell` 分支 `already_reserved` 判定与回滚保护严密，测试覆盖完整。 |
| **R5-002 + A8** | `multi_source.py` / `config.py` | ✅ **VERIFIED** | 指数饱和 `edge = 1 - exp(-abs(dev)/σ)`（采用滚动残差 σ）、USDC 层 `cap` 后除以 `cost` 转 shares、`AGG_*` 单一资本权威注入及 T1–T12 + A8 突变验证全部通过。 |
| **R5-003** | `weather_data_ingestion/cleaning.py` | ✅ **VERIFIED** | `copy.deepcopy` 兑现不可变输入契约，单测通过。 |
| **R5-004** | `strategy_engine/ensemble_fusion.py` | ✅ **VERIFIED** | 归一化后抬升最小权重并按比例扣回超量，边界退化处理正确。 |
| **R5-007 / R5-008** | `strategy_engine/backtest/metrics.py` | ✅ **VERIFIED** | 真实时间戳反推年化因子 `(last-first)/(n-1)` 及同 token FIFO 持仓时间配对均已落地并验证。 |
| **A2（P1-007）** | `bin/server.rs` / `grpc/service.rs` | ✅ **VERIFIED** | `gate_after_reconcile` 在预留重建失败或 `unresolved > 0` 时强制保持非 `Ready`（Fail-Closed）。 |
| **A4（P1-012）** | `fast/state_sync.rs` | ✅ **VERIFIED** | `parse_json_f64` 拒绝 `NaN/Inf/非法值`，异常恢复成交进入 `unresolved_orders`。 |
| **A5（P1-013）** | `clob/signing/hmac_sig.rs` | ✅ **VERIFIED** | 已移除 raw ASCII fallback，空或非法 Base64 secret 严格 Fail-Closed。 |
| **A6（P1-014）** | `fast/mempool.rs` | ✅ **VERIFIED** | 全局容量仅统计 active 订单，终态订单正确释放容量。 |

> 🔒 **以上 9 项禁止回退**（no-reopen）。任何后续改动若触碰这些文件/行为，须重新走三重证据核验。
> 📌 **本节同步覆盖「二-F」相关条目状态**：R5-001/002/003/004/007/008 由「已有实现、待测试验收」升为 **VERIFIED**；A2/A4/A5/A6 由「FIXED 待验证」升为 **VERIFIED**。

---

### 2. Round 06 待修清单（双 AI 交叉核验：核心层 + 上游同步解决）

| 统一编号 | 级别 | 问题域 | 问题描述与根因定位 | 状态 | 归属任务组 |
|---------|------|--------|-------------------|------|-----------|
| **P0-BUYNO-001** | **P0** | 策略 / 聚合器 / Kelly 仓位 | **BUY_NO 概率、市价二次取反与限价错位（双 AI 共识）**：<br>① `multi_source.py`（及偏差策略）在 `BUY_NO` 时传入 `target_price = P(YES)`，但 `market_price` 传入了 `no_price (1 - P_mkt(YES))`；<br>② `position_sizer.py:_kelly` 在 `BUY_NO` 分支对 `price` 再算一次 `1 - price`（二次取反还原成 YES 价），且未将获胜概率转为 `p_win = 1 - p`，导致真实看空信号算出 `f* < 0`、`quantity = 0`；<br>③ 下游 `AggregatedOrder` 将 `P(YES)` 直接作为 `BUY_NO` 的下单限价发往 Rust，导致挂单价与 USDC 敞口计算失真。 | ✅ **VERIFIED（2026-12-08，T-19 交付独立复审；见 §39）** | **R6-G1** |
| **P1-RISK-UNIT-001（B3）** | **P1** | Python 风控闸门 | **RiskGate 份额（Shares）与名义价值（USDC）单位混淆**：<br>`risk_gate.py` 的 `_check_position_limit` 与 `_check_global_exposure` 直接将 `order.quantity`（shares）与 `max_position_per_market`（USDC）相加比对；且 `RiskState.position_notionals` 缺少按方向成本计算的统一辅助方法。 | 🟠 **OPEN / WAITING_AUTHORIZATION**（proto `RiskState` 增配置字段属冻结契约变更，须 Human 明确授权；见二-E B3、二-F §三） | **R6-G1** |
| **P0-GAMMA-001** | **P0** | 上游市场发现（`market_discovery`） | **Gamma API 字段 JSON 字符串解析失败与静默 Mock 回退**：<br>`market_discovery/models.py` 假设 `outcomes` 与 `clobTokenIds` 为原生列表，但官方 API 常返回序列化 JSON 字符串（如 `'["Yes", "No"]'`），且 V2 市场可能使用 `positionIds`；`gamma_client.py` 在解析失败或网络异常时**静默回退到 Mock 假市场**，实盘存在**误交易假 token 风险**。 | ✅ **VERIFIED（2026-12-08，T-16 交付独立复审；见 §32）** | **R6-G2** |
| **P0-FORECAST-001** | **P0** | 上游气象映射（`forecast_utils.py`） | **非降水指标返回物理量而非 [0, 1] 概率**：<br>`forecast_utils.py` 对温度返回摄氏度均值、对风速返回 m/s，后续策略却将其当作 `0~1` 概率与 `market.implied_probability` 相减计算偏差。必须根据市场阈值规则转换为概率，或对未配置阈值的非概率指标**显式跳过（Fail-Closed）**。 | ✅ **VERIFIED（2026-12-08，T-17 交付独立复审；见 §35）** | **R6-G2** |
| **P1-RISK-015**<br><sub>（源标签 `P1-B1-LATEFILL`）</sub> | **P1** | Rust 成交与撤单预留（`service.rs` / `order_state.rs`） | **撤单后迟到成交导致预留二次释放与终态倒退（B1 二审发现）**：<br>订单经 `settle_cancel` 转为 `Cancelled` 并释放全部 `remaining_size * limit_price` 预留后，若收到在途迟到 `TradeEvent`，`on_market_trade` **未检查订单是否已处于终态或剩余可释放额度**，再次按 `trade.size * limit_price` 释放预留（**偷扣同 token 其他挂单预留**），且将 `Cancelled` **倒退回** `PartialFilled/Filled`。 | 🟢 **预留二次释放子项 VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`；NEX-003 提交链 `7cb1bf4` → `2a047f5` → `bdd29a4` → `d3a0e75` → `c23383e` 已随主分支 `feature/trading-database` `fc9c611..3e8bbfb` fast-forward 合入（状态文档提交 `79b4f64`）并推送至 `79b4f64`（`fc9c611..79b4f64` 7 commits），未 CLOSED）；**P1-RISK-015 总体仍 PARTIAL**；见 §49 | **R6-G3** |
| **P1-CONSIST-016**<br><sub>（源标签 `P1-B2-INDOUBT`）</sub> | **P1** | Rust 状态同步（`state_sync.rs` / `server.rs`） | **已立即成交的 In-Doubt 订单永久锁死 TradingGate & 指纹时间戳过严（B2/A3 二审发现）**：<br>① 下单超时处于 `Received`（无 exchange_id）的订单若**已在交易所立即全部成交**，不会出现在 `/data/orders`（open orders）中，`resolve_in_doubt_orders` 仅查 open orders 导致该单**永远 `unresolved`**，`TradingGate` **永久卡死在 `Reconciling`**；<br>② `fingerprint_match` 要求 `created_at` **秒级严格相等**，跨秒延迟即匹配失败；<br>③ `A3` 分页 `next_cursor` 直接拼接**未做 URL 编码**。 | 🟠 **OPEN（R6-G3；见 §〇「P1 开放（新增）」行）** | **R6-G3** |

**Round 06 任务组归口**

| 任务组 | 范围 | 含 |
|--------|------|-----|
| **R6-G1** | Python 策略 / 风控核心层 | P0-BUYNO-001（P0）、P1-RISK-UNIT-001（P1） |
| **R6-G2** | 上游数据链路 | P0-GAMMA-001（P0）、P0-FORECAST-001（P0） |
| **R6-G3** | Rust 执行层后置缺陷 | P1-RISK-015、P1-CONSIST-016 |

> **Round 06 新增 3 项 P0**（P0-BUYNO-001 / P0-GAMMA-001 / P0-FORECAST-001）→ 总体状态维持 🔴 **LIVE = NO-GO**。
> ⚠️ `P1-RISK-UNIT-001` 为**再登记**（非新建），沿用既有编号，详见「二-E」B3 与「二-F」§三。

---

### 3. 过时审查项防返工声明（Already Verified — 🔒 DO NOT RE-OPEN）

以下由外部早期快照审查提及的问题，在当前分支**均已修复并验证闭环**，实施者（OpenCode）**严禁重复修改**：

1. **Docker 钱包密码文件读取**：已由 `P0-002`（`server.rs:load_wallet_password`）闭环，已优先读取 `WALLET_PASSWORD_FILE`。
2. **下单前 OrderStore 原子占位去重**：已由 `P0-004` / `P1-010`（`OrderStore::claim_or_retry` 单写锁原子占位）闭环。
3. **Rust 下单预留与实时成交记账接线**：已由 `P0-008`（`check_and_reserve`）与 `P0-013/014/015`（`on_market_trade -> on_fill` + `claim_trade` 幂等）闭环。
4. **Python pytest 挂起与 fixture 缺失**：已由 `ENV-001` 与 `TST-001`（`conftest.py` + session loop）闭环，当前基线 **126 passed**。

---

## 二-H、Round 06 追加审查：Fill 事实源 / D1 持久化 / 启动恢复（2026-10-21）

> **来源**：Round 06 审查指令（Fill 事实持久化、Settlement D1 事务、成交摄取完整性、启动恢复与 Ready/Halt 门禁）
> **审查基线**：`fe53960d232ac9b1738d68a75f48ccf31cc8708c`（分支 `feature/trading-database`）
> **性质**：**设计方向已批准、待实施与验证**。本节**仅登记**审查结论与候选 Finding；**本轮不施工**。
> ⚠️ **设计批准 ≠ 代码已修复 ≠ Finding 已关闭。** `FIXED` 不等于 `VERIFIED`。
> **证据文档**：`docs/PHASE3_FILL_FACT_SOURCE_REVIEW_2026-10-20.md`（只读源码级评审报告）
> **总体状态**：🔴 **LIVE = NO-GO**（维持）

### 1. 审查范围与限制

- **已读源码**：`fast/market_events.rs`、`fast/state_sync.rs`、`grpc/service.rs`、`fast/fill_records.rs`、`fast/order_state.rs`、`bin/server.rs`、`fast/risk_engine.rs`、`fast/trading_gate.rs`、`Cargo.toml`、`db/migrations/0001_init.up.sql`、`db/tests/test_trading_schema.py`。
- **本轮未执行**：`cargo test` / `cargo clippy` / `cargo fmt --check` / `python -m pytest`；**未执行**任何数据库迁移；**未启用**生产 D1 写入；**未修改**任何生产代码。
- **证据分级**：源码级静态审查（`file:line` 可复核）＋设计推断；**未做**真实 CLOB / Data API 调用，**未做**真实 PG 集成验证。
- **未验证事项**：成交 ID 全局唯一性与稳定性、历史查询窗口与保留期限、`feeRateBps` 与实际费用关系、PG 生产可用性。

### 2. 核心事实（源码证据）

1. **Fill 事实只存在内存**：`FillLedger.fills: RwLock<HashMap>`（`fill_records.rs:319-326`）；`record` 仅写内存（`:353-368`）。`src/` 内无任何 PG 驱动使用。
2. **下单路径不写 Fill**：成交记账只经 `on_market_trade`（`service.rs:1212-1214`、`:669`）。
3. **冷启动无法重建逐笔 Fill**：`local_pending_orders` 取自内存 `OrderStore`（`server.rs:155-156`），冷启动为空；`build_recovery_plan` 只遍历 pending 集合（`state_sync.rs:1009`）；`fetch_trades` 仅在存在“消失订单”时调用（`state_sync.rs:780-786`）→ 重启后只剩聚合持仓，**逐笔 Fill 丢失**。
4. **两条成交读取路径不一致**：`state_sync.fetch_trades` 支持 `next_cursor`、≤100 页、游标不前进 fail-closed（`state_sync.rs:537-590`）；`poll_trades` **无分页**、按裸数组解析（`market_events.rs:285, 313`），与 `PaginatedResponse` 文档结论（`docs/state_sync_json_decode_investigation.md:122-144`）不一致；每 token 已知 ID 缓存上限 500 后 `clear()`（`market_events.rs:400-413`）。
5. **成交费用被丢弃**：`TradeApiResponse.feeRateBps`（`market_events.rs:165-166`）未使用；`on_market_trade` 固定 `mark_filled(price, 0.0)`（`service.rs:668`）→ **在证据补齐前不得宣称结算 PnL 精确**。
6. **结算无错误通道**：`apply_settlement -> (usize, f64)`（`service.rs:476-484`），`consume_trade_events:911-915` **丢弃返回值** → 持久化失败无法向上传播或 fail-closed。
7. **结算无生产级 ID**：`SettlementEvent` 无 `settlement_id`（`market_events.rs:110-121`）；`0001_init.up.sql:303` 明确 **POC-3 前禁止生产写入**。
8. **订单方向无权威来源**：`orders.direction` 必填且受约束（`0001:155`），但 `OrderState` 只存 `side`（`order_state.rs:59-72`）；`fill_records` 侧 Fill 携带的是**交易所** order id，与 `client_order_id` 映射依赖内存 `OrderStore`（重启即失效）→ fills 的 FK 订单行无法在重启后重建。
9. **D1 前内存不可逆**：`settle_by_token_with_pnl`（`fill_records.rs:421-457`）在同一写锁内**同时**计算 PnL 并把 Fill 置 `Settled` → 与「COMMIT 前不得改内存账务」冲突（工作区已有 `preview_settlement_pnl` / `commit_settlement` **未提交草稿**，尚未接入 `apply_settlement`）。

### 3. 新登记候选 Finding（Round 06 追加）

> 编号口径：按「统一编号规则」新增域 `FILL`；因最终级别尚未定级，**暂以候选标识 `OBS-FILL-0x` 登记**，定级后再分配正式 `P0-FILL-00x` / `P1-FILL-00x`。
> **状态以本表逐项为准**（原「一律 `⬜ TODO（候选）`」为登记时声明，已随逐项推进失效；勿整列覆盖）。

| 候选编号 | 建议级别 | 问题域 | 问题描述与根因定位 | 状态 | 归属 |
|---|---|---|---|---|---|
| **OBS-FILL-01** | P0 候选 | Fill 事实持久化 | **已接线、待独立验证**：生产 `server.rs:868` → `service.rs:1697` → `service.rs:1298` 先 `append_fill`（`fill_wal.rs:503`，`sync_all` `:559-560`），再 `service.rs:1335` 入内存；PG 投影 `fill_projection.rs:134/236-249`，production 启动恢复 `startup_gate.rs:654`。`fee_rate_bps` 列由 `0003` 补入、投影已写入；完整性检查已纳入，覆盖字段为 **12 个**（9 原字段 `trade_id` / `token_id` / `side` / `direction` / `client_order_id` / `exchange_order_id` / `filled_price` / `size` / `fee` + `limit_price` + `filled_at` + `fee_rate_bps`）；`slippage` / `slippage_pct` 在 PG 有列但投影恒 0、WAL 无对应字段，不参与比对。崩溃恢复实证见 `docs/samples/fill/01-03`（复现指令见 `00_harness_invocation.txt`）。 | 🟡 **FIXED_PENDING_REVIEW（2026-12-14 实证）** | R6-F1 |
| **OBS-FILL-02** | P0 候选 | 启动恢复 | **冷启动重建已接线 + WAL↔PG 双向完整性已补（12 字段）**：`server.rs:83/97/109` replay/rebuild/verify；`startup_gate.rs:654` 投影恢复，新增 `reconcile_fill_completeness`（`:531`）：`fee_rate_bps` 列由 `0003` 补入、投影已写入；完整性检查已纳入，覆盖字段为 **12 个**（`trade_id` / `token_id` / `side` / `direction` / `client_order_id` / `exchange_order_id` / `filled_price` / `size` / `fee` + `limit_price` + `filled_at` + `fee_rate_bps`；`slippage` / `slippage_pct` 在 PG 有列但投影恒 0、WAL 无对应字段，不参与比对）；缺失告警后补齐；PG 多余/字段不符 Halt，不删除不覆盖。三失效路径实测见 `docs/samples/fill/05_completeness_failures.json`，P2-1/P2-2 新增五用例见 `09_p2_2_cargo_test.log`。交易所对账 provider 仍为 `UnavailableExchangeTradesProvider` 桩，WAL↔交易所完整性未验证，不得计入通过。 | 🟡 **FIXED_PENDING_REVIEW（WAL↔PG 通过；交易所对账未验证）** | R6-F1 |
| **OBS-FILL-05** | P0 候选 | 结算错误传播 | `apply_settlement` 无错误返回且消费者丢弃结果（`service.rs:476-484, 911-915`）→ 结算失败不可重试、不可审计，且无法 fail-closed 阻断交易 | 🔧 **FIXED（代码级；待独立验证）** | R6-F2 |
| **OBS-FILL-06** | P0/P1 候选 | 订单方向权威源 | 订单方向 `BUY_YES/BUY_NO` 无持久化来源（`order_state.rs:59-72`），`orders.direction` 必填（`0001:155`）；且成交携带交易所 order id、映射依赖内存态 → 缺失方向时若以默认值填充即构成造假 | 🔧 **FIXED（代码级；待独立验证）** | R6-F2 |
| **OBS-FILL-03** | P1 候选 | 成交摄取完整性 | `poll_trades` 无分页、裸数组解析、500 条缓存清空（`market_events.rs:285, 313, 400-413`），与 `state_sync` 的分页实现不一致 → 成交漏取/重复风险 | 🔧 **FIXED（代码级；待独立验证；禁止仅凭 WireMock 关闭）** | R6-F1 |
| **OBS-FILL-04** | P1 候选 | 费用口径 | 成交 fee 固定 0、`feeRateBps` 未使用（`service.rs:668`、`market_events.rs:165-166`）→ 结算 PnL 可能系统性偏差；证据不足前不得宣称 PnL 精确 | ⬜ **TODO（候选；费用来源待验证）** | R6-F2 |

> **2026-12-14 复核（审计方，改判 01/02 状态）**：原 `⬜ TODO` 描述「无任何耐久来源 / 依赖内存 pending 集合」已不准确。实测结论：**机制齐备、生产零接线**。证据链——① `append_fill`（`fill_wal.rs:503`）与 `project()`（`fill_projection.rs:120`）全仓调用点**仅存在于 `#[cfg(test)]`**（`server.rs:954` 起）与模块单测；② `market_events.rs` / `executor.rs` / `grpc/service.rs` 对 `wal` / `append_fill` / `FillFact` 零生产引用；③ `reconcile_token_completeness` 已由 `startup_gate.rs:383/390` 实调用（原「全仓零调用」已不成立）。
>
> ⚠️ **本节判断已被证伪（同日 20:34，审计方错误，留痕不删）**：上述「生产零接线」**不成立**。实测 `git show ebdf5ab:.../grpc/service.rs` 第 **1299** 行即 `wal.append_fill(&fact)`；`startup_gate.rs:540` 即生产 `repo.project(&facts)`。**错因**：核验时用 `grep … | head -8`，`bin/server.rs` 与 `fast/fill_wal.rs` 的 8 条命中占满截断窗口（路径字典序 `bin/` < `fast/` < `grpc/`），`grpc/service.rs` 与 `fast/startup_gate.rs` 的命中被截掉，我却据此下了「全仓零调用」的**全称结论**。**教训：全称判断禁止基于任何截断输出（`head` / `tail` / 分页）**；`project()` 与 `append_fill` 两处核验犯了同一个错。正确状态见本表 01/02 行（`4e98a0a` 已更正为 `FIXED_PENDING_REVIEW`）。
> ⇒ **01 = 接线缺失**（有机制、无生产写入方），**02 = 依赖 01**（重建路径已通，但 WAL 恒空）。**两项均未验证，不得据此判 `FIXED` / `VERIFIED` / `CLOSED`**；`§7.4` 第一条门槛仍为未通过。
> **修复方向（供 R6-F1 实施参考，不构成授权）**：在成交摄取路径（`market_events` 成交处理 → `FillFact` 构造 → `wal.append_fill`）接线，再驱动 `project()`；接线后必须做 `kill -9` 崩溃恢复实证 + 三次重启不重复入账。

> **既有阻塞（非本轮新登记）**：`OBS-FILL-07`＝`SettlementEvent` 缺生产级 `settlement_id`，POC-3 前禁止硬编码或未经验证派生（关联 `0001_init.up.sql:303`、`settlement_pnl_risk_wiring.md` §18）。
> **任务组归口**：`R6-F1`＝Fill 事实源与启动恢复（WAL + PG 投影 + 交易所对账）；`R6-F2`＝D1 事务与结算错误通道（方向来源、费用口径、错误传播）。

### 4. 关联既有 Finding 状态（本轮**不变**）

| 编号 | 状态 | 说明 |
|---|---|---|
| `P0-RISK-001` | 🔴 **PARTIAL** | 维持；生产结算源、持久化与恢复链未获验证 |
| `P0-RISK-004` | 🟢 FIXED（待独立定级） | **不得**因广播补强标 `VERIFIED/CLOSED`（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`） |
| `P0-RISK-002` | 🔴 OPEN | 结算窗口未知即放行；Fail-Closed 接线未实施 |
| `P0-RISK-003` | 🔴 OPEN | 盘中平仓 FIFO + 剩余敞口防双计，仅设计 |

### 5. 已批准但**尚未实施**的设计方向（Round 06）

1. Fill 事实源采用 **B + A + C**：WAL + PG 投影 + 交易所对账。
2. D1 结算事务内对 `fills` 执行**幂等 UPSERT**。
3. 每笔 Fill 写入后 **fsync**。
4. 按故障类别 **fail-closed**；关键状态不确定时不得正常放行。
5. 通过**水位 + 对账**判定 Fill 完整性；历史不完整时不得普通放行。
6. **验证费用来源后**启用真实费用。
7. **下单时持久化**权威订单方向。
8. **WAL 运维规范**与实现同步交付。
9. `0002` 迁移**按职责分阶段**审查。
10. `OBS-FILL-01..06` 登记为**候选 Finding**，最终级别以影响分析与独立验证为准。
11. **暂不新增独立 Settlement spool**；优先闭合现有 PG `settlements` 状态表与可靠摄取路径。

> ⚠️ 以上 11 条**仅为设计批准**，**尚未施工**；`Phase 3 = PAUSED`，不得据此声称任何修复已完成。

### 6. 本轮强制约束（记录，实施时须遵守）

- 不修改冻结的 `db/migrations/0001_init.up.sql`；只提出并审查新的 `0002_*.up.sql` / `.down.sql`。
- Settlement 必须**同步等待** PG D1 durable COMMIT；**不得**以异步 Settlement spool 替代既有 D1 决策。
- `accounting_effects` 是日 PnL **唯一权威来源**；`pnl_records` 仅审计，**禁止双计**。
- COMMIT 结果不确定时按 `(account_id, settlement_id)` 查询；无法判定则 **Halt**。
- 启动恢复必须在 **Ready 之前**完成。
- 未经批准不得改变 `RiskConfig` 阈值、aggregator、gRPC/proto 契约或交易语义。

### 7. 验收标准（**本轮未执行**，实施后逐项验证）

- [ ] WAL fsync / 损坏 / 截断 / 重复记录 / 内容冲突 / 重放测试通过
- [ ] 成交分页、响应包装、游标与历史缺口验证完成
- [ ] PG UPSERT、外键、唯一约束、事务回滚与迁移测试通过
- [ ] 并发重复 Settlement 不产生第二笔 `accounting_effects`
- [ ] COMMIT 后崩溃恢复不重复入账
- [ ] COMMIT 结果不确定时可查询权威状态，无法判定时 Halt
- [ ] 冷启动无 pending orders 时仍能完成独立 Fill 恢复
- [ ] Fill 缺口 / PG 故障 / 持久 Halt / 关键恢复失败时不误进入 Ready
- [ ] `cargo clippy --all-targets`、`cargo test`、`python -m pytest -q` 在目标版本通过
- [ ] 独立审查者确认修复证据与 Finding 状态

### 8. 下一步

- **本轮到此为止：只登记、不施工。** 等待 Human 明确授权后按批次实施 `R6-F1`（Fill 事实源 + 启动恢复）与 `R6-F2`（D1 事务 + 错误通道）。
- 实施期间每批须：隔离 worktree → 单测 + 变异检查 → 独立审查 → 再提交。
- **状态规则不变**：`P0-RISK-001` 保持 `PARTIAL`；`P0-RISK-004` 不得 `VERIFIED/CLOSED`；新 Finding 在修复并独立验证前保持候选/进行中；**整体 LIVE NO-GO**。 📌（其中「`P0-RISK-004` 不得 `VERIFIED/CLOSED`」为历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

---

## 二-I、MT-P3-02 实施范围与验收标准（2026-10-23 审批基线拆分）

> **来源**：`MASTER_TASKS.md` **§7.7 第三阶段（MT-P3-02）正式审批基线**（Human 2026-10-23 有条件批准）。
> **本节职责**：只承载「**实施范围与验收标准**」；审批裁决、执行边界、阶段放行条件保留在 `MASTER_TASKS.md` §7.7，避免两处维护同一份计划。
> **状态口径**：`实施状态` 由实施者填写（最多 `FIXED`）；`验收状态` **只能**由独立审查者勾选，实施者不得代勾。

### 1. 范围与验收标准

| 编号 | 实施范围 | 验收要求 | 关联候选 | 实施状态 | 验收状态 |
|---|---|---|---|---|---|
| **MT-P3-02-01** | 下单时持久化权威 `BUY_YES` / `BUY_NO`；明确来源与传递路径；禁止默认值 | 方向映射正确；缺失方向可被明确检测；覆盖正常、异常、重启恢复场景 | `OBS-FILL-06` | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-02** | 审查 `0002` 及上下迁移；清理 `spool_entry_id`；按职责拆分；核验字段/约束/索引/FK；提交回滚风险与备份要求 | `0001` 未改；新增结构仅经后续迁移；迁移可上行/下行；清理依据有记录 | `OBS-FILL-01`（部分） | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-03** | WAL 成交事实 → PG `orders` / `fills` 幂等 UPSERT（D2） | 重复重放不产生重复成交/重复账务；同身份同事实幂等；关键字段冲突明确报错不覆盖；投影成功/失败/重试/恢复状态语义清晰 | `OBS-FILL-01`、`OBS-FILL-06` | 🔧 FIXED | ⬜ 待独立核验 |
| **MT-P3-02-04** | PG 不可达/投影失败的 fail-closed 处理；WAL 事实保留；Halt 与安全重试边界 | 失败不得标记已投影；不得静默丢弃成交事实；Halt/重试边界明确可验证 | `OBS-FILL-01`、`OBS-FILL-05` | 🔧 FIXED（投影未接入运行时，接线属 MT-P3-04） | ⬜ 待独立核验 |
| **MT-P3-02-05** | 阶段测试与交付：文件清单、完整 diff、迁移内容、方向测试、UPSERT 测试、重复/冲突/重启测试、PG 故障/重试测试、命令与退出码 | 不以定向测试通过替代阶段整体结论；交付与剩余风险完整 | — | 🔧 报告已提交 | ⬜ 待独立核验 |

### 2. 实施者证据（供核验，不作为验收结论）

**证据文件**：`docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md`

**关键文件**

- `polymarket-rust/.../src/fast/fill_wal.rs`（WAL）
- `polymarket-rust/.../src/fast/fill_projection.rs`（PG UPSERT）
- `polymarket-rust/.../src/fast/order_state.rs`（方向）
- `polymarket-rust/.../src/grpc/service.rs`（下单方向 + 先 WAL 后内存）
- `db/migrations/0002_*.sql`、`0003_*.sql`
- `db/tests/test_trading_schema.py`

**实跑摘要（实施者自证）**

| 项 | 结果 |
|---|---|
| `cargo test`（含真实嵌入式 PG 17.11.0） | **439 passed / 1 ignored** |
| `cargo test ... fill_projection` | 5 passed |
| `cargo clippy --all-targets` | exit 0；21 lib warnings（基线一致） |
| `cargo fmt --check` | exit 1；**73 hunk**（与基线一致，无新增） |
| `python -m pytest -q` | **175 passed** |
| `git diff --check` | exit 0 |

> 实施者未执行：生产迁移、生产 Settlement 写入、真实 CLOB/Data API 调用（`feeRateBps` 语义未验证）。

### 3. 独立核验清单（仅审查者可勾选）

- [ ] 逐行复核 Git diff 与新增迁移，确认 `0001_init.up.sql` 未被修改
- [ ] 确认 `spool_entry_id` 已移除且无残留引用
- [ ] 确认方向缺失/冲突路径无任何默认值兜底
- [ ] 确认 `fills` 幂等键与订单聚合不会重复累加
- [ ] 确认冲突事实未被静默覆盖
- [ ] 确认 PG 不可达/投影失败不会把未持久化事实标记为已投影
- [ ] 确认 `cargo test` / `clippy` / `fmt` / `pytest` 结果与报告一致
- [ ] 确认未接入运行时的部分被如实标注（投影接线属 MT-P3-04）
- [ ] 确认 `OBS-FILL-03` / `OBS-FILL-06` 的定级与状态
- [ ] 确认 `P0-RISK-001` 仍 PARTIAL、`P0-RISK-004` 未 `VERIFIED/CLOSED`、整体 `LIVE NO-GO` 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

### 4. 状态边界

- `FIXED` ≠ `VERIFIED`；本节所有 `实施状态` 均**不构成**验收结论。
- `OBS-FILL-03`（成交分页/包装/500 边界）与 `OBS-FILL-06`（订单方向）为代码级修复，**待独立验证后定级**。
- `OBS-FILL-01` / `OBS-FILL-02` / `OBS-FILL-05` 仍有未完成部分（运行时投影接线、启动恢复门禁、结算错误通道），**保持候选/TODO**。
- `P0-RISK-001` 保持 `PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`；整体 **LIVE NO-GO**。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

---

## 二-J、Round 06 追加审查：MT-P3-02 登记与 MT-P3-03 验收要求（2026-10-23）

> **来源**：Human 2026-10-23「MT-P3-02 实施报告登记与 MT-P3-03 审查任务」。
> **报告**：`docs/PHASE3_MT-P3-02_IMPLEMENTATION_REPORT_2026-10-23.md`
> **报告性质**：实施者证据，**不是独立验收**。
> **本轮性质**：**只登记问题、状态与验收要求**；未实施 MT-P3-03、未修改代码。
> **未 commit、未 push；未执行生产迁移；未启用生产 Settlement 写入。**
> **整体**：🔴 `LIVE NO-GO`。

### 1. 审查前基线核实（本次实测）

| 项 | 实测值 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c` |
| 暂存区 | 空 |
| 已修改（未提交） | 13 个跟踪文件（`+1640 / −142`） |
| 未跟踪 | 8 个（`0002`/`0003` 迁移四件、`fill_wal.rs`、`fill_projection.rs`、两份 Phase 3 文档） |
| `git diff --check` | 退出码 0 |
| 生产迁移 / 生产 Settlement | 未执行 / 未启用 |

> 报告 HEAD 仅作参考；**独立审查必须基于当前实际工作区**重跑 `git diff` 与测试。

### 2. 实施者报告声明（自述，待独立核验）

| # | 声明 | 证据位置 | 状态 |
|---|---|---|---|
| 1 | Fill WAL：追加、`fsync`、校验、重放、冲突、轮转、受控清理 | `src/fast/fill_wal.rs` | 待独立核验 |
| 2 | 成交摄取：`poll_trades` 分页、包装、游标、去重 | `src/fast/market_events.rs` | 待独立核验 |
| 3 | 订单方向：`OrderState.direction` + 严格校验 + 下单接入 | `src/fast/order_state.rs`、`grpc/service.rs` | 待独立核验 |
| 4 | 迁移：重写 `0002`、新增 `0003` | `db/migrations/` | 待独立核验 |
| 5 | PG 投影：`FillProjectionRepo` 幂等 UPSERT | `src/fast/fill_projection.rs` | 待独立核验 |
| 6 | 测试：Rust 439 passed / 1 ignored；Python 175 passed | 实施报告 §6 | 待独立复现 |

### 3. Finding 状态（冻结口径）

| ID | 当前状态 | 禁止动作 | 说明 |
|---|---|---|---|
| `MT-P3-01` | `FIXED — PENDING INDEPENDENT REVIEW` | 不得 `VERIFIED` / `CLOSED` | 测试通过≠验收通过 |
| `MT-P3-02` | `FIXED — PENDING INDEPENDENT REVIEW` | 同上 | 同上 |
| `P0-RISK-001` | `PARTIAL` | 不得升级/关闭 | 生产结算源、生产结算身份、持久化与恢复链未闭环 |
| `P0-RISK-004` | 未 `VERIFIED/CLOSED` | 不得关闭 | 广播成功≠消费者可靠处理/持久化（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`） |
| `OBS-FILL-03` | `FIXED（代码级；待独立验证）` | 不得仅凭 WireMock 关闭 | 真实 API 语义未验证 |
| `OBS-FILL-04` | `TODO（候选；费用来源待验证）` | 不得宣称真实费用计算完成 | `feeRateBps` 与实际费用关系未验证 |
| `OBS-FILL-06` | `FIXED（代码级；待独立验证）` | 不得关闭 | 需验证来源、持久化、缺失处理、冲突、重启 |

### 4. MT-P3-02 独立审查清单

- [ ] 1. `FillProjectionRepo` 是否真实实现**事务性、幂等 UPSERT**
- [ ] 2. `orders.filled_size` 是否**仅在首次成功插入成交**时增加
- [ ] 3. 冲突成交是否**拒绝覆盖**已有数据
- [ ] 4. 整批失败是否**可靠回滚**（无部分投影）
- [ ] 5. 订单方向 / `client_order_id` 缺失时是否**拒绝投影**
- [ ] 6. `0002` / `0003` 是否符合冻结的 `0001` 基线（未改 `0001`）
- [ ] 7. 迁移回滚是否会删除已写入的审计信息或必要状态
- [ ] 8. WAL 归档清理是否**只允许**清理已确认持久化投影的归档
- [ ] 9. `git diff` 是否包含**未被报告覆盖**的未提交/未跟踪变更
- [ ] 10. 报告测试结果是否可从**当前代码与测试配置**复现

### 5. MT-P3-03 审查任务与验收要求

| 编号 | 验收要求 | 状态 |
|---|---|---|
| **MT-P3-03-01** | D1 原子事务：`accounting_effects`、`settlements`、`fills` 同一事务原子提交 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-02** | 结算幂等：`(account_id, settlement_id)` 唯一身份；重复请求、冲突内容、并发重复结算 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-03** | Preview/Commit：COMMIT 前无可逆内存修改；COMMIT 后才内存提交与 `report_pnl` | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-04** | 错误传播：`apply_settlement` 与消费者不忽略错误、不伪装成功、不丢弃失败 | 🔧 实施者声明 FIXED（代码 + 真实 PG 测试；待独立核验） |
| **MT-P3-03-05** | 恢复与 Halt：持久化 Halt 写入、重启恢复、受控清除；普通启动不得覆盖已有 Halt | 🔧 实施者声明 FIXED（仓储 + 启动读取；整体启动门禁仍属 MT-P3-04） |

### 6. 必须提供的测试证据

- [x] 重复结算与冲突结算（`cargo test settlement_repo`，10 passed）
- [x] 并发重复结算（同上；并发仅一笔 `Applied`）
- [x] 数据库事务失败及回滚（同上；中途冲突 → effect/settlement 均无残留）
- [ ] COMMIT 后崩溃与重启恢复（仅**模拟** COMMIT 已成功但客户端收到错误 + `query_state` 恢复；真实进程崩溃/重启恢复属 MT-P3-04，未验证）
- [x] COMMIT 结果不明确时的幂等查询
- [x] 每日 PnL 不重复累计（`AlreadyApplied` 不重复 `report_pnl`）
- [x] Fill 状态、结算状态与账务效果一致性
- [x] `apply_settlement` 错误传播（`mt_p3_03` 6 passed）
- [x] 持久化 Halt 的恢复与清除约束（仓储级 + 启动读取；完整启动门禁未验证）

> 测试证据必须包含**实际命令、退出码与原始输出摘要**；未运行项须明确声明，不得引用历史结果替代。
> 本轮证据见 `docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md` §5（命令与退出码）。

### 7. 状态管理规则

1. 必须区分 `OPEN` / `PARTIAL` / 实施者声明 `FIXED` / 独立验证 `VERIFIED` / `CLOSED`。
2. 不得将实施者自述直接升级为 `VERIFIED`。
3. 不得因进入 MT-P3-03 而关闭 `MT-P3-01`、`MT-P3-02` 或现有 P0 Finding。
4. 生产结算身份未确认、启动恢复门禁未闭环前，整体保持 **`LIVE NO-GO`**。

### 8. 本轮结论

- 本轮**只登记**问题、状态与验收要求；**未实施 MT-P3-03**、未修改代码、未关闭任何 Finding。
- `MT-P3-01` / `MT-P3-02` = `FIXED — PENDING INDEPENDENT REVIEW`。
- `OBS-FILL-03` / `OBS-FILL-06` = 代码级 `FIXED`，**待独立验证**。
- `OBS-FILL-04` 保持候选（费用来源待验证）。
- `P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`；整体 **`LIVE NO-GO`**。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

### 9. MT-P3-03 实施登记（2026-10-29，实施者自证，非独立验收）

> **性质**：仅登记实施者提交的证据与状态；**未**将任何 Finding 标为 `VERIFIED` / `CLOSED`。
> **报告**：`docs/PHASE3_MT-P3-03_IMPLEMENTATION_REPORT_2026-10-29.md`。

| 项 | 实施者状态 | 独立核验 |
|---|---|---|
| **MT-P3-03** | `FIXED — PENDING INDEPENDENT REVIEW` | ⬜ 待核验 |
| `MT-P3-03-01` ~ `MT-P3-03-05` | 代码 + 真实 PG 测试已完成 | ⬜ 待核验 |
| `OBS-FILL-05` | 代码级 `FIXED`（错误显式返回、消费者不再丢弃、关键故障 fail-closed） | ⬜ 待验证，**不得关闭** |
| `OBS-FILL-07`（生产 `settlement_id`） | ⬜ **未解决**（POC-3 前禁止推导） | ⬜ 阻塞 |
| `OBS-FILL-04`（费用口径） | ⬜ **仍为候选** | ⬜ 未验证 |

**实施要点**

1. `SettlementRepo` 在**单事务**内写 `settlements` / `accounting_effects` / `fills`；`(account_id, settlement_id)` 为唯一身份，重复请求 `AlreadyApplied`、内容冲突 `Conflict`（不覆盖）。
2. `apply_settlement` 返回 `Result<SettlementOutcome, SettlementError>`；PG 模式严格 `Preview（只读）→ COMMIT → 内存 commit → report_pnl`；`AlreadyApplied` 不重复 `report_pnl`。
3. 缺 `settlement_id`、成交身份/方向不完整、内容冲突、PG 不可达/DB 错误 → `Err` + 持久化 Halt（`settlement_gate_state`）；非法输入仅 `Err(InvalidInput)`，不 Halt。
4. COMMIT 结果不确定 → `query_state(account_id, settlement_id)` 判定；已 `ACCOUNTED` 则幂等恢复内存且不重复计 PnL；无法判定 → Halt + `Uncertain`。
5. 未新增 Settlement spool；重试复用 `settlements(PENDING/RETRYABLE)` 与 `attempt_count/next_attempt_at/last_error`。

**仍未完成（不得据此宣称闭环）**

- 生产 `settlement_id` 未定 → 生产 D1 结算保持 fail-closed。
- `FillProjectionRepo` 运行期接线、`fill_ingest_state` 水位、WAL/PG/对账完整性纳入 `Ready` 门禁 → **MT-P3-04**。
- 真实进程崩溃/重启恢复未验证（仅模拟 COMMIT 歧义 + 仓储级 Halt 恢复）。
- 真实 CLOB/Data API 分页与 `feeRateBps` 语义未验证。

## 二-K、Round 07：Phase 3 四文件代码审查登记（2026-10-30）

> **来源**：`C:\Users\32389\Downloads\MASTER_TASKS_P3_CODE_REVIEW.md`（逐字归档：`docs/PHASE3_CODE_REVIEW_2026-10-30.md`，SHA-256 一致）。
> **审查对象**：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs` 的既有静态审查记录。
> **性质**：审查发现 / 待验证项，**不代表均已在运行时复现**；本轮**只登记**，未修改代码、未关闭任何 Finding。
> **状态**：🔴 `LIVE NO-GO` 不变；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

### 1. P0（必须优先，未闭合）

| 编号 | 主题 | 关键要求（摘要） | 状态 | 来源 |
|---|---|---|---|---|
| `MT-P3-RV-001` | Settlement COMMIT ambiguity 与恢复 | 区分“明确 COMMIT 失败”与“结果不确定”；歧义时按 `(account_id, settlement_id)` 查询持久化状态；仅确认 `Accounted` 才能恢复 `AlreadyApplied`；查询失败、状态未知或内存恢复失败必须 fail-closed/Halt；`FillLedger.commit_settlement()` 错误不得被忽略；不得重复记账或重复 `report_pnl` | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30，报告 `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md` 第 222 行明示不得据此 VERIFIED/CLOSED；代码首次入库 `a692590`；2026-11-07 Round 08 静态审查非独立验证；已被 2026-12-27 独立复审取代） | SR-001、SVC-02 |
| `MT-P3-RV-002` | `FillLedger::record()` 原子幂等 | 拒绝空 `trade_id`；相同 ID 相同内容 → Duplicate，不重复累计 order；相同 ID 不同内容 → Conflict，不覆盖原成交；seen IDs / fills / orders 聚合必须原子一致；WAL replay 的 claim 与 record 不得存在“已 claim、未写入、重放又跳过”的窗口 | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30，报告 `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md` 第 222 行明示不得据此 VERIFIED/CLOSED；代码首次入库 `a692590`；2026-11-07 Round 08 静态审查非独立验证；已被 2026-12-27 独立复审取代） | FR-001/003/004 |
| `MT-P3-RV-003` | Preview / Commit 必须绑定相同成交快照 | Preview 生成稳定快照/摘要；Commit 校验完整成交集合身份及关键字段（`trade_id`、order identity、token、side、size、price、fee 及计算字段）；Preview→Commit 必须有可证明的并发隔离策略，不能只依赖注释；固定遍历/累加顺序，明确金额精度与规范化比较策略；成交集合不同但数量/总 PnL 相同必须拒绝 | ✅ **VERIFIED（2026-12-27；仅针对本行已修复子项，OPEN 子项 `SR-003`/`SR-002`/`FR-007` 不在本次 VERIFIED 范围内；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**（原登记「🔧 FIXED — 待独立复审」，Batch 1 实施者自证 2026-10-30，报告 `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md` 第 222 行明示不得据此 VERIFIED/CLOSED；代码首次入库 `a692590`；2026-11-07 Round 08 静态审查非独立验证；已被 2026-12-27 独立复审取代） | FR-002/008 |
| `MT-P3-RV-004` | 生产启动必须强制 PG 与完整账务恢复 | 显式区分 production 与 paper/test；Production 下 DB URL 缺失、连接/schema 初始化失败、持久化状态无法读取，均不得 READY；Production 不得静默退化到内存结算；READY 前完成 WAL replay/completeness、Fill Projection recovery、`accounting_effects` 驱动的 runtime PnL recovery、未完成 settlement 检查/恢复、StateSync；任一必要恢复失败或结果不确定，保持非 READY | ⚠ **任务级整体不标 VERIFIED**：`SRV-001` 已单独 ✅ **VERIFIED（2026-12-27；复审人 WorkBuddy (senior-developer) non-implementer，依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）**；`SRV-002` 仍 OPEN，任务级整体待 SRV-002 口径裁定（原登记「门禁已实现；恢复链由 MT-P3-04（`b631f1c`）交付；RV-004 本身无独立复审」，2026-10-30；已被 2026-12-27 独立复审取代） | SRV-001/002 |

> **复审注意项与勘误（2026-12-27）**：`MT-P3-RV-002` —— 10-30 实施者报告 `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md` §7.2（第 194 行）称 `known_trade_matches` **忽略** `filled_at`，但代码 `polymarket-rust/polymarket-rust/src/fast/fill_records.rs:541-552` 实际**会比较** `filled_at`。**独立复审裁定**：§7.2 表述错误，代码确实比较 `filled_at`，与 `record` 同口径且有 `existing_filled_at` 回退（`service.rs:1621`），行为正确；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md` §3，原始复审包见 `docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md` §2.2。

### 2. P1（账务完整性、状态机、运行恢复）

| 编号 | 主题 | 关键要求（摘要） | 状态 | 来源 |
|---|---|---|---|---|
| `MT-P3-RV-005` | Service `AlreadyApplied` / `Ambiguous` 路径错误处理 | `FillLedger` commit 失败必须返回错误并 Halt/保持非 READY；不得 `warn!` 后返回成功；不得重复 `report_pnl` | ⬜ TODO（未修复） | SVC-01/02 |
| `MT-P3-RV-006` | `SettlementRepo` 幂等与数据完整性 | 空 `trade_id` 拒绝并核对 DB 唯一索引；`AlreadyApplied` 比较完整 fills 集合与 settlement canonical fields；已有 `accounting_effects` 时验证 settlement 行及 `accounting_effect_id` 关联；验证 `FillFact` 的 size/price/fee/`fee_rate_bps`/`filled_at`；重复成交冲突比较 `limit_price`、`fee_rate_bps`、`filled_at` 等账务关键字段；`mark_retryable` 检查 affected rows；`mark_failed` 不得将已有 effect 的 settlement 标为 FAILED；`clear_halt` 验证授权、恢复条件和审计 | ⬜ TODO（未修复） | SR-003 ~ SR-010 |
| `MT-P3-RV-007` | 数值精度与合法性 | 不得用固定 `format!("{v:.6}")` 无差别转换所有金额/数量；为 PnL、size、price、fee、outcome 定义字段级精度、舍入与存储策略；校验 finite、范围和 side；未知 side 不得默认为 0 PnL；Preview/Commit 使用稳定顺序与规范化金额策略；先核对 DB schema/CLOB 精度，不得擅改交易语义 | ⬜ TODO（未修复） | SR-002、FR-006/007/008 |
| `MT-P3-RV-008` | `FillRecord` 生命周期与逐笔结算口径 | 核对 `FillRecord::new()` 所有调用方，确认其代表真实成交还是订单占位，未确认前不得直接改状态；统一 `settle()` 与 `settle_by_token_with_pnl()` 的逐笔 PnL 口径；找不到订单聚合不得静默跳过；明确 Filled/Settled/Cancelled 状态机，禁止非法终态转换 | ⬜ TODO（未修复） | FR-005/009/011/012 |
| `MT-P3-RV-009` | 后台 `TradingGate` 与 Recovery 收敛 | 后台对账恢复一致后必须有明确 `Reconciling→Ready` 路径；recovery 有 actions 时即使 `applied=0` 也要检查结果并执行必要复核；`apply_recovery` 区分成功/部分成功/失败；预留重建返回明确结果并校验 token 级额度；Poller 健康状态纳入统一 Ready 条件；Halt 保持闩锁语义 | ⬜ TODO（未修复） | SRV-003/004/005/010 |
| `MT-P3-RV-010` | 凭证与 `MarketEventPoller` Fail-Closed | Secret 文件未配置时才按明确策略允许 env fallback；已配置但读取失败不得静默回退；Poller 启用但 Token 列表为空/注册表失败时，按成交采集依赖决定启动失败或非 READY | ⬜ TODO（未修复） | SRV-006/007 |
| `MT-P3-RV-011` | Fill Projection 与 watermark 生产接线 | 核实 `FillProjectionRepo` 生产接线、`fill_ingest_state` watermark、启动 completeness reconciliation；若其他模块已完成，提供真实调用链和测试证据，不重复实现；重启后能证明 WAL 与 PG projection 完整一致，watermark 不越过未持久化成交 | ⬜ TODO（MT-P3-04 范围） | MT-P3-03 报告未完成项、SRV-002 |

### 3. P2（边界与审计完善）

| 编号 | 要求 | 状态 |
|---|---|---|
| SR-011 | `u64 → i64` 时间戳转换前检查范围 | ⬜ TODO |
| SR-012 | `fills_updated` 只统计真实更新 | ⬜ TODO |
| SR-013 | PG 测试隔离 schema/唯一数据，避免固定 ID 污染 | ⬜ TODO |
| FR-010 | 明确 slippage 加权口径 | ⬜ TODO |
| SRV-008/009 | 保留 Secret 读取错误上下文（不泄密）；Recovery 输出逐项 `applied/skipped/failed` | ⬜ TODO |

### 4. 与既有条目 / 任务的关系

1. `OBS-FILL-05`：仍为代码级 `FIXED`，但 `RV-001` / `RV-005` 指出残留缺陷（`AlreadyApplied` 与 Ambiguous 分支内存 commit 失败仅 `warn!` 后返回成功）→ **不得关闭**，等待修复与独立复审。
2. `MT-P3-03`：状态口径调整为 `FIXED — PENDING INDEPENDENT REVIEW`，但附注 **4 项 P0（RV-001/002/003/004）未闭合，禁止验收/关闭**。
3. `MT-P3-RV-004` / `RV-011` 与 **MT-P3-04** 高度重叠；MT-P3-04 仍未批准，其验收范围至少应覆盖这两项。
4. `RV-007`（数值精度）与 `OBS-FILL-04`（费用来源）相关但不等同；`OBS-FILL-04` 仍为候选。
5. 审查独立确认 `CHECKSUMS.txt` 中 0001 SHA 与 `schema_migrations` placeholder checksum 问题（与 MT-P3-03 报告 §8.4 一致）；**禁止修改 frozen `0001` 来掩盖**。

### 5. 关闭条件（引自审查 §5）

每项必须附：commit、修改文件、测试名称与**实际输出**、数据库/重启/并发证据、独立复审结果。
实施报告或单元测试数量**不足以**关闭 P0；`pytest` 因环境/fixture 初始化失败**不得**记为通过。

### 6. 本轮结论

- 本轮**只登记**审查发现；**未修复**、**未关闭**任何 Finding，未修改任何代码。 📌 历史表述（2026-10-30）；2026-12-27 Human 裁定已将 `MT-P3-RV-001/002/003` 改为 `FIXED — 待独立复审`、`RV-004` 改为「门禁已实现；恢复链由 MT-P3-04（`b631f1c`）交付；RV-004 本身无独立复审」；子项 `SR-002`/`SR-003`/`FR-007`/`SRV-002` 仍 OPEN。原计数不作重写。📌 **2027-01-01 勘误**：上述「待独立复审 / 无独立复审」为 2026-12-27 复审**前**状态 —— 该独立复审已于 2026-12-27 完成（WorkBuddy，非实施者），verdict 已回填 §二-K §1（详见 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`）；4 个 OPEN 子项维持 OPEN。
- 修复需**另行授权**；建议顺序 `RV-001 → RV-003 → RV-002 → RV-004 → P1`。
- P0 未闭合前，不得将 MT-P3-03 表述为“可验收”，不得声称启动恢复链路闭环。

## 二-L、Round 07b：四文件静态审查 Findings 明细（2026-10-30）

> **来源**：`C:\Users\32389\Downloads\BUGTRACKER_P3_FOUR_FILE_FINDINGS.MD`；逐字归档 `docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md`（SHA-256 `C8DA86AC…`，见归档文件）。
> **审查对象**：`settlement_repo.rs`、`fill_records.rs`、`service.rs`、`server.rs`。
> **性质**：基于既有源码静态审查记录；初始状态沿用源文件（默认 `OPEN` / `NEEDS-VERIFICATION`）。2026-10-30 **Batch 1 修复**的项已在表中标注 `FIXED-PENDING-REVIEW`（实施者声明，**未** `VERIFIED`/`CLOSED`），证据见 §9。📌 **2026-12-27 独立复审回填**：其中 `SR-001`、`SVC-02`、`FR-001`、`FR-003`、`FR-004`、`FR-002`、`FR-008`、`SRV-001` 共 8 项已升 `VERIFIED`（依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`，§9 状态汇总表同步）；`SR-003`、`SR-002`、`FR-007`、`SRV-002` 仍保持 OPEN。
> **与 §二-K 的关系**：§二-K 为**任务级**汇总（`MT-P3-RV-001~011`）；本表为**文件级**明细（`SR/FR/SVC/SRV`）；二者为多对多映射（见 §7）。
> **状态定义**（源文件口径）：`OPEN`＝未修复；`FIXED-PENDING-REVIEW`＝实施者称已修复待复审；`NEEDS-VERIFICATION`＝依赖调用方/DB/运行时确认；`VERIFIED`＝独立复审与验收通过；`CLOSED`＝满足关闭条件并留证。

**总量**：39 项 = P0 **8** + P1 **22** + P2 **9**；其中 `OPEN` 31、`NEEDS-VERIFICATION` 8。

### 1. A. `settlement_repo.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SR-001` | P0 | COMMIT 错误未充分区分确定失败与 ambiguity；真实 ambiguity 查询恢复路径需验证 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `SR-002` | P0 | `num(f64)` 固定六位小数格式化，可能损失 PnL/size/price/fee/outcome 精度 | OPEN（📌 2026-12-27 勘误：字面 `num(f64)` 固定 6 位在 `settlement_repo.rs:1878-1906` 已换成字段级 `quantize` scale，文字滞后；未逐项验证关闭） |
| `SR-003` | P1 | 未验证空 `trade_id`，唯一索引仅对 `trade_id <> ''` 生效 | OPEN |
| `SR-004` | P1 | `AlreadyApplied` 未比较完整 fills 集合身份 | OPEN |
| `SR-005` | P1 | 已有 `accounting_effects` 时未完整验证 settlement canonical fields 与 effect 关联 | OPEN |
| `SR-006` | P1 | `FillFact` 的 size/price/fee/`fee_rate_bps`/`filled_at` 验证不完整 | OPEN |
| `SR-007` | P1 | `mark_retryable` 未检查 UPDATE affected rows | OPEN |
| `SR-008` | P1 | `mark_failed` 未充分检查 `accounting_effects`，可能错误标记已有 effect 的 settlement | OPEN |
| `SR-009` | P1 | 重复成交冲突字段不足，缺 `limit_price`/`fee_rate_bps`/`filled_at` 等关键字段 | OPEN |
| `SR-010` | P1 | `clear_halt` 只检查 actor 非空；授权、恢复条件、审计需确认 | NEEDS-VERIFICATION |
| `SR-011` | P2 | `u64 → i64` 时间戳转换可能截断 | OPEN |
| `SR-012` | P2 | `fills_updated` 统计可能不准确 | OPEN |
| `SR-013` | P2 | 固定 account/settlement 测试 ID 且未清理，重复运行可能受旧数据影响 | OPEN |

### 2. B. `fill_records.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `FR-001` | P0 | 重复 `trade_id` 可能覆盖 fill 明细却再次累计 order 聚合 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `FR-002` | P0 | Preview/Commit 只比较数量和 `actual_pnl.to_bits()`，未验证成交集合身份；并发隔离依赖调用方注释 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `FR-003` | P1 | WAL rebuild 先 `claim_trade` 再 `record`，后续失败可能导致重放跳过成交 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `FR-004` | P1 | fills / orders / seen_trade_ids 多锁更新不原子 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `FR-005` | P1 | `FillRecord::new()` 创建即 `Filled`，需核对是否可能代表未成交订单 | NEEDS-VERIFICATION |
| `FR-006` | P1 | `compute_pnl()` 未知 side 返回 `0.0`，fail-open | OPEN |
| `FR-007` | P1 | size/price/fee/PnL/聚合值缺统一 finite 与范围校验 | OPEN |
| `FR-008` | P1 | 浮点 bit 比较与 `HashMap` 累加顺序可能导致账务比较不稳定 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `FR-009` | P1 | `settle()` 与 `settle_by_token_with_pnl()` 逐笔 PnL 口径不一致 | OPEN |
| `FR-010` | P2 | `total_slippage_pct` 简单累加百分比，缺加权口径 | OPEN |
| `FR-011` | P2 | 找不到订单聚合时静默跳过 | OPEN |
| `FR-012` | P2 | settle / cancel 缺统一终态保护 | OPEN |

### 3. C. `service.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SVC-01` | P0 | `AlreadyApplied` 路径 `FillLedger` commit 失败只 `warn`，仍可能返回成功 | 🔧 FIXED-PENDING-REVIEW（2026-10-30 Batch 1；本次 Batch-1 复审未纳入） |
| `SVC-02` | P0 | Ambiguous COMMIT 查询 `Accounted` 后忽略 `FillLedger` commit 错误 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `SVC-03` | P1 | PG path `count==0` 时 `Pending/Retryable` 可能被当作成功 noop | NEEDS-VERIFICATION |
| `SVC-04` | P1 | consumer 错误路径是否可靠触发 Halt、Halt 持久化失败如何处理需验证 | NEEDS-VERIFICATION |

### 4. D. `server.rs`

| ID | 优先级 | Finding | 状态 |
|---|---|---|---|
| `SRV-001` | P0 | PG URL 缺失或 `SettlementRepo` 初始化失败仍继续启动，可能进入 READY | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW，2026-10-30 Batch 1） |
| `SRV-002` | P0 | 启动代码未展示 WAL/Projection/PnL/未完成 settlement 完整恢复闸门 | ⚠️ 门禁已实现；恢复链未实现（依赖 MT-P3-04）— **仍 OPEN**（📌 2026-12-27 勘误：OPEN 理由「恢复链未实现」口径滞后于 HEAD，`run_startup_recovery_with_lifecycle` 已接线 `startup_gate.rs:441-500` / `bin/server.rs:718-781`；残余范围待单独逐项裁定） |
| `SRV-003` | P1 | 后台对账恢复一致但未进入复核分支时，可能无法从 `Reconciling` 回 `Ready` | OPEN |
| `SRV-004` | P1 | recovery 有 actions 但 `applied=0` 时可能跳过恢复后复核 | NEEDS-VERIFICATION |
| `SRV-005` | P1 | 预留额度重建缺明确结果/额度校验 | NEEDS-VERIFICATION |
| `SRV-006` | P1 | Secret 文件已配置但读取失败时静默回退环境变量 | OPEN |
| `SRV-007` | P1 | Poller 启用但注册表读取失败时以空 Token 列表继续 | OPEN |
| `SRV-008` | P2 | Secret 文件读取错误原因被 `.ok()` 丢弃 | OPEN |
| `SRV-009` | P2 | 启动恢复只记录动作数量，缺逐项结果 | OPEN |
| `SRV-010` | P2 | Poller 健康状态未形成统一 Ready 恢复条件 | NEEDS-VERIFICATION |

### 5. E. 跨文件依赖（源文件 §E）

1. `SR-001` ↔ `SVC-02`：Repository COMMIT ambiguity 与 Service `AlreadyApplied` **必须一起修复**。
2. `FR-001/003/004` ↔ WAL replay / Fill Projection：防止漏记或重复累计。
3. `FR-002/008` ↔ `SVC-01/02`：Preview/Commit 快照与 Service commit 处理必须闭环。
4. `SR-002` ↔ `FR-007/008`：DB 精度与 FillLedger 数值策略必须一致。
5. `SRV-001/002` ↔ POC-3：生产 DB 与完整恢复是 READY 前置；生产 `settlement_id` 未解决前仍 `LIVE NO-GO`。
6. `SRV-003/004/005/010` ↔ `TradingGate`：后台恢复、预留重建与 Ready 收敛统一验收。

### 6. F. 修复批次（源文件 §F，**未授权执行**）

| 批次 | 范围 |
|---|---|
| Batch 1（P0） | `SR-001/002`、`FR-001/002`、`SVC-01/02`、`SRV-001/002` |
| Batch 2（P1） | `SR-003~010`、`FR-003~009`、`SVC-03/04`、`SRV-003~007` |
| Batch 3（P2） | `SR-011~013`、`FR-010~012`、`SRV-008~010` |

### 7. `MT-P3-RV-*` ↔ 文件级明细映射

| 任务级（§二-K） | 文件级明细（本节） |
|---|---|
| `RV-001` | `SR-001`、`SVC-02` |
| `RV-002` | `FR-001`、`FR-003`、`FR-004`、`SR-003` |
| `RV-003` | `FR-002`、`FR-007`、`FR-008` |
| `RV-004` | `SRV-001`、`SRV-002` |
| `RV-005` | `SVC-01`、`SVC-02` |
| `RV-006` | `SR-003 ~ SR-010` |
| `RV-007` | `SR-002`、`FR-006`、`FR-007`、`FR-008` |
| `RV-008` | `FR-005`、`FR-009`、`FR-011`、`FR-012` |
| `RV-009` | `SRV-003`、`SRV-004`、`SRV-005`、`SRV-010` |
| `RV-010` | `SRV-006`、`SRV-007` |
| `RV-011` | 明细单未单列（见 MT-P3-03 报告未完成项、`SRV-002`） |
| **未映射** | `SVC-03`、`SVC-04`（`RV` 汇总未单列，须并入修复批次） |
| P2 汇总 | `SR-011~013`、`FR-010`、`SRV-008/009` |

### 8. 本轮结论

- 本节**只登记**；39 项均**未修复**（`OPEN` / `NEEDS-VERIFICATION`），**未关闭**任何 Finding，未修改代码。 📌 历史表述（2026-10-30）；2026-12-27 Human 裁定已将 `MT-P3-RV-001/002/003` 改为 `FIXED — 待独立复审`、`RV-004` 改为「门禁已实现；恢复链由 MT-P3-04（`b631f1c`）交付；RV-004 本身无独立复审」；子项 `SR-002`/`SR-003`/`FR-007`/`SRV-002` 仍 OPEN。原计数不作重写。
- 审查新增暴露的 P0：`SR-002`（精度）、`FR-001`（order 聚合重复累计）、`SVC-01/02`（内存 commit 错误被吞）、`SRV-001`（生产可能带病 READY）。
- 关闭条件（源文件 §G）：每项须记录 commit、修改文件、测试名称与**真实输出**、数据库/重启/并发证据、独立复审结果；不得仅凭实施报告或单测数量关闭 P0；测试因环境初始化失败未执行成功**不得**记为通过。
- `LIVE NO-GO` 不变；`P0-RISK-001 = PARTIAL`；`P0-RISK-004` 未 `VERIFIED/CLOSED`。 📌（历史表述，2026-10-19～10-30；已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ **VERIFIED**，生产结算源（UMA / C2 / C3）仍 ⛔ **BLOCKED**；Human 2026-12-27 裁定以该独立判为准；见 `docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、修复提交 `fe53960`）

### 9. Batch 1 修复登记（2026-10-30，实施者自证）

> 依据：`OPENCODE_INSTRUCTIONS_P3_FOUR_FILE_REMEDIATION.md` §3；仅 Batch 1。
> 报告：`docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md`。
> 状态为**实施者声明**；**不得**据此 `VERIFIED`/`CLOSED`。 📌 **2026-12-27 独立复审回填**：下表 `SR-001`、`SVC-02`、`FR-001`、`FR-003`、`FR-004`、`FR-002`、`FR-008`、`SRV-001` 共 8 项已升 `VERIFIED`（`SVC-01` 未纳入本次复审，仍 `FIXED-PENDING-REVIEW`；`SRV-002` 仍 OPEN）；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`。

| Finding | 修复要点 | 状态 |
|---|---|---|
| `SR-001` | COMMIT 错误 → `Ambiguous`；COMMIT 前失败保持确定分类；服务层逐状态处理 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `SVC-01` / `SVC-02` | 所有 `Accounted` 内存 commit 失败 → Halt + `LedgerCommit` | `SVC-01` FIXED-PENDING-REVIEW（本次未纳入复审）；`SVC-02` ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `FR-001` | 拒绝空 `trade_id`；`Duplicate`/`Conflict`；订单聚合不重复累计 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `FR-003` | 移除 claim→record 两步；WAL 重放单次原子入账 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `FR-004` | 单 `RwLock<LedgerInner>` 覆盖 fills/orders/seen | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `FR-002` | Preview 稳定快照 + 摘要；Commit 全量校验 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `FR-008` | 稳定排序累加 + bit 摘要；无 epsilon | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `SRV-001` | `TRADING_ENV` 显式化；production 缺 DB/仓储/Halt 不可读 → 启动失败 | ✅ VERIFIED（2026-12-27；WorkBuddy (senior-developer) non-implementer；依据 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`；原 FIXED-PENDING-REVIEW） |
| `SRV-002` | 启动恢复**门禁**已实现；恢复链本体未实现 → production 必然 fail-closed | ⚠️ 仍 OPEN（MT-P3-04；📌 2026-12-27 勘误：OPEN 理由「恢复链未实现」口径滞后于 HEAD，见 §二-L 文件级明细表） |

**证据（2026-10-30）**

- `cargo test`（真实 PG 17.11）：**477 passed / 1 ignored / 0 failed**（lib 454 + bin 4 + p0 18 + doctest 1）。
- `cargo clippy --all-targets`：exit 0；lib 21 warnings + 19 duplicates（基线，无新增）。
- `cargo clippy --all-targets -- -D warnings`：exit 101；**仅** 21 项既有 warning，被提升为 error。
- `cargo fmt --check`：exit 1；**72 hunk**（基线 73，净 −1，无新增；逐文件见报告 §6.1）。
- `git diff --check`：exit 0。
- `pytest`：环境失败（`initdb`），不记为通过。

**待裁决**

- `SR-002`（精度）在审查 §F 属 Batch 1，但执行指令 §3 未列 → 本次未改；需确认归属。
- `SRV-002` 恢复链依赖 **MT-P3-04（未批准）**；在其完成前 production 不得启动（预期行为）。


## 二-M、Round 08：六文件源码审查 Bugtracker（2026-11-07）

> **审查范围**：`fill_records.rs`、`service.rs`、`executor.rs`、`settlement_repo.rs`、`startup_gate.rs`、`server.rs`。
> **审查方式**：实际源码静态审查；**未重新运行测试**，不代表测试已通过。
> **当前状态**：🔴 **`LIVE NO-GO`**。
> **登记性质**：初始登记 26 项全部 `OPEN`；**Batch A（2026-11-07）** 后 7 项为 `FIXED_PENDING_REVIEW`、1 项 `BLOCKED`（见 §10），其余仍 `OPEN`；未关闭任何条目。
> **总任务清单**：`MASTER_TASKS.md` **§7.11**。
> **统计**：P0 **3** / P1 **15** / P2 **8** = **26**。

### 1. 状态定义

| 状态 | 含义 |
|---|---|
| `OPEN` | 已确认问题，尚未修复 |
| `IN_PROGRESS` | 正在整改 |
| `FIXED_PENDING_REVIEW` | 实施者报告已修复，待独立审查 |
| `VERIFIED` | 源码、测试及验收证据全部通过 |
| `BLOCKED` | 被外部依赖或环境阻塞 |
| `DEFERRED` | 经批准延后 |

> **不得**仅凭实施者报告将状态改为 `VERIFIED`。
>
> **D9-A 别名映射（2026-12-25）**：新条目使用 canonical `FIXED`；历史 `FIXED_PENDING_REVIEW` ≡ `FIXED`、`OPEN` ≡ `TODO`（旧行留痕保留，不改写历史）；`VERIFIED` 仍仅由非实施者判定（红线不变）。

### 2. P0 — 上线阻断（3 项，均 `OPEN`）

#### P0-01 — `AlreadyApplied` 未验证成交集合身份

- **Status**：`FIXED_PENDING_REVIEW`（Batch A / 2026-11-07）｜**Priority**：P0｜**Files**：`settlement_repo.rs`、`service.rs`
- **现象**：`AlreadyApplied` 主要比较 Settlement canonical fields / PnL，未完整验证本次请求与 DB 成交集合。
- **风险**：不同 fills 集合可能被识别为同一结算，导致 DB 与内存状态不一致。
- **修复要求**：
  - 建立稳定 Fill Set Digest；
  - 覆盖 `trade_id`、`order_id`、`side`、token、price、size、fee、`filled_at`；
  - `AlreadyApplied` 完整比较持久化成交集合；
  - 不一致 → `Conflict` / Halt；
  - 不得提交内存 Preview。
- **测试**：不同 `trade_id`、相同 PnL；同集合重试；DB 缺失成交；DB 多出成交；成交字段不一致。
- **验收证据**：`[ ]` 源码 diff｜`[ ]` 定向测试｜`[ ]` 并发/重放测试｜`[ ]` 独立复审

#### P0-02 — Server 未证明接入 FillWal

- **Status**：`IN_PROGRESS`（Batch B：装配/replay/挂载/门禁已实现；completeness reconciliation 与进程级启动测试未完成）｜**Priority**：P0｜**Files**：`server.rs`、`service.rs`、`startup_gate.rs`
- **现象**：Service 默认 `fill_wal=None`；Server 启动路径未证明完成 WAL 创建、replay、reconciliation 与挂载。
- **风险**：进程崩溃时可能丢失已处理但未持久化的成交事实。
- **修复要求**：Server 创建 FillWal → replay + validation → completeness reconciliation → `Service::set_fill_wal()` → 恢复完成后才允许 READY。
- **测试**：真实 Server 装配；WAL 初始化失败；replay 失败；数据损坏；reconciliation 失败；未挂载 WAL 时阻止生产成交处理。
- **验收证据**：`[ ]` Server 装配 diff｜`[ ]` 启动集成测试｜`[ ]` 故障注入测试｜`[ ]` 独立复审

#### P0-03 — 生产 `settlement_id` 来源未证明

- **Status**：🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human；仍无生产事件源/样本可证明稳定唯一 `settlement_id`；见 Batch C 报告 §3）📌（原 `BLOCKED` 为历史表述，2026-11-07 Round 08 / Batch C 登记口径；已被 2026-12-27 Human 裁定取代；实质未变，仍无生产事件源/样本）｜**Priority**：P0｜**Files**：`service.rs` + 生产事件源
- **现象**：Service 缺少 `settlement_id` 时会 fail-closed，但未证明生产事件源提供稳定、唯一、可重放 ID。
- **修复要求**：确认字段来源；明确唯一性范围；同一事件重放 ID 稳定；不同结算周期 ID 不同；提供真实事件样本。
- **测试**：同一事件重放；进程重启后重放；不同结算周期；缺失 ID。
- **验收证据**：`[ ]` 生产事件样本｜`[ ]` ID 生成规则｜`[ ]` 重放测试｜`[ ]` 独立复审

### 3. P1 — 必须整改（15 项，均 `OPEN`）

| ID | 文件 | 问题 | 整改 | Status |
|---|---|---|---|---|
| `P1-01` | `fill_records.rs`、`service.rs` | FillLedger 与 WAL 的成交字段来源不一致 | 统一规范化 `FillFact` | FIXED_PENDING_REVIEW |
| `P1-02` | `fill_records.rs`、`service.rs`、`settlement_repo.rs` | 手续费固定为 0 | 明确权威来源、maker/taker 口径、缺失处理 | **BLOCKED**（无生产样本/权威口径） |
| `P1-03` | `settlement_repo.rs` | `mark_retryable` 未检查 affected rows | 检查 UPDATE 行数 | FIXED_PENDING_REVIEW |
| `P1-04` | `settlement_repo.rs` | `halt_persisted` 写失败仅记录日志 | 返回持久化结果，区分内存 Halt 与 durable Halt | FIXED_PENDING_REVIEW |
| `P1-05` | `startup_gate.rs` | Startup Gate 未强制必需步骤 | required steps 内置，缺失按 `Unavailable` | FIXED_PENDING_REVIEW |
| `P1-06` | `fill_records.rs` | `known_trade_matches` 忽略 `filled_at` | 统一 Duplicate 判定字段 | FIXED_PENDING_REVIEW |
| `P1-07` | `fill_records.rs`、`service.rs`、`settlement_repo.rs` | 成交字段校验不足 | finite、正数、side、订单聚合一致性检查 | FIXED_PENDING_REVIEW（`compute_pnl` 未知 side 见 `P2-05`） |
| `P1-08` | `settlement_repo.rs` | `accounting_effects` 已存在时关联校验不足 | 完整校验 Settlement 行及 `accounting_effect_id` 关联 | FIXED_PENDING_REVIEW |
| `P1-09` | `settlement_repo.rs` | 重复 `trade_id` 字段比较不足 | 补齐 `limit_price`、`filled_at`、`fee_rate_bps` 等比较 | FIXED_PENDING_REVIEW |
| `P1-10` | `settlement_repo.rs` | `clear_halt` 恢复条件不足 | 恢复条件、授权和审计 | FIXED_PENDING_REVIEW |
| `P1-11` | `server.rs` | Secret 文件读取失败静默 fallback | 已配置但读取失败时必须失败 | FIXED_PENDING_REVIEW |
| `P1-12` | `server.rs` | Token Registry 读取失败可能空列表启动 | Poller 启用时 Registry 失败或为空必须阻止启动 | FIXED_PENDING_REVIEW |
| `P1-13` | `server.rs` | PostgreSQL 使用 `NoTls` | 确认部署网络；不可信网络启用 TLS 与证书校验 | **BLOCKED**（compose 无 PG 服务，拓扑未定义） |
| `P1-14` | `settlement_repo.rs` | 数值统一六位小数可能损失精度 | 按 price / size / fee / PnL 定义字段级精度 | FIXED_PENDING_REVIEW |
| `P1-15` | `executor.rs` | `cancel()` 可能取消已成交 Fill | 仅取消未成交剩余量；已成交保持 `Filled`；全仓搜索调用方 | FIXED_PENDING_REVIEW |

### 4. P2 — 次级整改（8 项，均 `OPEN`）

| ID | Status | 文件 | 问题 | 修复要求 |
|---|---|---|---|---|
| `P2-01` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `u64 as i64` | `try_from` |
| `P2-02` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `mark_failed` 未检查行数 | 检查 affected rows |
| `P2-03` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `requested_size`/`status` 语义 | 核对投影 |
| `P2-04` | FIXED_PENDING_REVIEW | `settlement_repo.rs` | `exchange_order_id` 核对不足 | 完整核对 |
| `P2-05` | FIXED_PENDING_REVIEW | `fill_records.rs` | 未知 side 返回 0 PnL | 显式错误 |
| `P2-06` | FIXED_PENDING_REVIEW | `fill_records.rs` | WAL replay 部分失败 | 明确失败语义 |
| `P2-07` | FIXED_PENDING_REVIEW | `fill_records.rs` | `apply_recovery` 返回数量 | 逐项结果 |
| `P2-08` | FIXED_PENDING_REVIEW | `executor.rs` | warmup 返回结果被忽略 | 明确门禁策略 |

### 5. 审查中已见的 Batch 1 源码改动（**不等于独立验证通过**）

- FillLedger 多状态共用写锁；
- 空 `trade_id` 拒绝；
- 相同 `trade_id` 同内容 `Duplicate`；
- 不同内容 `Conflict`；
- Preview 只读；
- Preview / Commit 校验成交快照身份；
- PostgreSQL 单事务写 effect、settlement、fills；
- COMMIT 错误按 `Ambiguous` 处理并查询状态；
- Service 内存提交失败后 Halt；
- 缺少 `settlement_id` 时拒绝结算；
- `TRADING_ENV` 未设置默认 Production；
- Production 缺 DB / Repo / Halt 可读性时阻止启动；
- WAL / Fill Projection / PnL / Settlement Recovery 未实现时拒绝 READY。

> 以上为**静态观察**，不作为任何条目的关闭依据。

### 6. 当前恢复门禁

以下步骤仍为 `Unavailable`：

- `fill_wal_replay`
- `fill_projection_recovery`
- `runtime_pnl_recovery`
- `settlement_recovery`

**结论**：Production 应拒绝 READY；**不得**将 `Unavailable` 人为改为 `Ok`。

### 7. 与既有 ID 的近似映射（不改变各自状态）

| 本节 | 既有条目 |
|---|---|
| `P0-01` | 新增（Batch 1 `FR-002`/`FR-008` 仅覆盖内存侧，**不等同**）；关联 `RV-001`/`RV-006` |
| `P0-02` | `SRV-002` 的真实实现（门禁已有，接线未做） |
| `P0-03` | `OBS-FILL-07` / POC-3 |
| `P1-02` | `OBS-FILL-04` |
| `P1-03` | `SR-007` |
| `P1-06` | Batch 1 引入的 `known_trade_matches` 取舍 |
| `P1-07` | `FR-006`/`FR-007` |
| `P1-08` | `SR-005` |
| `P1-09` | `SR-009` |
| `P1-10` | `SR-010` |
| `P1-11` | `SRV-006` |
| `P1-12` | `SRV-007` |
| `P1-14` | `SR-002` |
| `P2-01` | `SR-011` |
| `P2-02` | `SR-008` |
| `P2-05` | `FR-006` |
| `P2-07` | `SRV-009` |

> 映射仅为定位参考；两套编号分别计数，互不替代。

### 8. 验收证据记录模板（每个 Bug 修复后填写）

| 项目 | 证据 |
|---|---|
| 修改文件 | |
| Git commit | |
| 具体 diff | |
| 新增测试 | |
| 定向测试 | |
| `cargo test` | |
| `cargo clippy --all-targets` | |
| `cargo fmt --check` | |
| `git diff --check` | |
| Python `pytest` | |
| 独立复审结论 | |
| 最终状态 | |

### 9. 上线结论

当前：🔴 **`LIVE NO-GO`**。

所有 P0 必须关闭并具备独立验证证据。**不能**以“编译成功”“测试数量增加”或“实施者报告 FIXED”代替账务一致性与恢复链验证。

### 10. Batch A 执行记录（2026-11-07，实施者自证）

> 依据：六文件整改指令 §二 Batch A。报告：`docs/PHASE3_SIX_FILE_BATCH_A_REPORT_2026-11-07.md`。
> 状态为 `FIXED_PENDING_REVIEW`，**未** `VERIFIED`。

| 项 | 证据 |
|---|---|
| 修改文件 | 新增 `src/fast/fill_identity.rs`；修改 `fill_records.rs`、`settlement_repo.rs`、`service.rs`、`fast/mod.rs` |
| Git commit | **无**（未提交） |
| 具体 diff | 工作区 `git diff` + 未跟踪 `fill_identity.rs` |
| 新增测试 | `fill_identity` 6；`settlement_repo` +5；`fill_records` +2；`service` +1 |
| 定向测试 | `settlement_repo` 16 passed（真实 PG）；`fill_identity` 6；`fill_records` 29 |
| `cargo test` | **491 passed / 1 ignored**（lib 468 + bin 4 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 lib + 19 duplicates（基线） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch 1 结束态一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（`initdb` 环境失败，fixture ERROR） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | `FIXED_PENDING_REVIEW` | **实现限制**：`fills` 无 `settlement_id` 列，按 `(account, token, status='settled', settled_at)` 关联；需强 FK 时另行批准 migration |
| `P1-01` | `FIXED_PENDING_REVIEW` | WAL 与 FillLedger 共用同一 `FillFact` |
| `P1-02` | **`BLOCKED`** | 无真实手续费样本/权威口径；未改 fee 语义 |
| `P1-06` | `FIXED_PENDING_REVIEW` | 预检与 `record` 统一含 `filled_at`；缺失交易所时间时复用首次值 |
| `P1-07` | `FIXED_PENDING_REVIEW` | `compute_pnl` 未知 side 仍返回 0 → `P2-05` |
| `P1-08` | `FIXED_PENDING_REVIEW` | settlement 行 + `accounting_effect_id` 校验 |
| `P1-09` | `FIXED_PENDING_REVIEW` | 增加 `limit_price` / `filled_at` / `fee_rate_bps` 冲突字段 |
| `P1-14` | `FIXED_PENDING_REVIEW` | 字段级 scale；**outcome 修正为 4dp**（`NUMERIC(6,4)`） |

**未开始**：`P0-02`（completeness/进程级测试）、`P0-03`（BLOCKED）、`P1-13`（BLOCKED）。 📌 历史表述（2026-12-27 Human 裁定）：`P0-03[R10]` 已改为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human）；仍无生产事件源/样本，实质未变；旧 `BLOCKED` 表述仅为历史记载，原文不作改写。

### 12. Batch C 执行记录（2026-11-07，实施者自证）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_C_REPORT_2026-11-07.md`。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_records.rs`、`settlement_repo.rs`、`service.rs`、`executor.rs`、`startup_gate.rs` |
| Git commit | **无**（未提交） |
| 新增测试 | `fill_records` +4；`settlement_repo` +3；`startup_gate` +1；recovery 断言更新 |
| 定向测试 | `fill_records` 33；`settlement_repo` 21（真实 PG）；`startup_gate` 15 |
| `cargo test` | **508 passed / 1 ignored**（lib 484 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch B 一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（initdb 环境） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P1-15` | FIXED_PENDING_REVIEW | `cancel()` 只取消订单剩余；已成交 fill 保持 `Filled`；终态保护 |
| `P2-01` | FIXED_PENDING_REVIEW | `to_ts` / ts 比较使用 `try_from` |
| `P2-03` | FIXED_PENDING_REVIEW | 投影 `requested_size/status` 语义明确；满量 → `filled` |
| `P2-04` | FIXED_PENDING_REVIEW | 已有订单 `exchange_order_id` 一致性校验（空值可填） |
| `P2-05` | FIXED_PENDING_REVIEW | `compute_pnl` → `Result`；未知 side 显式错误；两阶段结算 |
| `P2-06` | FIXED_PENDING_REVIEW | 任一 WAL 存档损坏 → 整体失败（新增测试） |
| `P2-07` | FIXED_PENDING_REVIEW | `RecoveryApplyReport` 逐项 applied/skipped/failed；server 按失败 Halt/非 READY |
| `P2-08` | FIXED_PENDING_REVIEW | warmup 失败显式 `warn!`（可降级但可观测） |
| `P0-03` | **OPEN**（证据齐备 2026-11-30；T-11 待 DEC-0012 签署后实施） | 证据包 §2：双源事件 + 派生方案满足四项验收；样本一手补采中 |
| `P1-13` | **BLOCKED** | `docker-compose` 无 PG 服务，拓扑未定义；跨网需 TLS + 依赖/证书批准 |

**证据要点**

- `P0-03`：`mark_settled_with_identity` 无调用方；poller 无结算数据源；`settlement_id` 仅消费端使用。
- `P1-13`：compose 仅 `app` + `polymorph`，无 PostgreSQL；仓库无 TLS 依赖。


### 11. Batch B 执行记录（2026-11-07，实施者自证）

> 报告：`docs/PHASE3_SIX_FILE_BATCH_B_REPORT_2026-11-07.md`。

| 项 | 证据 |
|---|---|
| 修改文件 | `settlement_repo.rs`、`startup_gate.rs`、`service.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 新增测试 | `startup_gate` +4；`settlement_repo` +2；`service` +5；`server` 密码 5 项 |
| 定向测试 | `startup_gate` 14；`settlement_repo` 18（真实 PG）；`service` 全通过；bin 5 |
| `cargo test` | **503 passed / 1 ignored**（lib 479 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo fmt --check` | exit 1；**72 hunk**（与 Batch A 一致，无新增） |
| `git diff --check` | exit 0 |
| Python `pytest` | **BLOCKED**（initdb 环境） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P1-03` | FIXED_PENDING_REVIEW | Missing → `NotFound`；ACCOUNTED 幂等 no-op；并发 0 行 → `NotFound` |
| `P1-04` | FIXED_PENDING_REVIEW | `halt_persisted` 返回 `HaltDurability`（MemoryAndDurable / MemoryOnly） |
| `P1-05` | FIXED_PENDING_REVIEW | `REQUIRED_STEPS` 内置；缺失/重复/未知/空 steps 均拒绝 |
| `P1-10` | FIXED_PENDING_REVIEW | `clear_halt(actor, reason, recovery_confirmed)` + `system_events` 审计 + 二次清除 no-op |
| `P1-11` | FIXED_PENDING_REVIEW | 已配置 secret 读取失败/为空 → 启动失败，仅未配置才 fallback |
| `P1-12` | FIXED_PENDING_REVIEW | Registry 失败/空 token → 启动失败 |
| `P2-02` | FIXED_PENDING_REVIEW | `mark_failed` 0 行 → `NotFound`；已有 effect → `Conflict` |
| `P0-02` | **IN_PROGRESS** | WAL open/replay/恢复/挂载/require_wal/门禁已实现；**completeness reconciliation 未接线**、**进程级启动测试缺失** |

**P0-02 未完成项**

1. completeness reconciliation 需交易所成交查询（`RemoteTrade` + 历史完整性），启动流程无该数据源 → `fill_wal_replay` 仍 `Unavailable`，production 继续 fail-closed。
2. `main` 依赖钱包/CLOB/凭证，无法进程级启动；现有测试覆盖 `main` 调用的同一装配函数，不等同进程级集成测试。
3. `P0-03`、`P1-13/15`、其余 P2 未开始。


### 13. Round 06 执行记录（2026-11-12，实施者自证）

> 报告：`docs/PHASE3_ROUND06_REPORT_2026-11-12.md`；Master Task：§7.11.14。
> 未提交；未标记 `VERIFIED`；`LIVE NO-GO` 不变。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_identity.rs`、`fill_records.rs`、`fill_wal.rs`、`settlement_repo.rs`、`service.rs`、`startup_gate.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 新增/更新测试 | Digest v2（分隔符/NULL/fee_rate）、WAL 幂等与冲突、FillRecord 完整身份、空 Preview fail-closed、同 token 单 settlement、Early/Recovery Gate |
| 定向测试 | `fill_identity` 8；`fill_records` 33；`fill_wal` 7；`settlement_repo` 20（真实 PG）；`startup_gate` 20 |
| `cargo test` | **518 passed / 1 ignored**（lib 494 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线） |
| `cargo clippy -- -D warnings` | 101；仅 21 项既有 warning |
| `cargo fmt --check` | 1；**72 hunk**（基线，无新增） |
| `git diff --check` | 0 |
| Python `pytest` | **N/A**（未改 Python 契约；历史环境 BLOCKED） |
| 独立复审 | ⬜ 待办 |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | FIXED_PENDING_REVIEW | Digest v2（长度前缀，NULL 与 0/空串区分）；`AlreadyApplied` 通过同事务 `pnl_records` 关联成交集合；空 Preview 不再直接成功。**关联设计需复审批准** |
| `P1-01` | FIXED_PENDING_REVIEW | `FillRecord` 保留 client/direction/fee_rate_bps；WAL 索引化幂等/冲突；服务 WAL-first |
| `P1-05` | FIXED_PENDING_REVIEW | Early Gate 只查基础设施；Recovery Gate 保留 REQUIRED_STEPS + `halted` |

**待审批 / 风险**

- `pnl_records`（审计表）用于 settlement↔fill 身份关联：若审查不接受，P0-01 应回退 BLOCKED，并改为审批 `fills.settlement_id` migration。
- 同 token 仅允许一个 `ACCOUNTED settlement_id`（新增守卫）。
- WAL `conflicts_with` 收紧（含 limit_price/filled_at/fee_rate_bps）；历史异常重复会 fail-closed。
- `P1-02`、`P0-02`、`P0-03`、`P1-13` 状态不变（BLOCKED / IN_PROGRESS）。 📌 历史表述（2026-12-27 Human 裁定）：`P0-03[R10]` 已改为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human）；仍无生产事件源/样本，实质未变；旧 `BLOCKED` 表述仅为历史记载，原文不作改写。

### 14. Round 07 资金安全整改执行记录（2026-11-17，实施者自证）

> 报告：`docs/PHASE3_ROUND07_IMPLEMENTATION_REPORT_2026-11-17.md`、`..._TEST_REPORT_...`、`..._FINANCIAL_INTEGRITY_IMPACT_...`、`..._BLOCKED_ITEMS_...`、`..._COMPLETE_GIT_DIFF_...`（均为 2026-11-17）。
> Master Task：§7.11.15。未提交；未标记 `VERIFIED`；`LIVE NO-GO` 不变。
> 开工前已核对分支/HEAD/工作区：`feature/trading-database` / `fe53960`，未覆盖任何未提交改动。

| 项 | 证据 |
|---|---|
| 修改文件 | `fill_records.rs`、`settlement_repo.rs`、`fill_identity.rs`、`fill_wal.rs`、`service.rs`、`startup_gate.rs`、`server.rs` |
| Git commit | **无**（未提交） |
| 本轮新增测试 | ① `test_verify_matches_wal_detects_set_differences`（Ledger/WAL 集合多/少/异事实 4 分支）；② `test_recovery_report_distinguishes_conflict`（同 `trade_id` 异事实 → Failed + Halt + 不覆盖原成交） |
| 定向测试 | `fill_identity` 8；`fill_records` 34；`fill_wal` 7；`settlement_repo` 20（真实 PG）；`startup_gate` 20；`recovery` 19（1 ignored） |
| `cargo test` | **520 passed / 1 ignored / 0 failed**（lib 496 + bin 5 + p0 18 + doctest 1），exit 0 |
| `cargo clippy --all-targets` | exit 0；21 + 19 duplicates（基线，无新增） |
| `cargo clippy -- -D warnings` | 101；仅 21 项既有 warning |
| `cargo fmt --check` | 1；**72 hunk**（与 Round 06 结束态一致，无新增） |
| `git diff --check` | 0 |
| Python `pytest` | **未运行**（本轮未改 Python 契约；历史环境 BLOCKED） |
| 独立复审 | ⬜ 待办 |

**本轮修复要点**

1. `P0-02`：启动恢复新增 `FillLedger::verify_matches_wal(facts)` —— replay 成功不再视为恢复完整，集合摘要不一致即 Halt / production 拒绝启动。
2. `P0-02`：`apply_recovery` 的 `MarkOrderFilled` 先用完整 `FillFact` + `known_trade_matches` 判 `Duplicate` / `Conflict`；`Conflict` → `Failed` + `halt_persisted`，不再降级为 `Skipped`。
3. `P1-01`：`rebuild_from_wal_facts` 改为 `FillRecord::from_fact`，恢复时保留 `client_order_id` / `direction` / `fee_rate_bps`（该缺陷由新增测试首次运行捕获）。

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-01` | FIXED_PENDING_REVIEW | 维持 Round 06 结论；方案 A（`pnl_records` 关联）已经用户批准，仍待独立复审 |
| `P0-02` | **IN_PROGRESS** | 新增 WAL↔Ledger 集合核对与恢复冲突语义；**交易所 completeness reconciliation、真实进程 kill 注入仍 BLOCKED**（2026-11-30：证据包 §3 解除路径已定——data-api 分页对账 + paper+SIGKILL kill 测试，见 Round 09 T-10） |
| `P0-03` | **OPEN**（DEC-0012 v4.1 APPROVED；0006 预检已清零——空库重建 `trading` 库 2026-12-02 夜） | 剩余：① 0006 回滚演练（待 OpenCode 交付 0006 up/down）；② OpenCode 按 T-11 v4.1 实施 → 审计方复审 → CLOSED。一手样本补登前生产 flag 保持 OFF |
| `P1-01` | FIXED_PENDING_REVIEW | 新增恢复路径身份一致性；WAL-first；严格 `conflicts_with` |
| `P1-02` | **BLOCKED** | `fee=0` 未验证；无手续费权威口径与样本 |
| `P1-05` | FIXED_PENDING_REVIEW | Early/Recovery Gate 拆分；`halted` 阻断 READY |

**待审批 / 风险**

- `pnl_records` 承载 settlement↔fill 身份（方案 A）：若复审不接受，`P0-01` 回退 `BLOCKED` 并申请 `fills.settlement_id` migration。
- 同 token 单 `ACCOUNTED settlement_id` 为新增业务约束，需业务确认（重新挂牌/争议改判场景）。
- WAL 冲突口径收紧：历史“同 `trade_id` 异时间/异价格”数据会在 replay 时 fail-closed。
- `P0-02` 的“WAL 自洽”**不等于**“与交易所一致”；`service.rs` 的 broadcast `Lagged` 丢事件仅依赖订单/持仓对账，不能还原逐笔成交。

### 15. Round 07 独立审计 Finding 登记（2026-11-26，`CHANGES_REQUESTED`）

> 明细：`docs/PHASE3_ROUND07_FINDINGS.md`；审计报告：`docs/PHASE3_ROUND07_INDEPENDENT_AUDIT_REPORT.md`；
> 整改指令：`docs/PHASE3_ROUND07_OPENCODE_REMEDIATION.md`；任务登记：`MASTER_TASKS.md` §7.12。
> 基线：HEAD `6c4370d`。`LIVE = NO-GO` 不变；实施者不得自行标记 `VERIFIED`。

| Finding | 等级 | 状态 | 对应任务 / 既有项 |
|---|---|---|---|
| `R7-REV-001` 同 token 不同 sid 并发竞争（无 DB 串行化、无并发测试） | P0 | **FIXED_PENDING_REVIEW**（advisory lock + 唯一索引 + 3 个真实 PG 并发用例） | `T-01`（DEC-0010 已解锁） |
| `R7-REV-002` `feeRateBps` 已解析但被丢弃，`fee=0` 硬编码 | P1（实盘阻断） | **BLOCKED**（补强证据） | `P1-02` / `T-12` |
| `R7-REV-003` WAL append/fsync 失败仅内存 Halt | P1 | **FIXED_PENDING_REVIEW**（durable Halt + `MemoryOnly` → 生命周期层 fatal 退出 + sidecar；6 项验收） | `T-02` |
| `R7-REV-004` 轮转覆盖未投影归档；安全清理零调用 | P1 | **FIXED_PENDING_REVIEW**（饱和 fail-closed + 用例；自动清理仍待投影水位） | `T-03` |
| `R7-REV-005` `effect_identity` 用 `\|` 拼接、无字符集校验 | P2 | **FIXED_PENDING_REVIEW** | `T-06`（字符集校验 + 单测通过） |
| `R7-REV-006` DACL 损坏 + 整改未入库 | P0（治理） | **VERIFIED**（审计方 2026-11-26） | 4 文件终验一致；Round 06/07 已 commit |
| `R7-REV-007` 交易所完整性对账未接线 | P1（实盘阻断） | **OPEN / IN_PROGRESS** | `P0-02` / `T-10` |
| `R7-REV-008` FillProjection 冲突校验缺 4 字段 | P2 | **OPEN** | `T-07` |
| `R7-REV-009` `CHECKSUMS.txt` 与 0001 实际哈希不符 | P2 | **FIXED_PENDING_REVIEW** | `T-05`（6/6 对拍通过；库内占位 checksum 待版本化修复） |
| `R7-REV-010` `orders` 唯一键不含 `account_id` | P2 | **OPEN**（调查完成：源码 + 测试库结构证据；migration 0005 **未实施**，待 Human 批准） | `T-08`（见 `docs/PHASE3_ROUND08_T08_ORDERS_ACCOUNT_ISOLATION_2026-11-26.md`） |
| `R7-REV-011` 成交摄取挂在 `MARKET_EVENTS_ENABLED` 之后 | P1 | **OPEN** | `T-09` |
| `R7-REV-012` FillProjection `format!("{v:.6}")` 精度风险 | P1 / 待验证 | **FIXED_PENDING_REVIEW**（`num()` → `quantize`；8 类测试） | `T-04`（见 `docs/PHASE3_ROUND08_T04_IMPLEMENTATION_REPORT_2026-11-26.md`） |

**既有大项复核（审计方结论，不改状态）**

| 项 | 审计结论 |
|---|---|
| `P0-01` | 证据支持修复有效；终验对拍一致；仍待独立复审（实施者不升级） |
| `P0-02` | WAL↔Ledger 一致性已证实；交易所对账缺口由 `R7-REV-007` 证据化，维持 `IN_PROGRESS` |
| `P0-03` | `BLOCKED` 维持，声称属实 | 📌 历史表述（2026-12-27 Human 裁定）：`P0-03[R10]` 已改为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human）；仍无生产事件源/样本，实质未变；旧 `BLOCKED` 表述仅为历史记载，原文不作改写。
| `P1-01` | 证据支持修复有效 |
| `P1-02` | `BLOCKED` 维持；新增“有字段未接线”证据 |
| `P1-05` | fail-closed 证据成立 |
| `P1-13` | `BLOCKED` 维持 |
| 测试 520 passed | **待验证**（审计方未复跑；PG 测试静默 SKIP 需门禁化） |

**本轮（2026-11-26）实施者进展**

- 已产出：`docs/design/token_settlement_invariant.md`（T-00 证据与裁决请求）；DEC-0010 已由 Human 确认同 token 单结算不变量。
- `T-01`（**FIXED_PENDING_REVIEW**）：advisory lock（长度前缀锁键）+ `(account_id, token_id)` 唯一索引（migration 0004）+ 违例 → `Conflict`；3 个真实 PG 并发用例（双 sid 20 轮 / 同 sid 幂等 / 跨账户同 token）。
- `T-02`（**FIXED_PENDING_REVIEW**）：`MemoryOnly` → 进程级 fatal 信号；`server.rs` 生命周期层写 `halt_sidecar.json` 后 `exit(70)`；消费循环停止；6 项验收测试。
- `T-04`（**FIXED_PENDING_REVIEW**）：`num()` 统一 `quantize`（DEC-0008）；8 类测试含 PG 往返；不同原始事实不合并。
- `T-03`（**FIXED_PENDING_REVIEW**）：归档饱和 fail-closed；用例通过。
- `T-05`（**FIXED_PENDING_REVIEW**）：checksum 修正；8/8 对拍通过（含 0004）。
- `T-06`（**FIXED_PENDING_REVIEW**）：身份字段字符集校验；单测通过。
- `T-08`（**FIXED_PENDING_REVIEW**）：orders 账户隔离只读调查完成（源码 + 测试库证据）；0005 草案未实施，需 Human 批准。
- 未开始：`T-07`/`T-09`/`T-10`~`T-13`（未解锁或外部依赖）。
- 详细报告：`docs/PHASE3_ROUND08_T01_IMPLEMENTATION_REPORT_2026-11-26.md`、`..._T02_...`、`..._T04_...`。

**本轮静态检查与测试**

- `cargo test`（真实 PG 17.11）：**535 passed / 1 ignored**，exit 0。
- `cargo clippy --all-targets`：exit 0（lib 21 / lib-test 19 duplicates，基线无新增）。
- `cargo fmt --check`：72 hunk（本次触碰文件 0 新增）；`git diff --check` 0。
- `python db/tests/test_migration_checksums.py`：exit 0（8/8）。
- `python -m pytest -q`：**未运行**（Python 3.14 环境缺 pytest/psycopg2/testing.postgresql）。

### 16. Round 10 T12-06 一手采样 — 审计方独立复审登记（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T12_FIRSTHAND_REVIEW_2026-12-04.md`；被复审：`..._T12_FIRSTHAND_2026-12-04.md`（HEAD `56d5733`）。
> 审计方独立重跑 curl（代理 `127.0.0.1:7897`）+ 字段逐项核对 + `git show 1250970` + 源码核对。**一手证据成立；`LIVE = NO-GO` 不变；`P0-03` 不关闭。**

| Finding | 等级 | 状态 | 说明 |
|---|---|---|---|
| `T12-07` `state_sync.rs` 仍调 v1 `/positions` → 410 Gone | **P1（生产阻断）** | **CONFIRMED**（审计方独立复现 v1 410 / v2 200） | `state_sync.rs:419` `"{}/positions?user={}"`，`data_api_host` 默认 `https://data-api.polymarket.com`（server.rs:321）；`RemotePosition` 仍 camelCase（`conditionId/avgPrice/currentValue/cashPnl`）。迁移 v2 需 URL + envelope + snake_case + 字段重映射（`asset→token_id`、`size→current_size`、`cashPnl→realized/unrealized/total_pnl`）+ cursor |
| `T12-08` 负风险市场 `v2/resolutions.price` 非赢家源（UMA 索引编码） | **P1（实盘阻断，设计红线）** | **CONFIRMED** | 5 个 gamma 样本全为 neg_risk 输家（`outcomePrices=["0","1"]`）；`resolutions.price="0"` 非 0/1 结果。T12-03 适配器赢家只认 CLOB `winner` / v2 `final_price`；resolutions 仅取 `tx/log` 链上复核；负风险组内唯一 `final_price=1` |
| `T12-09` P1-02 手续费口径升级 | **P2** | **CONFIRMED** | `fees.md` 一手确认公式 + 舍入（5 位小数，min 0.00001 USDC）+ 仅 taker + 费率表；报告"舍入未确认"与样本矛盾。剩余：`base_fee=1000`↔`rate` 换算、`exponent` 精确公式、逐笔 fee 需按公式计算（API 无逐笔 fee 字段） |

**状态变更**

| ID | 状态 | 备注 |
|---|---|---|
| `P0-03` | **OPEN**（不变） | 一手样本已采齐（T12-06 通过复审）；仍待 T12-03 真实适配器 + T12-04 生产者接线 + G6 复审 + Human LIVE 放行 |
| `P1-02` | **BLOCKED → OPEN（口径已升级）** | 权威公式/舍入/费率已一手确认，可解"无权威口径"；实现前仍需 base_fee↔rate、exponent 支出样本对账 |
| 新增 `T12-07` | **OPEN（P1）** | 见上表；v1 已退役，生产对账现会 410 失败 |
| 新增 `T12-08` | **OPEN（P1）** | 并入 T12-03 设计红线 |
| 新增 `T12-09` | **OPEN（P2）** | 并入 P1-02 |

**既有大项复核（不改状态）**

| 项 | 审计结论 |
|---|---|
| `T12-05` `require_settlement_identity` | 🟢 属实；默认 false、非法值 fail-closed、开启后缺身份 `halt+IdentityUnavailable`（service.rs:745）；bin 单测 8 分支 |
| `T12-01` DSN 兼容 | 🟢 属实；`Config::options` 替代 `?options=` 字符串拼接；双格式测试 |
| `T12-02` Python 0006 | 🟢 属实；`test_trading_schema.py` 补 0006 |

### 17. GPT 审查文件（CHANGES_REQUESTED）— 审计方交叉复核（2026-12-04）

> GPT 对 OpenCode T12-06 报告给出 `CHANGES_REQUESTED` 整改指令（T12-06-A~E + T12-07/T12-10）。审计方**不采信 GPT 也不采信 OpenCode**，独立交叉复核后裁决如下。`LIVE = NO-GO` 不变。

#### 17.1 关键纠错 — GPT 手续费费率表错误（已独立确证）

- GPT 指令 2.1 声称官方费率为 `Crypto=0.07 / Finance=0.04 / Politics=0.04 / Mentions=0.04 / Tech=0.04 / Economics·Culture·Weather=0.05`，并要求追溯 OpenCode 报告的 `0.01`、标记 `SOURCE NOT VERIFIED`。
- **审计方实时抓取官方 `docs.polymarket.com/trading/fees.md`（快照 `docs/samples/fees_official_live_2026-12-04.md`，2026-12-04），逐项对拍：官方费率 = OpenCode 采样，14 行完全一致；GPT 声称的 11 项中 8 项错误，`0.07` 在任何官方页面均不存在，`0.04` 仅出现在永续（Perps）按 30 天量分档、非现货类别费率。**
- **裁决**：GPT 指令 2.1 **整条剔除**；OpenCode 报告的 `0.01` 来源可确证，`SOURCE NOT VERIFIED` 标记不适用。

#### 17.2 Finding 三方对齐（GPT 定级 vs 审计方定级 vs Human）

| Finding | GPT 定级 | 审计方定级 | Human 终审 | 说明 |
|---|---|---|---|---|
| `T12-07` state_sync v1 `/positions` | P1 | **P1** | 一致 | 审计方已源码固化：`:419` v1 调用、`server.rs:321` 默认无 `/v2`、`RemotePosition` camelCase（`:37-52`） |
| `T12-08` 负风险 winner 映射 | **P2** | **P1** | **P1（2026-12-04 拍板）** | 错误赢家→错误结算=资金损失，样本已实证 `neg_risk` price 非 0/1；并入 T12-03 设计红线 |
| `T12-09` / P1-02 手续费 | P2 / P1 | **P2 / P1** | 一致 | 口径已升级（§16）；GPT 的费率表错、但"公式/舍入/费率已权威确认"方向正确 |
| `T12-10` Positions 完整性 | P1（候选） | **P1（PROPOSED，情况 B）** | 维持 PROPOSED | 见 §17.3 源码事实 |
| `P0-02` | P0 OPEN | P0 OPEN | — | 一致 |
| `P0-03` | P0 OPEN | P0 OPEN | — | 一致 |

#### 17.3 T12-10 源码事实（审计方核查，判定「情况 B」）

| GPT 担忧 | 源码事实 | 判定 |
|---|---|---|
| 只读第一页 | `fetch_positions`（`state_sync.rs:412`）已实现 cursor 分页，`MAX_PAGINATION_PAGES=100` | 不成立 |
| 410 误解释为空仓位 | `!status().is_success()` → `Err`（`:430-437`，fail-closed） | 不成立 |
| cursor 未推进 / 超页 | 均有 fail-closed 保护（`:446-454`） | ✅ |
| dust(<0.1)/archived/inactive/resolved-but-unredeemed | 源码无处理，依赖 API 端默认过滤 | ⚠️ 设计风险 |
| 去重字段 | 用 v1 `asset`，v2 是 `token_id`，迁移必须改（`:449`） | 隐患 |
| 链上余额校验 | 无（已知 P0-02 缺口） | 已知 |

**裁决**：`T12-10` = **情况 B（设计风险，源码未证明实际影响）→ 维持 `PROPOSED`，不升级**。与 GPT 一致。

#### 17.4 状态变更

| ID | 状态 | 备注 |
|---|---|---|
| `T12-08` | **OPEN（P1）** | Human 2026-12-04 拍板 P1；GPT 原定 P2 已被审计方+Human 否决 |
| 新增 `T12-10` | **PROPOSED（P1 候选）** | 情况 B；待 v2 迁移后以真实 dust/archived/inactive 样本证实是否实际漏仓 |
| `P1-02` | **OPEN（P1）** | 维持；费率表已权威确证，剩余 base_fee↔rate、exponent 待支出样本 |
| `T12-07` | **OPEN（P1）** | 维持；v1 已退役，生产对账失效 |

**既有大项复核（不改状态）**：`P0-02` OPEN、`P0-03` OPEN、`LIVE = NO-GO`。

### 18. Round 10 T-13 执行记录（2026-12-04，OpenCode，文档/核查）

> 依据：`docs/PHASE3_ROUND10_T13_REMEDIATION_2026-12-04.md`（审计方交叉复核后下发）。
> 本轮**未修改生产代码、未迁移 v1、未实施 Adapter/Producer**；未标 `VERIFIED`。

**交付物**

| # | 文件 |
|---|---|
| 1 | `docs/PHASE3_ROUND10_T12_FIRSTHAND_2026-12-04.md`（T13-05 修订：三层证据/链上字段/边界测试/archive 措辞/positions 风险/手续费） |
| 2 | `docs/PHASE3_ROUND10_T13-01_DATA_API_V2_AUDIT_2026-12-04.md`（v1 全仓清单 + state_sync 调用链 + v2 迁移设计） |
| 3 | `docs/PHASE3_ROUND10_T13-04_POSITIONS_COMPLETENESS_2026-12-04.md`（A/B/C 分析） |
| 4 | `docs/PHASE3_ROUND10_T12-08_NEGRISK_REDLINE_2026-12-04.md`（T12-08 设计红线） |
| 5 | `docs/PHASE3_ROUND10_T13-03_FEES_REVISION_2026-12-04.md`（费率表/公式/舍入/未验证项） |

**状态（与 §16/§17 一致，不新增升级）**

| ID | 状态 |
|---|---|
| `T12-07` | **OPEN（P1，CONFIRMED）**；v1 迁移 **NOT AUTHORIZED** |
| `T12-08` | **OPEN（P1）**；Adapter 实施 **NOT AUTHORIZED** |
| `T12-09` / `P1-02` | **OPEN（P2/P1）**；费率/舍入已确证，`base_fee↔rate`、`exponent`、扣取方式仍待样本 |
| `T12-10` | **PROPOSED（P1 候选，情况 B）** |
| `P0-02` / `P0-03` | **OPEN** |
| Adapter / Producer / v1 迁移 / `SETTLEMENT_PRODUCER_ENABLED` | **未授权 / OFF** |
| `LIVE` | **NO-GO** |

**验证**

- 本轮无代码改动 → 未运行 `cargo test` / `clippy` / `pytest`（不伪造结果）；`git diff --check` = 0。
- 采样与复核记录见上述文档 §7 与 `docs/samples/`（原始样本保留，未删除/覆盖）。

**未验证事项（保持 OPEN）**：`base_fee=1000↔rate`、`feeSchedule.exponent`、BUY/SELL 扣取、maker rebate 入账、争议/改判/负风险多 outcome 样本、历史链上回执（archive）、v2 仓位完整性实测（dust/archived/redeemable）。

### 19. GPT 补充指令两个新线索 — 审计方独立实证（2026-12-04）

> GPT 复核后产出补充指令（撤销错误费率表 + 新增两个源码线索）。审计方不采信，独立实证如下。

#### 19.1 线索①：分页解析器不兼容 v2 嵌套 `pagination.next_cursor`（已实证）

- `parse_paginated`（`state_sync.rs:151-165`）先试 `PaginatedResponse<T>`，读**顶层** `p.next_cursor`（`:156`）。
- `PaginatedResponse<T>`（`:117-124`）：`next_cursor` 是**顶层**字段 `#[serde(default, rename="next_cursor", alias="nextCursor")]`。
- v2 实际响应 `next_cursor` **嵌套**在 `pagination.next_cursor`（见 `docs/samples/v2_positions.json`）。
- `RemotePosition`（`:37-52`）字段 camelCase（`asset`/`conditionId`/`avgPrice`/`currentValue`/`cashPnl`）vs v2 snake_case（`token_id`/`condition_id`/`avg_price`/`current_value`/`total_pnl`）——**完全不匹配**。
- **两种失败模式**：
  1. 仅改 URL（`/positions`→`/v2/positions`）不碰 DTO → `RemotePosition` 反序列化失败 → `parse_paginated` 返回 `Err`（fail-closed，功能失效但**不静默**）；
  2. 改了 DTO 字段映射、但**漏改分页结构** → `data` 解析成功、`next_cursor` 恒为 `None` → **静默只取第一页**（最危险：不报错但数据不全）。
- **结论**：T12-07 迁移方案必须**同时**覆盖 DTO 字段重映射 + 分页结构（顶层→嵌套 `pagination.next_cursor`），且需对「静默截断」加 fail-closed 断言（如 `has_more=true` 但 `next_cursor=None` 时应报错）。

#### 19.2 线索②：远端缺失仓位 → 本地清零链路已确凿（已实证）

- `build_recovery_plan`（`state_sync.rs:1100-1107`）第 3 段：本地有、远端无的非零仓位 → 生成 `RebuildPosition { qty: 0.0, notional: 0.0 }`。
- `apply_recovery`（`service.rs:1519-1526`）：`qty.abs() < 1e-9 && notional.abs() < 1e-9` → `rs.positions.remove(token_id)`（**删除本地仓位**）+ `re.sync_position(token_id, 0.0, 0.0)`（RiskEngine 同步清零）。
- **生产调用链确凿**：`server.rs:332/338`（启动时 `full_reconcile_with_recovery` → `apply_recovery`）、`server.rs:532/586`（后台对账循环）。
- **含义**：若 v2 `/v2/positions` 因 dust(<0.1)/archived/inactive/resolved-but-unredeemed 默认过滤**漏报**真实持仓，现有链路会**真实删除本地仓位**——不再是「抽象设计风险」，而是「有确凿代码路径的风险」。

#### 19.3 对 T12-07 / T12-10 的影响

| Finding | 影响 | 状态 |
|---|---|---|
| `T12-07` | 迁移方案新增硬要求：分页结构同步改造 + 静默截断 fail-closed 断言 | **OPEN（P1）不变** |
| `T12-10` | 清零链路源码确凿（build_recovery_plan→apply_recovery→positions.remove）；**唯一缺口 = 实证 v2 默认过滤会漏报真实持仓** | **PROPOSED 不变**，但风险强度从「抽象」升为「代码确凿，待 v2 行为触发实证」 |

**实证方向（送 OpenCode）**：用已知含 dust 仓位（<0.1 token）或 archived 市场仓位的账户，对拍 `/v2/positions` 返回值 vs CLOB/链上真实仓位，验证 v2 是否漏报；若漏报 → T12-10 升级为 C（已证实缺陷）。

### 20. Round 10 T-13 交付 — 审计方全量复审（2026-12-04）

> 复审报告：`docs/PHASE3_ROUND10_T13_REVIEW_2026-12-04.md`；被复审：OpenCode commit `c2c3974`（7 files +605/−1）。
> **总体：🟢 全部通过，交付质量高**；5 份文档结论与审计方独立实证一致；`LIVE = NO-GO` 不变。

- **git 真实性**：HEAD=`c2c3974`；审计方 4 文件（T12_FIRSTHAND_REVIEW/T13_GPT_REVIEW/T13_REMEDIATION/fees_official_live）均 `??` 未被 OpenCode 改动 ✓。
- **关键细节独立核实**：v2 请求参数名 = `cursor`（openapi 确认）；`include_archived`/`filter_type`/`filter_amount`/`status` 参数存在（佐证 B1/B2/B4）。
- **审计方新增确认 B9（`user` 参数语义）**：`server.rs:56` `WALLET_ADDRESS`（通常 EOA）→ `state_sync.rs:420` `user={wallet_address}`；v2 的 `user` 语义为 proxy wallet。**EOA≠proxy → 空集合 → 触发清零**。为 OpenCode 补充、审计方此前遗漏的实质风险（B 类，待部署配置实证）。
- **复审裁决**：T12-07 P1/OPEN（迁移方案完整，NOT AUTHORIZED）；T12-08 P1/OPEN（红线准确）；T12-09/P1-02 OPEN；T12-10 PROPOSED（新增 B9）；P0-02/P0-03 OPEN；LIVE NO-GO。
- **下一步缺口**：① T12-10 升级需「v2 漏报实测」或「EOA≠proxy 实证」；② P1-02 关闭需收费成交样本；③ 争议/改判/负风险多 outcome/WS 样本待采。

### 21. GPT 审查指令两处不精确 — 审计方交叉验证（2026-12-05）

> GPT 另出一份「WorkBuddy 独立审查任务」指令（T-13 文档整改验收），§E 手续费章节新增两条「已确认规则」。审计方独立抓官方文档核实，**两条均不精确**（一条币种错、一条推断当事实）。OpenCode 的 `T13-03` 文档本身正确，**不必改动**。

#### 21.1 ① Maker rebate 币种：pUSD，非 USDC

- GPT 写：「Maker rebate 按日以 **USDC** 支付，达到 $1 才发放」。
- 官方 `https://docs.polymarket.com/programs/maker-rebates.md` 原文：
  - `Earn daily pUSD rebates by providing liquidity on Polymarket`
  - `Paid daily in pUSD: Rebates are calculated and distributed every day.`
  - `A minimum accrued rebate of $1 pUSD is required for a payout.`
- **判定**：按日 ✓、$1 门槛 ✓；**币种错**（官方 `pUSD`，非 `USDC`）。

#### 21.2 ② BUY/SELL 扣取方式：官方无表述，推断当事实

- GPT 写：「BUY 方向以 shares 收取手续费；SELL 方向以 USDC 扣取手续费」。
- 官方 `https://docs.polymarket.com/trading/fees.md` 原文：
  - `fee = C × feeRate × p × (1 - p)`，`C = number of shares traded`、`p = price of the shares`；
  - `Taker fees are calculated in USDC and vary based on the share price.`
  - **全文无任何 BUY/SELL 分方向扣取表述**。
- 官方 `https://docs.polymarket.com/trading/place-orders.md:1191` 反而给出相反线索：
  - `A market BUY's amount is the pre-fee USD notional.`（BUY 的 amount 是扣费前 **USD** 名义额，非 shares）。
- **判定**：GPT 的「BUY 收 shares / SELL 收 USDC」**官方无出处**，且与 place-orders 表述矛盾 → 属**推断当事实**，应保持「待验证」。

#### 21.3 裁决与影响

| 项 | GPT 定性 | 审计方裁决 | OpenCode `T13-03` 现状 | 是否需要改 OpenCode |
|---|---|---|---|---|
| Maker rebate $1 门槛 + 按日 | 已确认（USDC） | 门槛/按日属实，**币种改 pUSD** | 「未确认」 | 否（未验证项保留） |
| BUY/SELL 扣取方式 | 已确认（shares/USDC） | **降回待验证**，官方无出处 | 「未确认」 | 否（原本就标未验证） |

- **状态不变**：`P1-02` 仍 OPEN；`BUY/SELL 扣取`、`base_fee↔rate`、`exponent`、`rebate 币种(pUSD)/时机` 仍待一手样本。
- **OpenCode `T13-03` 维持不变**（它正确地把这两项标为「未验证」，未被 GPT 带偏）。
- **治理记录**：GPT 两次「凭记忆/推断写已确认事实」（上次费率表 0.07/0.04，本次 pUSD→USDC + BUY/SELL 扣取）。交叉验证原则再次生效：三方任何一方结论均需独立抓官方原文复核。

### 22. Round 10 T-14 采集结果（2026-12-05，OpenCode，只读）

> 报告：`docs/PHASE3_ROUND10_T14_RESULTS_2026-12-05.md`；原始样本：`docs/samples/t14-*`。未改代码；未标 VERIFIED；`LIVE = NO-GO`。

| 项 | 判定 | 关键证据 |
|---|---|---|
| A4 proxy/EOA 语义 | **已证实**机制 | 链上 `owner(0x53dd…)=0x1937…`；`/v2/positions?user=proxy` 82 行（`has_more=false`），`user=EOA` 0 行 |
| A5 链上基准 | **已证实**已上报仓位一致；未证明全量 | 20/20 `balanceOf` 与 `current_size` 一致（v2 4dp 舍入，链上 6dp）；未枚举全量 token |
| B2 `base_fee↔rate` | **已证实不存在** `rate×1e5` | rate 0.01/0.05/0.25 的 `mbf/tbf` 均为 1000；`fd.rate` 正确 |
| B3 `exponent` | **已证实存在 e=2**；公式未证实 | 6 个 `crypto_fees`、rate 0.25、e=2 市场 |
| B5 逐笔 fee | **未证实** | 无 L2 凭据（环境/`.env` 均无），未认证请求 401 |
| C1 负风险赢家 | **已证实** | 组内唯一 Yes 赢家：CLOB winner=true ↔ final_price=1.0；`resolutions.price=1e18`（非 0/1） |
| C2 争议/改判 | **已证实历史争议≠当前未决**；当前未决待样本 | `umaResolutionStatuses` 含 disputed，但 `was_disputed=false`、status=resolved |
| C4 payouts | **已证实字段按类型不同** | native v2 `payouts=[1000000,0]`+`resolved_block`；v1_ctf `payouts=null` |

- **状态不变**：`T12-07` OPEN(P1)、`T12-08` OPEN(P1)、`T12-09/P1-02` OPEN、`T12-10` PROPOSED；`P0-02/P0-03` OPEN。
- **新增事实**：官方类别费率表**非穷尽**（存在 0.25/e2 的 `crypto_fees` 市场）；不得按类别表硬编码 fee。
- **未验证**：生产 `wallet_address` 是 proxy 还是 EOA；全量链上 token 枚举；`exponent` 公式；逐笔 fee；当前未决争议样本；archive 历史回执。

### 23. Round 10 T-14 第一批 — 审计方独立复审（2026-12-05）

> 报告：`docs/PHASE3_ROUND10_T14_REVIEW_2026-12-05.md`。被复审：OpenCode commit `e044e1a`（8 项：A4/A5/B2/B3/B5/C1/C2/C4）。
> **总体结论**：🟢 **8 项全部属实，3 个实质发现确认成立**，其中 2 项**推翻/修正了审计方此前的假设**。`LIVE = NO-GO` 不变。

#### 23.1 Git 真实性核验

- HEAD = `e044e1a` ✓；审计方 6 个未跟踪文件（`T14_SAMPLING`、`T13_REVIEW`、`fees_official_live` 等）均 `??` 未被改动 ✓。
- commit 含报告 + 30 样本（`t14-*`）+ 台账，**无 `.rs` 改动** ✓。

#### 23.2 三个实质发现（推翻/修正审计方此前结论）

**发现 1：`base_fee=1000` 是废弃固定字段，不能反推 rate（否证审计方假设）**
- 审计方此前在 T-14 采集指令 T14-B2 假设里写「疑似 `1000 = rate × 1e5`」（§16 仅记为「`base_fee↔rate` 待对账」中性表述，未作该换算断言）。
- OpenCode 实证：rate=0.01/0.05/0.25 三档 `maker_base_fee=taker_base_fee=1000` **恒等**。
- **权威费率在 CLOB `fd` 字段**（`fd.r`/`fd.e`/`fd.to`）；`base_fee↔rate` 换算**无需进行**，P1-02 费率来源应以 `feeSchedule.fd` 为准，废弃 `maker/taker_base_fee`。

**发现 2：官方类别费率表非穷尽，存在 rate=0.25 / exponent=2（新发现）**
- 6 个 `feeType=crypto_fees` 市场 `fd={"r":0.25,"e":2,"to":true}`。
- P1-02 费率**不能靠官方类别表硬编码**，必须逐市场读 `fd.r/e/to`；exponent 有 `=2` 的情况，公式不能只按 `e=1` 实现。

**发现 3：`resolutions.price` 是 UMA 1e18 标度定点数（修正「索引编码」表述）**
- 更准确：它是 **UMA 1e18 标度定点数**（`price=1e18` 表示 1.0；`reproposed="69"` 是原始整数）。
- T12-08 红线不变：`resolutions.price` **无论标度如何都不得直接当 0/1 winner**，赢家只认 CLOB `winner` / v2 `final_price`。

#### 23.3 状态更新

| Finding | 更新 |
|---|---|
| `T12-10` | B9（地址语义）从「设计风险」→「**已实证：地址传错会空集合**」；但「生产 `WALLET_ADDRESS` 实际传 EOA 还是 proxy」仍未证明 → **维持 PROPOSED**，风险强度提升 |
| `P1-02` | `base_fee↔rate` 待验证项**已否证解决**（base_fee 固定 1000，读 `fd`）；**新增**「费率表非穷尽，须逐市场读 `fd.r/e/to`」+「exponent=2 公式」两项 |
| `T12-08` | 补充「price 是 1e18 标度」表述修正；红线不变 |
| 其余 | T12-07/T12-09/P0-02/P0-03 不变；迁移/Adapter/接线 NOT AUTHORIZED；LIVE NO-GO |

#### 23.4 剩余风险 / 下一步

1. B5 逐笔 fee：待伯森先生提供 L2 凭据（或确认无逐笔 fee 字段，走 `fd`+公式兜底）。
2. C2 当前未决争议样本：仍缺（历史 disputed 已采集，当前未决 `reproposed_price≠price` 缺）。
3. A5 全量 token 枚举：需链上 `balanceOf` 全量枚举才能证明「缺失=漏报」。
4. P1-02 实现前置：确认逐笔 fee 来源（`fd`+公式）后，才能写手续费核算。

### 24. Phase 3 工业化实盘验收基线 — 审计方独立复审（2026-12-06）

> 报告：`docs/PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md`。被审：`83d8829`（P0 事实摘录）+ `0b16b7e`（验收基线，15 决策 / 14 验收 / 五道 LIVE 门）。
> **裁决**：🟡 **CHANGES_REQUESTED**。核心方向正确、`0/14 无完整验收证据` + `LIVE=NO-GO` 成立；3 处 P1 + 4 处 P2 + 2 处 P3 需修正。

- **P1（F-1 待 OpenCode 修正；F-3/F-4 已由 Human 裁定定稿）**：F-1 编号维度颠倒 + 虚构 `P0-002`（台账旧清单 2 位 `P0-02`→重映射新编号 3 位 `P0-831`；不存在 `P0-002`）；F-3 ✅ RPO=0 = 本地已确认事实零丢失（WAL+PG crash-safe），交易所侧另设同步延迟 SLA 归 G4 数据源门、不叫 RPO；F-4 ✅ 单市场 2,000 受总敞口约束，「总损失 10,000」= 瞬时敞口红线（触达即全面降仓/熔断）、「总敞口 5,000」= 正常目标敞口，层级 2,000 ≤ 5,000 ≤ 10,000。
- **P2（应改）**：F-2 「部分证据」口径过松；F-5 IG-06/07 跨门重复未说明；F-6 「4 周演练」时序矛盾；F-7 UMA 解耦前提未核实（endDate vs umaEndDate 时间语义）。
- **P3（建议）**：F-8 请求文件 HEAD 过期；F-9 P0-03 UMA 标注过绝对。
- **DEC-0013 建议**：纳入 D-02/03/05/06/07（D-02/D-07 已按 Human 裁定定稿）；D-08 已由 DEC-0012 覆盖不重复。待 Human 正式追认后落盘。
- **一句话**：不能托管真实资金；最先关 **G1 账务门**（IG-06 恢复 + IG-07 结算最终性，关联 P0-02[R10]/P0-03[R10]/OBS-FILL-01/02）。
- **Human 裁定记录（2026-12-06）**：D-02 = 10,000 USDC 瞬时敞口红线 / 5,000 正常目标敞口 / 2,000 单市场硬上限（受总敞口约束）；D-07 = RPO 仅覆盖本地已确认事实（WAL+PG crash-safe 零丢失），交易所实时事实另设同步延迟 SLA 归 G4、不纳入 RPO。详见报告 §9。
- **状态不变**：`LIVE=NO-GO`；未产生任何 `VERIFIED`/`CLOSED`。

### 25. Gemini 复审意见综合 — 工业化基线（2026-12-08）

> 报告 §10：`docs/PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md`。不采信转述，全部回 `git show` + 被审文档 file:line 实证。
> **裁决维持**：🟡 CHANGES_REQUESTED + `LIVE=NO-GO`；未产生任何 `VERIFIED`/`CLOSED`。`1250970..HEAD` 的 `*.rs/*.py/*.sql` 改动 = 0（HEAD 已前进至 `9c727e5`，纯文档基线成立）。
- **REV-01（缺正文，P0）**：❌ 对当前不成立。`0b16b7e`(1 file/294 行)、`83d8829`(1 file/201 行) 均独立存在、正文可取；`9c727e5` 提交说明即「审查请求补入两被审文档全文」。§24 已据正文完成逐条对拍。
- **REV-02（放行门槛失真，P0）**：✅ 成立并采纳。明确区分「正式基线草案决策」与「实盘放行许可」；放行须 14/14 独立证据齐备 + P0 清零；P0-02[R10]/P0-03[R10] 未关闭、LIVE=NO-GO 不变。
- **REV-03（敞口/热冷对齐，P1）**：⚠️ 半覆盖。10,000 vs 5,000 冲突已由 F-4 裁定消除；新增 **F-10(P1)**：热钱包 ≤2,500 + 冷钱包 7,500 与总敞口 ≤5,000 的口径未定义（名义本金 vs 资金占用），IG-05 演练未测「目标敞口可达性」→ 由 Human 裁定，审计方不代拍。
- **REV-04（RPO/RTO/样本，P1）**：⚠️ 半覆盖。RPO 边界已由 F-3 裁定闭合；新增 **F-11(P2)**：RTO≤5min 计时起止点未定义、IG-07 争议/改判样本无最低覆盖与人工介入红线 → OpenCode 修。
- **对 15 决策/14 验收/DEC-0013「无法出具」**：报告 §4/§5/§6 已逐条定性，缺口已覆盖，无需重复等待。
- **下一步（取代 §24 旧 §8）**：① Human 裁定 F-10 → ② OpenCode 修 F-1/F-11 + P2/P3 → ③ Human 追认落 DEC-0013（D-06 待 F-10）→ 排 G1 门。

### 26. GPT 工业化基线独立复审综合（2026-12-08）

> 报告 §11：`docs/PHASE3_INDUSTRIAL_GRADE_REVIEW_WORKBUDDY_2026-12-06.md`。GPT 16 条 IG-REV 逐条回 `file:line` 核验：**15 条属实、1 条（D-02）已由 F-4/F-10 + Human 裁定覆盖但暴露裁定未写回文档**。裁决维持 🟡 CHANGES_REQUESTED + `LIVE=NO-GO`；无 Finding 关闭、无 VERIFIED/CLOSED、无代码授权。
- **F-12（P0，IG-REV-001 新增）**：`ACCEPTANCE.md:18-19`/`IG-07:137` 把「CLOB winner / v2 final_price」定义为权威结果并与「不可再改判」的最终化定义连成等价链，但 disputed→re-proposed 会改变 winner、final_price 随改判更新，不能单独证明最终性。要求拆「候选市场结果」vs「生产结算最终性」（+ UMA 争议/改判 + 链上证据）。**守 T12-08 红线**：赢家来源仍认 CLOB winner / v2 final_price，`resolutions.price` 无论标度不得当 0/1，T12-08 保持 P1/OPEN、Adapter 未授权。
- **新增/扩展**：F-13(P1) D-03 USDC vs pUSD 资产角色矩阵（§21 已确认 rebate 币种 pUSD，BUY/SELL 扣取仍待一手样本）；F-11 扩展（IG-06 故障模型 7 问，WAL+PG 一致 ≠ 交易所事实完整）；F-14(P1) IG-05 密钥/Allowance/EOA 攻击模型；F-15(P1) Finding→IG→Gate 全量映射（建议归属非重新定级）；F-16(P1) IG-09:162 事件簇 ≤2,000 未经 D-10 确认，标待 Human。
- **其余属实项**：D-02 日亏 PnL 口径（并入 F-10，关联 P0-RISK-003[Intraday]）；IG-08 六类告警盲区；IG-03 Critical 分级响应；IG-11 Canary 量化；IG-12 熔断语义；IG-13 备份防篡改；IG-14 外部事件改可验证防复发（P2）；P0 统计 17 条含候选（请求文件:27/192-195）；D1 编号重复拆 D1-A/D1-B（请求文件:233/:234）；版本元数据三元冲突（ACCEPTANCE:5）。
- **DEC-0013**：暂缓晋升。GPT 指出「15 条均称 Human 确认却只建议 5 条入 DEC-0013、其余 10 条状态不明」属实，须先明确决策结构。
- **下一步（取代 §25 旧 §8）**：① Human 裁定（F-10 / F-12 措辞 / D-03 资产矩阵 / 事件簇 / DEC-0013 结构）→ ② OpenCode 仅文档修订（F-1/F-11/F-12 + IG-REV-002~016，标 FIXED_PENDING_REVIEW）→ ③ WorkBuddy 独立复审 → ④ Human 终审。排 G1 门不绕过状态机。
- **Human 裁定（2026-12-08，见报告 §11.6）**：① F-12 按「三层证据框架 + 守 T12-08 红线」边界定稿；② DEC-0013 按**三层方案**（否决 5/15 二选一）——立册 D-02/D-07；引用+补丁 D-03/D-08；挂起 D-01/04/05/06/09/10/11/12/13/14/15（11 条）。修正原 §6 把 D-06 列「纳入」的疏漏（挂 F-10+F-14，改挂起）。
- **T-15 指令已出**：`docs/PHASE3_ROUND11_T15_DOC_REVISION_2026-12-08.md`，仅文档修订、零代码授权；F-1 编号已按码点断言（虚构 P0-002 / 重映射 P0-002 / 序列 P0-001,P0-002,P0-003~007 / legacy P0-002[legacy]）。待 OpenCode 执行后 WorkBuddy 复审。

### 27. T-15 交付独立复审（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T15_REVIEW_2026-12-08.md`。被审 OpenCode T-15 交付 HEAD `66099cd`（4 提交，全文档，代码改动 0）。
> **裁决**：✅ **APPROVE（文档修订层面）**。全部核心项经 git + 原文 + 码点独立核验属实；两条硬红线守住（T12-08 赢家来源未改、无静默定级/无 Finding 状态改动/无 VERIFIED-CLOSED）。附 1 处 P3（`ACCEPTANCE:8` review HEAD 写 9c727e5 未更新到 66099cd）。
- **通过项**：F-12 三层证据 + 赢家红线、DEC-0013 三层（2 立册 D-02/D-07 + 2 引用补丁 D-03/D-08 + 11 挂起，D-06 挂起）、F-13 资产矩阵、F-11 故障模型、F-14 威胁模型、F-1 编号（码点断言）、F-15 22 条映射、F-16 事件簇 NOT CONFIRMED，及 10 项属实修订（REV-002/007/009/010/011/012/013/014/015/016）+ 附带 F-7/F-9。
- **下一步**：① Human 追认 DEC-0013（先让 OpenCode 修 review HEAD）→ ② Human 裁定 F-10 敞口口径 / D-02 日亏口径 / IG-08 盲区 → ③ 按 F-15 矩阵排 G1 账务门。
- **状态不变**：`LIVE=NO-GO`、P0-02[R10] IN_PROGRESS、P0-03[R10] BLOCKED、T12-08 P1/OPEN、Producer OFF、DEC-0013 PROPOSED、无 VERIFIED/CLOSED。 📌 历史表述（2026-12-27 Human 裁定）：`P0-03[R10]` 已改为 `OPEN — 等外部输入`（T12-03 适配器 / T12-04 生产者 / G6 / Human）；仍无生产事件源/样本，实质未变；旧 `BLOCKED` 表述仅为历史记载，原文不作改写。

### 28. 三线作战图评估（GPT 2026-12-08 意见 + 审计方修正）

> 详见 `MASTER_TASKS.md` §7.14。GPT 提 A 线（历史 P0 清零）/ B 线（外部证据）/ C 线（UMA 专项）三线并行。
> **框架采纳，三处须修正**：① A 线「逐项清零」表述过度简化，P0 真实状态分三桶；② 三线并非真并行，有硬依赖；③ C 线须收敛范围 + 独立取证。

- **A 线三桶（回 §〇 核验后）**：
  - **已 FIXED 待 VERIFIED**：P0-GAS-001、P0-RISK-004、P0-EXEC-004、P0-EXEC-005（🟢 代码级 FIXED 09-17）→ 动作是**补三重证据判级**，不是「清零」；严禁自证。 📌 历史表述（2026-10-19～10-30）；其中 `P0-RISK-004` 已被 2026-12-08 独立审计判定取代：代码级预结算旁路 ✅ VERIFIED，生产结算源仍 ⛔ BLOCKED；Human 2026-12-27 裁定以该独立判为准。证据：docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md、修复提交 `fe53960`。
  - **BLOCKED 依赖 UMA/外部样本**：P0-RISK-001（PARTIAL，生产结算源+持久化 BLOCKED）、P0-RISK-004（生产源未接通）、P0-03[R10]（BLOCKED）→ A 线内部无法闭环，依赖 C 线 + B 线 C2/C3。 📌（其中「P0-03[R10]（BLOCKED）」为历史表述，2026-12-08 §28 口径；已被 2026-12-27 Human 裁定取代为 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human）；实质未变，仍无生产事件源/样本）
  - **OPEN 待设计/实施**：P0-RISK-002、P0-RISK-003[Intraday]、P0-BUYNO-001、P0-GAMMA-001、P0-FORECAST-001、P0-01[R10]、P0-02[R10]（IN_PROGRESS）→ 真正的清零对象，需授权 + 六态状态机。
- **交叉依赖**：P0-RISK-001/RISK-004 生产结算源、P0-03[R10] settlement_id 源 → 依赖 C 线；P0-03[R10] 另依赖 B 线 C2/C3。三线为**战略并行、执行有硬依赖**。 📌（「P0-03[R10] BLOCKED」为历史表述，2026-12-08 §28 口径；已被 2026-12-27 Human 裁定取代为 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human）；实质未变，仍无生产事件源/样本；上述依赖关系不变）
- **优先级（2026-12-08 读代码后修正）**：① **4 项已 FIXED 补验证**（P0-GAS-001/RISK-004/EXEC-004/005）——唯一零前置纯审计动作，审计方可立即启动 → ② **B 线 Human 拍板**（D1-A/D1-B/D2/B5，解锁面最大）→ ③ **G1 账务门**（需先授权 MT-P3-04 + 外部凭据；P0-01[R10] 复审可并行）→ ④ C 线 UMA 并行 → ⑤ OPEN 项逐项授权。
- 🔴 **修正说明**：初版把 G1/P0-02 列第 1 属误判。源码实证：`startup_gate.rs:281-292` 三项 recovery 硬编码 `Unavailable` → production 恒 `RecoveryIncomplete`；修复即 `MT-P3-04`，台账明载「未批准/待授权」（`MASTER_TASKS:979/1067/1084/1116`）；`server.rs:178-182` completeness reconciliation 缺交易所成交源恒 `Unavailable`。故 G1 非「可直接推进」，须先授权 + 外部凭据。
- **红线**：不因「优先推进」绕过 Finding 状态机、不经授权改代码、不自证 VERIFIED、不擅自动 `MT-P3-04`；UMA 结论须独立抓官方文档/合约/链上事件，不采信 GPT 记忆。
- **状态不变**：`LIVE=NO-GO`；未产生任何授权、未改变任何 Finding 状态。

### 29. 4 项 FIXED 独立验证 — 判 VERIFIED（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`。方法：git 提交证据 + 源码事实 + **实测 cargo test**（非只看 diff）。
> **结果**：4 项全部判 `VERIFIED`（三线作战 §7.14.5 修正后第 1 优先项，已闭环）。

| Finding | 修复提交 | 实测证据 | 判定 |
|---|---|---|---|
| P0-GAS-001 | `cb6d768`（service.rs +161） | `cargo test --lib gas` = 9 passed；含 `test_gas_protection_rejects_high_gwei`、`test_place_order_fails_closed_when_gas_fetch_fails` | ✅ VERIFIED |
| P0-EXEC-004 | `97adf69`（server.rs +44、market_events.rs +408） | `cargo test --lib market_events` = 31 passed；含 L2 认证 / token 列表 / 错误不吞 / 分页 fail-closed | ✅ VERIFIED |
| P0-EXEC-005 | `e02d26f`（market_events.rs +74、state_sync.rs +77） | 同上；含 maker 反转 / 多单无匹配不误判 / taker 不误伤 | ✅ VERIFIED |
| P0-RISK-004 | Phase 1（10-19） | `test_mark_settled_emits_only_never_settles_ledger` 等 passed；Poller 类型不持有 FillLedger（源码结构） | ✅ VERIFIED（**仅代码级旁路**；生产源仍 BLOCKED） |

- 🔴 **环境限制（不得静默）**：本机 `cargo test --lib` = **514 passed / 22 failed / 1 ignored**；22 项失败**全部为「需要真实 PostgreSQL」的环境性失败**，已逐项验根因（`settlement_repo.rs:3007`「T-11 身份测试需要真实 PostgreSQL」、`service.rs:4873`「T-02 需要真实 PostgreSQL」等）。非代码回退；判定不依赖这 22 项。**G1 账务门 PG 验证必须在有真实 PG 环境执行**。
- **P0-RISK-004 残余**：生产结算源未接通（依赖 C 线 UMA + B 线 C2/C3），该部分**不随本判定解除**。
- **状态不变**：`LIVE=NO-GO`；P0-RISK-001 PARTIAL、P0-RISK-002/RISK-003[Intraday]/BUYNO/GAMMA/FORECAST OPEN、P0-01[R10] FIXED_PENDING_REVIEW、P0-02[R10] IN_PROGRESS、P0-03[R10] BLOCKED、T12-08 P1/OPEN、Producer OFF、DEC-0013 PROPOSED。 📌（「P0-03[R10] BLOCKED」为历史表述，2026-12-08 §29 口径；已被 2026-12-27 Human 裁定取代为 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human）；实质未变，仍无生产事件源/样本）
- **下一步**：① 提供真实 PG 环境重跑 → ② Human 授权 `MT-P3-04` → ③ B 线 Human 拍板 → ④ P0-01[R10] 复审。

### 30. 历史 P0 三项事实核查（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_P0_FACTCHECK_2026-12-08.md`。三项 OPEN 登记于 2026-10-14（近两个月），**先核实是否仍存在再派活**，避免 OpenCode 修已修好的代码。方法：读源码 + 独立复现，未改任何代码。

| 项 | 台账 | **实测结论** | 动作 |
|---|---|---|---|
| **P0-GAMMA-001** | OPEN | 🔴 **仍存在，已实证复现**；**另有台账未登记缺陷**（静默 mock 降级） | OpenCode 五项修复 → 复审 |
| **P0-BUYNO-001** | OPEN | 🟢 **已修复**（R2-P0-01 / P0-02 / P0-08 / R2-P1-12 四处痕迹） | 补调用链核查后申请 VERIFIED |
| **P0-FORECAST-001** | OPEN | 🟢 **已修复**（P0-07，`probability.py` 专做概率化） | 补调用链核查后申请 VERIFIED |

- **GAMMA-001 缺陷一（实证）**：`models.py:29-41` `_parse_prices` 假定 `raw` 是 list，但 Gamma `outcomePrices` 返回 **JSON 字符串** `'["0.55","0.45"]'` → `for p in raw` 逐字符遍历 → 全部解析失败 → 静默填 0.5。独立复现：应得 `[0.55,0.45]`（2 个），实得 **16 个垃圾值** `[0.5,0.5,0.0,0.5,0.05,...]`。影响链：错误 market_price → `ensemble_fusion.py:658` 方向判反 → 买错 token → 资金损失。
- **GAMMA-001 缺陷二（台账未登记）**：`gamma_client.py:61-74` API 失败/空列表 → **静默返回 mock 假盘**（`mock-*` token），仅 `logger.warning`，无 Halt 无门禁；mock `liquidity` 2000~30000 可通过 IG-09「≥500」校验 → 下游可能拿假 token 下单真钱。日常有网测试永不触发该分支。
- **BUYNO-001 已修证据**：`service.rs:48` BuyNo→Side::Buy（测试 passed）；`models.py:108-122` token_for/price_for 按方向取；`aggregator.py:309-312` BUY_NO 成本 = `1-market_price`（**正确公式，非缺陷**）；`position_sizer.py:98-103` 赔率按方向分离。
- **FORECAST-001 已修证据**：`strategy_engine/probability.py` 全文标注「P0-07 修复」，提供 `normal_cdf`/`probability_above`/`probability_below`，docstring 明示「避免上层把原始值误当概率」。
- **未核验项（需 OpenCode 补）**：BUYNO「限价错位」在 Python 侧无独立 `limit_price`（可能在 Rust 侧）；FORECAST `probability.py` 是否被所有策略实际调用（防「有工具没接上」）。
- **状态不变**：本次核查**未改任何 Finding 状态**（BUYNO/FORECAST 需补测方判 VERIFIED；GAMMA 待修）；`LIVE=NO-GO`。

### 31. T-16 指令 — P0-GAMMA-001 修复（2026-12-08）

> 指令：`docs/PHASE3_ROUND11_T16_GAMMA_FIX_2026-12-08.md`。依据 §30 实证核查。
> **授权范围**：仅 `market_discovery/models.py`、`market_discovery/gamma_client.py`、`test_market_discovery.py`；禁改 `.rs`/proto/RiskConfig/迁移/`strategy_engine/`/`weather_data_ingestion/`。

| 任务 | 级别 | 内容 |
|---|---|---|
| T16-01 | P0 | `_parse_prices` 支持 JSON 字符串（`json.loads`）；**删除 `except → 0.5` 静默兜底**，解析失败抛 `ValueError` |
| T16-02 | P0 | `from_gamma` 价格为空或长度≠outcomes → raise（封死 16 垃圾值路径） |
| T16-03 | P0 | 禁静默 mock 降级：新增 `allow_mock_fallback`（默认 False，由 `ALLOW_MOCK_FALLBACK` 控制）；False 时抛 `GammaUnavailableError` |
| T16-04 | P1 | `MarketInfo` 新增 `is_mock: bool = False`（带默认值）；mock 盘标 True；**本次不改执行层** |
| T16-05 | P1 | 回归测试补齐（保留 `check()` 风格），重点：16 垃圾值必须被拒、默认不降级 |

- 🔴 **重要约束**：Python 侧**无统一 `ENV`/`production` 判定**（已核实，仅散落 `os.getenv`）→ 指令明确**禁止**自行发明 `ENV=production` 语义，只用 `ALLOW_MOCK_FALLBACK` 单开关。
- 🔴 **兼容约束**：`force_mock=True` 行为必须保留（本地调试/回放依赖）；`fetch_mock_markets()` 签名不改；`is_mock` 带默认值不破坏既有构造点。
- **终态**：P0-GAMMA-001 `OPEN` → `FIXED_PENDING_REVIEW`（复审通过方可 VERIFIED）；其余 Finding 不变；`LIVE=NO-GO`。

### 32. T-16 交付独立复审 — P0-GAMMA-001 判 VERIFIED（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T16_REVIEW_2026-12-08.md`。被审 HEAD `b81d64d`（3 个 Python 文件，+276/-27，禁止路径零命中）。
> **裁决**：✅ **APPROVE**。5 任务全落地，**7 项针对性断言实测全绿**，两个原始缺陷封死，兼容性未破。附 2 处 P3（`gui/dashboard.py:1036` 注释过期、`main.py` CLI 错误提示），不阻断。

**实测证据（非只看报告）**：

| # | 断言 | 结果 |
|---|---|---|
| 1 | `_parse_prices('["0.55","0.45"]')` | ✅ 恰好 `[0.55, 0.45]` 2 值 |
| 2 | 16 垃圾值路径 | ✅ 被拦：`outcomePrices 数量 16 != outcomes 数量 2` |
| 3 | 真实 Gamma 全 JSON 字符串形状 | ✅ 正确构造，`is_mock=False` |
| 4 | 无 0.5 静默兜底 | ✅ `['abc']`/`'bad json'` 均抛 ValueError |
| 5 | 默认构造 + API 异常 | ✅ 抛 `GammaUnavailableError` |
| 6 | `force_mock=True` | ✅ 直接 mock，不触网，`is_mock` 全 True |
| 7 | `ALLOW_MOCK_FALLBACK=1` | ✅ 降级 + **stderr 实测捕获** `logger.error("...返回 mock 假数据")` |

- **全量测试**：`python test_market_discovery.py` = **76 通过 / 0 失败**（基线 53 + 新增 23），与交付报告一致。
- **扩展项核验**：`outcomes`/`clobTokenIds` 同为 JSON 字符串一并解析——实测证明**必要**，否则真实盘因 `len(outcomes)!=2` 被拒。仍属 P0-GAMMA-001 原始范围，未越界。
- **诚实性加分**：OpenCode 主动披露 `gui/dashboard.py` 注释过期、`main.py` 行为变化、测试 stderr 兼容修正——本审计核实准确。
- **状态变更（本轮唯一）**：P0-GAMMA-001 `OPEN` → ✅ **VERIFIED**。其余不变：BUYNO-001/FORECAST-001 仍 OPEN（待补调用链核查）、P0-RISK-001 PARTIAL、P0-RISK-002/003[Intraday] OPEN、P0-01[R10] FIXED_PENDING_REVIEW、P0-02 IN_PROGRESS、P0-03 BLOCKED、T12-08 P1/OPEN、Producer OFF、DEC-0013 PROPOSED、`LIVE=NO-GO`。 📌（「P0-03 BLOCKED」为历史表述，2026-12-08 §32 口径；已被 2026-12-27 Human 裁定取代为 🔴 **OPEN — 等外部输入**（T12-03 适配器 / T12-04 生产者 / G6 / Human）；实质未变，仍无生产事件源/样本）
- **下一步**：① BUYNO/FORECAST 补调用链核查 → 可再清两项 → ② T16-REV-001/002 小指令 → ③ B 线 Human 拍板 → ④ `MT-P3-04` 授权待 Human。

### 33. 🔴 更正 §30 误判 — P0-FORECAST-001 实际仍存在（2026-12-08）

> **自我更正**：§30 判 P0-FORECAST-001「已修复」，**错误**。§30 只验证「`probability.py` 工具有没有」，未验证「有没有用」。深查调用链后推翻。

- **`probability.py` 工具真实调用点**（grep 实证）：仅 `strategy_engine/strategies/nowcast_correction.py:37,362,374` 一处。`forecast_deviation` / `multi_source` / `historical_statistical` 等**均不走它**。
- **真缺陷位置**：`strategy_engine/strategies/forecast_utils.py:14-110`
  - 函数名 `extract_probability`，docstring 承诺 `Returns: 概率值 (0.0~1.0)，或 None`
  - 实际：`temperature` 分支 `:66-75` 返回 **`sum(temps)/len(temps)` 均值 °C**；`wind` 分支 `:77-86` 返回 **`max(speed_kph)` KPH**；`humidity` 返回均值湿度比例
  - 仅 `rain` 和默认分支返回真正的 0~1 概率
- **影响链**：策略拿到 `23.5` 当概率 → 与 `market_price`(0~1) 比较 → **23.5 恒大于任何市场价** → 方向判定恒定错误 → 必然错误下单。这是**契约违反**，比单纯「量纲错」更严重。
- **教训（已写入 §30 §3.5）**：「有工具」≠「已修复」。判据必须是**契约是否在所有调用路径成立**，而非「是否存在修好的模块」。
- **处置**：出 T-17 指令（`docs/PHASE3_ROUND11_T17_FORECAST_FIX_2026-12-08.md`），T17-01 要求温度/风速/湿度改用 `probability_above/below` 概率化，阈值解析失败 fail-closed 返回 `None`，并加**属性测试**（全 event_type 返回值必须 ∈ [0,1] ∪ {None}）。
- **状态**：P0-FORECAST-001 维持 `OPEN`（T-17 交付后 → `FIXED_PENDING_REVIEW`）；`LIVE=NO-GO` 不变。

### 34. T-17 阻塞报告裁决 — 采用方案 D（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T17_BLOCKER_RULING_2026-12-08.md`。OpenCode 报 T17-01 因「阈值来源缺失」无法实现，**未改任何代码**（符合授权）。

- **阻塞成立**（逐条核验准确）：`extract_probability` 签名无 question（`forecast_utils.py:14-18`）；`WeatherForecast`（`weather_data_ingestion/models.py:164-182`）、`MarketSnapshot`（`strategy_engine/models.py:73-94`）均无 question；`to_market_snapshot()`（`market_discovery/models.py:151-170`）丢弃 question；4 处策略调用 + 4 处 pipeline 调用全无 question。**实施者未偷懒，是指令设计缺陷**。
- **否决 A/B/C**：A 用 `setattr` 把市场信息挂到气象对象（层次污染 + 动态属性无语义约束）；B 改动面过大；C 只是把错误信号变无信号，非修复。
- **采用方案 D**（本审计发现）：策略侧 `_evaluate_one` **本就同时持有** `market: MarketSnapshot`，`evaluate_batch:86-94` 保证 index 一一对应 → question 应走 `MarketSnapshot` 通道，不需挂到 forecast。三处最小改：`MarketSnapshot` 加 `question: str = ""`、`to_market_snapshot()` 透传、`extract_probability` 加可选 `market_question` 参数。
- **零破坏已核验**：`MarketSnapshot` 全部 5 处构造点均用关键字参数（`backtest/engine.py:281`、`pipeline.py:914/937/961`、`mock_market.py:72`）。
- **std 裁决**：温度 1.5°C / 风速 5 km/h **暂准但须注明沿用 `nowcast_correction` 现有值、非科学依据**；🔴 **湿度 std 暂不准自行定义**，本轮湿度分支返回 `None` + warning，待 Human 裁定。
- **T17-02**：同意源码级静态断言交付（非运行时 E2E），但三问（BUY_NO 限价来源 / 补单路径风险 / 预留金额正确性）必须逐条回答，不得用「测试通过」替代。
- **新增 Finding T17-FC-001（P1，本轮不修）**：`pipeline.py:804-805/842-845/1021-1022/1102-1103` 把 `extract_probability` 返回的 `None`（无数据）静默回退为 `0.5`（中性概率）→ **把「不知道」伪装成「五五开」**，缺数据时策略仍会下单。与 P0-GAMMA-001「静默 mock 降级」同属**用假数据填补缺失**一类，建议合并为治理主题，另行排期。
- **状态**：P0-FORECAST-001 仍 `OPEN`（阻塞解除，待方案 D 实施）；P0-BUYNO-001 `OPEN`；P0-GAMMA-001 `VERIFIED` 不变；代码改动 0；`LIVE=NO-GO`。

### 35. T-17 交付独立复审 — FORECAST 判 VERIFIED + BUYNO MISMATCH 实锤（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T17_REVIEW_2026-12-08.md`。被审 HEAD `cbd2246`（`3819350` 9 文件 + `cbd2246` 2 文件；禁止路径零命中，**零 `.rs` 改动**）。
> **裁决**：✅ **APPROVE — P0-FORECAST-001 判 VERIFIED**；T17-02 的 BUYNO MISMATCH 发现**属实**（本审计独立确认），`P0-BUYNO-001` 维持 `OPEN` 待 T-18 修复。

- **属性断言独立复现**：rain=0.7 / temperature=6.3e-5（question "exceed 30°C"）/ wind=0.2923（"exceed 25 mph" 含换算）/ humidity=None / snow=0.7 / unknown=0.7 → **全部 ∈ [0,1] ∪ {None}，无一越界**。
- **概率语义数学抽查**：temperature 实际 0.0001 ≈ `probability_above(24.25, 1.5, 30.0)` 期望 0.0001，一致 → 非「形式合规数学错误」。
- **硬边界逐条守住**：零 `setattr`、`to_market_snapshot` 既有 key 全原样仅追加 question、无 AGG_*/min_confidence/Kelly 变更、`probability.py` 仅调用未改、湿度返回 None 未偷偷定 std、std 注释逐字含来源与「不得视为科学依据」。
- **测试复跑**：test_p0_fixes 41✅ / test_grpc 全✅ / test_market_discovery 76✅ / test_aggregator 16✅。
- **T17-02 MISMATCH 实锤（独立确认）**：`forecast_deviation.py:204` BUY_NO 时 `target_price=round(model_prob,4)` 不随方向换算（model_prob=P(YES)）→ `converter.py:73` 原样透传 → `service.rs:1817` `set_limit_price` 直接存 → **BUY_NO 限价=P(YES)，应为 1-P(YES)**。补单/重试继承原值无重算（:1274-1288/:491）；预留按 P(YES)×qty 系统性偏差（:1355-1364）。**实施者守住「只报告不修」**。
- **加分项**：OpenCode 主动发现 §3.4 关联观察——`position_sizer.py` docstring 声明 market_price 是 YES 价格但策略传 `price_for(direction)`（BUY_NO 时是 NO 价格），`_kelly` 的 `q=1-p`/`cost=1-price` 在 BUY_NO 下**双重取反** → 与限价错位同源，属同一 BUY_NO 定价链问题。本审计核实属实。
- **处置**：P0-BUYNO-001 维持 `OPEN`；修复需 **T-18 指令 + Human 授权**（定价语义属策略域变更）；湿度 std 待 Human 裁定后小改启用。
- **状态变更（本轮唯一）**：P0-FORECAST-001 `OPEN` → ✅ **VERIFIED**。`LIVE=NO-GO` 不变。
- **历史 P0 进度**：已清 6 项（GAS-001/RISK-004/EXEC-004/EXEC-005/GAMMA-001/FORECAST-001）；剩 6 项（BUYNO 待修 + RISK-001/002/003[Intraday] 需授权 + P0-01/02/03[R10] 待复审/授权/外部输入）。

### 36. T-18 指令 — P0-BUYNO-001 定价链修复（2026-12-08，Human 三项拍板后出）

> 指令：`docs/PHASE3_ROUND11_T18_BUYNO_FIX_2026-12-08.md`。Human 拍板：①语义统一「target_price/limit_price = 目标 token 价格」②本轮继续零 `.rs` ③回测归档重跑、旧数据留对照。
> **本轮解除 Python 策略域冻结**（首次授权改策略数学）：新增允许 `aggregator/position_sizer.py`、`backtest/engine.py` 等；**仍零 `.rs`**。

| 任务 | 内容 |
|---|---|
| T18-01（P0） | 信号层 BUY_NO 时 `target_price = 1 - model_prob`（forecast_deviation:204 / multi_source:307）；融合前先换算 |
| T18-02（P0） | `position_sizer` 消除双重取反：`market_price` 语义统一为目标 token 价，删 `:119` 的 `(1.0-price)` 分支，`p_win` 按 direction 取；**BUY_YES 必须逐字节不变** |
| T18-03（P1） | 回测 `engine.py:301-322` 信号段同规则对齐；**simulator/portfolio/metrics 禁改**（入场/结算公式已核验正确） |
| T18-04（P1） | 旧回测归档 `*_pre_t18.json`（不删）→ seed=42 重跑 → 新旧对照表（预期 BUY_NO qty 约 ×1.86） |
| T18-05（P1） | 回归测试：BUY_NO 三点一致性、**BUY_YES 黄金样本逐字节锁定**、Kelly 解析解、融合方向感知、回测 entry_price 回归 |

- **审计事实基础**：旧回测 `use_aggregator=false` 走 `backtest_simple`，**未受 position_sizer 双重取反污染**；BUY_NO qty 分母误用 yes_price → 系统性买少 ~×0.54（66 笔中 42 笔 BUY_NO 占 64%）；入场/结算公式正确，旧 equity 13,088.94「方向未错、幅度虚低」。
- **附带登记 T18-FC-001（P1，本轮不修）**：`portfolio.py` realized_pnl 全程 0.0（66 笔 18 赢却恒 0）疑似盈亏统计缺陷，审计方标记待查；本轮禁止顺手修。
- **预期收益**：复审通过后历史 P0 清至 **7/12**。
- **终态**：P0-BUYNO-001 实施 `FIXED_PENDING_REVIEW`；`LIVE=NO-GO` 不变。

### 37. T-18 交付独立复审 — 主体通过，P0-BUYNO-001 维持 OPEN（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T18_REVIEW_2026-12-08.md`。被审 HEAD `aa74cd3`（`081ad6a` 7 文件 + `aa74cd3` 10 个 data 归档）。禁止路径零命中、零 `.rs`、零参数值改动。
> **裁决**：✅ **T-18 五任务全部通过**；**P0-BUYNO-001 维持 OPEN**——OpenCode 自我披露的 **T18-FC-002 属实**（本审计独立核验），同一 Finding 有残留路径未闭合，不判 VERIFIED。

- **Kelly BUY_NO 解析解独立手算复现**：p=0.35/no_price=0.50 → b=1.0、f*=0.30、qty=150（精确命中）；no_price=0.65 公平价 → f*=0、qty=0。推导核验一致。
- **BUY_YES 黄金样本逐字节**：A=`120.00000000000003`、B=`136.36363636363626`，本审计独立复算与报告逐字节一致；**新旧公式代数等价独立验证通过**（BUY_YES 零变化有数学保证）。
- **测试复跑**：test_buyno_pricing（新增）34✅ / test_aggregator 16✅ / test_p0_fixes 41✅ / test_backtest EXIT=0。
- **回测对照**：归档 `*_pre_t18.*` 存在未删；OpenCode 诚实指出历史对照不可直接归因（synthetic 事件以 now() 为锚，窗口不同），以**受控 A/B**（同窗口、pre-T18 代码 vs 新代码）为有效对照——BUY_NO 19→27、avg qty ×0.881（该样本 no_price>yes_price，修正后按 NO 成本收缩）、profit_factor 0.48→0.72；**新回测仍为负收益，如实报告未调参数**。OpenCode 主动纠正指令「预期 ×1.86」的先入预期（仅 yes>no 场景解析特例），用数据说话。
- **T18-FC-002 核验属实**：`historical_statistical.py:257`（blended_prob）、`nowcast_correction.py:196`（corrected_prob）BUY_NO 时 target_price 仍为 P(YES) 未换算，market_price 已是方向价 → 同信号两价格语义不一致，与修复前主链同病。**责任在指令侧**：T-18 §1 仅列 forecast_deviation/multi_source 两处（基于 T17-02 时点证据），未要求全量排查 BUY_NO 产出点——审计方指令疏漏已记录。
- **处置**：需 **T-19 小补丁**（2 文件各 1 处换算 + 2 条 BUY_NO 用例，单 commit）；闭合后 P0-BUYNO-001 方可 VERIFIED，历史 P0 方清至 **7/12**（当前 6/12）。
- **附带登记**：T18-FC-001（realized_pnl 恒 0）、T17-FC-001（None→0.5）均按边界未顺手修，维持待排期。
- **状态**：`LIVE=NO-GO`；其余 Finding 不变；VERIFIED/CLOSED 无新增。

### 38. T-19 指令 — T18-FC-002 残留补齐（2026-12-08，Human 批准）

> 指令：`docs/PHASE3_ROUND11_T19_FC002_FIX_2026-12-08.md`。纯机械对齐（规则沿用 T-18 §0.1），无新决策。
> 允许文件严格限定 3 个：`historical_statistical.py`（仅 :257 一处）、`nowcast_correction.py`（仅 :196 一处）、测试文件（仅 2 条用例）。**改多了即退回**。
> 预期：T-19 复审通过后 P0-BUYNO-001 → VERIFIED，历史 P0 清至 **7/12**。

### 39. T-19 交付独立复审 — P0-BUYNO-001 判 VERIFIED，历史 P0 清至 7/12（2026-12-08）

> 报告：`docs/PHASE3_ROUND11_T19_REVIEW_2026-12-08.md`。被审 HEAD `c3a5a6e`（单 commit，**恰好 3 文件** +208/-2）。
> **裁决**：✅ **APPROVE — P0-BUYNO-001 判 VERIFIED**；T18-FC-002 随主 Finding 闭合。

- **四条复审重点全过**：① 文件数恰好 3（2 策略 + 1 测试），多一个即退回的红线守住；② 两处换算写法与 T-18 语义一致（`forecast_deviation` 为三元风格、T-19 为 if/else 块——均符合指令示例，语义相同，仅风格差异，记录备查）；③ `market_price` 差分为空（`price_for(direction)` 原样）；④ 新用例走策略真实 `evaluate_sync`/`evaluate` 路径（monkeypatch 固定 prob=0.35），修复前会真实失败，非源码字符串假测试。
- **实测**：`test_t19_buyno_target_price.py` **17 通过 / 0 失败**；13 个测试文件全绿，T-18 的 34 项无回归；语义独立抽查 BUY_NO=0.65 / BUY_YES=0.35 ✅。
- **状态变更**：P0-BUYNO-001 `OPEN` → ✅ **VERIFIED**。
- **🎯 历史 P0 清至 7/12**：GAS-001、RISK-004、EXEC-004、EXEC-005、GAMMA-001、FORECAST-001、**BUYNO-001** 全部 VERIFIED。**剩余 5 项无一可纯代码独立清零**：RISK-001（卡 UMA+MT-P3-04）、RISK-002/RISK-003[Intraday]（需授权设计）、P0-01[R10]（待复审，唯一可立即推进）、P0-02/03[R10]（待授权+外部输入）。
- **终态**：`LIVE=NO-GO`；其余 Finding 不变。

### 41. P0-01[R10] 独立复审 — 判 VERIFIED（含条件）（2026-12-10）

> 报告：`docs/PHASE3_ROUND12_P001_R10_REVIEW_2026-12-10.md`。Batch A / 2026-11-07 实施，修复入库 `a692590`（2026-11-26）。
> **裁决**：✅ **VERIFIED（纯函数层实测 + 集成层证据齐备；PG 运行时验证列为 G1 关闭前置）**。

- **三重证据**：① 源码实现逐条对照台账 6 项要求全部满足且多项超出（digest 覆盖 trade_id/order_id/client_order_id/direction/token/side/limit_price/filled_price/size/fee/fee_rate_bps/filled_at 共 12 字段；空 trade_id 与重复 trade_id 拒绝；不一致 → Conflict 带 digest_hint）；② 测试 9 项直接 + 8 项基础性质，覆盖台账全部 5 场景；③ **纯函数 8 项实测通过**（digest 顺序无关/分隔符防碰撞/字段敏感/quantize）。
- 🔴 **审计关键发现 RUST-SKIP-001（方法项，新登记）**：本仓库测试存在 `else { eprintln!("SKIP..."); return; }` 模式——无 PG 时**显示 ok 实际未执行**。`--nocapture` 实锤：`already_applied` 3 项集成测试 SKIP 但报 passed。**本机「514 passed」含假阳性**（PG 依赖测试约 22 项）。建议：SKIP 显式化或 CI 强制不跳过；**G1 账务门必须以真实 PG 环境执行输出为准**。
- **风险残留**：集成路径未在本机运行时验证（低——digest 纯函数数学性质已实测；集成测试曾于 T-11 有 PG 时期 559 tests 复现）。
- **状态变更**：P0-01[R10] `FIXED_PENDING_REVIEW` → ✅ **VERIFIED（附 G1 关闭前置：真实 PG 重跑 already_applied 3 项）**。
- **历史 P0：7.5/12**（第 7 项 BUYNO 后半项——P0-01[R10] 属 R10 批次，与 P0-02/03[R10] 并列计数）。`LIVE=NO-GO` 不变。

### 42. PG 运行时证据确认 — P0-01 G1 前置闭合（2026-12-10）

> OpenCode 以便携版 PG 17.9（`%TEMP%\opencode\pg17`，端口 55433，无提权/无服务/可整体删除）补齐运行时证据。**审计方独立复跑确认，非采信报告**：already_applied 3/3 passed（0.65s 真实耗时）、全量 **561 passed / 1 ignored / 0 failed**、`SKIP: TRADING_DATABASE_URL` 计数 **0**——与报告逐项一致。关键甄别：无 PG 时同类测试 0.00s 瞬过，本轮 lib 全量 6.17s 有真实耗时，假阳性排除。唯一 ignored = DCR-001 合规延期项。
- **三项确认**：① P0-01 G1 前置闭合（3 项 + 22 项 PG 测试真实执行）✅；② RUST-SKIP-001 按「框架隐患另行排期」登记（设 env 即真跑已证；无 env 静默 skip 的框架问题单独修）✅；③ PG 环境保留供 MT-P3-04 / G1 复用 ✅。
- **PG 解锁下一步**：P0-02[R10] 的进程级启动测试现可真实执行；G1 账务门仅剩 completeness reconciliation（B5 凭据）+ MT-P3-04 授权两项外部依赖。
- **状态**：P0-01[R10] VERIFIED 维持 + G1 前置闭合落账；`LIVE=NO-GO` 不变。

### 43. T-21 指令 — P0-02[R10] 完整接线 + 进程级启动测试（2026-12-10，Human 授权）

> 指令：`docs/PHASE3_ROUND12_T21_P002_WIRING_2026-12-10.md`。审计方事实核验后修正认知：**B5 真实凭据不阻塞代码级闭环**——completeness 接线可用 mock/注入验证管线，B5 只影响「真实交易所数据验证」。
> 审计方核验事实：`reconcile_token_completeness` 全仓零调用（仅 fill_wal.rs 纯函数+单测）；server.rs bin 仅 6 个 secret 测试无启动测试；startup_gate 20 单测全绿。

| 任务 | 内容 |
|---|---|
| T21-01（P0） | completeness 接线：WAL facts 按 (account,token) 分组调 `reconcile_token_completeness`；数据源 trait 注入（B5 后续接，本轮 mock）；Complete→Ok / Gap→production 拒 READY / Unknown→同 Gap |
| T21-02（P0） | 进程级启动集成测试 6 场景（真实 PG 55433）：Ok 路径 / Gap fail-closed / Unknown fail-closed / WAL 损坏 / 无 WAL_PATH / PG 投影一致；**新测试禁复刻 RUST-SKIP-001 静默跳过** |
| T21-03（P1） | RUST-SKIP-001 显式化：方案 A（无 env panic）或 B（feature flag + `[SKIPPED-N]` 汇总行），选一并说明理由 |

- **硬边界**：startup_gate REQUIRED_STEPS 与 fail-closed 语义不得放宽（只增不改）；fill_wal.rs 数学逻辑不动；零 B5 硬编码；无 env 全量预期 failed 数如实报告。
- **预期**：复审通过后 P0-02[R10] → VERIFIED，历史向 **8/12** 推进；G1 账务门仅剩 B5 凭据 + MT-P3-04 授权两项外部输入。

### 44. T-21 交付独立复审 — P0-02[R10] 判 VERIFIED，历史 P0 清至 8/12（2026-12-10）

> 报告：`docs/PHASE3_ROUND12_T21_REVIEW_2026-12-10.md`。被审 HEAD `9d9126d`（`8e640ad` 接线 + `9d9126d` 测试/SKIP 框架）。禁止路径零命中、**REQUIRED_STEPS diff 为空**（门禁红线守住）、`fill_wal.rs` 未动。
> **裁决**：✅ **APPROVE — P0-02[R10] 判 VERIFIED**；RUST-SKIP-001 → **已闭合**。

- **审计方亲跑**：有 env 全量 **568 passed / 0 failed**（lib 6.24s）；无 env **487 passed / 51 failed**（方案 A panic 逐字出现，0 静默）；startup_gate **22 项全绿无回归**（20 原有 + completeness 三态 + PG 投影）；T21 server bin 测试 5 项全过；already_applied 3 项维持。
- **接线真实性**：`server.rs:113` → `reconcile_wal_completeness`（startup_gate:361）→ 逐组 `reconcile_token_completeness`——从零调用到真实接线；写死 `Unavailable("...BLOCKED...")` 全仓清零；`ExchangeTradesProvider` trait 注入（Unavailable 实现默认 fail-closed）。
- **两个说明点裁定（均接受）**：① `StepStatus::Ok` 无载荷——分组计数落启动日志已满足可审计性，RecoveryStep 携带明细列为后续增强；② 「进程级」测试驱动 `bootstrap_fill_wal`（main 抽出的完整装配函数）而非 spawn OS 进程——main 在 WAL 前强制 keystore，spawn 会先死于钱包校验，符合本轮意图。
- **RUST-SKIP-001 闭合**：改前同环境 50 次静默跳过不可见 → 改后 51 failed 全部显式暴露（panic「PG 环境缺失…禁止静默 skip」）。
- **状态变更**：P0-02[R10] `IN_PROGRESS` → ✅ **VERIFIED**；历史 P0 **8/12**。剩 4 项：RISK-001（UMA+MT-P3-04）/ RISK-002 / RISK-003[Intraday]（需授权）/ P0-03[R10]（B5+D2 外部输入）。**G1 账务门代码侧阻断已全部清除**，仅剩 B5 凭据 + MT-P3-04 授权两项 Human 输入。
- **终态**：`LIVE=NO-GO` 不变；T17-FC-001 待排期。

### 45. T-22 指令 — MT-P3-04 授权实施（2026-12-10，Human 批准）

> 指令：`docs/PHASE3_ROUND12_T22_MTP304_RECOVERY_2026-12-10.md`。MT-P3-04 自 2026-10-23 起三处登记「未批准」，本轮 Human 正式授权；PG 环境就绪、P0-01/02 闭合，为 G1 最后一块代码拼图。
> **审计方事实核验**：三项 unavailable 的现状——① `FillProjectionRepo::project()` 幂等投影已实现但启动未调，`fill_ingest_state` 水位表**不存在于任何迁移**（需新增 0007）；② `accounting_effects` 表 0001 已有（复合主键），`service.rs:943` 注释明示「权威归属交 PG」但启动恢复未接；③ `settlements.status` 含 PENDING/RETRYABLE（0002 已建 retry 部分索引 + `settlement_gate_state` 持久化 Halt 表）。

| 任务 | 内容 |
|---|---|
| T22-01（P0） | fill_projection_recovery：0007 新增 `fill_ingest_state` 水位表（只许新增表）→ 启动对比水位补投影 → 投影冲突 production Halt |
| T22-02（P0） | runtime_pnl_recovery：启动从 accounting_effects 重建当日 UTC PnL 喂 DailyLossLimit；ACCOUNTED 缺 effect → Halt（禁止静默补建） |
| T22-03（P0） | settlement_recovery：启动扫描 PENDING/RETRYABLE → 有则 failed + production 拒 READY；**禁止启动路径自动重试**（只扫描+报告） |
| T22-04（P0） | 7 场景真实 PG 测试；缺 env 显式 panic（沿用 T-21 纪律） |

- **🔴 核心红线**：recovery 是「验证并报告」不是「自动修复」——发现不一致必须 fail-closed 交人工，任何顺手补数/自动对齐即整批退回；0001~0006 迁移零改动。
- **预期**：复审通过后 MT-P3-04 → FIXED，startup_gate 三项 unavailable 归零，production 启动门禁具备真实通过路径，**G1 账务门代码侧 100% 清除**；P0-RISK-001 的跨重启持久化子项解除 BLOCKED。

### 46. T-22 交付独立复审 — MT-P3-04 判 FIXED，G1 账务门代码侧 100% 清除（2026-12-10）

> 报告：`docs/PHASE3_ROUND12_T22_REVIEW_2026-12-10.md`。被审 HEAD `d6c84b3`（`b631f1c` 接线+0007 / `d6c84b3` 测试）。迁移红线：0001~0006 零改动（git diff 实测空）、0007 up/down 成对只新增表。**「自动修复」红线甄别**：grep `UPDATE settlements`/`mark_retryable`/`INSERT INTO accounting_effects` → 启动路径零命中（唯一 INSERT 在 `#[tokio::test]` 夹具 `startup_gate.rs:1363`，逐行确认）。
> **裁决**：✅ **APPROVE — MT-P3-04 判 FIXED**；三项 unavailable 归零（grep "MT-P3-04 未实现" = 0）。

- **审计方亲跑**：T22 六场景 **6 passed（0.39s）**；startup_gate **28 项全绿无回归**；有 env 全量 **574/1/0**（lib 6.13s）；无 env **487/57 failed**（方案 A 显式失败）；already_applied 3 项维持。
- **fail-closed 实测**：`recovery_steps` 真实产出三项 Failed（projection conflict / accounted missing effect / pending settlement）——不再是硬编码字符串。
- **说明点裁定**：① FillFact 无 per-fact seq → 整组幂等 project() 接受（幂等性有测试覆盖）；② **NULL next_attempt_at 口径——原则通过、列入 T-22-R1 整改**（实测 `settlement_repo.rs:816` 谓词比 0002 索引谓词窄：漏掉 `PENDING/RETRYABLE AND next_attempt_at IS NULL` 的行；启动恢复职责是发现并报告，NULL 行更不该漏）；③ 进程级口径沿用 T-21 接受。
- **flake 披露接受**：identity_concurrent 一次性 PG 并发竞态，单测复跑过、最终 0 failed，如实披露符合治理纪律。
- **状态变更**：MT-P3-04 `TODO(未批准)` → ✅ **FIXED**；P0-RISK-001 跨重启持久化子项解除 BLOCKED（UMA 部分仍卡）。**G1 账务门代码侧 100% 清除**：剩 B5 凭据（completeness 真实验证）+ C 线 UMA（生产结算源）两项外部输入。
- **T-22-R1 小补丁待出**：NULL 口径 + 1 条测试。`LIVE=NO-GO` 不变。

### 47. T-22-R1 指令 — 未完成 settlement 扫描 NULL 口径（2026-12-10）

> 指令：`docs/PHASE3_ROUND12_T22R1_NULL_SCOPE_2026-12-10.md`。单查询级补丁。
> **生产依据（审计方实锤）**：`commit_settlement` 初建 INSERT（`settlement_repo.rs:343`）`status='PENDING'` 且不含 `next_attempt_at` 列 → **「PENDING + NULL」是生产写入的真实初始态**，当前扫描谓词（`:816` IS NOT NULL）漏掉的正是最新入库、尚未排期的 settlement。
> **改动**：谓词改 `(next_attempt_at IS NULL OR next_attempt_at <= now())` + 1 条用例（含「不自动重试」对照断言）。允许文件严格 2 个，禁改 mark_retryable 写入逻辑与 0002 索引。

### 48. T-22-R1 独立复审 — 闭合（2026-12-10）

> 报告：`docs/PHASE3_ROUND12_T22R1_REVIEW_2026-12-10.md`。被审 HEAD `97a964d`（恰好 2 文件）。✅ **APPROVE — T-22 说明点 2 整改完成，MT-P3-04 FIXED 扫尾干净**。
- 审计方亲跑：新用例 `t22_r1_null_next_attempt_settlement_is_reported` 1 passed（0.30s，断言三连：扫描报告 + 样本含该行 + **status 仍 PENDING / attempt_count=0 不自动重试**）；startup_gate **29 项全绿**（28+1）；有 env 全量 **575 passed / 0 failed**；无 env 58 failed 全显式（方案 A，0 SKIP）。
- 范围合规：用例放 startup_gate 测试模块而非独立文件——文件数仍 2、改动仅在测试模块，符合意图，接受。flake 披露（resolution_producer PG 并发竞态）与 T-22 同源既有问题，接受。
- **Round 12 收口**：T-16→T-17→T-18→T-19→T-20→T-21→T-22→T-22-R1 任务链全部 APPROVE 零退回；历史 P0 **8/12**；G1 账务门代码侧 100% 清除；剩 B5 凭据 / D2 拍板 / UMA 专项 / RISK-002·003[Intraday] 授权 / T17-FC-001 治理债。`LIVE=NO-GO` 不变。

### 40. T-20 — 湿度概率化启用（Human 裁定 std=0.19，2026-12-10）

> **背景**：T-17 湿度分支 fail-closed（std 待裁定）。阶段 1 估算：预报端 std=0.0935（NOAA 07-29 存档 182h）/ 实况端 std=0.1925（KNYC 近 7 天 170 条，api.weather.gov 观测仅保留 7 天）。**Human 裁定 `HUMIDITY_STD_PCT = 0.19`**（取实况端值，更宽，防高估模型置信度 → 过度交易）。
> **阶段 2 待办**：每日预报快照积累 30 天 as-of 样本后重校准；30 天回溯可由 CDS/ERA5（注册流程已给 Human）补齐。

**改动（审计方直接落，3 处）**：

| # | 文件 | 内容 |
|---|---|---|
| 1 | `forecast_utils.py:24-26` | 新增 `HUMIDITY_STD_PCT = 0.19`（注释含裁定日期与阶段 1 依据） |
| 2 | `forecast_utils.py:35-41` | `_parse_threshold` 新增 humidity 分支（`%`/`percent`/`rh` 后缀可选，>1.0 视为百分数，clamp 0~1） |
| 3 | `forecast_utils.py:172-193` | 湿度分支：**修复读取路径 bug**——湿度在 `ForecastPeriod` 顶层（NOAA/彩云源 `humidity=round(h/100,4)` 0~1），T-17 旧代码读 `p.temperature.humidity` 是错误假设（Temperature 无此字段，旧代码因恒 None 从未暴露）；现读顶层 + `probability_above(mean, 0.19, threshold)` |

**测试**：`test_p0_fixes.py` 旧断言「humidity 本轮 None」改为 4 条新断言（概率化命中 `probability_above(0.80,0.19,0.70)`≈0.7007、∈[0,1]、无%符号解析、无阈值 None）；fixture humidity 80.0→0.80（对齐真实源口径）。
**回归**：test_p0_fixes 44✅ / buyno_pricing 34✅ / aggregator 16✅ / multi_source✅ / nowcast 12✅ / historical 14✅ / market_discovery 76✅。
**发现顺带修**：T-17 旧湿度分支的 `p.temperature.humidity` 读取路径 bug（死代码级缺陷，因恒 None 未暴露）——本轮修正。
**状态**：湿度分支从 fail-closed → **启用**；`LIVE=NO-GO` 不变。

- **2026-12-12 T-23**：W1 三项 Human 裁定（F-10 敞口口径=资金占用、D-02 日亏=已实现口径 UTC、D-09 告警升格）落盘；T15-REV-001 按方案 A 闭合（H=75cb77b/H2=7645f7a）；DEC-0013 PROPOSED→APPROVED（3 立册+2 引用+10 挂起）。独立复审 APPROVE（docs/PHASE3_ROUND12_T23_REVIEW_2026-12-12.md，1 处 P3 提示）。代码改动 0，LIVE=NO-GO 不变。下一步：RPC+conditionId 样本→C 线 UMA POC-1。

- **2026-12-13 POC-1 样本 A / R1**：Alchemy key 截断修复（25→26，POST eth_blockNumber 通，块 98959949）； 默认 0；两命中窗口以 10 块收窄复核 MATCH（Prep 66150845 / tx 0xf431777b… / logIndex 122；Res 81662288 / tx 0x0b34b752… / logIndex 1843）+ 交易回执 MATCH；Gamma 脚本 ERROR（本机 DNS/网络栈），Human 直查  MATCH 5/5（questionID 与 Preparation topic[3] 逐字节一致）。**工程约束：Alchemy Free tier  单次上限 10 块**（200k 窗口需约 20k 请求不可行），POC-3/生产范围扫描须升端点或换源。复审裁定 **A（接受收窄）**，附 P3 一条（报告补「定点复核≠窗口完整性证明」声明）。代码改动仅 POC 脚本； 不变；无 VERIFIED/CLOSED。

- **2026-12-13 POC-1 样本 A / R1**：Alchemy key 截断修复（25→26，POST eth_blockNumber 通，块 98959949）；POC_ALLOW_PUBLIC_FALLBACK 默认 0；两命中窗口以 10 块收窄复核 MATCH（Prep 66150845 / tx 0xf431777b… / logIndex 122；Res 81662288 / tx 0x0b34b752… / logIndex 1843）+ 交易回执 MATCH；Gamma 脚本 ERROR（本机 DNS/网络栈），Human 直查 closed=true&condition_ids= MATCH 5/5（questionID 与 Preparation topic[3] 逐字节一致）。工程约束：Alchemy Free tier eth_getLogs 单次上限 10 块（200k 窗口需约 20k 请求不可行），POC-3/生产范围扫描须升端点或换源。复审裁定 A（接受收窄），附 P3 一条（报告补「定点复核≠窗口完整性证明」声明）。代码改动仅 POC 脚本；LIVE=NO-GO 不变；无 VERIFIED/CLOSED。

- **2026-12-13 POC-1 样本 B / a758cb1**：全程 Alchemy（fallback_allowed=false）；S=66830200，P=66830131（startDate 前 69 块，14 次 10 块请求 stage1 命中），C=66960333，R=66960333（1 次请求命中，与 closedTime 块完全重合）；payouts [0,1]、denom 1、winner [1]（NO 赢）；questionID 0x156526fa… 与 Preparation topic[3] 一致；重拉一致 true；Gamma 脚本 ERROR（本机 DNS），待 Human 直查补证；无凭据、A/A_r1 未动。**方法学二次验证**：Preparation 锚点 = startDate 前约 2~3 分钟（A 159s / B 138s）；Resolution 锚点 = closedTime 块精确命中（A、B 均 R=C）；P→R 130,202 块对应 3.29 天 → 实测约 1.87s/块，坐实「禁用 2s/块估算、必须二分定位」。复审 APPROVE（Gamma 补证待 Human）。

- **2026-12-13 POC-1 样本 B / Gamma 补证**：Human 侧直查 closed=true&condition_ids= MATCH 5/5（closed=True / outcomePrices=["0","1"] / resolved / negRisk=False / questionID 0x156526fa… 与 Preparation topic[3] 逐字节一致），归档 docs/PHASE3_ROUND12_POC1_B_GAMMA_CITATION_2026-12-13.md（复审方引用，非实施者自证）。至此 POC-1 A/B 双样本双侧证据全部闭环；C 样本不跑；POC-1 收口，下一步 POC-2 待 Human 确认 outcome 映射覆盖的市场类型。

- **2026-12-13 POC-2 组映射 / 020a107**：NYC 2025-08-19 最高温 7 区间组，4 条组级不变量独立复算全 PASS（完备 7/7、唯一 yes_count=1、区间 -inf/70..81+/+inf 连续无缝隙、一致性 human_table 7/7）。关键独立证据：7 条 Resolution 的 log blockTimestamp 与各自 closedTime **秒级精确重合**；7 条 topics[3] 末位 ef3000~ef3006 与 negRiskMarketID 后缀一一对应（组完备性自证）；payout_denominator 经 eth_call payoutDenominator 实测（非默认填 1），data 首字 0x02 为 outcomeSlotCount 未与分母混淆。Preparation 实际偏移 S-458（stage1 S-200 未命中），非指令建议值。**复审 APPROVE**，附 P2-1 一条（须补「组映射 PASS ≠ 温度源口径已验证」语义边界句，否则不予定稿）+ P3 四条（分母 view call 未落盘 / stage1 空结果未落盘 / 06_group_map 与 group_map 字节重复 + 11_gamma_map 命名易误读 / 286 请求中 222 未分项）。**自查纠正方法学常数**：POC-1 B 记录「1.87s/块」不成立，按原始时间戳重算为 2.184（B）/ 2.127（POC-2），正确取 ~2.13；「禁常数估算、必须二分」结论不变且被加强。待 Human 下令第二批样本（建议 1°F 步长 event）。LIVE=NO-GO 不变；无 VERIFIED/CLOSED。

- **2026-12-13 POC-2-R1 / fe02411**：仅 Gamma 脚本侧补证尝试记录，新增链上请求 0；3 文件（`12_gamma_script_raw.json` / `13_gamma_script_map.json` / 报告 §1+§6.2），`10_gamma_group.json` 原 ERROR 正文未覆盖，POC-1 样本 0 变动，无 `.env`。questionID 三值：`expected == onchain` **7/7 True**（脚本首次自动比对 `topics[3]`，P3-5 的一半已闭合），`observed = null` → 三值一致记 `false`。脚本侧 Gamma 仍 `ERROR`（multi 与 7 条 single 全 TimeoutError）。**复审 APPROVE（作为尝试记录）**，附 P3：`question_id_match = false` 应为 `null` / `UNVERIFIED`——`false` 表意是「已发现不一致」，会被下游告警读成真实错报。**重要诊断推翻**：R1 报「本机 DNS/网络栈不可达」不成立——同一台机由命令行（Invoke-RestMethod）对 gamma-api 多次查询均成功（POC-1 A/B 补证、样本普查），而 Python aiohttp 失败；症状由 POC-2 的 `ClientConnectorError(WinError 121/1231)` 漂移为 R1 的 `TimeoutError`，符合「命令行工具走系统代理、aiohttp 默认 `trust_env` 未生效」的典型特征。**须单独立项定位，优先级高于 POC-3**：生产服务同为 Python 进程，若拿不到 Gamma 即无数据源，属生产前提级隐患，不可归档为「网络问题」了事。

- **2026-12-13 POC-2-R1 成功 / 6c5644d**：脚本侧 Gamma **PASS**（count=7，逐条 `closed=true` 单查 7/7；`questionID` 三值 7/7；链上 payouts ↔ Gamma `outcomePrices` 7/7 MATCH；新增链上请求 0）。根因为**本机 DNS 被劫持**：`gamma-api.polymarket.com` 解析至 `103.200.31.172` / `face:b00c…`（伪造段），`1.1.1.1` / `8.8.8.8` / `9.9.9.9` 全部返回同一伪造地址 → **换公共 DNS 无效**，改走本机代理后恢复。**升级为部署硬约束**：生产环境须海外节点或固定代理出口，并对代理可用性单独告警，否则链路静默降级为「Gamma ERROR」而系统看似正常。**复审方自身错误（P3-6）**：指令样本表标 `negRisk=false` 有误，实测 `negRisk=true`——依据 `negRiskMarketID` 与 index 0 `questionID` 逐字节相同、且 `questionID = negRiskMarketID + i` 仅 negRisk 组成立；错误来源为沿用 POC-1 单市场的 `false`，属跨样本值传播。实施方按实测记录并显式标注差异、未回填，处置正确。**API 行为（P3-7）**：`condition_ids` 多值返回 **HTTP 200 + `[]`**（静默失败，非错误码）→ 必须逐条单查，且生产须以 `count == 预期条数` 判成功，禁止以 200 判成功。字段格式差异：`closedTime` 为 `"2025-08-19 17:58:27+00"`（空格），`umaEndDate` 为 `"…T17:58:27Z"`（ISO T），同一时刻不同格式。POC-2 至此四项闭环（链上 4 不变量 + Gamma 脚本侧），仅余 P2-1 语义边界句待补即可定稿。

- **2026-12-13 E1 双端点可复现性 / 511349d**：12/12 样本 PASS（Resolution 9 + Preparation 3），114 请求申报。复审方用 **canonical JSON + SHA-256 独立重算**（不采信实施方 keccak 与自报指纹）：18 条日志两端点内容完全一致、18 个指纹两两互不相同（C3/C5 同块不同题指纹正确区分），`field_compare` 覆盖含 `data`（payouts）共 8 项——「不能只比 tx/block/logIndex」的加固已落实。**意外收获**：`A-Prep=66,150,845`（低于已证归档点 75M 约 884 万块≈218 天）drpc 仍可查，未触发任何 `unverified` 分支 → 已证点只是下界，非边界；报告 §5 保留「事前分层≠实际剪枝」措辞正确。**复审方错误再修正**：我此前「A、B 都早于 75,000,000」有误，A=81,622,288 在之后；实施方已在报告 §5 正确标注。**P3 三项（不阻断）**：① 请求数申报 114，产物可核每端点 38 `getLogs` + 12 `getBlockByNumber` = 50（合计 100），差额 14 无归因，方向为多报、非虚增证据，`requests_by_category` 仍未闭合（POC-2 P3-4 整改延续）；② 两端点日志均含 `blockTimestamp`，该字段非 `eth_getLogs` 标准项，需确认 drpc 原生支持还是脚本归一化补齐，若为后者须在报告声明归一化字段清单；③ `endpoint` 仅为自述标签，单请求未记 host，独立性靠 `latency_ms` 差异间接支持，建议后续记录 host 以便回放。**结论**：E1 供 POC-3 §3 直接引用不重跑；POC-3 可自 E2 起跑；副端点无 SLA（同日 publicnode 即封禁 `eth_getLogs`），不得升格为生产依赖。

- **2026-12-13 POC-2 定稿补丁 / 82b367e**：任务 A~E 全部按令完成并经独立核验——语义边界句落 §5:300 与 §10:384（逐字一致）+ §1:14 增「可定稿」；`group_map.json` 三值改造（`question_id_expected` / `question_id_observed` 取 `topics[3]` / `question_id_match` **7/7 true**，旧字段已移除，18 个原有字段零丢失）；`06_group_map.json` 重复件已删、`11_gamma_map.json` → `11_gamma_notrun.json` 并加 `note`；`09_payoutDenominator.json` 落盘（selector `0xdd34de67` 真值、7 条 raw 均 `…0001`、分母全 1）；§1:23 补请求口径 `286 = 64 + 222`（222 如实标注未留逐条台账）。**未回归**：`10_gamma_group.json` 的 `status` 仍为 `ERROR`——失败证据被完整保留、未被"修正"，此为正面记录。本次链上请求仅 7 次 `eth_call`，未发 `eth_getLogs`、未重跑 `run_poc2`。**复审裁定：POC-2「温度阈值区间类组映射」具备定稿条件，建议 Human 签发定稿**（范围仅限同一 negRisk event 内以阈值区间划分的互斥子市场组；不含温度源口径 / 跨 event / 1°F 细粒度 / `settlement_id`）。遗留 P3-2（stage1 0 命中仅有计数级证据）不阻断，建议不单独补，而是在 POC-3 建立 `requests_by_category` 后把「为负结果留证」固化为流程。

- **2026-12-13 E1 追补复审 / ea2485a**：发现一枚**未申报**提交 `ea2485a poc(e1): P3 澄清`（位于 511349d 与 82b367e 之间，已推送但回执未列）。补审结论 APPROVE——纯澄清型，仅改报告 + `00_endpoint_probe.json`，未触碰 `01_*` / `02_*` 与任何日志证据，数据面未被污染。**复审方撤回 P3-1**：`00_endpoint_probe.json` 新增 `requests_by_category` 后复核确认，`headers` 为字典且 C-Prep 跨 7 个不同块 → 每端点 header = 11 + 7 = **18**，加 health 1 与 getLogs 38 = **57**，两端点 **114**；我此前按「每样本 1 个 header」计成 12，得出「可核 100、差额 14 无归因」属**复审方计数错误**，实施方申报无误。P3-3 闭合（端点级 host 已补）。P3-2 降级为**断言级**：报告称 `blockTimestamp` 为两端点原生字段，但 `02_raw` 未更新、无独立可回放证据，沙箱无法直接复测 drpc——不阻断，建议 POC-3 首次 `eth_getLogs` 时把一条 drpc 裸响应原样落盘即闭环。**流程整改（记入）**：交付回执须列全本轮所有 commit，含「顺手整改」型小提交，否则复审范围会与推送状态脱节。

- **2026-12-13 POC-3 / 2f2ee73 + 9b59e20**：E2 / E3 / 任务 F 全项经**独立复算**成立（复审方先用两条标准向量自检仓库 keccak 实现，再据其验算）：E2 五点指纹全等且 t0 指纹复算命中（`0x5bf8c0bd…`）、10 次分母全 1、真实推进 0→168 块、边界声明逐字落地；E3 正向 23 次观测重算与记录**零不符**、10 组组内全等且跨组互异（9×2 + 1×5 = 23 完全对账）、负向 5 个扰动**各只改动一个分量**且 6 个 id 两两不同；二次结算检测器 9/9 `single_resolution`。请求 84 全项无残差（30+44+10），按端点 74/10。**E1 P3-2 实证闭合**：`9b59e20` 落 drpc 裸 HTTP body，复审方直接解析确认 `blockTimestamp=0x69685284` 原生存在，且该值 = `2026-01-15T02:35:48Z` 与样本 A 的 `closedTime` 完全一致——本会话质量最高的一条证据（可被第三方独立解析的原始字节，而非声明）。**P2 两项（不阻断技术结论）**：① 未申报提交**同日第二次**（`ea2485a` / `9b59e20`），建议回执固定附 `git log <首个未审 commit>..HEAD`；② `2f2ee73` 单独不可审——报告 §1 已写 `86` 且 §9 引用 `07_*`，但该 commit 树中无此两文件，属「报告先行、证据后补」的悬空引用，建议交付单元与 commit 一一对应并加 `git cat-file -e` 校验。**P3 三项**：E2 `actual Δ` 过冲偏大（`128→168` 约 85 s 一次判定，与「10 s 轮询」描述不符，建议落 `head_polls` 序列自证）；`06_multi_resolution` 的 `logs` 为空数组（`count=1` 未存日志）；`05_negative_tests` 缺 `case` 标签。**`settlement_id` 规范具备定稿条件但须先补一段范围界定**：它是 **per-log 身份**而非 per-condition 结算身份，改判会产生两个 id，下游若以 conditionId 作幂等键会**静默覆盖**改判——须同时维护 `resolution_count` 并告警。

- **2026-12-13 POC-3 最终补丁 / 9fd7023**：任务 A/B/C 全项按令完成——§5.3 适用范围（per-log 身份，含「设计期断言非实测结论」）:77、§5.4 幂等键选型 + 三项持久化 + 两条告警条件 :84、§5.5 覆盖边界（链/合约/签名/不覆盖/未证）:103、规范状态 `DRAFT` 待签发 :111；`06_multi_resolution` 的 `logs` 由 9 个空数组补为 9 条实日志（`backfill.mode: read-only, no re-query`，取自 E1 raw）；`05_negative_tests` 五个 label 齐全且 `only_one_component_changed: true`；零链上请求；poc1/poc2/e1 零变动。**P3-1 由 `head_polls=[1,1,2,6,19]` 闭合**（`Δ=128` 轮询 19 次≈190 s，证明是轮询非长 sleep，过冲 +40 得解释）。**重大流程事件：已推送且已复审的历史被改写**——reflog 显示 `reset --hard 82b367e` → `a71107f` → `amend 24ac138`，且 `git merge-base --is-ancestor` 证实 `2f2ee73` / `9b59e20` **已不是** `origin/feature/trading-database` 的祖先（远端被 force-push，origin HEAD=9fd7023）。影响：复审文书引用的哈希在远端不可达，破坏「哈希↔内容」对应关系；严重性高于此前两次漏报（漏报是覆盖不全，本次是对象被替换）。**复审方仍沿用原结论，但依据是自行逐项比对内容等价**（指纹/分母/23 条 settlement_id/负向 5 id/9 个 count 全等；`24ac138` 的 +384/−53 全为追加性元数据），**未采信 commit message 的「含复审整改」字样**。**新增纪律（须写入协作规范）**：已推送且已复审的提交禁止 rebase/squash/amend/reset；需整合一律用叠加提交；若必须改写，回执须给旧→新哈希映射 + 逐文件差异 + 测量值等价证明，经复审方独立验证后方可沿用。`settlement_id` 规范 v1 具备签发条件（附四项限定：仅 Polygon mainnet / 仅 CTF ConditionResolution / per-log 身份 / 不裁定赢家）。

- **2026-12-12 T17-FC-001 代码级修复（状态同步，依 commit `4587e1f`）**：§34/§37/§39/§48 记「本轮不修 / 待排期 / 治理债」均为 12-08~12-10 时点状态。12-12 提交 `4587e1f` 已实施 `_generate_mock_markets` / `_multi` / `observations` / `climatology` 缺数据返回 `None`（不再静默 `0.5`）+ `evaluate_batch` 前对齐过滤 + `test_p0_fixes.py` 回归断言，代码级 **FIXED，待独立复审**（未产生 VERIFIED）。§39/§48 旧表述保留留痕，不回改；当前状态以本条为准。
- **2026-12-14 Fill 耐久实证（状态同步，依 commits `4e98a0a` / `f61d36d` / `02c5305`）**：`OBS-FILL-01` / `OBS-FILL-02` 已由 CANDIDATE 改判 🟡 FIXED_PENDING_REVIEW（WAL↔PG 12 字段完整性 + 24 笔 kill -9 / 3 次重启实证；交易所对账 provider 仍为桩、未验证）。`f61d36d` 撤回「生产零接线」误判（错因 `grep | head -8` 截断）。**未完成**：P2-2（`fee_rate_bps` 纳入比对，11→12 字段）代码 + 2 条单测工作区已写完但**未提交**，日志 `docs/samples/fill/09_p2_2_cargo_test.log` 被 `.gitignore *.log` 忽略；状态升级须待提交 + 独立复审后另行裁定，不得据工作区改动提前改级。

- **2026-12-18 状态同步（依 commit `43bfce2`）**：P2-2（`fee_rate_bps` 纳入比对，11→12 字段）已提交入库，全量 `cargo test` 581 passed / 0 failed / 1 ignored，样本日志 `docs/samples/fill/09_p2_2_cargo_test.log` 已随提交入档；`OBS-FILL-01` / `OBS-FILL-02` 维持 🟡 `FIXED_PENDING_REVIEW`（WAL↔PG 12 字段通过；交易所对账 provider 仍为桩，未验证）。上一条 2026-12-14 记录中「P2-2 未提交」为当时状态，保留留痕不回改；当前状态以本条及 §3 候选表为准。

### 49. NEX-P0 排查、allowance 预检与订单终态修复断点（2026-12-18；2026-12-24 NEX-002/NEX-004 合入；2026-12-25 NEX-003 合入与 VERIFIED；P1-GAMMA-002 与 NEX-001-S1 VERIFIED）

> 2026-12-24 NEX-004（`3b1131a`）与 NEX-002（`d5e4b12`）在隔离 worktree 提交，主分支 `feature/trading-database` 以 `--ff-only` 线性合入；`origin/feature/trading-database` 现为 `fc9c611`（`a0de405`/`986a0f8`/`c4fd3ec`/`adb128b`/`fc9c611` 均已推送，含 NEX-004/NEX-002/TST-002 及收工文档）；**2026-12-25：NEX-003 实现已在隔离 worktree `nex-p0-repair` 完成（提交链 `7cb1bf4` → `2a047f5` → `bdd29a4` → `d3a0e75` → `c23383e`，末提交 `c23383e` 修复 D6-B FAILED 审计回放/幂等），独立 review APPROVE WITH COMMENTS 接受并完成 D1-A～D9-A follow-up + follow-up review APPROVE WITH COMMENTS（major 审计回放项已由 `c23383e` 修复）；非实施者 2026-12-25 独立门禁：Rust `cargo check --offline --target x86_64-pc-windows-msvc` exit 0、全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = 704 passed / 0 failed / 1 ignored（lib 655 + server 14 + p0_production_validation 34 + doctest 1），`pytest -q --ignore=db/tests` exit 0 = 163 passed，`pytest -q db/tests/test_migration_checksums.py` exit 0 = 1 passed（16/16 LF 哈希）；全量 `pytest -q` 仍因本地 `testing.postgresql`/`initdb.exe` 路径 CRLF/换行在 `db/tests` setup 报错（环境项，不声称通过）。Human 接受 review 并授权合入；主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md` 已备份至 `C:\Users\32389\AppData\Local\Temp\opencode\main_stale_NEX_003_REVIEW_2026-12-25.md` 并移除，主分支 `feature/trading-database` 以 `git merge --ff-only omos/nex-p0-repair` 线性合入 `fc9c611..3e8bbfb`（6 commits：`7cb1bf4`/`2a047f5`/`bdd29a4`/`d3a0e75`/`c23383e`/`3e8bbfb`）；NEX-003 记 🟢 VERIFIED（不标 CLOSED）；本状态文档提交 `79b4f64` 位于 `3e8bbfb` 之后；`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`（`origin/feature/trading-database` 现为 `79b4f64`）；该批次 + 状态 docs 提交 `85afa11` 已于 2026-12-25 推送（`origin/feature/trading-database == HEAD == 85afa11`；其中 P1-GAMMA-002 与 NEX-001-S1 均记 VERIFIED，见 `MASTER_TASKS.md` §7.15.8 与 §7.15.7）；worktree 与 `omos/nex-p0-repair` 已快进至主分支最新 tip**；NEX-002/NEX-004 状态保持。WorkBuddy 独立 review 对 NEX-004/NEX-002 均 APPROVE WITH COMMENTS（无阻塞），Human 2026-12-24 接受并授权合入；NEX-004 终态倒退子项与 NEX-002 实现/测试/调用链子项均记 `VERIFIED`（不标 CLOSED）；P1-RISK-015 仍 PARTIAL；NEX-002 Production 因 `Unverified` 仍必然 Halt；`LIVE = NO-GO` 不变。任务授权与完整证据见 `MASTER_TASKS.md` §7.15.7、`docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md`。

- **P1-RISK-015 / NEX-004 — P1-RISK-015 总体 PARTIAL；NEX-004 终态倒退子项 ✅ VERIFIED（2026-12-24 独立 review + Human 接受并合入 `3b1131a`；不标 CLOSED）**：
  - **根因**：`OrderState::mark_submitted/mark_live/update_fill` 无四终态守卫；`OrderStore::upsert` 跨锁读改写可用非终态旧快照覆盖已终态条目，且 `apply_fill_by_exchange_order_id` 会返回旧快照，造成状态回退与“更新已生效”误判。
  - **2026-12-24 更新**：worktree `fast/order_state.rs` 改动 310 insertions / 20 deletions；focused `cargo test --lib fast::order_state` = **31 passed / 0 failed**；全量门禁证据目录 `C:\Users\32389\AppData\Local\Temp\opencode\nex004_gate_20261224_203027\`：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0（46.7s，warning only）；全量 `cargo test --offline --target x86_64-pc-windows-msvc` 首跑 exit 101：全新空集群多模块并行应用 `0006` 触发 `CREATE ROLE app_role` 竞态，`fast::condition_resolution::tests::candidate_does_not_create_finality` 报 `23505 duplicate key ... pg_authid_rolname_index`，lib 555 passed / 1 failed / 1 ignored；非 NEX-004 代码缺陷，已单独登记 `TST-002`；同集群同命令复跑 exit 0 = **586 passed / 0 failed / 1 ignored**（lib 556 + init_wallet 0 + server 11 + p0_production_validation 18 + doctest 1）；对齐 `9df6418` 后 Python `pytest --ignore=db/tests` = **163 passed / 0 failed**（日志 `C:\Users\32389\AppData\Local\Temp\opencode\nex004_align_20261224_205514\pytest_count.log`；对齐前 `05_pytest.log` 的 138 为 `1cb4269` 基线，不作 163 口径）。
  - **2026-12-24 独立 review 与合入**：WorkBuddy 独立 review APPROVE WITH COMMENTS（无阻塞；非阻塞 comments：M-1 调用方暂忽略 bool 返回值，后续 NEX-003/B4 接入告警；M-2 upsert 既有“终态→终态”覆盖设计属 B4 加固范围；N-1/N-2/N-3 为非阻塞观察项）；Human 当日接受并授权合入。
  - **状态口径**：NEX-004 以 worktree 提交 `3b1131a` 仅含 `fast/order_state.rs`，主分支 `--ff-only` 线性合入；NEX-004 终态倒退子项记 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受，2026-12-24），不标 CLOSED；预留二次释放子项由 NEX-003 实现（提交链 `7cb1bf4` → `2a047f5` → `bdd29a4` → `d3a0e75` → `c23383e`，独立 review 已接受 + follow-up review APPROVE WITH COMMENTS（major 审计回放项已由 `c23383e` 修复）；非实施者 2026-12-25 独立门禁 Rust 704/0/1、Python gate 163 passed、checksum test 1 passed（全量 `pytest -q` 的 `db/tests` 仍为本地环境项）；Human 接受 review 并授权合入，主分支 `feature/trading-database` 已 `fc9c611..3e8bbfb` fast-forward 合入（6 commits；本状态文档提交在其后）），记 🟢 预留二次释放子项 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；不标 CLOSED；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`），已推送至 `79b4f64`；**P1-RISK-015 总体保持 PARTIAL（未 CLOSED —— 两个子项均已 VERIFIED；旧措辞「仍 OPEN」已于 2027-01-01 废弃，改为「总体仍 PARTIAL」）**；TST-002 当时 OPEN/TODO 不阻塞（已由 2026-12-24 提交 `c4fd3ec` 修复，见下）。
- **NEX-002 启动前 allowance 双通道预检 — ✅ VERIFIED（2026-12-24；WorkBuddy 独立 review APPROVE WITH COMMENTS 无阻塞 + Human 接受并合入 `d5e4b12`；不标 CLOSED）**：
  - **实现范围**：新增 `src/fast/preflight_allowance.rs`、`tests/p0_production_validation/preflight_allowance.rs`；修改 `src/bin/server.rs`（钱包解锁后、`StateSync` 前挂载 production-only 预检）、`src/clob/constants.rs`（5 个 V2 地址常量）、`src/clob/endpoints.rs`（`UPDATE_BALANCE_ALLOWANCE` 仅人工指引文本）、`src/fast/mod.rs`、`tests/p0_production_validation.rs`；仅 7 文件；未改 `types/enums.rs` / `clob/client.rs` / `auth.rs` / `rpc_pool.rs` / `state_sync.rs` / migrations / docs / `.env.example`。
  - **验证证据**：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；focused lib 11 passed；focused integration 16 passed；全量证据目录 `C:\Users\32389\AppData\Local\Temp\opencode\nex002_gate_20261224_222043\`：首跑 exit 101（lib 568 = 566 passed / 1 failed / 1 ignored，`fast::condition_resolution::tests::finalize_is_idempotent_and_conflict_preserves_existing` 报 `E23505 ... pg_authid_rolname_index`，已知 TST-002 迁移竞态，非 NEX-002 缺陷，首跑止于 lib）；同集群复跑 exit 0 = **613 passed / 0 failed / 1 ignored**（lib 567 + init_wallet 0 + server 11 + p0_production_validation 34 + doctest 1）；TST-002 当时 OPEN/TODO（已由 `c4fd3ec` 修复，见下）。
  - **独立 review**：WorkBuddy 2026-12-24 结论 APPROVE WITH COMMENTS（0 Critical / 0 Major / 0 Minor，仅 4 个非阻塞 Nit）；Human 当日接受并授权合入。非阻塞 Nit：N-1 `Unverified` 下仍发 CONDITIONAL-V2 只读请求（设计选择）；N-2 重复 normalize 静态地址；N-3 `balance` 解析仅格式校验；N-4 `token_ids_checked` 计数口径。
  - **状态口径**：代码 / 测试 / 调用链子项记 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受，2026-12-24），不标 CLOSED；官方未证实 CONDITIONAL-V2 缓存数值阈值，`server.rs` 固定 `ConditionalCachePolicy::Unverified`，Production 启动预检必然 Halt（预期 fail-closed，不代表生产可启动/可交易）；`LIVE = NO-GO` 不变。
  - **范围差异 / 后续**：按 PLAN 仅检查 3 个 pUSD spender（`0xE111` / `0xe222` / `0xe333`）；NegRisk Adapter 作为第 4 个 spender 的官方资料存在冲突，未纳入，后续另案；Deposit Wallet / `signature_type=3` 未支持（仅 EOA=0，其他 fail-closed，未扩 `SignatureType`）；P1-AUTH-QUERY-001 仍 OPEN（2026-12-25 静态定位见 §49 P1-AUTH-QUERY-001）；`RequireAtLeast` 仍公开、响应体大小上限未加、非 2xx / RPC 错误 body 上游可能回显 URL 均为后续非阻塞加固。
- **NEX-003 双轨生命周期 — 🟢 VERIFIED（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；已合入本地 `feature/trading-database`（`fc9c611..3e8bbfb` fast-forward，状态文档提交 `79b4f64`）；`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`、未 CLOSED；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`）**：根因：`TradeEvent.status` 从 `/data/trades` 透传后未被 `on_market_trade` 消费、`market_events` 以单 `trade_id` 去重导致后续 CONFIRMED/FAILED 被静默吞掉并按任意 status 入账、账本单轨、预留池 `.max(0)` 可跨单偷扣、恢复硬编码 MATCHED。
  - **提交链与 review**：隔离 worktree `nex-p0-repair`（分支 `omos/nex-p0-repair`）提交链 `7cb1bf4`（parent `fc9c611`，15 files，+9458/−673，reviewed 冻结；新 `trade_lifecycle.rs`、`0008_fill_lifecycle.up/down.sql`、CHECKSUMS 0007/0008、`market_events` 复合键三态去重、独立 lifecycle WAL、`FillLedger` pending/confirmed/failed 双轨、`RiskEngine` order-level 预留守恒/三态/pending 恢复、`service` 三态分流 + FAILED 远端确认后单笔撤单（失败 Halt、禁 `cancel_all`）、`state_sync` 真实 status、`fill_projection` lifecycle 投影、`startup_gate` pending 重建/超龄 Halt、server 接线）→ `2a047f5`（D4-A/D6-B 告警/审计 + harness 纳入 0008）→ `bdd29a4`（D8-A `.gitattributes` `*.sql text eol=lf`）→ `d3a0e75`（docs 记录 review 接受、决策与 follow-up 证据）→ `c23383e`（D6-B FAILED 审计回放/幂等修复）。WorkBuddy 独立只读 review 结论 APPROVE WITH COMMENTS（0 Critical / 0 Major / 0 Minor / 4 Nit），Human 2026-12-25 接受并裁决 D1-A～D9-A（见 `DECISIONS.md` DEC-0015 补充、`docs/NEX_003_REVIEW_2026-12-25.md` §8）；follow-up 独立 diff review 结论 **APPROVE WITH COMMENTS**，其 major 审计回放 finding 已由 `c23383e` 修复，剩余 minor/nit（额外定向测试覆盖、审计行无 DB unique index、`.gitattributes` 仅 `*.sql`）作为非阻塞已知边界登记。**已合入 `feature/trading-database`（`fc9c611..3e8bbfb` fast-forward，6 commits，含 `3e8bbfb` 门禁证据 docs 提交；状态文档提交 `79b4f64`）；`fc9c611..79b4f64` 7 commits（`7cb1bf4`/`2a047f5`/`bdd29a4`/`d3a0e75`/`c23383e`/`3e8bbfb`/`79b4f64`）已推送至 `79b4f64`（`origin/feature/trading-database` 现为 `79b4f64`）；未 CLOSED**。
  - **验收证据**：reviewed 提交全量门禁：全新空 PG 集群首跑 **697 passed / 0 failed / 1 ignored**（日志 `C:\Users\32389\AppData\Local\Temp\opencode\nex003_final_gate_20261225_010129\`），`cargo check --offline` exit 0，未触发 TST-002；follow-up 后 focused Rust 测试 8+10 通过、`cargo check` exit 0；D7-A 24 笔基准复跑 `SUMMARY no_duplicates=true pnl_not_double_counted=true all_snapshots_equal=true`（failures 用例均 true，日志 `C:\Users\32389\AppData\Local\Temp\opencode\nex003_d7_20261225\`）；D8-A checksum 测试 16/16 通过（worktree 迁移 LF）。
  - **初始 review 已知边界更新**：① `NEX003_PENDING_MAX_AGE_SECS` 默认 300 秒已由 Human 接受（D3-A；显式空/0/负数/非整数/溢出 → fail-closed Halt，仅未设置用默认）；② checksum CRLF 失败已由 D8-A 修复（`.gitattributes` `*.sql text eol=lf`，16/16 通过）；③ harness reset 列表已补 `0008_fill_lifecycle` 并复跑 24 笔基准（D7-A），但 `recover_once` 仍为 legacy confirmed 路径、不覆盖 pending 崩溃恢复（已知边界）；④ FAILED 结构化告警（`alert="strategy_reevaluate_pending_orders"`）与 `system_events` 审计行（`trade_failed_reversal`）已实现（D4-A/D6-B），**代码库内无策略层消费者**，外部策略层消费日志/查询 `system_events` 为 follow-up；⑤ pending 浮动未确认 PnL 计算与看板 D5-A 豁免/不实施，不得声称已实现。
  - **`c23383e` 审计回放/幂等修复（D6-B follow-up，2026-12-25）**：`system_events` 写入改为事务内 `pg_advisory_xact_lock`（key `fill_lifecycle:trade_failed_reversal:{account_id}:{trade_id}`）+ `INSERT ... WHERE NOT EXISTS`（按 `component='fill_lifecycle'` / `event_type='trade_failed_reversal'` / `payload->>'account_id'` / `payload->>'trade_id'` 去重）；Duplicate FAILED 重投补写缺失审计（`source='duplicate_backfill'`，不发告警），启动时从 lifecycle WAL Failed 终态回放补齐（`source='replay'`）；`source=live|duplicate_backfill|replay`；不可得的 `freed_size`/`freed_notional` 等字段及回放专有字段写 JSON `null`（回放非空字段仅 `account_id`/`trade_id`/`status`/`source`）；启动回放或审计写库失败 fail-closed（Halt + 启动返回 `Err`）；无新 migration、无 DB unique index。**边界**：崩溃窗口靠 Duplicate 重投或下次启动回放补齐；若既无重投且 lifecycle WAL 丢失则无法重构。
  - **独立门禁（非实施者编排器，2026-12-25）**：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = **704 passed / 0 failed / 1 ignored**（lib 655 + server 14 + p0_production_validation 34 + doctest 1）；`pytest -q --ignore=db/tests` exit 0 = **163 passed**；`pytest -q db/tests/test_migration_checksums.py` exit 0 = **1 passed**（16/16 LF 哈希）。全量 `pytest -q` 仍因本地 `testing.postgresql` / `initdb.exe` 路径 CRLF/换行在 `db/tests` setup 报错（环境问题，与代码无关；不声称通过）。
  - **follow-up 独立 diff review**：结论 **APPROVE WITH COMMENTS**；其 major 审计回放 finding 已由 `c23383e` 修复；剩余 minor/nit（额外定向测试覆盖、审计行无 DB unique index、`.gitattributes` 仅 `*.sql`）记为非阻塞已知边界。
  - **合入与下一步（2026-12-25）**：Human 接受 review 并授权合入；主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md` 已备份至 `C:\Users\32389\AppData\Local\Temp\opencode\main_stale_NEX_003_REVIEW_2026-12-25.md` 并移除，主分支 `feature/trading-database` 已 `git merge --ff-only omos/nex-p0-repair` 线性合入 `fc9c611..3e8bbfb`（6 commits），状态记 🟢 VERIFIED（不标 CLOSED）；worktree `nex-p0-repair` 与 `omos/nex-p0-repair` 已快进至主分支最新 tip（含本状态文档提交 `79b4f64`）。该 7 commits（`fc9c611..79b4f64`）已推送至 `79b4f64`；该批次 + 状态 docs 提交 `85afa11` 已于 2026-12-25 推送（`origin/feature/trading-database == HEAD == 85afa11`；见 `MASTER_TASKS.md` §7.15.6 / §7.15.8）；CLOSED 未设置。`LIVE = NO-GO` 不变。
- **P1-GAMMA-002 — 🟢 VERIFIED（Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）；不标 CLOSED；批准推送）：天气标签参数失效**：2026-12-18 真实 Gamma 请求中 `tag=weather` 与 `tag_slug=weather` 均 HTTP 200 但返回足球盘，`tag_id=84` 才返回天气盘；修复前（`79b4f64`）本地 `market_discovery/gamma_client.py` 在 `:112-114` 的 `params` 中发送 `"tag": self.tag`（构造参数 `:45` `tag: str = "weather"`、`:52` `self.tag = tag`；旧稿所写 `:133-139` 行号有误，已更正）。**根因**：请求过滤参数与当前 Gamma 契约不匹配（`tag` 非天气标签），且客户端只凭 HTTP 200 接受任意市场，存在市场扫描拉错类别的风险。**修复（2026-12-25，Human 授权；提交 `c02b2c5`）**：`market_discovery/gamma_client.py` 新增 `WEATHER_TAG_ID = 84`（注释引 NEX-001 2026-12-18 实测），构造参数/属性改为 `tag_id: int = WEATHER_TAG_ID` / `self.tag_id`（旧 `tag` 不再接受，`GammaClient(tag=...)` 抛 `TypeError`），请求改发 `params["tag_id"]` 并移除 `"tag"`（limit/offset/active/closed/分页/超时/headers 不变）；新增 `_is_weather_market_raw()` 响应类别断言：raw 带 `tags` 时仅当任一 tag 的 `id==84` 或 `slug`/`label`/`name` 含 weather/climate 才放行（显式非天气标签优先拒绝），无 `tags` 时按 `question`/`slug` 关键词兜底（复用 `WEATHER_EVENT_TYPES`，另含 hottest/coldest/heat/cold/storm/thunder/hurricane/typhoon/cyclone/tornado/flood/drought/wildfire/earthquake/volcano/volcanic/meteor/disaster 等；不单独用城市名：`extract_location` 对任意大写词有兜底，且俱乐部名可能含已知城市）；混合页跳过非天气项并记 warning，非空页零天气项抛 `GammaUnavailableError`（默认 fail-closed；仅显式 `allow_mock_fallback` 时返回 `is_mock=True` 的 mock）；空列表报错保持。**实测注记（2026-12-25，经授权代理只读）**：`GET https://gamma-api.polymarket.com/markets?tag_id=84&limit=20&active=true&closed=false` → HTTP 200、20 条，响应项与嵌套 `events` **均无 `tags` 字段**，故类别断言不能只依赖 `tags`（样本问题含 hottest-year / hurricane / earthquake / volcano / meteor / measles / natural disaster；只读样本 `C:\Users\32389\AppData\Local\Temp\opencode\gamma_tag84_sample20.json`，未入库）。**测试证据**：`test_market_discovery.py` 新增 6 个 pytest 用例（`test_gamma_tag_id_request_params` / `test_gamma_tag_id_happy_path_real_market` / `test_gamma_wrong_category_fails_closed` / `test_gamma_mixed_page_filters_non_weather` / `test_is_weather_market_raw` / `test_gamma_tag_id_pagination`），全离线 mock `aiohttp.ClientSession`；focused = 20 passed（基线 14 + 6），Python 全量（`--ignore=db/tests`）= 169 passed（基线 163 + 6），脚本 `python test_market_discovery.py` = 90 通过 / 0 失败；全量 `pytest -q` 的 `db/tests` 环境问题仍在，不声称通过。**边界**：无 `tags` 时关键词为启发式——可能误放行（如 "Miami Heat"、"Oklahoma City Thunder"、"Carolina Hurricanes"、"Seattle Storm"、"Iowa State Cyclones"）或误过滤（如 "tropical depression"、"precipitation"、"sunny"）；实测 20 条样本中 measles 条目（`Will there be at least 10000 measles cases in the U.S. in 2026?`）被有意过滤（19/20 通过）；mock 降级由构造参数 `allow_mock_fallback=True` 或环境变量 `ALLOW_MOCK_FALLBACK=1/true/yes` 触发（环境变量存在时覆盖构造参数）；未做真实网络端到端。**独立复审与 Human 接受（2026-12-25）**：Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）；残余风险 / 限制保留（见上：关键词启发式误放行/误过滤、20 条样本中 measles 条目被有意过滤 19/20 通过、mock 降级触发条件、未做真实网络端到端）。**状态**：🟢 VERIFIED（Verified By：独立复审 APPROVE WITH COMMENTS（2026-12-25）+ 独立门禁（`test_market_discovery.py` 20 passed；Python gate 169 passed；checksum 1 passed）+ Human 接受（2026-12-25）；不标 CLOSED）；`LIVE = NO-GO` 不变；已随 `c02b2c5` 于 2026-12-25 推送；`origin/feature/trading-database == HEAD == 85afa11`。
- **P1-AUTH-QUERY-001（候选）— 🟠 OPEN / 生产影响未验证**：本地 `state_sync.rs` / `market_events.rs` 将 `?query` 拼入 L2 HMAC `request_path`；官方 v2 SDK 对 `/balance-allowance`、`/data/trades` 均只签路径、query 单独传输。根因是历史签名口径与官方 SDK 不一致；NEX-002 未复用该模式，但既有 `/data/trades` / `/data/orders` 是否被服务端兼容尚未实测，未改既有认证代码，需另案只读验证后裁定。**2026-12-25 静态定位（只读，仅代码核对，未改代码）**：query 入签点 — `state_sync.rs:498-511`（`/data/orders` 将 `?next_cursor=` 拼入 `request_path`）、`state_sync.rs:571-577`（`/data/trades` 整串 query 进 `request_path`）、`market_events.rs:341-356`（`/data/trades?token_id=…&next_cursor=…` 一并签名）；对照 — `preflight_allowance.rs:11,335-347,1035-1060`（NEX-002 路径严格 path-only，单测断言禁止 query 入签）。**静态结论**：本地签名口径与官方 SDK 不一致属实（本地 query 入签）；服务端是否兼容/是否 401 未实测。**下一步**：单次只读 L2 凭据探测（`GET /data/orders`、`/data/trades`）确认是否 401 后由 Human 裁定；裁定前不改既有认证代码。

- **TST-002（测试基础设施）— ✅ VERIFIED（2026-12-24；修复提交 `c4fd3ec` 已合入；全新空集群首跑通过；不标 CLOSED）**：新空集群并行应用 0006 迁移触发 CREATE ROLE app_role 竞态导致 Rust 全量测试首跑假红
  - **现象**：隔离 PG 16.16 新集群 `127.0.0.1:55433`、`TRADING_DATABASE_URL=postgres://postgres@127.0.0.1:55433/postgres`，首跑 exit 101（lib 557 run = 555 passed / 1 failed / 1 ignored），`condition_resolution.rs:342` unwrap 报 `SqlState(E23505) duplicate key ... pg_authid_rolname_index` / `Key (rolname)=(app_role) already exists` / `CREATE ROLE app_role NOLOGIN`；复跑 exit 0，586 passed / 0 failed / 1 ignored；与 NEX-004 `order_state.rs` 无关。
  - **根因**：`db/migrations/0006_settlement_identity.up.sql:111-117` 非原子 check-then-create 建 cluster 全局 role；`fast/condition_resolution.rs:316-345` 使用模块内 `static SETUP`；`fast/resolution_producer.rs:274-284` 的 `schema_pool()` 不共享该锁；`fast/pg_test_support.rs:28-54` 的 `ensure_schema()` 仅进程内 `OnceCell` 仍未跨模块互斥。全新空集群无 role 时概率高，已有 role 复跑不触发。
  - **影响/边界**：仅测试初始化竞态，不影响生产运行时代码；`db/migrations/README.md` 禁止修改已合入 migration，`CHECKSUMS.txt` 固定 0006，不得改 0006；最小修复方向为测试侧跨模块共享迁移锁或串行初始化，待单独立项授权。
  - **证据**：`C:\Users\32389\AppData\Local\Temp\opencode\nex004_gate_20261224_203027\` 中 `04_cargo_test.log`（失败 L697-711）、`04_cargo_test.exit`（101）、`06_cargo_test_rerun.log`、`06_cargo_test_rerun.exit`（0）、`03_cargo_check.exit`（0）、`SUMMARY.md`、`env.txt`。
  - **修复（2026-12-24）**：测试侧新增进程级 `MIGRATION_LOCK` / `acquire_migration_lock()`（`src/fast/pg_test_support.rs`），5 条会重放 0006 的 setup 路径全部持共享锁（`ensure_schema` OnceCell 闭包内、`t11_schema_tests::test_0006_schema_append_only_and_down_gate`、`condition_resolution::tests::schema_client`、`resolution_producer::tests::schema_pool`、`settlement_repo::tests::identity_fixture`）；移除 3 处模块内 `static SETUP`；新增锁互斥单测 `migration_lock_is_mutually_exclusive`。仅 4 个 Rust 测试文件；未改 `db/migrations/**`、`CHECKSUMS.txt`、生产逻辑。
  - **验收证据**：修复提交 `c4fd3ec`（父 `986a0f8`），worktree `tst-002` 提交、主分支 `--ff-only` 合入；日志 `C:\Users\32389\AppData\Local\Temp\opencode\tst002_gate_20261224_230114\`；全新集群 #1 跑前 `app_role=0`、第一命令即全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = **614 passed / 0 failed / 1 ignored**（lib 568 + init_wallet 0 + server 11 + p0_production_validation 34 + doctest 1），跑后 `app_role=1`；全新集群 #2 `app_role=0` → lib 568 passed / 1 ignored、全量 614；`cargo check --offline` exit 0；临时 PG 127.0.0.1:55433 已停并清理、5432 未触碰。
  - **边界**：进程级锁覆盖 `cargo test` 单进程；未来 nextest / 多进程并发同一 DSN 或 `examples/fill_recovery_harness.rs` 需另评估 PG advisory lock；新增迁移 fixture 必须调用 `acquire_migration_lock`；不改 0006/CHECKSUMS。
  - **状态**：`Verified By：全新空集群门禁证据 + 独立 diff 复核 + Human 2026-12-24 确认合入`，不标 CLOSED。

### 50. P1-PIPELINE-001 registry 模式「未匹配城市」占位快照分支必现 `NameError`（2026-12-27 Human 授权登记与修复）

> **性质**：新登记 P1（缺陷已由 Human 核实）；2026-12-27 已实施修复，状态 `VERIFIED`（2026-12-27 由**非实施者**判定；不标 CLOSED）；`LIVE = NO-GO` 不变。
> **授权**：2026-12-27 伯森先生批准登记并修复；任务范围（Goal / Allowed / Forbidden / Required Tests / Acceptance）见 `MASTER_TASKS.md` §7.15.9。

- **P1-PIPELINE-001 — 🟢 VERIFIED（2026-12-27；Verified By：非实施者审核〔4c262f5 仅 1 行 + 无别名 + :1085 分支经 verifier S2 实测走通〕+ 伯森先生独立复核；pytest 173 passed 未独立复跑；不标 CLOSED）**：**registry 模式下「注册表无匹配市场 → 占位快照 0.5」分支必然抛 `NameError`**
  - **缺陷（Human 核实）**：`strategy_engine/pipeline.py:50` 在**模块级**定义为 `def __normalize_location_safe(location: str)`（双下划线），而 `:1085` / `:1109`（位于 `StrategyPipeline` 方法内、无 `self.` 前缀）以 `_normalize_location_safe`（单下划线）调用 → 模块全局查找失败 → **`NameError`**。
  - **根因说明（更正）**：**模块级**双下划线标识符**不受** Python 名字改写（name mangling）影响（名字改写只发生在类体内部）；因此本缺陷**与 `market_discovery` 是否可导入无关**，也不是导入失败引起的 —— 缺陷性质单纯是**定义名与调用名不一致**（`__x` vs `_x`）。
  - **溯源**：`git blame` 显示 `:50` 来自 **init 提交 `8e6934d`（2026-08-12）** → 「占位快照」兜底分支**从未生效过**。
  - **引用面**：全仓 Python 检索中，`strategy_engine/pipeline.py` 内**仅此 3 处**（`:50` 定义 + `:1085` / `:1109` 两处调用）；`__normalize_location_safe` **无其他调用者**（`verify_city_pipeline_e2e.py` 内仅有进程内别名补齐 shim，属测试脚本手段，**不在本任务范围**，不得改动该文件）。**补充（2026-12-27）**：该 shim 已随 `P1-PIPELINE-001` 的修复在提交 `4a6d924`（`verify: drop N1-4 in-process alias now that P1-PIPELINE-001 is fixed`）中删除 —— 本条修复提交 `4c262f5` 本身**未触碰**该文件；别名移除与重跑证据见 `MASTER_TASKS.md` §7.15.6 的 N1-4 条目。
  - **触发路径**：`market_mode="registry"` → `_load_registry_markets` / `_load_registry_markets_multi` → `_registry_market_for` 返回 `None` → 进入占位 0.5 分支 → 崩溃。
  - **既有覆盖缺口**：`test_market_discovery.py:849` `test_pipeline_registry()` 只覆盖**匹配成功**路径，且在 `data/raw/noaa_NewYork_20260729T130543Z.json` 缺失时**静默 SKIP**（打印 `[SKIP]` 后 `return`）→ 该缺陷从未被任何测试覆盖。
  - **影响说明**：修复后仅使「占位 0.5」兜底**真正生效**（不再崩溃）；**并不使占位市场变为可交易**（占位 `token_id=unmatched_<loc>` 非真实市场）。
  - **修复实施（提交 `4c262f5`，`fix: P1-PIPELINE-001 rename module-level __normalize_location_safe to _normalize_location_safe`）**：按授权方向实施，改动**仅 1 行** —— `strategy_engine/pipeline.py:50` 的定义名 `__normalize_location_safe` → `_normalize_location_safe`；`:1085` / `:1109` 两处调用点**未动**；**未新增双下划线别名 shim**；无阈值 / Risk Model / 交易语义改动；`pipeline.py` 内**无其他逻辑改动**。同提交新增 `test_pipeline_registry_unmatched.py`（4 用例）：**自建临时 forecast JSON**、**不触网**、**不依赖** `data/raw/noaa_NewYork_20260729T130543Z.json`；单源 / 多源两条未匹配分支均断言 `token_id == f"unmatched_{loc}"`、`yes_price == no_price == 0.5` 且**不抛异常**；另有 registry 模式端到端 `run` / `run_multi_source` 两例。
  - **验证证据（2026-12-27，实施者自测，非独立验证）**：**先红后绿** —— 修复前 `python -B -m pytest -p no:cacheprovider test_pipeline_registry_unmatched.py` → **退出码 1**、`4 failed`、`NameError: name '_normalize_location_safe' is not defined`（`strategy_engine/pipeline.py:1085` / `:1109`）；修复后同命令 → **退出码 0**、`4 passed`。修复后全量门禁 `python -B -m pytest -p no:cacheprovider --ignore=db/tests` → **173 passed / 0 failed**（原基线 169 + 新增 4）。注意：`pytest.ini` 已含 `addopts = -q`，命令中再额外加 `-q` 会变成 `-qq` 并隐藏统计行。
  - **状态**：🟢 VERIFIED（2026-12-27；Verified By：非实施者审核〔4c262f5 仅 1 行 + 无别名 + :1085 分支经 verifier S2 实测走通〕+ 伯森先生独立复核；pytest 173 passed 未独立复跑；不标 CLOSED）；`LIVE = NO-GO` 不变。
