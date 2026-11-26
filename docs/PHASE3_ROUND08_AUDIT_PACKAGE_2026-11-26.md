# Phase 3 / Round 08 整改审计包（2026-11-26）

> 用途：供独立审计方（WorkBuddy / GPT）逐项复审。
> 原则：实施者（OpenCode）不自证 `VERIFIED`；所有完成项只登记 `FIXED_PENDING_REVIEW`。
> 判定：`CHANGES_REQUESTED` 未变；`LIVE = NO-GO` 未变。

- **分支**：`feature/trading-database`
- **Round 08 起始 HEAD**：`51e5a4c`
- **当前 HEAD**：`1f4bd98`
- **依据裁决**：DEC-0007（T-02）、DEC-0008（T-04）、DEC-0010（T-01）
- **范围**：T-01 / T-02 / T-04 / T-08（T-07、T-09、migration 0005、P0-02/03、P1-02/13 未解锁）

---

## 1. 提交清单（每任务单独提交）

| 顺序 | Commit | 任务 | 内容 |
|---|---|---|---|
| 1 | `496a8c8` | T-01 | 同 token 并发结算串行化：advisory lock + 唯一索引 0004 + 并发测试 |
| 2 | `321e3d7` | T-02 | durable Halt 失败 → 进程级致命关闭 + sidecar |
| 3 | `cbf3ca9` | T-04 | 投影数值规范化统一 `quantize` |
| 4 | `1f4bd98` | T-08 | orders 账户隔离只读调查（零代码） |

> 未执行 `git add .` / `reset` / `clean` / `rebase`；用户文件 `docs/PHASE3_ROUND07_GPT_REVIEW_PACKET_2026-11-26.md` 全程未动（仍未跟踪）。

---

## 2. Finding 状态总表

| Finding | 等级 | 本轮前 | 本轮后 | 依据 |
|---|---|---|---|---|
| `R7-REV-001` 同 token 并发竞争 | P0 | OPEN（阻塞于 T-00） | **FIXED_PENDING_REVIEW** | DEC-0010 + T-01 |
| `R7-REV-002` 手续费字段丢失 | P1 | BLOCKED | **BLOCKED**（未变） | 缺权威口径/样本 |
| `R7-REV-003` WAL 失败仅内存 Halt | P1 | IN_PROGRESS | **FIXED_PENDING_REVIEW** | DEC-0007 + T-02 |
| `R7-REV-004` 归档覆盖未投影 | P1 | FIXED_PENDING_REVIEW | 未变（维持） | T-03（Round 07） |
| `R7-REV-005` effect_identity 编码 | P2 | FIXED_PENDING_REVIEW | 未变（维持） | T-06（Round 07） |
| `R7-REV-006` DACL/入库 | P0 | VERIFIED（审计方） | 未变 | 审计方判定 |
| `R7-REV-007` 交易所完整性未接线 | P1 | OPEN / IN_PROGRESS | 未变 | 外部依赖 |
| `R7-REV-008` 投影冲突字段缺失 | P2 | OPEN | 未变（T-07 未解锁） | — |
| `R7-REV-009` checksum 不一致 | P2 | FIXED_PENDING_REVIEW | 未变（维持） | T-05（Round 07） |
| `R7-REV-010` orders 唯一键缺 account | P2 | OPEN | **OPEN**（调查完成） | T-08 |
| `R7-REV-011` 摄取开关 | P1 | OPEN | 未变（T-09 未解锁） | — |
| `R7-REV-012` 投影精度 | P1 | OPEN | **FIXED_PENDING_REVIEW** | DEC-0008 + T-04 |

---

## 3. T-01 同 token 并发结算（R7-REV-001，P0）

### 3.1 变更

| 项 | 内容 |
|---|---|
| 修改文件 | `src/fast/settlement_repo.rs`、`src/fast/pg_test_support.rs` |
| 新增迁移 | `db/migrations/0004_account_token_unique.up.sql` / `.down.sql` |
| 其他 | `db/migrations/CHECKSUMS.txt`、`db/tests/test_trading_schema.py` |
| 交易语义 | **NO** |
| 配置 | 无 |

### 3.2 实现

1. **Advisory lock**（事务级，先于 token 守卫）：
   ```sql
   SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))
   ```
   锁键 = `"{account_id.len()}:{account_id}:{token_id}"`（长度前缀，字段含 `:`/`|` 仍无歧义）。
