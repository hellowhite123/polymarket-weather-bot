# Phase 3 — Round 07 测试报告（2026-11-17）

- **分支 / HEAD**：`feature/trading-database` / `fe53960d232ac9b1738d68a75f48ccf31cc8708c`
- **工作区**：16 个已跟踪文件修改 + 新增文件（未提交）
- **结论**：本轮改动 **全部测试通过**；但 `P0-02` / `P0-03` / `P1-02` 的**外部依赖验证未执行**（BLOCKED），因此本报告**不构成** `VERIFIED`，`LIVE NO-GO` 不变。

---

## 1. 环境

| 项 | 值 |
|---|---|
| OS | Windows（win32） |
| Rust | `rustc 1.97.1 (8bab26f4f 2026-07-14)` / `cargo 1.97.1` |
| Target | `x86_64-pc-windows-msvc` |
| `protoc` | `C:/Users/32389/tools/protoc/bin/protoc.exe`（仅构建期） |
| PostgreSQL | 17.11.0，本地实例 `127.0.0.1:55433`，数据目录 `pgdata_r7`，`--locale=C --encoding=UTF8 -A trust` |
| 连接串 | `TRADING_DATABASE_URL=postgresql://postgres@127.0.0.1:55433/postgres` |
| 日志 | `C:\Users\32389\AppData\Local\Temp\opencode\R7_*.log` |

说明：`settlement_repo` / `p0_production_validation` 相关测试需要真实 PG；未设置 `TRADING_DATABASE_URL` 时相关用例会被跳过或失败，因此全量结果均在**真实 PG**下取得。

---

## 2. 命令与结果

| # | 命令 | 退出码 | 结果 |
|---|---|---|---|
| 1 | `cargo test --no-run` | **0** | 编译通过（无 error） |
| 2 | `cargo test --lib`（首次） | 101 | 新增用例 `test_verify_matches_wal_detects_set_differences` 失败 → 定位为 `rebuild_from_wal_facts` 未保留完整身份，已修复（见 §4） |
| 3 | `cargo test --lib`（修复后） | **0** | 496 passed / 1 ignored |
| 4 | `cargo test`（全量，真实 PG） | **0** | **520 passed / 1 ignored / 0 failed** |
| 5 | `cargo clippy --all-targets` | **0** | lib 21 warnings；lib test 19（19 duplicates）；无 error |
| 6 | `cargo clippy --all-targets -- -D warnings` | 101 | 仅 21 项**既有** warning（与 Round 06 基线一致，无新增） |
| 7 | `cargo fmt --check` | 1 | **72 hunk**（与 Round 06 结束态**逐文件一致**，无新增） |
| 8 | `git diff --check` | **0** | 无空白/冲突标记问题 |
| 9 | `python -m pytest` | **未运行** | 本轮未改 Python 契约（`db/tests/*` 无新变更）；历史因 `initdb` locale 环境为 BLOCKED，不以此充抵 Rust 证据 |

全量输出（逐 target）：

```
test result: ok. 496 passed; 0 failed; 1 ignored   (lib)
test result: ok.   0 passed; 0 failed              (空测试 target)
test result: ok.   5 passed; 0 failed              (bin)
test result: ok.  18 passed; 0 failed              (p0_production_validation)
test result: ok.   1 passed; 0 failed              (doctest)
```

合计 **520 passed / 1 ignored**，与 Round 06 的 518 相比 **+2**，正好等于本轮新增用例数。

---

## 3. 定向测试

| 模块 | 通过 | 过滤掉 | 说明 |
|---|---|---|---|
| `fill_identity` | **8** | 489 | Digest v2：分隔符碰撞、NULL vs 空串、`fee_rate_bps` 差异、集合顺序无关 |
| `fill_records` | **34** | 463 | 含本轮新增 `verify_matches_wal` 4 个断言分支；Round 06 为 33（+1） |
| `fill_wal` | **7** | 490 | 幂等 append、同 `trade_id` 异事实 → `Conflict`、损坏存档整体失败 |
| `settlement_repo` | **20** | 477 | **真实 PG**：`pnl_records` 关联、成交集合全量比较、额外/缺失/字段差异 → `Conflict`、同 token 单 settlement |
| `startup_gate` | **20** | 477 | Early Gate 仅基础设施；Recovery Gate `REQUIRED_STEPS`；`halted` 阻断 READY |
| `recovery` | **19**（1 ignored） | 477 | 含本轮新增 `test_recovery_report_distinguishes_conflict`；被忽略项为既有 `#[ignore]` |

> 定向过滤为 `cargo test <substring>`，与全量结果互不冲突（同一二进制重复执行）。

---

## 4. 本轮新增 / 变更测试

### 4.1 新增 `fast::fill_records::tests::test_verify_matches_wal_detects_set_differences`

覆盖 4 个分支：

