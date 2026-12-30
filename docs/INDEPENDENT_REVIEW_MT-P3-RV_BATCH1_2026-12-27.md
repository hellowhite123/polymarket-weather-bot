# 独立复审报告 — Round-07b Batch-1（`MT-P3-RV-001` … `MT-P3-RV-004`）

> - **复审日期**：2026-12-27（2026-12-30 归档落盘）
> - **主复审人（正式判定）**：WorkBuddy (senior-developer)（**非实施者**）
> - **交叉复核旁证**：Gemini（non-implementer, draft from bundle）——代码层结论与主复审人一致（4 × `APPROVE WITH COMMENTS`），但其草稿因 bundle 证据缺口判 `May be marked VERIFIED: NO`；相关缺口已由 WorkBuddy 实测闭合（见 §6 对照）。
> - **复审依据**：`docs/REVIEW_PACKET_MT-P3-RV_BATCH1_2026-12-27.md`（§5 模板）；状态机约束：实施者自证（10-30 报告）与 11-07 静态审查不作为 `VERIFIED` 依据；`MT-P3-04` 的既有 APPROVE **未**被当作 `RV-004` 的复审。
> - **行号口径**：下文所有 `.rs:行号` 基于 HEAD `ad29436`（与复审包基准 `1bcfe55` 的 Rust 代码完全一致）；对 `BUG_TRACKER.md` / `MASTER_TASKS.md` 的引用以「ID + 章节号」为准（复审期间 OpenCode 并行执行 `DOC-ALIGN-001` 文档对齐，推移了 `.md` 行号，但未改动任何 Finding 状态）。
> - **状态说明**：截至 2026-12-30 归档时，`BUG_TRACKER.md` 尚未回填本复审结论（RV-001~004 仍登记为「待独立复审」）。回填需 Human 批准并避开在途未提交改动。

---

## 0. 复审人填写栏与快照核验

- **主复审人身份**：WorkBuddy (senior-developer)（non-implementer）· 日期：2026-12-27 · 是否非实施者：**YES**
- **复审 commit**：`ad29436`（`feature/trading-database` HEAD，与 `origin/feature/trading-database` 同步）
- **与包基准 `1bcfe55` 的关系**：
  - `git rev-parse --short 1bcfe55` → `1bcfe55`（存在）；`a692590`（Batch-1 首次入库，2026-11-26）存在。
  - `git diff --stat 1bcfe55..HEAD`（`ad29436`）仅含 5 个 `.md`（`AGENTS.md`、`BUG_TRACKER.md`、`MASTER_TASKS.md`、`docs/PHASE3_ROUND11_VERIFIED4_REVIEW_2026-12-08.md`、本复审包自身），**Rust 代码零改动**。
  - 区间间 `9921637`（文档裁决）与 `ad29436`（文档批注）均为纯文档提交。

---

## 1. 结论汇总（TL;DR）

| 条目 | 子项范围 | Verdict（WorkBuddy） | 可标 VERIFIED | OPEN 子项 |
|---|---|---|---|---|
| `MT-P3-RV-001` | `SR-001`、`SVC-02` | `APPROVE WITH COMMENTS` | **YES**（限上述子项及对应任务行） | `SR-003`、`SR-002` 保持 OPEN |
| `MT-P3-RV-002` | `FR-001`、`FR-003`、`FR-004` | `APPROVE WITH COMMENTS` | **YES**（限上述子项；报告 §7.2 表述勘误） | `SR-003`、`SR-002` 保持 OPEN |
| `MT-P3-RV-003` | `FR-002`、`FR-008` | `APPROVE WITH COMMENTS` | **YES**（限上述子项） | `FR-007` 保持 OPEN |
| `MT-P3-RV-004` | `SRV-001`（`SRV-002` 排除关闭） | `APPROVE WITH COMMENTS` | **任务级整体 NO**；**`SRV-001` 单独 YES** | `SRV-002` 保持 OPEN |

**4 个 OPEN 子项**：`SR-003`、`SR-002`、`FR-007`、`SRV-002` 经核对 `BUG_TRACKER.md` 文件级明细表，**全部维持 OPEN 不变**，本次不关闭任何一个。