2. **唯一索引（最终防线）**：
   ```sql
   CREATE UNIQUE INDEX uq_accounting_effects_account_token
       ON accounting_effects (account_id, token_id);
   ```
3. **违例映射**：SQLSTATE 23505 → `SettlementRepoError::Conflict`（不抛裸 PG 错误）。
4. **原 token 守卫保留**：守卫（语义）→ advisory lock（并发）→ 唯一索引（最终）。

### 3.3 写入路径盘点

生产代码仅 `settlement_repo.rs` 一处 `INSERT INTO accounting_effects`；其余 `DELETE` 仅测试。

### 3.4 测试（真实 PG，缺 DSN 即 panic）

| 用例 | 断言 |
|---|---|
| `test_concurrent_different_settlement_ids_same_token_exactly_one_wins`（20 轮） | 恰一 Applied / 一 Conflict；(account,token) 恰 1 行；失败 sid 无 `pnl_records` |
| `test_concurrent_same_settlement_id_stays_idempotent` | 一 Applied / 一 AlreadyApplied；审计行不重复 |
| `test_concurrent_different_accounts_same_token_do_not_conflict` | 两账户均 Applied，各自 1 行 |

### 3.5 未解决

- 生产历史重复预检未执行（无生产连接）；0004 上线前必须跑：
  ```sql
  SELECT account_id, token_id, count(*) FROM accounting_effects
   GROUP BY 1,2 HAVING count(*) > 1;
  ```
- `CREATE UNIQUE INDEX`（非 CONCURRENTLY）锁窗口未评估；回滚演练未做。

---

## 4. T-02 Fatal Shutdown（R7-REV-003，P1）

### 4.1 变更

| 项 | 内容 |
|---|---|
| 新增 | `src/fast/fatal_shutdown.rs` |
| 修改 | `src/fast/mod.rs`、`src/grpc/service.rs`、`src/bin/server.rs` |
| 交易语义 | **NO** |
| 配置 | 新增可选 `TRADING_HALT_SIDECAR_PATH` |

### 4.2 关闭顺序

1. `halt_persisted` 先关 TradingGate（内存）；
2. 返回 `MemoryOnly` → `trigger_fatal(trade_id, reason)`（首个事件为准）；
3. `consume_trade_events` 循环顶部检测 `fatal_pending()` → 停止接收；
4. `server.rs` 生命周期层：原子写 `halt_sidecar.json`（tmp + fsync + rename）→ error 日志 → `exit(70)`；
5. **底层库不调用 `std::process::exit()`**。

### 4.3 六项验收

| # | 场景 | 用例 | 结果 |
|---|---|---|---|
| 1 | append 失败 + durable 成功 | `test_wal_append_failure_persists_durable_halt` | PASS |
| 2 | append 失败 + MemoryOnly | `test_wal_append_failure_without_repo_triggers_fatal` | PASS |
| 3 | fsync 失败 + MemoryOnly | `test_wal_fsync_failure_without_repo_triggers_fatal` | PASS |
| 4 | 重启后持久 Halt | `active_persisted_halt_blocks_recovery_gate` | PASS |
| 5 | 完整性不可证明 | `production_unavailable_step_blocks` + `wal_step` 恒 Unavailable | PASS |
| 6 | 恢复全通过 | `production_all_steps_ok_passes` | PASS |

附加：sidecar 原子写/覆盖、fatal 粘性（首因不覆盖）各 1 单测。

### 4.4 未解决

- OS 级 kill/重启注入未执行（`main` 依赖钱包/CLOB 凭证）；
- sidecar 多实例路径需部署配置；
- 瞬时 DB 故障导致进程退出属 DEC-0007 明确取舍。

---

## 5. T-04 投影规范化（R7-REV-012，P2）

### 5.1 前置核实

| 项 | 结论 |
|---|---|
| scale ↔ DB | price/size/fee=6 ↔ `NUMERIC(10,6)/(20,6)/(20,6)`；fee_rate=4 ↔ `NUMERIC(10,4)`，对齐，无需迁移 |
| 负数舍入 | `quantize(-0.1234565) = -0.123457`（half-away） |
| 边界 | `1e12` guard 严于 `NUMERIC(20,6)`（≈1e14）；渲染最长 20 字符 |
| guard 字段 | 所有经 quantize 的字段；`fee_rate_bps` 保持整数文本 |
| f64 损失 | 仅 f64 表示误差；`(v*10^n).round() as i128` 后精确渲染 |
| 红线 | 不超列宽，不需要迁移 |

