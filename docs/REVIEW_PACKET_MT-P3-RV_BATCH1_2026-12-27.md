# 独立复审包 — Round-07b Batch-1（`MT-P3-RV-001` … `MT-P3-RV-004`）

> **生成日期**：2026-12-27
> **快照**：`feature/trading-database` @ HEAD `1bcfe55`（只读核对；本文件不修改任何代码）｜📌 **快照漂移勘误（2027-01-01）**：复审基准**仍为 `1bcfe55`**，且**代码侧未变** —— `git diff --stat 1bcfe55..d279114` 仅含 `AGENTS.md` / `BUG_TRACKER.md` / `MASTER_TASKS.md` + 3 份 `docs/*.md`，**`.rs` / `.py` / `.sql` / proto / config 零改动**；复审完成时 HEAD 为 `ad29436`，回填后为 `d279114`，`BUG_TRACKER.md` / `MASTER_TASKS.md` 行号已推移 —— 引用**一律以「ID + 章节号」为准**。
> **用途**：交给**非实施者**独立复审（拟 WorkBuddy 或 Gemini）。
> **⚠️ 行号口径**：本文所有 `path:line` 基于 HEAD `1bcfe55`。`BUG_TRACKER.md` / `MASTER_TASKS.md` 后续文档批次会推移行号，**引用时请以「ID + 章节号」为准**，行号仅作定位辅助。
> **状态机约束**：`VERIFIED` 只能由**非实施者**判定；实施者自证报告与静态审查**不得**用于标 `VERIFIED` / `CLOSED`（`BUG_TRACKER.md` §二-K 相关条目，`:1048`、`:1055`、`:1104`）。

## 0. 复审人填写栏

- 复审人身份：__________________ · 日期：______ · 是否非实施者：YES / NO
- 复审的 commit：__________________（建议以 HEAD 现状为准，见各条「后续改动」）

## 1. 既有证据的性质（复审人必读）

| 证据 | 性质 | 局限 |
|---|---|---|
| `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md`（`:4-6`、`:222`） | **实施者自证** | 自述「不得据此 VERIFIED/CLOSED」；且**当时代码未提交** |
| 首个带 Batch-1 代码的提交 **`a692590`（2026-11-26）** | 代码入库 | **当前 HEAD ≠ `a692590` 快照**（见各条「后续改动」） |
| 2026-11-07 Round 08 **静态**审查（`BUG_TRACKER.md:1084-1089`） | 静态审查 | 未重跑测试；明写「**不等于独立验证通过**」 |
| 独立（非实施者）复审 | **不存在** | `docs/` 与 `audits/` 全库检索 `RV-00x` / `SR-001` / `FR-001` / `Batch 1` 无命中 |