---

## 2. 门禁实测证据（非实施者亲自运行，真实 PG）

### 2.1 工具链与运行环境

- `cargo 1.97.1` / `rustc 1.97.1`，`PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe`
- Target：`x86_64-pc-windows-msvc`
- **PG 环境**：独立一次性 PostgreSQL **16.16** 集群（`C:\Program Files\PostgreSQL\16\bin\initdb --auth=trust --encoding=UTF8 --locale=C`），监听 `127.0.0.1:55434`。
  - DSN：`postgresql://postgres@127.0.0.1:55434/postgres`（URL 格式，避免 `?options=` 拼接 helper 在 libpq 关键字格式下的已知兼容问题）。
  - 本机既有 `5432` 实例**全程未触碰**；复审结束后临时 PG 已 `pg_ctl stop -m fast` 停止，端口 55434 监听数为 0。
- **源码运行目录**：因工作区 22 个核心 `.rs` 文件存在 DACL 拒读（见 §8.1），使用 `git show HEAD:...` 做行级审查，并用 `git archive HEAD polymarket-rust db proto` 导出干净源码树至 `%TEMP%\rv_batch1_gate\src` 编译运行（共用原 `CARGO_TARGET_DIR` 复用依赖缓存）。**未修改仓库工作区任何代码文件或 ACL**。
  - 注：临时目录 `%TEMP%\rv_batch1_gate` 在系统重启或清理后可能不存在；本报告已内嵌全部关键计数与结论，可独立作为证据快照。

### 2.2 全量门禁（含真实 PG）

命令：

```bash
TRADING_DATABASE_URL="postgresql://postgres@127.0.0.1:55434/postgres" \
PROTOC="C:/Users/32389/tools/protoc/bin/protoc.exe" \
cargo test --target x86_64-pc-windows-msvc
```

- **结果**：**exit code = 0**；`PG env used = YES`；`SKIP: TRADING_DATABASE_URL` 出现次数 = **0**。
- **计数**：**704 passed / 0 failed / 1 ignored**
  - `src/lib.rs` unittests：**655 passed / 0 failed / 1 ignored**
  - `src/bin/init_wallet.rs`：0 passed / 0 failed
  - `src/bin/server.rs` unittests：**14 passed / 0 failed**
  - `tests/p0_production_validation.rs`：**34 passed / 0 failed**
  - Doctests：**1 passed / 0 failed**
- **复现情况**：真实 PG 下有效全量共通过 **2 次**，关键用例逐条确认 `... ok`：
  - `fast::settlement_repo::tests::test_ambiguous_commit_is_recoverable_by_query ... ok`
  - `fast::settlement_repo::tests::test_commit_failure_before_commit_is_definite_not_ambiguous ... ok`
  - `grpc::service::tests::test_batch1_memory_commit_failure_halts_and_returns_error ... ok`
  - `grpc::service::tests::test_batch1_pending_without_pending_fills_is_not_success_noop ... ok`

### 2.3 无 PG 门禁（验证 RUST-SKIP-001 禁止静默 skip）

命令：`unset TRADING_DATABASE_URL` 后执行 `cargo test --target x86_64-pc-windows-msvc`。

- **结果**：**exit code = 101**；lib **581 passed / 74 failed / 1 ignored**（cargo 遇 lib 失败 fail-fast 停止后续 target）。
- **74 个失败全部为显式 panic**：73 条 `PG 环境缺失：TRADING_DATABASE_URL 未设置（PG 测试必须显式失败，禁止静默 skip）` + 1 条 `PG 环境缺失：TRADING_DATABASE_URL 未设置（T-21 禁止静默 skip）: NotPresent`，**0 静默 skip、0 假阳性通过**。精确复现 `AGENTS.md` 记载基线（74 failed / lib 581 passed）。

### 2.4 定向测试（16 个 filter，串行执行避免 PG schema 并发冲突，PG env 全程开启）

全部 **exit code = 0**、`failed = 0` 且非空命中：

