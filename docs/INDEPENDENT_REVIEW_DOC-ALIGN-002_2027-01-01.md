# 独立复审报告 — DOC-ALIGN-002（`02eb9e3`）

> **复审人**：Oracle（Gemini 4 Argon），**非实施者**（non-implementer reviewer）
> **复审日期**：2027-01-01
> **复审提交**：`02eb9e3202ee8e319c5da9f73f62537c4df906ac`（parent `d279114c0d1fcf16732370ad18e78e1ad2a1e399`，分支 `feature/trading-database`）
> **复审范围**：`BUG_TRACKER.md`、`MASTER_TASKS.md`、`docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md`（3 files changed, 52 insertions(+), 16 deletions(-)；**零** code / SQL / proto / config 改动）
> **模式**：只读（`git` + 源码/文档核对；未编辑任何文件、未运行 `cargo` / `pytest`）
> **最终结论**：**APPROVE WITH COMMENTS** —— 0 Critical / 0 Major / **3 Minor** / **3 Nit**

## 1. 声明 A–F 逐条裁定

| 声明 | 裁定 | 要点 |
|---|---|---|
| **A** `R5-002` 公式口径 | **PARTIAL** | A.1 饱和公式与实现**为真**（`multi_source.py:443-446`、`:476-485`：`edge = 1.0 - math.exp(-abs(market_dev) / dev_scale_sigma)`、`advisory_notional = base_capital * kelly_fraction * edge`、USDC 层 `cap` 后 `/cost` 得 shares）；A.3 `config.py:72-73` 确有 `base_capital = 1000.0` / `kelly_fraction = 0.25`，生产装配由 `AggregatorParams.from_env()`（`strategy_engine/aggregator/aggregator.py:57,59,95-97,101-103`）注入 —— 为真；**A.2「2026-09-18」日期为假**（真实为 **2026-10-14**，见 §2 Minor-1） |
| **B** `MT-P3-RV-001..004` 判定传播 | **PASS** | 4 行与 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md:25-32,109-185`、`BUG_TRACKER.md:30-33,902-907` 一致：`RV-001/002/003` VERIFIED 且**逐项限定**子项，`RV-004` 任务级**不标 VERIFIED**；8 项 VERIFIED（`SR-001`/`SVC-02`/`FR-001`/`FR-003`/`FR-004`/`FR-002`/`FR-008`/`SRV-001`）与 4 项 OPEN（`SR-002`/`SR-003`/`FR-007`/`SRV-002`）吻合；`SVC-01` 仍 `FIXED-PENDING-REVIEW` 未被触碰；`run_startup_recovery_with_lifecycle` **确实存在**（`src/fast/startup_gate.rs:452` 定义，`src/bin/server.rs:37` 导入、`:738-744` 调用） |
| **C** 复审包头漂移勘误 | **PASS** | `git diff --stat 1bcfe55..d279114` = **6 个 `.md`**（`AGENTS.md`/`BUG_TRACKER.md`/`MASTER_TASKS.md` + 3 份 `docs/*.md`）；对 `*.rs`/`*.py`/`*.sql`/`*.proto`/`*.toml`/`*.json`/`*.yaml` 的 diff 为**空**；`git merge-base --is-ancestor 1bcfe55 d279114` exit 0；`§1` 表第 4 行的「独立复审 = 不存在」已被紧随其后的勘误说明为生成时点状态 |
| **D** 门禁数字 | **PARTIAL** | 静态可核项**为真**：lib 656 test 属性 − 1 `#[ignore]`（`src/grpc/service.rs:4902`）= 655 active；`server` bin 14；`init_wallet` bin 0；`tests/p0_production_validation/*.rs` = 4+1+16+5+3+5 = **34**；doctest 1 → 合计 704 active + 1 ignored；`db/migrations/*.sql` **16** 个且全 LF（`git ls-files --eol`）+ `CHECKSUMS.txt` 16 条；`pytest.ini:11` `addopts = -q`；crate root `polymarket-rust/polymarket-rust`。**动态运行结果为 UNVERIFIED-BY-REVIEWER**（见 §3）；另有 target 名标签与 panic 引用不准（见 §2 Minor-3、Nit-1） |
| **E** 废件处置 | **PASS** | 归档目录内两文件均存在：根件 242 bytes / 5 行 = `cargo.exe test` 参数错误输出；rust 件 2475 bytes / 72 行 = **13** 个代码段（4×`RV-001` + 3×`RV-002` + 3×`RV-003` + 3×`RV-004`）**全部**含 `MISSING FILE:`，末尾另有 1 个空 `## Gate / Test Log` 段；标题 `# Review Bundle (HEAD 1bcfe55)` 与第 3 行 `Git HEAD: ad29436` 矛盾**属实**；两文件已不在仓库（`git status` 空、`git ls-files` 无）；权威件 `docs/REVIEW_PACKET_...` 与 `docs/INDEPENDENT_REVIEW_...` 均已入库 |
| **F** 内部一致性与越权检查 | **PARTIAL** | F.1 **PASS**：逐条枚举 diff 内新增的每个 `VERIFIED` 断言，均有 `BUG_TRACKER.md` 既有非实施者判定背书，**实施者未自行授予任何 `VERIFIED`/`CLOSED`**，`DOC-ALIGN-002` 自身停在 🔧 FIXED；F.4 **PASS**：仅 3 个 `.md` 变更，无级别变更；F.5 **PASS**：§7.15.11 六项字段齐备；F.6 **PASS**：§7.15.10 改写后的清单逐项属实；**F.2 FAIL**（表格列数被未转义 `|` 破坏，见 §2 Minor-2）；F.3 PARTIAL（`DECISIONS.md:238,244` 与新措辞**不矛盾**；但新写入的 `2026-09-18` 与 `BUG_TRACKER.md:532`、`MASTER_TASKS.md:13,17-18,51` 的 `2026-10-14` **互相矛盾** —— 见 §2 Minor-1；另有相邻历史表未标注，见 §2 Nit-2） |

## 2. Findings（按严重度）

### Minor

**Minor-1 — `R5-002 + A8` 的 `VERIFIED` 日期误记为 `2026-09-18`（应为 `2026-10-14`）**
- 位置：`BUG_TRACKER.md:374`、`MASTER_TASKS.md:236`、`MASTER_TASKS.md:411`
- 错误文本：
  - `BUG_TRACKER.md:374`：`✅ **VERIFIED**（2026-09-18 Round 05 独立审查；见「二-G」§1「\`R5-002 + A8\`」）｜📌 **2027-01-01 勘误**：本行原「⏸️ **未实施**（按伯森先生指示跳过）」与「价差优势系数」为 **2026-09-18 之前的历史口径**`
  - `MASTER_TASKS.md:236`：`✅ 已验收 **VERIFIED**（2026-09-18 Round 05 独立审查；见 \`BUG_TRACKER.md\` §二-G §1「\`R5-002 + A8\`」`
  - `MASTER_TASKS.md:411`：`该项已于 2026-09-18 由独立审查判定 ✅ **VERIFIED**（见 \`BUG_TRACKER.md\` §二-G §1「\`R5-002 + A8\`」，🔒 禁止回退）`
- 事实：`BUG_TRACKER.md:532`（§二-G 标题含 `2026-10-14`，基线 `7c75285`/`a2dde81`，提交 `6722efd`）与 `MASTER_TASKS.md:13,17-18,51` 均把 Round 05 的 9 项 `VERIFIED` 记在 **2026-10-14**；`2026-09-18` 是 `R5-001`（Sell 分支）独立审查日与 `R5-002` 未定审实施报告（`IMPLEMENTED — 待独立审查`）的头部日期；`2026-09-23`（`04665b7`）时 `R5-002` 仍记「未实施」。
- 最小修正：`2026-09-18 Round 05 独立审查` → `2026-10-14 Round 05 独立终审`；`已于 2026-09-18 由独立审查判定` → `已于 2026-10-14 由 Round 05 独立终审判定`；`2026-09-18 之前的历史口径` → `R5-002 实施前（\`a2dde81\` 前）的历史口径`。

**Minor-2 — 表格单元格内未转义 ASCII `|` 破坏 GFM 列数（2 行）**
- 位置：`BUG_TRACKER.md:374`（表头 `:371` 为 **5 列** → 该行被解析为 **7 列**）、`MASTER_TASKS.md:236`（表头 `:233` 为 **3 列** → 该行被解析为 **5 列**）
- 错误文本：`` `edge = 1 - exp(-|market_dev| / dev_scale_sigma)` ``（`BUG_TRACKER.md:374`）；`` `edge = 1 - exp(-|dev|/σ)` ``（`MASTER_TASKS.md:236`）
- 事实：GFM §4.10 中未转义的 `|` 在行内代码 span 解析**之前**即充当单元格分隔符。
- 最小修正：`|market_dev|` → `abs(market_dev)`（`BUG_TRACKER.md:374`）；`|dev|` → `abs(dev)`（`MASTER_TASKS.md:236`），与 Python 端 `multi_source.py:476` 的 `abs(market_dev)` 一致。

**Minor-3 — 门禁执行者标注含混 + 无 DSN 情形的命令/panic 引用不准**
- 位置：`MASTER_TASKS.md:2285`、`MASTER_TASKS.md:2287`
- 错误文本：
  - `:2285` `- **门禁独立复跑（2027-01-01，独立执行，非实施者自测口径）**：`
  - `:2287` `- 同命令**不设** TRADING_DATABASE_URL → 按设计 panic（PG 环境缺失：TRADING_DATABASE_URL 未设置，src/fast/pg_test_support.rs:18）= lib 581 passed / 74 failed / 1 ignored`
- 事实：中文「非实施者自测口径」在「非实施者的自测口径」与「非实施者的测试口径」之间歧义，且未写执行者身份与日志出处；「同命令」继承 `:2286` 的 `--no-fail-fast`（会继续跑 `server`/`p0_production_validation`/`doctest`），而止于 lib 的 `581 passed / 74 failed` 属**默认 fail-fast** 行为；74 条 panic 实为 **73 条**出自 `src/fast/pg_test_support.rs:18`（`PG 环境缺失：TRADING_DATABASE_URL 未设置（PG 测试必须显式失败，禁止静默 skip）`）+ **1 条**出自 `src/fast/startup_gate.rs:1795`（`PG 环境缺失：TRADING_DATABASE_URL 未设置（T-21 禁止静默 skip）`）。
- 最小修正：`:2285` 写明执行会话/身份与「本轮文档复审人未重跑 `cargo`/`pytest`」；`:2287` 改写为默认 fail-fast 的 `cargo test --target x86_64-pc-windows-msvc` 并分列 `73 + 1` 两处 panic 位置。

### Nit

**Nit-1 — 集成测试 target 标签误写 `p2p 34`（真实 target 无 `p2p`）**
- 位置：`02eb9e3` commit message 第 20 行；既有 `AGENTS.md:45`、`BUG_TRACKER.md:42,62,2105,2123`、`docs/REVIEW_PACKET_...:78`、`docs/NEX_003_REVIEW_2026-12-25.md:190,207`、`docs/PLAN_NEX_P0_adaptation.md:10,158`、`DECISIONS.md:234`、`MASTER_TASKS.md:2184`
- 错误文本：`cargo test 704 passed/0 failed/1 ignored (lib 655 + server 14 + p2p 34 + doctest 1)`
- 事实：真实集成测试 target 为 `tests/p0_production_validation.rs`（`p0_production_validation`）；`MASTER_TASKS.md:2286` 已正确写 `p0_production_validation 34`。
- 最小修正：新写口径统一用 `p0_production_validation 34`；`02eb9e3` **已推送**，不得 amend（见 §4）。

**Nit-2 — 相邻历史表仍缺快照标注**
- 位置：`MASTER_TASKS.md:1298-1305`（§7.10.1 Batch-1 子项表，仍写 `🔧 待独立复审`）、`MASTER_TASKS.md:235,237-240`（§7 分类整改表）、`MASTER_TASKS.md:918-924`（A1–A8 表）、`BUG_TRACKER.md:375-376,379-380`（§四 Round-05 同批兄弟行）
- 事实：§二-G 已于 2026-10-14 把 Round 05 的 9 项统一升 `VERIFIED`，这些相邻表仍保留终审前口径。
- 最小修正：在这些表上方各加一行快照勘误横幅（指向 §7.9.1 / `BUG_TRACKER.md` §二-L §9）。

**Nit-3 — 措辞精度**
- 位置：`MASTER_TASKS.md:980`、`:2291`
- 错误文本：`:980` `MT-P3-RV-001..003 任务级已 ✅ VERIFIED`（限定语在后半句）；`:2291` `13/13 段全 MISSING FILE`（实为 13 个代码段 + 末尾 1 个空 `## Gate / Test Log` 段）且废件归档授权应归于本任务 Goal 第 7 项而非 §7.15.10。
- 最小修正：`:980` 补 `（仅限已修复子项）`；`:2291` 补「代码段」与空 Gate Log 段说明，并更正归档授权来源。

## 3. 未复核项（`UNVERIFIED-BY-REVIEWER`）

1. **2027-01-01 门禁动态运行结果与宿主工具链版本**（`MASTER_TASKS.md:2285-2290`）：按复审指令**未**重跑 `cargo test` / `cargo check` / `pytest`，也未探测 `Python 3.13.14` / `rustc 1.97.1` / `cargo 1.97.1` / `protoc v25.1` / 本机 PostgreSQL `127.0.0.1:5432`。运行期数字（`704/0/1`、`581/74/1`、14 warnings、`173 passed`、`1 passed`）在本报告中标记为未由复审人复核；Rust 数字与 WorkBuddy 归档的 2026-12-27（代码同构的 `ad29436`）运行一致。
2. **`02eb9e3` 之后 push 的执行者**：`git reflog --date=iso origin/feature/trading-database` 显示 `origin/feature/trading-database` 在提交后 96 秒由 `ad29436` 推进到 `02eb9e3`，但 reflog 不记录执行者是 Human 监督者还是自动化会话。

## 4. 流程红线检查

- **越权 `VERIFIED`/`CLOSED` 检查**：**PASS** —— 实施者**未**授予任何新的 `VERIFIED` 或 `CLOSED`；每个新增 `VERIFIED` 字样都是传播 `BUG_TRACKER.md` 中已存在的非实施者判定（parent `d279114` 即已记录），`DOC-ALIGN-002` 自身停在 🔧 FIXED。
- **`LIVE = NO-GO` 检查**：**PASS** —— `BUG_TRACKER.md`、`MASTER_TASKS.md`、`DECISIONS.md` 中的 🔴 `LIVE = NO-GO` 全程未改。
- **提交历史纪律警告（`AGENTS.md`）**：`02eb9e3` **已推送**至 `origin/feature/trading-database`，**不得** `git commit --amend` / `rebase`；任何修正必须以**叠加提交**落地。
- **推送状态注记**：`MASTER_TASKS.md:2280`（§7.15.11 Forbidden）写「不得 push」，而 `02eb9e3` 的 commit message 写 `Not pushed`，但该提交随后被 push —— 文档与事实不符，须以叠加提交更正。

## 5. 最终建议

**APPROVE WITH COMMENTS**
复审人：**Oracle（Gemini 4 Argon）**，**非实施者**复审人，日期 **2027-01-01**，复审提交 `02eb9e3202ee8e319c5da9f73f62537c4df906ac`。