### 5.2 变更

- `src/fast/fill_projection.rs`：`num(v)`（`format!("{:.6}")`，half-even）→ `num(fact, value, scale, field)`，内部 `fill_identity::quantize`；
- 失败返回 `ProjectionError::InvalidFact`（不静默转 0）；
- 未放宽冲突比较、未增加小数位、未改 Schema。

### 5.3 八类测试

| 类 | 用例 | 结果 |
|---|---|---|
| 正负 half-way | `test_num_matches_digest_quantize` | PASS |
| >6dp 价格/数量/极小值 | `test_pg_roundtrip_matches_quantize` | PASS |
| 1e12 guard/超限拒绝 | `test_num_rejects_non_finite_and_guard` | PASS |
| PG 写入-读取往返 | 同上 | PASS |
| Digest ↔ Projection 同输入同输出 | 纯函数 + 往返期望取自 `quantize` | PASS |
| 不同原始事实不合并 | `test_pg_distinct_raw_facts_not_merged`（0.1234565 vs 0.1234564；重复投影 inserted=0） | PASS |

### 5.4 观察（非本任务引入）

首次全量运行时（4 次中 1 次）`test_projection_concurrent_and_restart_replay_no_duplicates` 失败：
`orders upsert 失败: db error`。该用例代码未改；单跑 5 次 + 全量 3 次均通过。判为既有并发投影竞争，**未定位根因**，建议独立登记。

---

## 6. T-08 orders 账户隔离调查（R7-REV-010，P2）

> 只读，零代码改动；证据 = 源码直读 + 本地测试库只读（生产库不可达）。

| 检查项 | 结论 |
|---|---|
| 唯一索引 | `uq_orders_platform_client UNIQUE (platform, client_order_id)`，缺 `account_id`（实测） |
| UPSERT | 仅 2 处（`fill_projection.rs:186`、`settlement_repo.rs:1106`），冲突目标均 2 列，**均不校验 account** |
| 外键 | 5 条指向 orders；**无 `fills.account_id = orders.account_id` 约束** |
| 查询路径 | `UPDATE orders ... WHERE order_id=$1` ×2；`OrderStore` 以 `client_order_id` 为键（单账户） |
| 测试库实测 | `(platform, client_order_id)` 重复 0；**跨账户 fills 1 行**（测试种子 `acct-r6-empty` → `acct-svc-happy`），证明结构允许错挂 |
| 多账户测试 | Python 有 trade/settlement/positions/signal，**无 orders**；Rust 无同 client 跨账户用例 |
| 生产数据 | **未验证**（无连接），不得声称零 |

**后果（逻辑可证）**：账户 B 的成交会命中账户 A 的订单行，返回 A 的 `order_id`，把 B 的成交量累加到 A，且无报错。

**0005 草案（未实施，需 Human 批准）**：

```sql
ALTER TABLE orders DROP CONSTRAINT uq_orders_platform_client;
CREATE UNIQUE INDEX uq_orders_platform_account_client
    ON orders (platform, account_id, client_order_id);
```

迁移前必须：生产重复检查、两处 `ON CONFLICT` 同步改三列、锁窗口评估、回滚演练。
可选加固（单独决策）：`orders(order_id, account_id)` 唯一 + `fills(order_id, account_id)` 复合外键。

---

## 7. 测试与静态检查汇总

