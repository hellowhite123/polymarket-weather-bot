# Phase 3 — Round 06 核心一致性整改报告

- **日期**：2026-11-12
- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **范围**：`P0-01`（Fill Set Digest / AlreadyApplied）、`P1-01`（FillFact 身份贯穿）、`P1-05`（Early/Recovery Gate 拆分）
- **提交**：**未提交**（工作区累计差异，无 commit hash）
- **总体状态**：🔴 **LIVE NO-GO**；本轮不改变上线结论

---

## 1. 基线核实（§1.1）

| 项 | 实测 |
|---|---|
| 分支 | `feature/trading-database` |
| HEAD | `fe53960d232ac9b1738d68a75f48ccf31cc8708c`（与任务基准一致） |
| 已修改（跟踪） | 16 |
| 未跟踪 | 24 |
| `git diff --check` | exit 0 |
| 源码一致性 | 与 2026-11-07/11-09 复审材料一致；本轮在其上增量修改 |

> 未回退、未覆盖、未清理任何用户工作区内容。

---

## 2. 修改文件清单（§8.1）

| 文件 | 修改内容 | 对应问题 |
|---|---|---|
| `src/fast/fill_identity.rs` | Digest v2 长度前缀编码；`CanonicalFill` 增加 `client_order_id` / `direction` / `fee_rate_bps`（Option，NULL 与空串/0 区分）；字段级精度常量 | P0-01 |
| `src/fast/fill_records.rs` | `FillRecord` 增加完整身份字段；`from_fact` 保留；`fact_mismatches` 统一口径；`PreviewFill` 内嵌 `CanonicalFill`；`preview_settled` | P0-01 / P1-01 |
| `src/fast/fill_wal.rs` | `WalInner` 增加事实索引；`append_fill` 幂等/冲突判定；`conflicts_with` 严格比较全部身份字段；新增 `WalAppendError::Conflict` | P1-01 |
| `src/fast/settlement_repo.rs` | `AlreadyApplied` 通过 `pnl_records` 关联成交集合；`commit_settlement` 同事务写 `realized_fill` 审计行；`verify_already_applied`；同 token 单 settlement 守卫 | P0-01 |
| `src/grpc/service.rs` | WAL-first 处理顺序；空 Preview 不再直接成功；已结算成交复核；`verify_already_applied` 接入；Halt 映射 | P0-01 / P1-01 |
| `src/fast/startup_gate.rs` | 新增 `EarlyStartupInputs` / `evaluate_early_startup`；`StartupInputs.halted`；Recovery Gate 保留 REQUIRED_STEPS | P1-05 |
| `src/bin/server.rs` | Early Gate 使用新函数；Recovery Gate 传入 `halted` | P1-05 |
| `src/fast/mod.rs` | 模块导出（既有） | — |

---

## 3. P0-01：Fill Set Digest 与 AlreadyApplied

### 3.1 Digest v2（长度前缀编码）

```text
"FILLS" | version:u16 | count:u32 |
  trade_id:str | order_id:str |
  client_order_id:opt_str | direction:opt_str |
  token_id:str | side:str |
  limit_price:str | filled_price:str | size:str | fee:str |
  fee_rate_bps:opt_str | filled_at:i64
```

- `str` = `len:u32` + UTF-8 bytes；`opt_str` = `tag:u8`（0=NULL / 1=SOME）+ `str`；
- 整数大端定长；小数使用字段级 scale 的定点十进制文本；
- 集合按全部字段排序；空/重复 `trade_id` 拒绝；
- 版本号写入哈希输入（`DIGEST_VERSION = 2`）。

**为何修复**：旧实现用 `|`/`;` 直接拼接，字段内容含分隔符时可构造相同哈希输入。新增测试 `digest_is_delimiter_collision_resistant`（`x|y`、`x;y`）与 `digest_distinguishes_null_empty_and_fee_rate`。

### 3.2 身份字段映射（§2.2）

