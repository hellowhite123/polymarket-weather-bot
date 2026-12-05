# Phase 3 / Round 07 审计整改进度报告（2026-11-26）

- **分支 / HEAD**：`feature/trading-database` / `6c4370d`（整改前基线）
- **执行者**：OpenCode
- **状态**：`CHANGES_REQUESTED` 未变；`LIVE = NO-GO` 未变
- **本轮完成**：`T-02`（部分）、`T-03`、`T-05`、`T-06`；`T-04` 完成核实；`T-00` 证据不足
- **未实施**：`T-01`（阻塞于 T-00）、`T-07`、`T-08`、`T-09`、`T-10`~`T-13`

---

## T-02 实施报告（R7-REV-003）

- 关联 Finding：`R7-REV-003`
- 修改文件：`polymarket-rust/polymarket-rust/src/grpc/service.rs`
- 修改函数：`ExecutionServiceImpl::on_market_trade`（WAL 非 Conflict 失败分支）
- 修改原因：原有分支只调用 `trading_gate.halt`（内存），进程重启后 Halt 丢失，失败事实无痕迹
- 交易语义是否变化：**NO**
- 是否涉及数据库迁移：否
- 是否涉及配置变化：否
- 新增测试：`test_wal_failure_persists_durable_halt`（真实 PG：`FailFsyncOnce` → Ledger 空、内存 Halted、`settlement_gate_state.halted=true` 且 reason 含 “FillWal 耐久写入失败”）
- 实际执行命令：`cargo test --lib test_wal_failure_persists_durable_halt`
- 测试退出码：0
- 测试结果：1 passed（PG 17.11，`127.0.0.1:55433`）
- 未解决问题：`halt_persisted` 返回 `MemoryOnly` 时，进程仍继续运行；仅记录 error，**未实现“持久化失败即拒绝 READY/停机”**（需裁决）。重启恢复测试通过读取 DB 行间接证明，未做 OS 级 kill 注入。
- 是否存在外部依赖：否
- 当前状态：**IN_PROGRESS**（要求 4 未完全满足）

---

## T-03 实施报告（R7-REV-004）

- 关联 Finding：`R7-REV-004`
- 修改文件：`polymarket-rust/polymarket-rust/src/fast/fill_wal.rs`
- 修改函数：`FillWal::rotate_locked_if_needed`
- 修改原因：原实现在归档槽位饱和时 `rename(.31 → .32)` 无条件覆盖最旧归档，且不检查投影水位
- 交易语义是否变化：**NO**
- 是否涉及数据库迁移：否
- 是否涉及配置变化：否
- 新增测试：`test_wal_rotation_refuses_to_overwrite_unprojected_archive`
- 实际执行命令：`cargo test --lib fast::fill_wal::tests`
- 测试退出码：0
- 测试结果：6 passed
- 未解决问题：`cleanup_projected_archives` 仍无生产调用方（投影水位表未实现，MT-P3-04）；本轮只保证“饱和不覆盖”，未实现自动清理。轮转过程中进程中断/Windows 长路径未单独测试。
- 是否存在外部依赖：否
- 当前状态：**FIXED_PENDING_REVIEW**

**行为**：归档槽位 `[.1 .. .max_archives]` 全部占用时，append 返回 `WalAppendError::Io("WAL 归档饱和…拒绝轮转")`，既有归档与活动文件均不改动；只有 `cleanup_projected_archives(durable_seq)` 提供已投影证据后才能释放槽位。

---

## T-05 实施报告（R7-REV-009）