**环境**：Windows x64 / rustc 1.97.1 / PostgreSQL 17.11（zonky embedded，`127.0.0.1:55433`，`pgdata_r7b`）。

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test`（全 target） | 0 | **535 passed / 1 ignored**（lib 511 + bin 5 + p0 18 + doctest 1） |
| `cargo test --lib test_concurrent_` | 0 | 5 passed |
| `cargo test --lib fatal` | 0 | 5 passed |
| `cargo test --lib startup_gate::tests` | 0 | 20 passed |
| `cargo test --lib fast::fill_projection::tests` | 0 | 9 passed |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线，无新增） |
| `cargo fmt --check` | 1 | 72 hunk；本轮触碰文件 **0 新增 hunk** |
| `python db/tests/test_migration_checksums.py` | 0 | 8/8 一致（含 0004） |
| `python -m pytest -q` | 未运行 | Python 3.14 缺 pytest/psycopg2/testing.postgresql |
| `git diff --check` | 0 | 干净 |

**PG 测试不得静默 SKIP**：本轮新增的 T-01/T-02/T-04 DB 用例在无 DSN 时显式 panic；既有部分用例仍沿用 `Option` 早退（历史遗留，见 §9）。

---

## 8. 迁移 0004 摘要

| 项 | 内容 |
|---|---|
| 文件 | `0004_account_token_unique.up.sql` / `.down.sql` |
| 上 | `CREATE UNIQUE INDEX uq_accounting_effects_account_token (account_id, token_id)` + `schema_migrations` v4 |
| 下 | `DROP INDEX` + 删除 v4 |
| CHECKSUMS | 已登记（8/8 对拍通过） |
| 测试 schema | `pg_test_support` 与 Python `UP_MIGRATIONS` 均已加入 0004 |
| 未执行 | 生产库；历史预检；回滚演练 |

---

## 9. 审计方需重点复核的风险

1. **0004 生产前置**：历史重复预检、锁窗口、回滚失败预案（若存在跨账户/重复数据）。
2. **T-02 的退出语义**：`exit(70)` 的运维可接受性；`MemoryOnly` 时是否还应等待在途请求。
3. **T-04 舍入**：DEC-0008 方案 A 下“两个原始值可规范化为同一 6 位值”的业务接受度。
4. **投影并发 flake**：`orders upsert 失败: db error` 未定位，可能属 T-07 范围。
5. **既有 SKIP 模式**：部分历史 DB 用例无 DSN 时静默早退，未在本轮统一收紧（避免扩大改动）。
6. **T-08 生产数据**：跨账户 fills 在生产是否存在未知；0005 未实施。
7. **未执行**：OS 级 kill、pytest、生产迁移。

---

## 10. 复现步骤

```powershell
# PG（zonky 便携包解压目录示例）
$bin = "C:\Users\32389\AppData\Local\Temp\opencode\pgsql17\bin"
$dir = "C:\Users\32389\AppData\Local\Temp\opencode\pgdata_r7b"
& "$bin\pg_ctl.exe" start -D $dir -o "-p 55433 -h 127.0.0.1" -l pg.log

cd "D:\WorkBuddyData\AI Weather\polymarket-rust\polymarket-rust"
$env:PROTOC = "C:/Users/32389/tools/protoc/bin/protoc.exe"
$env:TRADING_DATABASE_URL = "postgresql://postgres@127.0.0.1:55433/postgres"

cargo test --target x86_64-pc-windows-msvc
cargo clippy --all-targets --target x86_64-pc-windows-msvc
cargo fmt --check

cd "D:\WorkBuddyData\AI Weather"
python db/tests/test_migration_checksums.py
git diff --check
```

---

## 11. 文件索引

| 任务 | 报告 |
|---|---|
| T-01 | `docs/PHASE3_ROUND08_T01_IMPLEMENTATION_REPORT_2026-11-26.md` |
| T-02 | `docs/PHASE3_ROUND08_T02_IMPLEMENTATION_REPORT_2026-11-26.md` |
| T-04 | `docs/PHASE3_ROUND08_T04_IMPLEMENTATION_REPORT_2026-11-26.md` |
| T-08 | `docs/PHASE3_ROUND08_T08_ORDERS_ACCOUNT_ISOLATION_2026-11-26.md` |
| 台账 | `BUG_TRACKER.md` §二-M §15、`MASTER_TASKS.md` §7.12.1~§7.12.8 |
| 裁决 | `DECISIONS.md` DEC-0007 / 0008 / 0010 |

---

## 12. 结论

- Round 08 已实施：T-01（P0）、T-02（P1）、T-04（P2）、T-08（只读）。
- 均待独立复审；**无任何一项由实施者标为 VERIFIED / CLOSED**。
- `R7-REV-002/007/008/010/011` 仍 OPEN/BLOCKED；`P0-02/P0-03/P1-02/P1-13` 维持外部阻断。
- **`LIVE = NO-GO` 不变**；实盘门禁不得因本轮提交而解除。