| 字段 | FillFact | FillRecord | CanonicalFill | PostgreSQL |
|---|---|---|---|---|
| `trade_id` | `String` | `String` | `String` | `fills.trade_id` |
| `exchange_order_id` | `String` | `order_id` | `order_id` | `fills.exchange_order_id` |
| `client_order_id` | `Option<String>` | `Option<String>`（新增） | `Option<String>` | `fills.client_order_id`（NOT NULL，空串） |
| `direction` | `Option<String>` | `Option<String>`（新增） | `Option<String>` | `orders.direction` |
| `token_id` | `String` | `String` | `String` | `fills.token_id` |
| `side` | `String` | `String` | `String` | `fills.side` |
| `limit_price` | `f64` | `f64` | 定点文本 | `NUMERIC(10,6)` |
| `filled_price` | `f64` | `f64` | 定点文本 | `NUMERIC(10,6)` |
| `size` | `f64` | `f64` | 定点文本 | `NUMERIC(20,6)` |
| `fee` | `f64` | `f64` | 定点文本 | `NUMERIC(20,6)` |
| `fee_rate_bps` | `Option<u64>` | `Option<u64>`（新增） | `Option<String>` | `NUMERIC(10,4)`，可 NULL |
| `filled_at` | `u64` | `u64` | `i64` | `TIMESTAMPTZ` |

说明：

- `fee_rate_bps` **纳入 digest**（不再被排除）；
- NULL 与 `0` / 空串在 `CanonicalFill` 中严格区分；
- `fills.client_order_id` 是 `NOT NULL DEFAULT ''`，DB 无法表示 NULL；结算请求强制要求非空 `client_order_id`，因此不会出现 NULL 持久化。

### 3.3 DB 成交集合与 settlement_id 的关联

**Schema 现状**：`fills` 没有 `settlement_id` 列（v3.1 冻结）。

**本轮方案（未新增 migration）**：在 D1 同一事务内，为每笔结算成交写入
`pnl_records(platform, account_id, pnl_type='realized_fill', amount, fill_id, order_id, settlement_id, token_id, accounting_day)`。

- 唯一索引 `uq_pnl_fill` 保证每个 fill 只有一条 `realized_fill` 审计行；
- `AlreadyApplied` 通过 `pnl_records.settlement_id` → `fill_id` → `fills` 取成交集合；
- `pnl_records` **仍仅用于审计**，daily PnL 仍只聚合 `accounting_effects`；
- 同 token 只允许一个 `ACCOUNTED settlement_id`（新增守卫）。

**新增/调整的校验顺序**：

```text
validate_request
  → token 是否已由其他 settlement_id 结算（Conflict）
  → settlements / accounting_effects canonical 校验
  → pnl_records 关联的成交集合 digest == 请求 digest（否则 Conflict）
  → AlreadyApplied
```

**仍需审批的设计点**：用审计表承载“settlement ↔ fill”身份关联是否可接受。
替代方案（未执行）：新增 migration `ALTER TABLE fills ADD COLUMN settlement_id TEXT` + 复合外键 + 回填索引；需独立审批。

### 3.4 空 Preview 路径

旧行为：`preview.fills.is_empty()` → 查询 `ACCOUNTED` → 直接 `AlreadyApplied`，可绕过集合校验。

新行为：

1. Preview 为空 → 用 `preview_settled(token, outcome, settlement_ts)` 取**内存中同一结算时间**的已结算成交；
2. 非空 → 重建 `FillFact` → `repo.verify_already_applied()` 校验 `pnl_records` 集合；
3. 仍为空 + DB `ACCOUNTED` → **`Conflict` + Halt**（无法证明集合一致）；
4. `Missing` → noop；`Pending/Retryable/Failed` → 保持原 fail-closed 处理。

测试：`test_r6_accounted_without_memory_facts_fails_closed`（DB ACCOUNTED、内存无事实 → Conflict + Halt）；正常重放仍由 `test_mt_p3_03_pg_happy_path_and_idempotent_replay` 覆盖。

---

## 4. P1-01：FillFact 身份贯穿 WAL / FillLedger

### 4.1 `FillRecord` 保存完整身份

新增字段（`#[serde(default)]` 兼容旧 JSON）：

- `client_order_id: Option<String>`
- `direction: Option<String>`
- `fee_rate_bps: Option<u64>`

`FillRecord::from_fact` 原样复制；`fact_mismatches` 比较上述字段，并与 WAL `conflicts_with` 使用同一字段集合（含 `limit_price` / `filled_at`，改用 bit 比较，不再 epsilon）。

