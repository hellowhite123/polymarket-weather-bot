# Round 09 T-11 — G4 迁移复跑 + G5 独立复审报告（2026-12-03）

- **审查方**：WorkBuddy（旺财，独立审计方）
- **实施方**：OpenCode（G3 全量交付 `0c6e4ae`/`419ddde`/`144bc79`/`512586f`/`f5dc141`，前置 `8fe2410`/`68de85b`）
- **HEAD**：`f5dc141`
- **判定边界**：仅 G4 + G5；不产生 G6，不关 P0-03，`LIVE = NO-GO` 不变。

---

## 一、G4 迁移复跑 / 回滚演练（审计方独立执行，scratch 库 `t11_g4`）

| 步骤 | 结果 |
|---|---|
| 0001–0006 依序应用 | ✅（0006 up **39.6ms**，空库锁窗口可忽略） |
| settlements 三列 `is_nullable=NO` | ✅ |
| `uq_settlements_account_condition` 存在 | ✅ |
| `condition_resolutions` + `condition_resolution_events` 两表 | ✅ |
| 两个 `*_no_mutate` 触发器 | ✅ |
| app_role 权限 = SELECT/INSERT（无 UPDATE/DELETE） | ✅ |
| schema_migrations 3/4/5/6 | ✅ |
| 空表 `0006 down` | ✅ 成功（12.6ms，列/索引/表消失） |
| 造 1 行 events 后 `down` | ✅ 正确 RAISE「0006 down 被拒绝」，数据完好（events=1，表仍存） |
| 演练后清理 | ✅ scratch 库已 drop；`trading` 基线（1–5）未动 |

**结论**：0006 迁移与数据保护门禁实测通过；锁窗口（空库 39.6ms）无阻塞风险。

## 二、G5 代码复审结论（逐项）

### 4.1 Migration
- 0005/0006 与 T-11 v4.1 §1 逐项一致（列类型、NOT NULL、索引、两表、触发器、权限、down 门禁）✅
- 0006 回填门禁（非空表即拒）符合生产预检结论 ✅
- down 不可逆边界与文档一致（前向修复语义）✅

### 4.2 身份与终态
- `normalize_condition_id`：ASCII/空白/0x/64hex/Unicode/双重前缀 → 全测覆盖 ✅
- `normalize_winning_asset_id`：前导零、全零、128 字节、78 位与 `UINT256_MAX` 字典序 → 全测覆盖 ✅
- `canonical_payload` 长度前缀；**已知 sha256 向量独立复算一致**（`stl-ae798c33...3eb6d4`）✅
- `finalize`：无 CTE、无 `ON CONFLICT DO UPDATE`、`crk:` 锁、`ChainUnavailable` 红线、winner 冲突留证不覆盖 → 直读确认 ✅
- 事件表只插不改：触发器（两表）+ app_role 权限（REVOKE）双保险，实测 UPDATE/DELETE 均 RaiseException ✅

### 4.3 Settlement 写入路径
- 锁序：终态（读，无锁，因行不可变）→ `sik:account:condition` → `len:account:token`，全仓一致，无反向嵌套 → 无死锁 ✅
- 派生 sid 唯一 + `(account_id, condition_id)` 唯一索引兜底；23505 → `Conflict`（异常路径，非幂等重放）✅
- 无终态 / winner 不符 → `Conflict`（fail-closed，禁候选结算）✅
- 跨账户同 condition 各自成行（`sik` 锁键含 account_id，互不阻塞）✅
- 过渡旧路径（无 condition）仅在 `require_settlement_identity=false` 时可用；启用后缺身份 → `halt_persisted` + `IdentityUnavailable` ✅

### 4.4 事件与生产者
- `SettlementEvent` 透传 condition/winner；`require_settlement_identity` 默认 false，启用后 fail-closed ✅
- 生产者状态机：API 不一致 → Candidate；链上不可用 → Candidate；链上不一致 → `ChainMismatch`；三层一致 → finalize ✅
- 真实适配器未实现（仅 `ResolutionSource` fake），不据此宣称 P0-03 解除 ✅