| Filter | 非零命中目标计数（passed/failed） |
|---|---|
| `ambiguous_commit` | lib: 1/0 |
| `commit_failure_before_commit` | lib: 1/0 |
| `batch1_memory_commit` | lib: 1/0 |
| `batch1_pending` | lib: 1/0 |
| `mt_p3_03` | lib: 6/0 |
| `fill_records::tests::test_record` | lib: 8/0 |
| `test_rebuild_from_wal_facts` | lib: 1/0 |
| `batch1_empty_trade` | lib: 1/0 |
| `batch1_duplicate` | lib: 1/0 |
| `batch1_conflicting` | lib: 1/0 |
| `preview_` | lib: 4/0 |
| `test_preview_commit_rejects` | lib: 2/0 |
| `test_preview_digest_is_order_independent` | lib: 1/0 |
| `startup_gate` | lib: 41/0 |
| `t21_` | lib: 1/0；server bin: 5/0 |
| `t22_` | lib: 13/0 |

### 2.5 环境异常与排除留痕（诚实披露）

首轮全量曾出现 `75 failed / 580 passed`。排查结论为**测试环境故障而非代码缺陷**：跨 Bash 命令用 `pg_ctl start` 守护化启动的临时 PG，在测试二进制启动前（启动后约 60 秒）后端子进程以 exit code 5 退出并触发 postmaster 关闭，导致全部 PG 用例报 `ConnectionRefused (10061)` 或其连锁 panic。随后改为**在同一个 Bash 任务进程内启动 `postgres` 并紧接执行 `cargo test`、结束后 `pg_ctl stop`**，随后 2 次全量均 `704/0/1` 全绿。

---

## 3. 正式 Verdict（每条一份，可直接回填/归档）

