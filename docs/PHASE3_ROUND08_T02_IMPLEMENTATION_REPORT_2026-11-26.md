# T-02 实施报告：Fatal Shutdown + 启动隔离（R7-REV-003，P1）

- **日期**：2026-11-26
- **基线**：`feature/trading-database` / HEAD `496a8c8`
- **依据**：DEC-0007（Human 追认）+ Round 08 §2 + GPT §5（关闭顺序 / sidecar / 并发安全）
- **状态**：**FIXED_PENDING_REVIEW**（待独立复审；不自行标 VERIFIED）

---

## 1. 修改内容

| 项 | 内容 |
|---|---|
| 新增文件 | `src/fast/fatal_shutdown.rs`（信号 + sidecar） |
| 修改文件 | `src/fast/mod.rs`、`src/grpc/service.rs`、`src/bin/server.rs` |
| 交易语义变化 | **NO** |
| 迁移 / 配置变化 | **NO / 新增可选 env `TRADING_HALT_SIDECAR_PATH`** |

### 1.1 致命信号（底层库不 exit）

`FatalShutdown`：`AtomicBool` + `Mutex<Option<FatalEvent>>` + `tokio::sync::Notify`。

- `trigger(trade_id, reason)`：**首个事件为准**（不覆盖根因），置 pending 并唤醒；
- `wait()`：先注册 `notified` 再检查，避免丢失唤醒；
- `sr/grpc/service.rs` 只置信号，**不调用 `std::process::exit()`**。

### 1.2 关闭顺序（服务生命周期管理层，`server.rs`）

`halt_persisted` 返回 `MemoryOnly` 时：

1. `halt_persisted` 内已先关 TradingGate（内存闸门）；
2. `trigger_fatal` 置位 → `consume_trade_events` 循环在下一轮检查 `fatal_pending()` 后**退出，不再接收新事件**；
3. `server.rs` 的 monitor 任务 `wait()` 到事件后：
   - best-effort 写 `halt_sidecar.json`（`TRADING_HALT_SIDECAR_PATH` 可覆盖；临时文件 + fsync + rename 原子替换）；
   - 写失败仅 error 日志，不阻断；
   - `tracing::error!` 记录 trade_id/reason；
   - `std::process::exit(70)`（**退出发生在 bin 生命周期层**）。

### 1.3 Sidecar

```json
{ "trade_id": "...", "reason": "FillWal 耐久写入失败 trade_id=...: ...", "timestamp": "RFC3339" }
```

- 不含私钥/API Key；
- 只作第三重辅助证据，**不替代** `settlement_gate_state`；
- 原子替换，测试断言临时文件不存在、二次覆盖成功。

### 1.4 启动隔离（核实，未改）

- `evaluate_startup` 已覆盖：`halted=true` → 拒绝 READY（`halt_active`）；`gate_state_readable=false` → 拒绝；必需步骤 Unavailable → 拒绝；
- `server.rs` 中 `wal_step` 在 replay+集合核对通过后仍显式 `Unavailable("completeness reconciliation BLOCKED")` → **P0-02 未解决前 production 恒拒 READY**，即“不得自动解除隔离”已天然满足；
- 本轮**未**放宽任何门禁。

## 2. 六项验收测试

| # | 场景 | 用例 | 结果 |
|---|---|---|---|
| 1 | WAL append 失败 + durable Halt 成功 | `test_wal_append_failure_persists_durable_halt` | PASS（DB `halted=true`，无 fatal） |
| 2 | append 失败 + MemoryOnly | `test_wal_append_failure_without_repo_triggers_fatal` | PASS（fatal pending，trade_id/reason 正确） |
| 3 | fsync 失败 + MemoryOnly | `test_wal_fsync_failure_without_repo_triggers_fatal` | PASS（fatal；WAL replay 为空） |
| 4 | 重启后持久化 Halt 存在 | `active_persisted_halt_blocks_recovery_gate`（既有） | PASS |
| 5 | 无法证明成交完整性 | `production_unavailable_step_blocks`（既有）+ `wal_step` 恒 Unavailable | PASS |
| 6 | 恢复全部通过 | `production_all_steps_ok_passes`（既有） | PASS |

附加：sidecar 原子写/覆盖、fatal 粘性（首因不覆盖）各 1 个单测。

## 3. 测试结果

| 命令 | 退出码 | 结果 |
|---|---|---|
| `cargo test --lib fatal` | 0 | 5 passed |
| `cargo test --lib startup_gate::tests` | 0 | 20 passed |
| `cargo test`（全量，PG 17.11） | 0 | **531 passed / 1 ignored**（lib 507 + bin 5 + p0 18 + doctest 1） |
| `cargo clippy --all-targets` | 0 | 21 / 19 duplicates（基线） |
| `cargo fmt --check` | 1 | 72 hunk；本次触碰文件 **0 新增 hunk** |
| `python db/tests/test_migration_checksums.py` | 0 | 8/8 |
| `python -m pytest -q` | 未运行 | Python 3.14 缺 pytest/psycopg2/testing.postgresql |
| `git diff --check` | 0 | 干净 |

## 4. 未解决 / 限制

1. **OS 级 kill/重启未执行**：`main` 依赖钱包/CLOB 凭证，无法在测试环境启动生产二进制；“重启后恢复”通过 DB 行断言与启动门禁用例间接证明，不等同进程级注入。
2. **退出码 70** 为本轮约定（sysexits EX_SOFTWARE）；如需统一运维口径可调整。
3. **sidecar 位置**：默认工作目录；多实例部署需通过 `TRADING_HALT_SIDECAR_PATH` 隔离。
4. **停止消费的时序**：`consume_trade_events` 在循环顶部检查，正在处理的单条事件允许完成（其 WAL 写入已失败 → 不入账）；未做“强杀在途任务”。
5. **瞬时 DB 故障导致退出**：属 DEC-0007 明确取舍（资金完整性优先于可用性）；重启后由 Recovery Gate 人工恢复。
