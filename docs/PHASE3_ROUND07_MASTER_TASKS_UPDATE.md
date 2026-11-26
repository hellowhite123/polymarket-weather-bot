# MASTER_TASKS 更新建议（Round 07 独立审计产出）

- **来源**：WorkBuddy 独立审计（2026-11-26），对应 `PHASE3_ROUND07_FINDINGS.md`
- **裁决人**：伯森先生（Human 监督者，总闸）
- **状态机**：TODO → IN_PROGRESS → FIXED_PENDING_REVIEW → VERIFIED（非实施者判定）→ CLOSED

---

## 一、新增待办（按优先级）

### M-R7-001【P0｜授权即实施】同 token 并发结算串行化与并发测试

- Status: TODO（建议入 §7.11.x）
- Goal: 消除 `(account_id, token_id)` 级 write-skew 窗口，并以真实并发测试证实
- Allowed: `src/fast/settlement_repo.rs`；（方案 A 时）`db/migrations/0004_*` + CHECKSUMS.txt + `db/tests/test_trading_schema.py`
- Forbidden: RiskConfig / proto / aggregator / 交易语义；`0001_init.up.sql`（不可改）
- Required Tests: `test_concurrent_different_settlement_ids_same_token_*` 两变体（详见 OPENCODE_REMEDIATION T-01）
- Acceptance: 恰一个 Applied、另一 Conflict；`accounting_effects` (account, token) ≤ 1；无孤儿 pnl_records；clippy 无新增

### M-R7-002【P0｜前置，无代码】DACL 修复 + 全量 commit

- Status: **DONE（2026-11-26，审计方验收）**
- Goal: ~~4 个 DACL 损坏文件恢复可读~~（已完成，终验对拍差异为零）；~~Round 06/07 全部整改入库~~（已完成，6 个分项 commit）
- Allowed: 无代码改动；仅 git add 分项提交
- Forbidden: `git reset/clean/rebase`、`git add .` 盲加、借 commit 关闭任何 Finding（未违反）
- Acceptance 验收记录：~~`git status` 清零~~ ✅；~~`cargo check` 通过~~ ✅（exit 0，2026-11-26）；~~独立审查方复读 4 文件~~ ✅（终验 §1b，对拍一致）
- Commit 链：baafa6e（迁移+测试）→ a692590（Rust 源码）→ 92d0cb5（台账）→ c47b593（Round 06/07 文档）→ 90bed15（历史批次）→ 9efbef1（独立审计交付）

### M-R7-003【P1】WAL append/fsync 失败 → 持久 Halt

- Status: TODO
- Allowed: `src/grpc/service.rs`
- Forbidden: 不得改变"内存未入账"语义
- Required Tests: fsync 注入 + 真实 PG 断言 `settlement_gate_state.halted`
- Acceptance: 见 OPENCODE_REMEDIATION T-02

### M-R7-004【P1】WAL 轮转饱和 fail-closed（过渡方案）

- Status: TODO
- Allowed: `src/fast/fill_wal.rs`
- Forbidden: 覆盖/删除未投影归档
- Required Tests: 饱和轮转拒绝 + 重启 replay 完整
- Acceptance: 见 OPENCODE_REMEDIATION T-03
- Note: 终态方案依赖 MT-P3-04（投影水位表）落地后重构

### M-R7-005【P2】effect_identity 字符集校验 + checksum 修复

- Status: TODO（两项合并，均为低成本）
- Allowed: `src/fast/settlement_repo.rs`、`db/migrations/CHECKSUMS.txt`、`db/tests/`
- Acceptance: 碰撞测试 + 哈希对拍 6/6（OPENCODE_REMEDIATION T-04）

### M-R7-006【P2】fill_projection 校验补 4 字段 + 多账户暴露测试

- Status: TODO
- Allowed: `src/fast/fill_projection.rs`、`db/tests/test_trading_schema.py`（新增测试）
- Forbidden: migration（唯一键改造留待 Human 批准后另立任务）
- Acceptance: OPENCODE_REMEDIATION T-05

### M-R7-007【P2｜治理】MARKET_EVENTS_ENABLED 部署强制化

- Status: TODO（或 Human 直接裁决 production 默认开启）
- Acceptance: OPENCODE_REMEDIATION T-06

## 二、既有任务状态更新建议

| 任务 | 建议更新 |
|---|---|
| MT-P3-01（FillWAL） | 维持；新增子项 M-R7-003/004 |
| MT-P3-02（FillProjection） | 维持未接线状态；M-R7-006 为前置小修 |
| MT-P3-03（Settlement D1） | 新增 M-R7-001 为 P0 子项 |
| MT-P3-04（投影水位/运行期恢复） | 维持 BLOCKED（外部依赖不变） |
| P0-02 / P0-03 / P1-02 / P1-13 | 全部维持 BLOCKED；解除条件不变（见 BUG_TRACKER_UPDATE） |

## 三、验收门禁新增条款（建议写入统一测试门禁）

1. PostgreSQL 相关测试：`TRADING_DATABASE_URL` 缺失时的 SKIP 一律视为 FAILED（登记原因），禁止静默缩水。
2. 并发测试必须使用独立连接/连接池 + 真实同步屏障（`tokio::join!` / `threading.Barrier`），单线程模拟不算。
3. 每轮报告必须附"SKIP 清单"，无 SKIP 才可声称全绿。
4. `cargo fmt --check` / clippy 基线以"不新增"为准（72 hunk / 21+19 warnings 历史债维持原状）。
5. pytest 在涉及 `db/tests` 改动时为强制项。

## 四、实盘 GO 前置条件（不变 + 新增）

原有 10 条全部保留，另加：
11. M-R7-001 完成并由独立审查 VERIFIED（同 token 并发串行化证实）；
12. M-R7-003/004 完成并 VERIFIED（WAL 失败与轮转的 fail-closed 证实）；
13. 4 个 DACL 文件终验完成（与旁路审计结论一致性确认）。