```text
Item: MT-P3-RV-001
Verdict: APPROVE WITH COMMENTS
Reviewer: WorkBuddy (senior-developer) (non-implementer)   Date: 2026-12-27
Commits reviewed: ad29436 (HEAD; 1bcfe55..ad29436 Rust code zero diff); original delivery a692590, subsequent changes in f5dc141/144bc79/419ddde/f13ce2c noted
Gate: TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/postgres (isolated PG 16.16 cluster, trust, temp data dir; port 5432 untouched) PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe cargo test --target x86_64-pc-windows-msvc -> exit 0; total 704 passed / 0 failed / 1 ignored (lib 655 + server 14 + integration 34 + doctest 1); PG env used: YES; SKIP count = 0. Unset TRADING_DATABASE_URL run -> exit 101, lib 581 passed / 74 failed / 1 ignored, all 74 failures explicit missing-DSN panic (0 silent skip). Targeted (all exit 0, PG on): ambiguous_commit 1/0/0; commit_failure_before_commit 1/0/0; batch1_memory_commit 1/0/0; batch1_pending 1/0/0; mt_p3_03 6/0/0
Invariants verified:
  1. Any COMMIT-phase failure -> Ambiguous, never deterministic Db (settlement_repo.rs:1852-1876 commit maps tx.commit() Err to Ambiguous; AmbiguousOnce only fires after successful commit).
  2. Pre-COMMIT failures stay Db/Invalid/Conflict and roll back via Transaction drop (settlement_repo.rs:275-584 ?-returns before commit(); proven by test_commit_failure_before_commit_is_definite_not_ambiguous :2780-2808 asserting Db + query_state==Missing on live PG).
  3. Ambiguous -> query_state(account_id, settlement_id) (settlement_repo.rs:588-623; service.rs:1265-1314): only Accounted proceeds to memory commit + AlreadyApplied; query Err -> halt_persisted + SettlementError::Uncertain (:1308-1312).
  4. Accounted paths (both AlreadyApplied :1256-1264 and Ambiguous-Accounted :1267-1274) use commit_memory_or_halt -> LedgerCommit + halt_persisted on failure (service.rs:958-973).
  5. No double accounting / no duplicate report_pnl: report_settlement_pnl called ONLY in Ok(Applied) arm (service.rs:1248), never in AlreadyApplied or Ambiguous-Accounted arms; DB-side accounting_effects / pnl_records idempotency and link checks (settlement_repo.rs:399-465, 518-578).
  6. In Ambiguous branch Pending/Retryable/Failed/Missing all return Err + Halt, never success (service.rs:1276-1307); settle_without_pending_fills rejects Pending/Retryable/Failed/query-Err with Halt+Err (service.rs:996-1023).
Residual / not verified:
  - Without pending fills (preview and preview_settled both empty) returns Ok(noop()) (settled_count=0, pnl_delta=0, already_applied=false, no report_pnl) when DB status is Missing (service.rs:995). This is empty-trigger convergence, NOT in the Ambiguous branch, and does not violate SVC-02, but is noted against the literal wording of invariant 6.
  - db_pnl.parse().unwrap_or(expected.total_pnl) (service.rs:1272; same pattern settlement_repo.rs:460-463) silently falls back to memory pnl on unexpected NUMERIC parse error; recommend explicit error in a future cleanup (non-blocking: memory commit still uses ledger-computed pnl).
  - Real process kill -9 / crash-restart recovery and the full Ambiguous->Accounted->memory-commit-failure chain on live PG are not covered by tests (Ambiguous is simulated via CommitPolicy::AmbiguousOnce); no Python side exists.
May be marked VERIFIED: YES — applies to SR-001 / SVC-02 (and task-level MT-P3-RV-001 row) only; does NOT close file-level OPEN items SR-003 / SR-002 and does NOT imply LIVE/§7.4 readiness.
Sub-item status confirmed: SR-003 (OPEN, partial unique index WHERE trade_id <> '' still present in db/migrations/0001_init.up.sql), SR-002 (OPEN in BUG_TRACKER; see SR-002 note under RV-002), FR-007 (OPEN), SRV-002 (OPEN) — all unchanged.

Item: MT-P3-RV-002
Verdict: APPROVE WITH COMMENTS
Reviewer: WorkBuddy (senior-developer) (non-implementer)   Date: 2026-12-27
Commits reviewed: ad29436 (HEAD; 1bcfe55..ad29436 Rust code zero diff); original a692590 + subsequent 7cb1bf4 (NEX-003 pending/confirmed/failed tracks, record_confirmed_locked) verified at HEAD
Gate: TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/postgres PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe cargo test --target x86_64-pc-windows-msvc -> exit 0; total 704/0/1; PG env used: YES (plus unset-DSN run exit 101 with 74 explicit panic, 0 silent skip). Targeted (all exit 0, PG on): fill_records::tests::test_record 8/0/0; test_rebuild_from_wal_facts 1/0/0; batch1_empty_trade 1/0/0; batch1_duplicate 1/0/0; batch1_conflicting 1/0/0
Invariants verified:
  1. Empty/whitespace trade_id rejected with RecordError::EmptyTradeId, never falls back to order_id (fill_records.rs:1203-1206 via :721); service on_market_trade gate halts fail-closed and returns FailedClosed (service.rs:1613-1618, :1432-1435).
  2. Same trade_id + identical facts -> Duplicate before any order accumulation (fill_records.rs:1253-1256 returns before :1279-1288).
  3. Same trade_id + differing facts -> Conflict, original fill untouched (fill_records.rs:1257-1261, fact_mismatches :1294-1330 using to_bits for floats and comparing client_order_id/direction/fee_rate_bps; also failed_trades check :726-731 and order token/side check :1264-1278).
  4. Single write lock held across checks and mutations of fills / orders / seen_trade_ids (LedgerInner in one RwLock :398-411; lock acquired at :723 and held to end of record_confirmed_checked); ALL fallible checks precede mutations in record_confirmed_locked (:1253-1278 before :1279-1288) so Err leaves zero partial state; pending removal also inside same lock and only on Ok (:741-744).
  5. rebuild_from_wal_facts calls single atomic self.record(rec) per fact (fill_records.rs:561-575); no claim-then-record window. (Per-fact atomic, not batch-transactional — an Err on fact k leaves facts 1..k-1 applied, safe because replay is idempotent.)
  6. filled_at discrepancy adjudicated: code DOES compare filled_at — known_trade_matches calls fact_mismatches(..., true) (:552) and :1326-1328 pushes "filled_at". Report 2026-10-30 §7.2 claiming it ignores filled_at is INACCURATE (documentation error, not code defect): matching record's field set avoids precheck-pass/final-conflict divergence (:541-542), and service reuses existing_filled_at when exchange timestamp==0 (service.rs:1621-1622; test_batch_a_duplicate_without_exchange_time_reuses_filled_at :6361 and test_record_conflicts_on_filled_at both PASS at HEAD). known_trade_matches precheck is used in apply_recovery (service.rs:2220-2231).
Residual / not verified:
  - SR-003 DB-side gap confirmed open in code: db/migrations/0001_init.up.sql partial unique index still filters WHERE trade_id <> ''.
  - SR-002: status in BUG_TRACKER remains OPEN (not re-verified item-by-item, not closed), but its literal text "num(f64) fixed 6-decimal" no longer matches settlement_repo.rs:1878-1906 — fixed num_* helpers have been replaced by field-specific num_price/num_size/num_fee/num_outcome/num_pnl using quantize with per-field scales; remaining precision/scale policy belongs to RV-007 / FR-006/FR-007. Human may want to re-scope SR-002 wording before verifying it.
  - Mid-replay process crash not tested end-to-end.
May be marked VERIFIED: YES — applies to FR-001 / FR-003 / FR-004 (and RV-002's fixed-scope row) only, with explicit note correcting the §7.2 report claim; does NOT close SR-003 / SR-002.
Sub-item status confirmed: SR-003 unchanged (OPEN), SR-002 unchanged (OPEN per registry), FR-007 unchanged (OPEN), SRV-002 unchanged (OPEN).

Item: MT-P3-RV-003
Verdict: APPROVE WITH COMMENTS
Reviewer: WorkBuddy (senior-developer) (non-implementer)   Date: 2026-12-27
Commits reviewed: ad29436 (HEAD; 1bcfe55..ad29436 Rust code zero diff); commit_settlement / preview_settlement / digest interval unchanged since a692590; service.rs callers at HEAD verified
Gate: TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/postgres PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe cargo test --target x86_64-pc-windows-msvc -> exit 0; total 704/0/1; PG env used: YES. Targeted (all exit 0, PG on): preview_ 4/0/0; test_preview_commit_rejects 2/0/0; test_preview_digest_is_order_independent 1/0/0; batch1_memory_commit 1/0/0
Invariants verified:
  1. Preview is read-only: preview_settlement / preview_settled take inner.read() and only build a vector (fill_records.rs:914-930, :1355-1384), never mutate fill status.
  2. Deterministic ordering & bitwise total: fills sorted by trade_id ascending (:1374), total_pnl summed in that order via fold (:1375); order-independent across insertion permutations (test_preview_digest_is_order_independent PASS).
  3. Commit recomputes current snapshot and rejects mismatch (commit_settlement :1092-1104): checks preview self-consistency (preview.digest == settlement_digest(&preview.fills) AND preview.total_pnl.to_bits() == expected_total.to_bits()) AND actual.digest == expected_digest AND actual.fills.len() == preview.fills.len(); build_settlement_preview Err also mapped to PreviewMismatch. Same-count + same-PnL different-set rejected (test_preview_commit_rejects_same_count_and_pnl_but_different_set PASS).
  4. Rejection causes no state mutation: all reachable rejection paths return before the mutation loop (:1106-1120); the defensive get_mut check inside the loop (:1108-1110) cannot miss under the write lock because actual.fills was just derived from inner.fills in the same critical section (also asserted by test_batch1_memory_commit_failure_halts_and_returns_error :6308-6311).
  5. Concurrent fill after Preview -> Commit rejected (test_preview_commit_rejects_after_concurrent_fill PASS; service.rs:1139-1247 builds expected preview then commit_memory_or_halt, halting on mismatch).
  6. No epsilon: float comparisons use to_bits() (:1099, :1305-1315); canonical digest quantizes to field scales via length-prefixed v2 encoding (fill_set_digest, fill_identity.rs:127-139).
Residual / not verified:
  - Invariant 3 wording mentions "order mismatch -> reject": settlement_digest delegates to fill_set_digest which sorts internally (fill_identity.rs:128), so digest is set-order-insensitive rather than order-sensitive. Non-blocking because commit_settlement writes back and returns actual.fills / actual.total_pnl recomputed from current ledger (sorted by trade_id), never trusting reordered caller-supplied preview.fills order for state changes.
  - FR-007 remains OPEN: validate_fill_record (fill_records.rs:1203-1244) checks side, finite/sign on size/prices/fee and filled_at!=0, but lacks unified upper-bound/range policy (e.g. outcome/price bounds) required by FR-007. Real concurrent DB COMMIT interleaving is not simulated (CommitPolicy::AmbiguousOnce only).
May be marked VERIFIED: YES — applies to FR-002 / FR-008 only; does NOT close FR-007.
Sub-item status confirmed: FR-007 unchanged (OPEN); SR-003, SR-002, SRV-002 unchanged (OPEN).

Item: MT-P3-RV-004
Verdict: APPROVE WITH COMMENTS
Reviewer: WorkBuddy (senior-developer) (non-implementer)   Date: 2026-12-27
Commits reviewed: ad29436 (HEAD; 1bcfe55..ad29436 Rust code zero diff); gate a692590, recovery chain b631f1c/d6c84b3/97a964d (MT-P3-04) and later 8e640ad/9d9126d/4e98a0a/02c5305/43bfce2/7cb1bf4/d5e4b12/c23383e; MT-P3-04's prior APPROVE was NOT treated as review of RV-004
Gate: TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55434/postgres PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe cargo test --target x86_64-pc-windows-msvc -> exit 0; total 704/0/1; PG env used: YES (plus unset-DSN run exit 101 with 74 explicit panic, 0 silent skip). Targeted (all exit 0, PG on): startup_gate 41/0/0 (lib); t21_ 1/0/0 (lib) + 5/0/0 (server bin); t22_ 13/0/0 (lib)
Invariants verified:
  1. TRADING_ENV unset/empty -> Production (startup_gate.rs:59-62); invalid value -> StartupError::InvalidEnvironment (:67) propagated by bin/server.rs:223 via `?`.
  2. Production missing DB URL / repo init failure / gate state unreadable / persisted Halt never READY: evaluate_early_startup (startup_gate.rs:183-201) rejects missing db/repo/gate_state -> bin/server.rs:472-476 halt + return Err; persisted Halt loaded and set via trading_gate.halt (bin/server.rs:388-396); evaluate_startup (startup_gate.rs:216-248) blocks on missing db/repo/unreadable gate_state, validate_step_set blockers, halted flag (:235-237), and non-Ok step status -> bin/server.rs:777-780 halt + return Err.
  3. No silent fallback to in-memory settlement in Production: bin/server.rs:417-419 logs error and SettlementRepo stays None -> Early Gate MissingDatabaseUrl fails and process returns Err before serving. gRPC serve (bin/server.rs:1083) runs ONLY after both Early Gate and Recovery Gate succeed.
  4. All 5 REQUIRED_STEPS (startup_gate.rs:40-46: fill_wal_replay, fill_projection_recovery, runtime_pnl_recovery, settlement_recovery, state_sync) must be Ok: validate_step_set (:250-282) rejects unknown and duplicate steps with InvalidSteps and turns missing steps into blockers; StepStatus::Failed / Unavailable both become blockers (:86-91); recovery_steps (:290-321) and run_startup_recovery_with_lifecycle (:452-500) wire real WAL/projection/runtime_pnl/settlement checks with fail-closed Failed on missing repo/WAL; bin/server.rs:718-776 feeds live results into evaluate_startup.
  5. Paper / test are not forced: evaluate_early_startup and evaluate_startup return Ok(()) early for non-production (:184-186, :217-219); bin/server.rs:762-768 logs warnings only.
  6. Bypass check (invariant 6): NO production path bypasses Halt found. Non-test set_state callers across src are only bin/server.rs:238 (Initializing, before gate evaluation) and trading_gate.rs:97/99 inside reconcile_complete. reconcile_complete explicitly returns early when state==Halted (trading_gate.rs:92-95; test test_reconcile_complete_does_not_override_halted PASS). Background 30s reconcile (bin/server.rs:864, :962) only calls tg.reconcile_complete, so Halt latch is never overwritten by background reconciliation. Startup persisted-Halt path (bin/server.rs:393 -> state==Halted at :774 -> evaluate_startup RecoveryIncomplete at :235-236 -> halt + Err at :779-780) holds. (pg_test_support.rs:9-21 dsn() panic path verified both by source read and by the unset-DSN full run: 74 explicit panics, exit 101.)
Residual / not verified:
  - Public TradingGate::set_state (trading_gate.rs:30-46) itself has NO Halt-latch guard (even clears reason and allows Halted->Ready, as test_set_state_clears_reason_unless_halted :162-168 demonstrates). Safe today only because no non-test caller invokes set_state(Ready). Defense-in-depth hardening (guard set_state or restrict visibility) is recommended as a future non-blocking task.
  - Ordering/log nit in bin/server.rs: :700 reconcile_complete(pos_ok, ord_ok) runs BEFORE Recovery Gate (:777); if pos/ord in sync and not Halted it briefly sets state=Ready and logs "TradingGate -> READY" (:709) before Recovery Gate runs. External clients cannot connect during this window (serve at :1083), and any Recovery Gate failure halts and returns Err, so fail-closed outcome is preserved; log wording is misleading.
  - BUG_TRACKER.md SRV-002 text still says "恢复链未实现（依赖 MT-P3-04）" / "恢复链本体未实现", which LAGS behind HEAD: run_startup_recovery_with_lifecycle is implemented and wired (startup_gate.rs:441-500; bin/server.rs:718-781) and MT-P3-04 is already FIXED/APPROVED. Whether SRV-002's residual scope is now empty requires a separate item-by-item verification (out of scope here).
  - Real process startup under live PG outage was verified via unit-level inputs / unavailable-port tests, not an end-to-end process spawn test; MT-P3-04's APPROVE was not counted as RV-004 review.
May be marked VERIFIED: NO for task-level MT-P3-RV-004 as a whole — SRV-001 gate invariants pass and SRV-001 individually meets VERIFIED criteria, but RV-004's mapped scope also includes SRV-002 which remains OPEN in BUG_TRACKER with stale rationale text; task-level promotion should wait for Human ruling on SRV-002's residual scope (or explicit split to SRV-001 only). SRV-001 alone: YES.
Sub-item status confirmed: SRV-002 unchanged (OPEN); SR-003, SR-002, FR-007 also unchanged (OPEN).
```