- 关联 Finding：`R7-REV-009`
- 修改文件：`db/migrations/CHECKSUMS.txt`；新增 `db/tests/test_migration_checksums.py`
- 修改原因：`0001_init.up.sql` 登记值 `7aacb461…` 与实际 SHA-256 `e1402c25…` 不符
- 交易语义是否变化：**NO**
- 是否涉及数据库迁移：否（只改清单；**未修改任何已应用 migration 内容**）
- 是否涉及配置变化：否
- 新增测试：`test_migration_checksums_match_manifest`（纯标准库，可独立运行）
- 实际执行命令：`python db/tests/test_migration_checksums.py`
- 测试退出码：0
- 测试结果：6/6 文件哈希一致；文件集合与登记集合一致
- 未解决问题：`schema_migrations` 表内 checksum 仍是占位串（`sha256:see-db/...`）；因 `0001` 不可修改，本轮不处理，建议后续以版本化 migration 写入真实哈希
- 是否存在外部依赖：否
- 当前状态：**FIXED_PENDING_REVIEW**

---

## T-06 实施报告（R7-REV-005）

- 关联 Finding：`R7-REV-005`
- 修改文件：`polymarket-rust/polymarket-rust/src/fast/settlement_repo.rs`
- 修改函数：`validate_request`（新增 `validate_identity_charset`）
- 修改原因：`effect_identity` 用 `|` 拼接 6 个字段，字段自身含 `|`/控制字符时可能产生编码歧义
- 交易语义是否变化：**NO**（只拒绝非法身份字段）
- 是否涉及数据库迁移：否
- 是否涉及配置变化：否
- 新增测试：`test_validate_request_rejects_ambiguous_identity_fields`
- 实际执行命令：`cargo test --lib test_validate_request_rejects_ambiguous_identity_fields`
- 测试退出码：0
- 测试结果：1 passed
- 未解决问题：数值字段（outcome/pnl）仍由固定格式生成，未新增独立规范化测试；`settlement_id` 真实字符集仍待上游（P0-03）
- 是否存在外部依赖：否
- 当前状态：**FIXED_PENDING_REVIEW**

---

## T-04 调查结论（R7-REV-012）

- 已完成：`docs/PHASE3_ROUND07_T04_PRECISION_VERIFICATION_2026-11-26.md`
- 结论：`fill_projection::num()` 使用 `format!("{v:.6}")`（half-even），`fill_identity::quantize` 使用 half-away；在 6 位半值边界（`0.1234565`、`0.0000005`）产生不同字符串 → 结算 `Conflict` + Halt
- 交易语义变化：**NO（未改代码）**
- 未解决：规范化规则（方案 A/B/C）待裁决；真实交易所精度无样本
- 当前状态：**OPEN**

---

## T-00 结论（R7-REV-001 前置）

- 已产出：`docs/design/token_settlement_invariant.md`
- 结论：现有代码假定“一个 token 终身一个结算”，但无上游样本；`settlement_id` 无生产来源；Schema 的 markets/market_tokens 未在生产写入
- 当前状态：**OPEN / BLOCKED（缺业务证据）**
- 门禁：未新增 `(account_id, token_id)` 唯一索引；`T-01` 未动

---

## 测试汇总（本轮）

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test`（真实 PG 17.11） | 0 | **523 passed / 1 ignored**（lib 499 + bin 5 + p0 18 + doctest 1） |
| `cargo clippy --all-targets` | 0 | lib 21 / lib-test 19 duplicates（基线，无新增） |
| `cargo fmt --check` | 1 | **72 hunk**（基线，无新增） |
| `python db/tests/test_migration_checksums.py` | 0 | 6/6 一致 |
| `python -m pytest -q` | 未运行 | 本机 Python 3.14 未安装 pytest / psycopg2 / testing.postgresql |
| `git diff --check` | 0 | 无空白问题 |

**测试环境**：Windows x64 / rustc 1.97.1 / PostgreSQL 17.11（zonky embedded binaries，`127.0.0.1:55433`，数据目录 `pgdata_r7b`）。

---

## 未实施项与原因

| 任务 | 原因 |
|---|---|
| `T-01` | `T-00` 无业务证据；禁止提前加唯一约束 |
| `T-07` | 可实施，未开始 |
| `T-08` | 需 migration `0005`（Schema 变更），未开始 |
| `T-09` | 可实施，未开始 |
| `T-10`~`T-13` | 外部依赖（交易所流水、Settlement ID、手续费、TLS） |
