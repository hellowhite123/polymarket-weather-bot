# Phase 3 / Round 07 — OpenCode 整改指令（独立审计产出）

- **来源**：`PHASE3_ROUND07_FINDINGS.md`（WorkBuddy 独立审计，2026-11-26）
- **实施者**：OpenCode（唯一工程实施者）
- **总原则**：资金安全优先于开发进度；每项完成后仍需独立复审（非实施者判定 VERIFIED）；**不得自行关闭任何 Finding**。

---

## §0 下一轮最小整改顺序（ROI 排序）

1. **T-00（前置）**：用户修复 4 个文件 DACL + 全部整改 commit 入库（无代码改动）——**DACL 已修复、终验已完成（2026-11-26，对拍一致），剩余动作仅 commit**
2. **T-01（P0）**：R7-REV-001 并发测试 + 数据库级串行化
3. **T-02（P1）**：R7-REV-003 WAL 失败路径持久 Halt
4. **T-03（P1）**：R7-REV-004 轮转水位保护（或过渡期 fail-closed）
5. **T-04（P2，低成本）**：R7-REV-009 checksum 修复 + R7-REV-005 字符集校验
6. **T-05（P2）**：R7-REV-008 投影校验补字段 + R7-REV-010 多账户测试
7. **T-06（治理）**：R7-REV-011 部署开关强制化
8. **外部依赖项**（P0-02/P0-03/P1-02/P1-13）继续 BLOCKED 登记，不在本轮工程范围内

---

## T-00 前置：修复文件访问与版本控制（R7-REV-006）

- **动作**：不涉及代码。用户以管理员执行 takeown/icacls（命令见审计报告）；文件可读后 OpenCode 校验 4 个文件与 `PHASE3_ROUND07_COMPLETE_GIT_DIFF_2026-11-17.md` §2.4 归档一致（行数/关键字节），然后按 `PHASE3_STATUS_PACKET_2026-11-22.md` §8 的"可提交候选"清单 commit。
- **【进度 2026-11-26】**：takeown/icacls 已执行，4 文件恢复可读；**独立审计终验已完成，4 文件直读与归档对拍差异为零**（token 守卫/linked-count/effect_identity/REQUIRED_STEPS/Digest v2 全部吻合，另附带确认 `validate_request` 对 client_order_id/direction 的前置校验覆盖 `ensure_fill_settled` 的 unwrap）。T-00 剩余动作仅剩按 §8 清单 commit + `cargo check`。
- **禁止**：`git reset` / `git clean` / `git rebase` / `git add .` 盲加；不得把 commit 当作关闭任何 Finding。
- **验收**：`git status` 清零；`cargo check` 通过；审计方复读 4 文件确认与旁路审计结论一致。

## T-01 R7-REV-001：同 token 并发结算串行化 + 并发测试

- **修改文件**：`polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs`；（方案 A 需批准时）新增 `db/migrations/0004_*.up.sql/down.sql` + CHECKSUMS.txt
- **修改函数**：`SettlementRepo::commit_settlement`（token 守卫段）
- **方案（按裁决选一，均不改变交易语义）**：
  - 方案 A（推荐，数据库级）：`accounting_effects` 增过滤唯一索引 `CREATE UNIQUE INDEX uq_effects_account_token ON accounting_effects (account_id, token_id)`；守卫失败路径保持现 `Conflict` 语义；新 migration 需 Human 批准（Schema 变更）。
  - 方案 B（不动 Schema）：守卫前 `SELECT pg_advisory_xact_lock(hashtextextended($1 || ':' || $2, 0))`。
- **新增测试（Rust，真实 PG）**：`test_concurrent_different_settlement_ids_same_token_*` 两个变体：
  - 变体 1：双 sid 同 fill 集，`tokio::join!` 并发 → 断言恰一个 `Applied`、另一个 `Conflict`；`accounting_effects` 该 (account, token) 恰 1 行；无孤儿 `pnl_records`/`fills` 写入。
  - 变体 2：双 sid 不相交 fill 集 → 断言仍只有一个 ACCOUNTED（或不变量违例被显式拒绝——按所选方案的预期行为断言）。
- **禁止**：把"同 settlement_id 并发测试"充当本测试；不得降低断言；不得改 RiskConfig/交易语义/proto/aggregator。
- **验收**：并发测试通过 + 双事务最终 DB 状态断言 + clippy 无新增。

## T-02 R7-REV-003：WAL 失败路径持久 Halt

- **修改文件**：`polymarket-rust/polymarket-rust/src/grpc/service.rs`
- **修改函数**：`on_market_trade` 的 `Err(e)`（非 Conflict）分支（现 service.rs:1198-1208）
- **动作**：`self.trading_gate.halt(...)` 改为 `self.halt_persisted(...).await`（与 Conflict 分支一致）；保留"内存未入账"语义。
- **（需裁决项，单独提交）**：`halt_persisted` 返回 `MemoryOnly` 时是否主动退出进程。默认仅记录并维持内存 Halt，待 Human 裁决。
- **新增测试**：fsync 故障注入（`SyncPolicy::FailFsyncOnce`）→ 断言 `settlement_gate_state.halted=true`（真实 PG）；DB 不可达变体 → 断言 `HaltDurability::MemoryOnly` 且日志包含告警。
- **验收**：两变体测试通过；无行为回归（`test_wal_append_fsync_failure_and_disk_full_do_not_accept` 保持绿）。