---

## 4. 不在本次复审范围项的遵守情况

- `P0-RISK-004`、`N1-4`、`P1-PIPELINE-001`、`P0-03[R10]`：未重做、未改动状态。
- 4 个仍 OPEN 子项（`SR-003`、`SR-002`、`FR-007`、`SRV-002`）：仅确认仍 OPEN，未做任何关闭。

## 5. 回填 `BUG_TRACKER.md` 的执行建议（供 Human 决定）

> 前提：OpenCode 并行执行的 `DOC-ALIGN-001`（`AGENTS.md` / `BUG_TRACKER.md` / `MASTER_TASKS.md` 三个文件存在未提交改动）截至 2026-12-30 仍未提交。**须待其提交或明确处置后再回填**，避免覆盖或混杂在途修改；定位一律用「ID + 章节号」，不用旧行号。

1. **可直接落 `VERIFIED` 的最小无争议集合**（依据本报告 WorkBuddy verdict + Gemini 代码层一致结论）：
   - 子项：`SR-001`、`SVC-02`、`FR-001`、`FR-003`、`FR-004`、`FR-002`、`FR-008`
   - 任务行：`MT-P3-RV-001`、`MT-P3-RV-002`、`MT-P3-RV-003`（备注注明「仅限本行已修复子项，不含 `SR-003`/`SR-002`/`FR-007` 等 OPEN 子项；门禁证据见 `docs/INDEPENDENT_REVIEW_MT-P3-RV_BATCH1_2026-12-27.md`」）