### 4.2 判重顺序：WAL 优先

```text
TradeEvent
  → 构造 FillFact（限价/时间/费用同源）
  → WAL append：
       同 (account, trade_id) + 同事实 → Duplicate（不追加）
       同 (account, trade_id) + 异事实 → Conflict（fail-closed）
  → FillLedger.record（完整身份比较）
  → RiskEngine / risk_state / OrderStore
```

- `FillWal` 新增内存索引 `(account_id, trade_id) -> FillFact`（open 时由 replay 构建）；
- `append_fill` 先查索引：重复不写盘、冲突直接报错；
- 服务层移除“先查 FillLedger 再写 WAL”的提前 return；
- WAL 写失败 → 内存不更新（原有行为保持）。

### 4.3 测试

- `test_wal_idempotent_duplicate_and_conflict_detection`（更新：重复不追加；price/client/direction/fee_rate 冲突）
- `test_record_conflicts_on_full_identity_fields`
- `test_record_conflicts_on_filled_at`
- `test_digest_*`（v2 编码）
- 既有：WAL fsync 失败不污染内存、并发重复、WAL replay 恢复

---

## 5. P1-05：Early Gate / Recovery Gate 拆分

### 5.1 Early Gate

`evaluate_early_startup(EarlyStartupInputs)` 只检查：

- 部署环境；
- DB URL；
- Repository 可用；
- `settlement_gate_state` 可读。

**不接收 steps，不要求恢复完成**；通过 Early Gate 不代表 READY。

### 5.2 Recovery Gate

`evaluate_startup(StartupInputs)`：

- 保留 `REQUIRED_STEPS`（5 项）；
- 缺失 → `Unavailable`；重复/未知 → `InvalidSteps`；
- 新增 `halted: true` → 追加 `halt_active` blocker；
- 全部通过才允许最终 READY。

### 5.3 测试

- `early_gate_passes_without_recovery_steps`
- `early_gate_rejects_missing_infrastructure`（DB / Repo / Gate）
- `early_gate_does_not_apply_to_paper_or_test`
- `active_persisted_halt_blocks_recovery_gate`
- 既有：空 steps、逐项缺失、重复、未知、步骤失败

---

## 6. 测试报告（§8.3）

**环境**：Windows / `x86_64-pc-windows-msvc`；PostgreSQL 17.11 `127.0.0.1:55433`；`PROTOC=C:/Users/32389/tools/protoc/bin/protoc.exe`。

| 测试/命令 | 目的 | 命令 | 退出码 | 结果 |
|---|---|---|---|---|
| 全量 Rust | 回归 | `cargo test --target x86_64-pc-windows-msvc` | 0 | **518 passed / 1 ignored**（lib 494 + bin 5 + p0 18 + doctest 1） |
| `fill_identity` | Digest v2 / NULL / 分隔符 | `cargo test ... fill_identity` | 0 | 8 passed |
| `fill_records` | 完整身份 / 冲突 / Preview | `cargo test ... fill_records` | 0 | 33 passed |
| `fill_wal` | 幂等/冲突/恢复 | `cargo test ... fill_wal` | 0 | 7 passed |
| `settlement_repo` | AlreadyApplied / 事务 / 同 token | `cargo test ... settlement_repo`（真实 PG） | 0 | 20 passed |
| `startup_gate` | Early/Recovery 分离 | `cargo test ... startup_gate` | 0 | 20 passed |
| clippy | 静态检查 | `cargo clippy --all-targets` | 0 | 21 lib + 19 duplicates（既有基线，无新增） |
| clippy `-D warnings` | 严格检查 | 同上 + `-- -D warnings` | 101 | 仅 21 项既有 warning，无新增 |
| fmt | 格式 | `cargo fmt --check` | 1 | **72 hunk**（既有基线，无新增；逐文件同上一轮） |
| `git diff --check` | 空白 | — | 0 | 通过 |
| Python `pytest` | 契约 | 未运行 | — | **N/A**：本轮仅改 Rust 内部实现，未改 Python 调用契约；历史上因 `initdb` 环境为 BLOCKED |

**新增/更新测试名称**