| 场景 | 期望 |
|---|---|
| WAL 事实集合 == Ledger 集合 | `Ok` |
| Ledger 多一条（WAL 缺失） | `Err` |
| WAL 多一条（Ledger 缺失） | `Err` |
| 同 `trade_id`、不同 `filled_price` | `Err` |

> 该用例首次运行时**失败**，暴露真实缺陷：`rebuild_from_wal_facts` 用 `FillRecord::new(...)` 手工重建，丢失 `client_order_id` / `direction` / `fee_rate_bps`，导致 WAL 恢复后的 Ledger 与 WAL 身份不一致。修复为统一走 `FillRecord::from_fact(fact)`（同时是 `P1-01` 的一致性要求）。**这是本轮唯一一次“测试先失败、后修复”的记录，保留在此以证明测试有效而非空转。**

### 4.2 新增 `grpc::service::tests::test_recovery_report_distinguishes_conflict`

- 预置一笔 `tr-rc` 成交（`filled_price=0.5`）；
- `RecoveryPlan` 用同 `trade_id` 但 `price=0.9` 回放；
- 断言：`failed=1`、`applied=0`、`skipped=0`、`TradingGate == Halted`、原成交价**未被覆盖**。

> 修复前该路径会把“同 id 异事实”归入 `Skipped`（等价于当作重复成交放过），属**资金安全语义降级**；本轮改为 `Failed` + 持久 Halt。

### 4.3 受影响但未新增的用例

- `test_apply_recovery_rejects_empty_trade_id`：随 `apply_recovery` 重构保持通过（空/空白 `trade_id` 仍 fail-closed，订单不得被标记 `Filled`）。
- `startup_gate` 20 项：随 Early/Recovery 拆分保持通过，无回归。

---

## 5. 代码质量基线对比

| 指标 | Round 06 | Round 07 | 判定 |
|---|---|---|---|
| `cargo test` | 518 / 1 ignored | **520 / 1 ignored** | +2（新增用例） |
| clippy warnings（lib） | 21 | 21 | 无新增 |
| clippy warnings（lib test） | 19 duplicates | 19 duplicates | 无新增 |
| `fmt --check` hunk | 72 | 72 | 无新增（本轮新增代码已手工对齐 rustfmt；过程中曾升至 75，已回落） |
| `git diff --check` | 0 | 0 | 持平 |

本轮曾新增 1 条 clippy `cloned_ref_to_slice_refs`（`&[f1.clone()]`），已按建议改为 `std::slice::from_ref(&f1)`，warning 总数回落到基线。

---

## 6. 未执行 / 不可执行的验证（不计入通过）

| 项 | 原因 | 影响 |
|---|---|---|
| 交易所成交流水 **completeness reconciliation** | 无只读 API 凭证/沙箱，无历史窗口完整性保证 | `P0-02` 不能关闭：WAL 自洽 ≠ 与交易所一致 |
| **真实 OS 级进程 kill** 注入（WAL fsync 后、Ledger 后、PG COMMIT 中） | `main` 依赖钱包私钥 / CLOB 凭证 / 链上 RPC，测试环境无法启动生产 server | 崩溃恢复仅有“写后退出 + 故障注入”模拟，非进程级证据 |
| 真实生产 `settlement_id` 重放测试 | 上游无字段、无样本 | `P0-03` BLOCKED |
| 手续费权威口径与样本回放 | 无 maker/taker 费率与真实 trade payload | `P1-02` BLOCKED |
| Python `pytest` | 本轮未改 Python 契约；历史环境受限 | 不构成本轮阻断，但整仓发布前仍需补 |

---

## 7. 复现步骤

```powershell
# 1) 启动测试 PG（已存在则跳过 initdb）
$bin = "C:\Users\32389\AppData\Local\Temp\trading_db_test_pg\17.11.0\bin"
& "$bin\postgres.exe" -D "C:\Users\32389\AppData\Local\Temp\opencode\pgdata_r7" -p 55433 -h 127.0.0.1

# 2) 全量测试
cd "D:\WorkBuddyData\AI Weather\polymarket-rust\polymarket-rust"
$env:PROTOC = "C:/Users/32389/tools/protoc/bin/protoc.exe"
$env:TRADING_DATABASE_URL = "postgresql://postgres@127.0.0.1:55433/postgres"
cargo test --target x86_64-pc-windows-msvc

# 3) 定向
cargo test --target x86_64-pc-windows-msvc fill_records

# 4) 静态检查
cargo clippy --all-targets --target x86_64-pc-windows-msvc
cargo fmt --check
cd "D:\WorkBuddyData\AI Weather"; git diff --check
```

---

## 8. 结论

- 本轮代码改动在 **现有测试范围内 100% 通过**，且新增用例确实捕获并修复了一个真实身份丢失缺陷。
- 测试通过**不等于**资金安全已验证：`P0-02` 的交易所对账与进程级崩溃注入、`P0-03`、`P1-02` 仍缺外部证据。
- 不得据此标记 `VERIFIED` 或 `LIVE GO`。