2. **`MT-P3-RV-004`**：建议仅给 `SRV-001` 落 `VERIFIED`；任务级整体**暂不标**，待 Human 裁定 `SRV-002` 残余范围口径。若要关闭 `SRV-002`，需另做一次明确的逐项验证。
3. **文档勘误注记（不改只读历史报告原文）**：
   - 在 `BUG_TRACKER.md` §二-K 相关位置确认 10-30 报告 §7.2「忽略 `filled_at`」为报告描述错误、以代码为准。
   - `SR-002` 备注其字面 `num(f64)` 代码形态已不存在（已改为字段级 `quantize` scale），后续在 `RV-007` 按字段精度策略重新验证。
4. 本次复审与回填均**不等于解除 LIVE = NO-GO**，也不替代 `MASTER_TASKS.md` §7.4 的 6 条实盘门禁。

## 6. 与 Gemini 草稿的对照（交叉验证）

| 维度 | Gemini 草稿 | 本报告（WorkBuddy） | 合并结论 |
|---|---|---|---|
| 代码层 Verdict | 4 × `APPROVE WITH COMMENTS` | 4 × `APPROVE WITH COMMENTS` | **一致** |
| `filled_at` 矛盾 | 认定代码比较 `filled_at`，与报告 §7.2 冲突 | 同左，并补证 `existing_filled_at` 回退测试通过、证明代码行为正确 | **一致**，属报告描述错误 |
| OPEN 子项 | 4 项全部 unchanged | 4 项全部 unchanged（附 `SR-003` 索引 SQL、`SR-002` 代码形态佐证） | **一致** |
| 可标 VERIFIED | 4 条均 `NO`（缺 HEAD 确认、缺当前 704 门禁、缺 PG/无PG 实测、缺部分代码切片） | 门禁与切片证据已全部实测补齐；`RV-001/002/003` 限定子项 YES，`RV-004` 任务级 NO / `SRV-001` YES | Gemini 的 `NO` 属**证据门槛型**而非代码拒绝型；正式 VERIFIED 依据以本报告 WorkBuddy verdict 为准，Gemini 作代码交叉旁证。**不得直接把 Gemini 署名行篡改为 VERIFIED**。 |