- `P0-01`：`digest_is_delimiter_collision_resistant`、`digest_distinguishes_null_empty_and_fee_rate`、`test_r6_accounted_without_memory_facts_fails_closed`、`test_different_settlement_same_token_is_rejected`、`test_already_applied_requires_identical_fill_set`（更新为 `pnl_records` 关联）、`test_already_applied_rejects_extra_db_fill`（更新）
- `P1-01`：`test_wal_idempotent_duplicate_and_conflict_detection`（更新）、`test_record_conflicts_on_full_identity_fields`、`test_record_conflicts_on_filled_at`
- `P1-05`：`early_gate_*`（3 项）、`active_persisted_halt_blocks_recovery_gate`

---

## 7. Git 状态（§8.4）

```text
分支: feature/trading-database
HEAD: fe53960d232ac9b1738d68a75f48ccf31cc8708c
已修改（跟踪）: 16
未跟踪: 24
git diff --stat: 16 files changed, 5314 insertions(+), 465 deletions(-)（累计）
git diff --check: exit 0
```

**本轮相关修改文件**：`fill_identity.rs`、`fill_records.rs`、`fill_wal.rs`、`settlement_repo.rs`、`service.rs`、`startup_gate.rs`、`server.rs`、`mod.rs`。

**本轮相关 untracked（完整源码即文件内容）**：

```text
src/fast/fill_identity.rs
src/fast/settlement_repo.rs
src/fast/startup_gate.rs
src/fast/fill_wal.rs
src/fast/fill_projection.rs
src/fast/pg_test_support.rs
```

> 完整 diff 可通过以下命令获取（未在本报告内粘贴 6000+ 行）：

```powershell
git diff -- <tracked files>
git diff --no-index -- /dev/null src/fast/fill_identity.rs
git diff --no-index -- /dev/null src/fast/settlement_repo.rs
git diff --no-index -- /dev/null src/fast/startup_gate.rs
```

---

## 8. 风险与待审批事项（§8.5）

| 项 | 说明 |
|---|---|
| **`pnl_records` 作为身份关联（需审批）** | 未新增 schema；利用现有 `(settlement_id, fill_id)` 审计行在同一事务内建立关联。若审查认为“审计表不得承载身份”，则 P0-01 应回退为 **BLOCKED**。 |
| **建议 migration（未执行）** | `ALTER TABLE fills ADD COLUMN settlement_id TEXT` + `(account_id, settlement_id)` 复合外键 + 回填索引；需独立审批，不得擅自执行。 |
| **同 token 单 settlement** | 新增守卫：同一 token 已有其他 `ACCOUNTED settlement_id` → Conflict。若业务确需同 token 多阶段结算，需重新设计。 |
| **WAL 口径收紧** | `conflicts_with` 现在严格比较全部身份字段（含 `limit_price`/`filled_at`/`fee_rate_bps`）；历史 WAL 中若存在“同 trade 不同时间”的重复记录，启动 replay 会 fail-closed。 |
| **`client_order_id` NULL 不可持久化** | DB 列为 `NOT NULL DEFAULT ''`；结算请求要求非空，故 NULL 不会落库；digest 层仍区分 NULL/空串。 |
| **`fee=0` 未解决** | `P1-02` 仍 BLOCKED；digest 只保证“如实的 0”。 |
| **`P0-02` completeness** | WAL 装配已实现，但 completeness reconciliation / 进程级启动测试未完成。 |
| **`P0-03` / `P1-13`** | 仍 BLOCKED（settlement_id 来源 / PG TLS 拓扑）。 |
| **未提交** | 复审与回滚以工作区为准。 |

---

## 9. 问题状态（§8.2）

| 问题 | 状态 |
|---|---|
| `P0-01` | **FIXED_PENDING_REVIEW**（Digest v2 + `pnl_records` 关联 + 空 Preview fail-closed；关联设计需复审批准） |
| `P1-01` | **FIXED_PENDING_REVIEW**（FillRecord 完整身份 + WAL 幂等/冲突 + WAL-first） |
| `P1-05` | **FIXED_PENDING_REVIEW**（Early/Recovery Gate 拆分） |

- 未标记 `VERIFIED` / `CLOSED`；
- **`LIVE NO-GO` 不变**；
- 本报告仅为实施者自证，等待独立源码复审。