### 4.5 测试缝审查
- `set_force_request_settlement_id` / `seed_test_finality` / `commit_settlement_seeded` / `force_request_settlement_id` 字段 全部 `#[cfg(test)]`；`forced_sid` 在 `#[cfg(not(test))]` 强制 None ✅
- 派生身份 + 终态门禁有隔离 schema 独立测试（`t11_schema_tests` + identity/condition_resolution 测试），未被测试缝掩盖 ✅

### 4.6 独立复跑（审计方在 git worktree `f5dc141` 执行）

| 命令 | 结果 |
|---|---|
| `cargo test`（URL 格式 DSN） | **559 passed / 0 failed / 1 ignored**（lib 535 + bin 18 + 5 + doctest 1），与实施者报告一致 ✅ |
| `cargo clippy --all-targets` | exit 0（21 lib / 19 test duplicates，基线）✅ |
| `cargo fmt --check` | 非零（既有基线债务），但 **G3 新增/改动文件 fmt 干净**（settlement_identity/condition_resolution/resolution_producer/settlement_repo 不在 diff；service.rs 新区域 711–770 不在 diff）✅ |
| `python db/tests/test_migration_checksums.py` | OK（10/10 含 0005/0006）✅ |
| `python -m pytest -q` | **未运行**（环境缺 pytest/psycopg2/testing.postgresql），如实声明，不判通过 |
| `git diff --check` | clean ✅ |

## 三、新登记 Finding

| 编号 | 严重度 | 问题 | 是否阻塞 |
|---|---|---|---|
| **T11-G5-001** | P1 | `settlement_identity.rs` / `condition_resolution.rs` / `resolution_producer.rs` 工作副本 **DACL 损坏**（读拒绝，`icacls` 亦拒绝），sandbox-cli 二次发作扩至 3 文件。本机 `cargo build` 无法读取；审计方以 `git worktree` 取 HEAD 副本才完成复跑。需 takeown/icacls 修复 | **阻塞 OpenCode 后续编辑与本机构建**（非代码缺陷）→ **已解决（2026-12-03 22:05，用户 takeown/icacls，复验 3 文件可读 + `cargo check` 从真实工作树通过 35.29s）** |
| **T11-G5-002** | P2 | 测试 helper（resolution_producer `schema_pool` 等）以 `?options=` 拼接注入 search_path，**假设 `TRADING_DATABASE_URL` 为 URL 格式**；libpq 关键字格式下 9 个 PG 测试误报 "db error"。仅测试环境移植性，生产代码不受影响 | 否 |
| **T11-G5-003** | P2 | `db/tests/test_trading_schema.py` 迁移清单仍为 0001–0005，未纳入 0006（CHECKSUMS.txt 已含 0006）。Python 层 schema 测试不覆盖 0006；实施方已声明 | 否（pytest 环境不可用；Rust 层已覆盖 0006） |

## 四、G6 前置判定

**不满足进入 G6**。缺口：
1. 真实 CLOB/Gamma/链上适配器未实现（缺一手样本，P0-03 解除硬条件）；
2. 生产者未接入 server 主循环；`SETTLEMENT_PRODUCER_ENABLED` 未加；
3. `require_settlement_identity` 生产未开启；
4. Python 迁移清单未含 0006。

## 五、结论

- **G4 迁移复跑 + 回滚演练：通过**。
- **G5 全量复审：通过**（代码与 v4.1 一致，独立复跑 559 passed，无 ON CONFLICT DO UPDATE 覆盖 winner，无死锁，测试缝均 cfg(test)）。
- **不产生 G6**；P0-03 保持 OPEN；`LIVE = NO-GO` 不变。
- 唯一需用户介入：**T11-G5-001 的 3 文件 DACL 修复**（takeown/icacls，阻塞 OpenCode 后续编辑与本机构建）——**已于 2026-12-03 22:05 由用户修复并复验通过，阻塞解除**。