## T-03 R7-REV-004：轮转保护未投影归档

- **修改文件**：`polymarket-rust/polymarket-rust/src/fast/fill_wal.rs`
- **修改函数**：`rotate_locked_if_needed`
- **动作（过渡期最小方案，不需要投影水位表）**：轮转前检测最旧归档槽（`.32`）是否将被覆盖——若存在且**无已证投影水位**（当前恒无）→ 返回 `WalAppendError::Io("归档饱和且未投影，拒绝轮转")`（fail-closed 停新单），**不覆盖**。
- **禁止**：删除/覆盖未投影 WAL；直接调 `cleanup_projected_archives` 绕过水位（该函数无生产水位来源）。
- **新增测试**：`max_archives` 设小（如 2-4）驱动饱和 → 断言 append 返回错误且所有归档完整；重启 replay 全集一致。
- **验收**：测试通过；`test_wal_rotation_and_safe_cleanup` 调整后仍绿。

## T-04 R7-REV-005 + R7-REV-009：编码与 checksum 低成本修复

- **T-04a（R7-REV-005）**：`settlement_repo.rs` `validate_request` 增加字符集校验：`account_id/settlement_id/token_id` 含 `|` 或控制字符 → `Invalid` 拒绝。新增碰撞测试：`("a|b","c")` vs `("a","b|c")` 必须一拒一过或编码可区分。
- **T-04b（R7-REV-009）**：重算 `0001_init.up.sql` SHA-256 并更新 `CHECKSUMS.txt`；`db/tests` 新增哈希对拍测试（读 CHECKSUMS.txt 逐文件比对）；migration INSERT 的占位 checksum 改为真实哈希需单独批准（涉及 0001 不可改规则——若判为不可改则在 CHECKSUMS.txt 层修复即可，并加注释说明）。
- **验收**：哈希测试 6/6 通过；字符集测试通过。

## T-05 R7-REV-008 + R7-REV-010：投影校验补齐 + 多账户测试

- **T-05a（R7-REV-008）**：`fill_projection.rs` 已存在 fill 的校验 SQL 补 4 字段（`limit_price`/`fee_rate_bps`/`direction`/`filled_at`，参照 `ensure_fill_settled` 的 `IS NOT DISTINCT FROM` 写法）；新增 4 个反例测试（同 trade_id 异各字段 → `ConflictingFill`）。
- **T-05b（R7-REV-010）**：新增双账户同 `client_order_id` 的 schema 测试，**先暴露当前行为**（预期：命中同一订单行/挂错归属）；修复（唯一键加 account_id 的 migration 0005）**需 Human 批准后另行实施**，本轮只登记。
- **验收**：T-05a 四变体测试通过；T-05b 暴露性测试按预期失败登记。

## T-06 R7-REV-011：MARKET_EVENTS_ENABLED 部署治理

- **修改文件**：`polymarket-rust/polymarket-rust/src/bin/server.rs`
- **动作**：production 且开关未开 → `tracing::error!` critical 级告警（内容说明后果：成交不入账）+ 在 Recovery Gate 的 `state_sync_detail` 中显式标注；或按裁决改为 production 强制开启。
- **新增测试**：production 环境变量组合下启动装配函数断言告警/拒绝。
- **验收**：测试通过；不改开关默认语义（除非 Human 裁决）。

---

## 全局禁止事项（重申）

1. 不得改变交易语义、RiskConfig 阈值含义、aggregator、gRPC contract。
2. 不得降低任何门禁/校验/错误等级来"让测试通过"；不得删除测试或削弱断言。
3. 不得把 Accepted 当 Filled、Partial 当 Fully Filled；Cancel 不得抹除成交事实。
4. 不得删除未完成投影的 WAL；不得用幂等掩盖不同事实冲突。
5. 不得自行把任何 Finding 从 FIXED_PENDING_REVIEW 升级为 VERIFIED——VERIFIED 只能由非实施者（独立审查方或 Human）基于三证据判定。
6. `VERIFIED → CLOSED` 必须具备 git diff、测试、调用链三重证据，且由非实施者验收。
7. 每完成一个 Task：`cargo fmt --check`（不新增 hunk）、`cargo clippy --all-targets`（不新增 warning）、`cargo test`（全绿，PG 测试不允许静默 SKIP——本次起 SKIP 视为失败处理并登记原因）、`python -m pytest -q`（涉及 Python 契约时）。

## 完成后流程

1. 输出实施报告（含命令、退出码、日志路径、无 SKIP 证明）；
2. 等待独立复审（WorkBuddy 或其他非实施方）；
3. 复审通过前，所有项维持 FIXED_PENDING_REVIEW；`LIVE = NO-GO` 不变。
