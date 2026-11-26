# T-01 实施报告：同 Token 并发结算串行化（R7-REV-001，P0）

- **日期**：2026-11-26
- **基线**：`feature/trading-database` / HEAD `51e5a4c`（实施前核实）
- **依据**：DEC-0010（Human 确认同 token 单结算不变量）+ Round 08 §1 + GPT 补充约束
- **状态**：**FIXED_PENDING_REVIEW**（待独立复审；不自行标 VERIFIED）

---

## 1. 修改内容

| 项 | 内容 |
|---|---|
| 修改文件 | `src/fast/settlement_repo.rs`、`src/fast/pg_test_support.rs` |
| 新增迁移 | `db/migrations/0004_account_token_unique.up.sql` / `.down.sql` |
| 其他 | `db/migrations/CHECKSUMS.txt`、`db/tests/test_trading_schema.py`（迁移清单） |
| 交易语义变化 | **NO**（仅增加并发串行化与最终唯一约束） |
| 配置变化 | 无 |

### 1.1 Advisory lock（`commit_settlement`）

在事务开启后、token 守卫 SELECT 之前：

```sql
SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))
```

- 锁键：`format!("{}:{}:{}", account_id.len(), account_id, token_id)`（长度前缀，字段含 `:`/`|` 也无歧义）；
- 事务级锁，事务结束自动释放；
- **写入路径盘点**：全仓生产代码仅 `settlement_repo.rs` 一处 `INSERT INTO accounting_effects`（本次锁所在函数）；其余 `DELETE FROM accounting_effects` 仅出现在测试模块。

### 1.2 唯一约束（最终防线）

`0004_account_token_unique.up.sql`：

```sql
CREATE UNIQUE INDEX uq_accounting_effects_account_token
    ON accounting_effects (account_id, token_id);
```

- `accounting_effects` 仅代表“结算生效”语义，故使用全表唯一索引（非部分索引）；
- 唯一违例（SQLSTATE 23505）在 `commit_settlement` 中**显式映射为 `SettlementRepoError::Conflict`**，不向上抛裸 PG 错误；
- 保留原 token 守卫（check-then-act）——三层防御：守卫（语义）→ advisory lock（并发）→ 唯一索引（最终）。

### 1.3 历史数据预检（Migration 0004 前置）

执行（本轮测试库）：无重复行（测试库每次 `DROP SCHEMA` 重建，不能代表生产）。

生产库上线前必须执行：

```sql
SELECT account_id, token_id, COUNT(*) FROM accounting_effects
GROUP BY account_id, token_id HAVING COUNT(*) > 1;
```

> 本仓库当前**没有生产数据库连接**，因此“生产历史无重复”**未验证**；迁移执行前置检查清单见 §5。

## 2. 新增测试（真实 PG，缺 DSN 即 panic）

| 测试 | 场景 | 断言 |
|---|---|---|
| `test_concurrent_different_settlement_ids_same_token_exactly_one_wins` | 同 account/token、不同 sid、不相交 fill；**20 轮** | 恰一 Applied / 一 Conflict；(account,token) 恰 1 行；失败 sid 无 pnl_records |
| `test_concurrent_same_settlement_id_stays_idempotent` | 同 sid 并发重复 | 一 Applied / 一 AlreadyApplied；effect=1；审计行不重复 |
| `test_concurrent_different_accounts_same_token_do_not_conflict` | 不同 account、同 token、不同 sid | 两者均 Applied；各自 1 行 effect |

## 3. 测试结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --lib test_concurrent_` | 0 | **5 passed**（3 新增 + 2 既有并发用例） |
| `cargo test`（全量，PG 17.11） | 0 | **526 passed / 1 ignored**（lib 502 + bin 5 + p0 18 + doctest 1） |
| `cargo clippy --all-targets` | 0 | lib 21 / lib-test 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk（**本次触碰文件 0 hunk**；审计基线记 80，环境换行差异，不新增） |
| `python db/tests/test_migration_checksums.py` | 0 | 8/8 文件哈希一致 |
| `python -m pytest -q` | 未运行 | Python 3.14 缺 pytest/psycopg2/testing.postgresql（保留声明，不以 Rust 替代） |
| `git diff --check` | 0 | 干净 |

环境：Windows x64 / rustc 1.97.1 / PostgreSQL 17.11（zonky embedded，`127.0.0.1:55433`）。

## 4. 未解决 / 需裁决

1. **生产历史数据预检未执行**（无生产库连接）：迁移 0004 在生产执行前必须跑 §1.3 SQL；若发现重复，停止并上报，不得自动清理/合并。
2. **迁移锁表影响**：`CREATE UNIQUE INDEX`（非 CONCURRENTLY）在事务内对 `accounting_effects` 持写锁；当前表量级极小，生产执行前需确认可接受窗口。`CONCURRENTLY` 不能放在事务块内；若需在线建索引，需拆分迁移并审批。
3. **唯一索引与未来“合法多结算”**：DEC-0010 已确认不变量；若业务改判，需要新决策 + 迁移回滚方案。
4. 事务失败回滚已有既有测试覆盖（`test_mid_transaction_failure_rolls_back_everything`）。

## 5. 生产迁移前置清单（未执行）

- [ ] 只读副本执行重复检查 SQL，结果为空；
- [ ] 确认无其他服务/脚本写入 `accounting_effects`；
- [ ] 评估建索引锁窗口；
- [ ] 备份 `accounting_effects` / `settlements`；
- [ ] 执行 0004，`schema_migrations` version=4 存在；
- [ ] 回滚脚本演练（`DROP INDEX` + 删除 version=4）。

## 6. 外部依赖

无（DEC-0010 已给人业务不变量；P0-03 的 settlement_id 样本仍缺，但不阻塞本项）。