## 7. 残余风险清单（未验证项，明确保留）

1. 真实进程 `kill -9` / 崩溃重启下的结算恢复端到端测试（当前 Ambiguous 由 `CommitPolicy::AmbiguousOnce` 注入模拟）。
2. `Ambiguous -> Accounted -> 内存提交失败` 完整链路在真实 PG 上的端到端测试。
3. 真实并发 DB COMMIT 交错测试、重放中途进程崩溃测试。
4. `TradingGate::set_state` 公开 API 无 Halt 闩锁保护（当前靠「无生产调用 `set_state(Ready)`」约束保证，建议后续加防御性守卫）。
5. `db_pnl.parse().unwrap_or(expected.total_pnl)`（`service.rs:1272`、`settlement_repo.rs:460-463`）解析失败静默回退（低风险，建议后续改显式报错）。

## 8. 环境留痕

### 8.1 工作区 `.rs` DACL 拒读问题（后续工程注意）

复审时发现 `polymarket-rust/polymarket-rust` 下 **22 个 `.rs`**（含 `settlement_repo.rs`、`service.rs`、`fill_records.rs`、`startup_gate.rs`、`bin/server.rs`、`risk_engine.rs`、`condition_resolution.rs` 及 `tests/`、`examples/` 部分文件）当前用户无法读取（`Read`/`Get-Content`/`head` 均拒绝访问，`icacls` 查看 ACL 亦被拒）。本次复审未修改 ACL，改用 `git archive` 干净副本完成编译测试。

如需恢复原工作区直接运行 `cargo test`，需由 Human **手动以管理员 PowerShell** 执行（仅处理源码目录，避开 29.5GB 的 `target`）：

```powershell
$crate = "D:\WorkBuddyData\AI Weather\polymarket-rust\polymarket-rust"
foreach ($d in "src", "tests", "examples") {
  takeown /f "$crate\$d" /r /d y
  icacls "$crate\$d" /reset /T /C
}
```

### 8.2 原始日志位置（临时目录，重启清理后可能失效）

`C:\Users\32389\AppData\Local\Temp\rv_batch1_gate\logs\`：`full_test_704_pg.log`（正式有 PG 全量）、`full_test_no_pg.log`（正式无 PG panic 门禁）。首轮环境失败日志为 `full_test.log`（已作废）。关键测量值已完整内嵌于本文件 §2 与 §3。