> 📌 **2027-01-01 勘误**：上表第 4 行「独立（非实施者）复审 = **不存在**」为 **2026-12-27 本包生成时点**的状态；该复审**已于同日完成** —— WorkBuddy（senior-developer，非实施者）结论 APPROVE WITH COMMENTS，报告 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`（归档提交 `2cdf7e7`），verdict 已回填 `BUG_TRACKER.md` §二-K §1（提交 `d279114`，Human 已批准回填）。本次复审**未**回填的子项 `SR-002` / `SR-003` / `FR-007` / `SRV-002` 保持 OPEN。

## 2. 复审条目

### 2.1 `MT-P3-RV-001` — Settlement COMMIT ambiguity 与恢复

| 项 | 内容 |
|---|---|
| 子项 | `SR-001`、`SVC-02` |
| 代码（HEAD） | `polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs:122-170`（`SettlementRepoError::Ambiguous`）、`:1852-1876`（`commit`）、`:587-660`（查询/校验状态）；`src/grpc/service.rs:1092-1341`（`apply_settlement_pg`，Ambiguous 分支 `:1265-1314`）、`:958-973`（`commit_memory_or_halt`）、`:977-1025`（`settle_without_pending_fills`）。仅 Rust，无 Python 对应。 |
| 承载 commit | `a692590`（16 files；相关：`settlement_repo.rs`、`service.rs`）。`commit()`（`settlement_repo.rs:1852-1876`）在 `a692590` 之后**无函数级改动**；`apply_settlement_pg` 后续被 `f5dc141`、`144bc79`、`419ddde`（2026-12-03）改动。文件级后续：`settlement_repo.rs` ← `61ae84f,496a8c8,8fe2410,1250970,9d9126d,97a964d,c4fd3ec,2a047f5,c23383e`；`service.rs` ← `92a4986,321e3d7,9d9126d,7cb1bf4,2a047f5,c23383e,f13ce2c`。 |
| 修复声称 | `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md:18,20,68,76`；ID 映射 `BUG_TRACKER.md:1030`（RV-001 → `SR-001`、`SVC-02`）；任务行 `BUG_TRACKER.md:894`、状态表 `:1059-1060`。原始 Finding：`docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md:17`（SR-001）、`:53`（SVC-02）、跨文件 `:73`。 |
| 待验证不变量 | ① COMMIT 阶段任何失败 → `Ambiguous`，绝不返回确定性 `Db` 错误（`settlement_repo.rs:1865-1869`）。② COMMIT 之前的失败保持确定性并完整回滚。③ `Ambiguous` 必须按 `(account_id, settlement_id)` 查询：仅确认 `Accounted` 才允许 `AlreadyApplied` / 内存恢复；查询失败 → Halt / 不确定（`service.rs:1266-1313`）。④ `Accounted`（含 Ambiguous 路径 `:1267-1274`）后内存提交失败 → `LedgerCommit` + Halt，不得忽略。⑤ 无重复记账 / 不得重复上报 `report_pnl`。⑥ `Pending` / `Retryable` / `Failed` / `Missing` 不得当作成功。 |
| 现有测试 | `settlement_repo.rs:2438` `test_ambiguous_commit_is_recoverable_by_query`；`:2780` `test_commit_failure_before_commit_is_definite_not_ambiguous`；`:2750` `test_pg_unavailable_is_reported`；`service.rs:6283` `test_batch1_memory_commit_failure_halts_and_returns_error`；`:6315` `test_batch1_pending_without_pending_fills_is_not_success_noop`；`:6010-6220` `mt_p3_03` 套件。**未覆盖**：真实进程崩溃/重启恢复（报告 R7 `:212`）、Ambiguous→`Accounted`→内存失败端到端、Python 侧（无）。 |
| 定向跑 | `cargo test --target x86_64-pc-windows-msvc ambiguous_commit` / `commit_failure_before_commit` / `batch1_memory_commit` / `batch1_pending` / `mt_p3_03` |

### 2.2 `MT-P3-RV-002` — FillLedger record 原子幂等

| 项 | 内容 |
|---|---|
| 子项 | `FR-001`、`FR-003`、`FR-004`；**仍 OPEN**：`SR-003`、`SR-002` |
| 代码（HEAD） | `src/fast/fill_records.rs:398-411`（`FillLedger` / `LedgerInner` 单 `RwLock`）、`:415-455`（`RecordOutcome` / `RecordError`）、`:543-553`（`known_trade_matches`）、`:561-575`（`rebuild_from_wal_facts`）、`:662-745`（`record` / `confirm` / `record_confirmed_checked`）、`:1249-1290`（`record_confirmed_locked`）、`:1294-1330`（`fact_mismatches`）、`:1203-1244`（`validate_fill_record`）；`src/grpc/service.rs:1613-1618`（`on_market_trade` 空 id 闸门）。 |
| 承载 commit | `a692590`；后续 `fill_records.rs` 仅 `7cb1bf4`（2026-12-25，NEX-003 pending/confirmed 双轨，新增 `pending` / `failed_trades` / `record_confirmed_locked`）。`record()` 本体（`:662-664`）未变，但其目标 `record_confirmed_checked` 在 `7cb1bf4` 中改动。 |
| 修复声称 | `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md:21-23,55-61,194`；ID 映射 `BUG_TRACKER.md:1031`（RV-002 → `FR-001`/`FR-003`/`FR-004` + open `SR-003`）；任务行 `:895`、状态表 `:1061-1063`。原始 Finding：`docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md:19`（SR-003）、`:35,37,38`（FR-001/003/004）。 |
| 待验证不变量 | ① 空 `trade_id` 必须被拒，**不得**回退到 `order_id`。② 同 `trade_id` + 同事实 → `Duplicate`，订单聚合不得二次累加。③ 同 `trade_id` + 不同事实 → `Conflict`，不得覆盖。④ `fills` / `orders` / `seen_trade_ids` 在**同一写锁**内原子更新；失败时不得留下部分修改。⑤ `rebuild_from_wal_facts` 对每条事实走单次原子 `record`，不得存在「先 claim 后 record」窗口。⑥ **需复审人自行核对的不一致**：报告 §7.2（`:194`）称 `known_trade_matches` **忽略** `filled_at`，但代码 `fill_records.rs:541-552` **确实比较** `filled_at`。 |
| 现有测试 | `fill_records.rs:1850`（空 id）、`:1866`（duplicate）、`:1887`（conflict）、`:1923`（完整身份字段）、`:1981`（`filled_at`）、`:2005`（8 线程并发）、`:2294`（rebuild 冲突/重放安全）、`:2039`（多 fill）；`service.rs:6224`、`:6240`、`:6254`（batch1）。**未覆盖**：`SR-003` 的 DB 侧空 `trade_id` 唯一索引缺口（`settlement_repo.rs`）、重放中途进程崩溃。 |
| 定向跑 | `cargo test --target x86_64-pc-windows-msvc fill_records::tests::test_record` / `test_rebuild_from_wal_facts` / `batch1_empty_trade` / `batch1_duplicate` / `batch1_conflicting` |

### 2.3 `MT-P3-RV-003` — Preview / Commit 快照绑定

| 项 | 内容 |
|---|---|
| 子项 | `FR-002`、`FR-008`；**仍 OPEN**：`FR-007` |
| 代码（HEAD） | `src/fast/fill_records.rs:489-508`（`SettlementPreview` / `PreviewFill`）、`:862-906`（`settle_by_token_with_pnl` 稳定排序）、`:914-930`（`preview_settlement` / `preview_settled`）、`:1087-1122`（`commit_settlement`）、`:1333-1416`（`build_settlement_preview` / `build_preview_filtered` / `settlement_digest`）；调用方 `service.rs:1139-1247`。 |
| 承载 commit | `a692590`。后续 `fill_records.rs` 文件被 `7cb1bf4` 触及；`commit_settlement` / `preview_settlement` 区间自 `a692590` 起未变（`git log -L` 核对）。`service.rs` 调用方被 `f5dc141`、`144bc79`、`419ddde` 改动。 |
| 修复声称 | `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md:24-25,58-59`；ID 映射 `BUG_TRACKER.md:1032`（RV-003 → `FR-002`/`FR-008` + open `FR-007`）；任务行 `:896`、状态表 `:1064-1065`。原始 Finding：`docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md:36,42`；完整不变量见 `BUG_TRACKER.md:896`。 |
| 待验证不变量 | ① Preview 只读（不改 fill 状态）。② Preview 确定性：按 `trade_id` 排序，`total_pnl` 在不同插入顺序下逐位一致。③ Commit 重算当前快照，任一身份/键字段/顺序/总额不一致即拒绝——含「条数相同 + PnL 相同但集合不同」。④ 拒绝时不得改动任何状态。⑤ Preview 后并发新增 fill → Commit 必须被拒。⑥ 不得使用 epsilon；浮点比较走 `to_bits`。⑦ **FR-007 仍 OPEN**（有限性/区间校验缺口），复审人仅确认其仍 OPEN。 |
| 现有测试 | `fill_records.rs:2162`（只读 + 篡改）、`:2216`（同条数同 PnL 不同集合）、`:2257`（并发 fill）、`:2331`（顺序无关 digest）；`service.rs:6283`（内存提交不匹配 Halt）。**未覆盖**：真实并发 DB COMMIT 交错（仅确定性注入 `CommitPolicy::AmbiguousOnce`）、`FR-007` 区间校验。 |
| 定向跑 | `cargo test --target x86_64-pc-windows-msvc preview_` / `test_preview_commit_rejects` / `test_preview_digest_is_order_independent` / `batch1_memory_commit` |

### 2.4 `MT-P3-RV-004` — 生产启动 PG / 恢复门禁

| 项 | 内容 |
|---|---|
| 子项 | `SRV-001`、`SRV-002`（**`SRV-002` 仍 OPEN**） |
| 代码（HEAD） | `src/fast/startup_gate.rs:40-46`（`REQUIRED_STEPS`）、`:50-74`（`DeploymentEnv`）、`:78-135`（`StepStatus` / `StartupError`）、`:183-248`（`evaluate_early_startup` / `evaluate_startup`）、`:250-282`（`validate_step_set`）、`:290-321`（`recovery_steps`）、`:380-424`（`reconcile_wal_completeness`）、`:441-501`（`run_startup_recovery*`）；`src/bin/server.rs:215-250`（`main`、`TRADING_ENV`）、`:331-477`（WAL + `SettlementRepo` + early gate）、`:718-781`（恢复 + `evaluate_startup` → Halt/Err）。`bin/server.rs:28-250` 后续被 `7cb1bf4,d5e4b12,c23383e` 改动。 |
| 承载 commit | 门禁在 `a692590`；**恢复链由 `MT-P3-04` 单独交付**：`b631f1c`（2026-12-10，7 files）、`d6c84b3`、`97a964d`，随后 `8e640ad,9d9126d`（T-21）、`4e98a0a,02c5305,43bfce2,7cb1bf4`。`MT-P3-04` 已有独立 APPROVE（`BUG_TRACKER.md` §〇 对应行）——**那不是对 RV-004 的复审**。 |
| 修复声称 | `docs/PHASE3_MT-P3-03_BATCH1_REMEDIATION_2026-10-30.md:26-27,81-91,197,206`；ID 映射 `BUG_TRACKER.md:1033`（RV-004 → `SRV-001`/`SRV-002`）；任务行 `:897`、状态表 `:998-999`、`:1066-1067`。原始 Finding：`docs/PHASE3_FOUR_FILE_FINDINGS_2026-10-30.md:61-62`。 |
| 待验证不变量 | ① `TRADING_ENV` 未设置 ⇒ Production；非法值 ⇒ 报错。② Production 下缺 DB URL / repo 初始化失败 / `settlement_gate_state` 不可读 / 存在持久化 Halt ⇒ **绝不 READY**（Halt + Err）。③ Production 下**不得**静默回退到内存结算。④ 5 个必需步骤必须全 `Ok`；`Unavailable` / `Failed` / 缺失 / 重复 / 未知步骤 ⇒ fail-closed。⑤ Paper/test 不被强制（已文档化）。⑥ 复审人应检查是否存在绕过 `set_state(Ready)` 或后台 reconcile 覆盖 Halt 的路径（报告 §10.3，`:230`）。 |
| 现有测试 | `startup_gate.rs:1345-1605`（14 个单测：默认 env、非法 env、全 ok、缺 DB、repo 不可用、gate state 不可读、failed/unavailable 步骤、`recovery_steps` 接线、paper/test）；`:1893-2780`（T-22 PG/生命周期恢复）；`bin/server.rs:1308-1580`（`t21_*` bootstrap）；`service.rs:6393` `test_batch_b_production_requires_fill_wal`。**未覆盖**：PG 故障下的真实进程启动（仅单测级输入）、完整生产启动端到端。 |
| 定向跑 | `cargo test --target x86_64-pc-windows-msvc startup_gate` / `t21_` / `t22_` |

## 3. 门禁

- 定向：`cargo test --target x86_64-pc-windows-msvc <filter>`，需 `PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe`。
- 全量：`cargo test --target x86_64-pc-windows-msvc` —— 最近一次结果 **704 passed / 0 failed / 1 ignored**（lib 655 + server 14 + p2p 34 + doctest 1）。
- **PG 集成测试需环境变量 `TRADING_DATABASE_URL`**；未设置时按 RUST-SKIP-001 / T-21 方案 A **直接 panic**（`src/fast/pg_test_support.rs:9-21`），禁止静默 skip。**没有 PG 时不得把这些用例计为通过。**
- Python：RV-001…RV-004 无 Python 对应；`pytest -q --ignore=db/tests` 基线 173 passed 与本复审无关。

## 4. 明确不在复审范围（勿重做）

- `P0-RISK-004` —— 2026-12-08 已有独立判定（代码级 VERIFIED；生产结算源仍 BLOCKED）。
- `N1-4`、`P1-PIPELINE-001` —— 2026-12-27 已 VERIFIED。
- `P0-03[R10]` —— OPEN，等外部输入（T12-03 适配器 / T12-04 生产者 / G6 / Human），不是复审项。
- 仍 OPEN 的子项 `SR-003`、`SR-002`、`FR-007`、`SRV-002` —— 是待修缺陷，不是复审目标；复审人仅确认它们**仍 OPEN**，除非明确逐项验证，否则不得关闭。

## 5. 需要的 verdict 格式（每条一份）

```
Item: MT-P3-RV-00N
Verdict: APPROVE | APPROVE WITH COMMENTS | REJECT
Reviewer: <identity> (non-implementer)   Date: YYYY-MM-DD
Commits reviewed: <hash(es)>
Gate: <command>; exit code; passed/failed/ignored counts; PG env used
Invariants verified: <list refs to code path:line>
Residual / not verified: <...>
May be marked VERIFIED: YES | NO — <reason>
Sub-item status confirmed: <open sub-items list, unchanged>
```

`VERIFIED` 需要非实施者 + 真实门禁输出；实施者报告与静态审查不能替代。
