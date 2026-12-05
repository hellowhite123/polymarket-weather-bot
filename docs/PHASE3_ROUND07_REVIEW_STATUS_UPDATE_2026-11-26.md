# Phase 3 / Round 07 独立复审状态更新

> **归档说明**：本文为 GPT 交叉复审书面结论（2026-11-26 晚），由用户转交。经 WorkBuddy（审计方）逐项核对，与当前台账（commit `7e85990`）完全一致，原样归档。核对要点：fmt 基线 80/80/新增 0（审计方已用独立 worktree 在 `6c4370d` 复核）；Finding 账本 VERIFIED 4 / IN_PROGRESS 1 / OPEN 6 与 `PHASE3_ROUND07_BUG_TRACKER_UPDATE.md` §四 一致；DEC-0007/0008/0009 已入库 DECISIONS.md。

---

# Phase 3 / Round 07 独立复审状态更新

**更新日期：** 2026-11-26
**项目分支：** `feature/trading-database`
**当前总体判定：** CHANGES_REQUESTED
**实盘状态：** LIVE = NO-GO

---

# 一、对 GPT 审查质疑的独立核实

## 1.1 `cargo fmt --check` 基线核实

**结论：本轮没有新增格式问题。**

通过独立 worktree，在 `6c4370d` 基线执行 `cargo fmt --check`，并与当前工作区结果进行比较。

| 检查对象 | Hunk 数量 |
|---|---:|
| `6c4370d` 基线 worktree | 80 |
| 当前工作区 | 80 |
| 本轮新增 | 0 |

核实结果：

- 之前报告的 72 hunk 计数不准确。
- 正确基线数量为 80 hunk。
- 当前工作区同样为 80 hunk。
- 本轮新增格式问题为 0。
- 已要求 OpenCode 更正历史报告口径。

**最终判定：**

本轮没有引入新的格式问题，不应将该项作为本轮整改的阻塞理由。

R7-REV-004、R7-REV-005、R7-REV-009 的 VERIFIED 状态不受影响。

## 1.2 Python pytest 未运行

当前尚未执行：

```bash
python -m pytest -q
```

原因：

本机 Python 3.14 环境缺少 pytest、psycopg2、testing.postgresql 等测试依赖。

处理原则：

- 必须保留为交付限制。
- 不得将 Rust 测试结果替代 Python 测试结果。
- 后续应在具备完整 Python 测试依赖的环境中补跑。
- 在补跑前，不得声称 Python 测试全部通过。

---

# 二、当前 Finding 账本

截至 2026-11-26，本轮 Finding 状态如下：

| 状态 | 数量 | Finding |
|---|---:|---|
| VERIFIED | 4 | R7-REV-006、R7-REV-004、R7-REV-005、R7-REV-009 |
| IN_PROGRESS | 1 | R7-REV-003 |
| OPEN | 6 | R7-REV-001、R7-REV-007、R7-REV-008、R7-REV-010、R7-REV-011、R7-REV-012 |

## 2.1 VERIFIED

- R7-REV-006：Windows DACL 损坏及文件入库问题。
- R7-REV-004：WAL 归档轮转 fail-closed。
- R7-REV-005：结算身份字段字符集校验。
- R7-REV-009：Migration checksum 修复。

## 2.2 IN_PROGRESS

- R7-REV-003：WAL append/fsync 失败后的持久化 Halt。

当前仍需完成 DEC-0007 两层保护和六项测试。

## 2.3 OPEN

- R7-REV-001：同 Token 不同 Settlement ID 并发竞争。
- R7-REV-007：交易所成交完整性对账未接入生产。
- R7-REV-008：FillProjection 成交事实冲突校验不完整。
- R7-REV-010：orders 唯一键缺少 account_id。
- R7-REV-011：生产成交摄取依赖非默认配置开关。
- R7-REV-012：FillProjection 数值精度可能改变原始成交事实。

**注意：**

R7-REV-001 目前等待 T-00 上游业务证据，不是单纯等待 OpenCode 编写代码。

R7-REV-003 已有部分实施，但尚未完成两层保护和全部验收测试。

---

# 三、下一阶段优先整改任务

## P0 / P1 优先级

### 3.1 第一优先级：DEC-0007 / R7-REV-003

目标：

完整解决 WAL append/fsync 失败后，持久化 Halt 失败所产生的系统安全问题。

必须固化两层保护：

**第一层：持久化 Halt**

当持久化 Halt 成功时：

- 系统进入持久化隔离状态。
- 禁止继续接受交易。
- 重启后仍然能够识别隔离状态。

**第二层：Fatal Shutdown**

当 `halt_persisted()` 返回 `MemoryOnly` 时：

- 不得继续运行交易服务。
- 立即停止接受新订单和新成交处理。
- 将错误升级为服务级 Fatal Shutdown。
- 由服务主生命周期负责受控关闭。
- 不得将 MemoryOnly 当作持久化成功。

**重启恢复要求：**

1. 重启必须重新执行 Recovery Gate。
2. 检查 WAL、Ledger 和数据库一致性。
3. 无法证明成交事实完整性时，不得 READY。
4. 不得因为进程重启成功而自动解除隔离。
5. 交易所完整性对账未完成时，必须保留相应恢复限制。

必须完成六项测试，覆盖持久化成功、MemoryOnly、append 失败、fsync 失败、重启恢复和无法证明成交完整性等情况。

完成后：

`IN_PROGRESS -> FIXED_PENDING_REVIEW`

由独立审计者复核。

### 3.2 第二优先级：R7-REV-012 / T-04

目标：

统一 FillProjection 与 Digest 的数值规范化规则。

已批准方案：

**方案 A：`num()` 复用现有 `quantize()` 规范化规则。**

不得交给 PostgreSQL 隐式舍入。

实施前必须核实：

- `quantize()` 的缩放因子和有效精度。
- 正数和负数的舍入行为。
- 最大值和最小值边界。
- `1e12` guard 的适用范围。
- PostgreSQL Numeric 字段的实际 precision / scale。
- f64 转十进制字符串时是否仍存在精度损失。

统一规范化链路：

`FillFact -> Digest -> WAL -> PostgreSQL Projection`

必须增加：

1. 正数和负数 half-way 边界测试。
2. 超过六位小数的价格测试。
3. 超过六位小数的数量测试。
4. 极小值测试。
5. `1e12` guard 边界测试。
6. PostgreSQL 写入和读取往返测试。
7. Digest 与 Projection 规范化一致性测试。
8. 不同原始成交事实不得因舍入后相同而被错误合并。

注意：

不得通过放宽冲突比较解决精度差异。

不得任意增加小数位数而不核实 PostgreSQL 实际存储能力。

完成后：

`OPEN -> FIXED_PENDING_REVIEW`

由独立审计者复核。

---

# 四、R7-REV-001：T-00 业务证据要求

当前仍维持 BLOCKED。

需要取得以下上游证据：

| 证据 | 需要回答的问题 |
|---|---|
| Market / Condition / Token 映射 | 一个 Token 是否始终对应一个结算对象？ |
| 正常 Settlement 样本 | 同一 Token 正常结算时，上游如何标识 Settlement？ |
| 争议或改判样本 | 争议后是否可能出现新的 Settlement ID？ |
| 分批结算样本 | 是否可能对同一 Token 分批结算？ |
| 重放样本 | 同一个 Settlement 事件重放时，ID 是否稳定？ |
| 多账户样本 | 同一个 Token 在不同 account 下的结算关系是什么？ |

在证据到位之前：

- 不增加同 Token 全局唯一约束。
- 不放宽现有结算守卫。
- 不合并不同 Settlement ID。
- 不自行生成 Settlement ID。
- 不将 advisory lock 的加入视为业务不变量已经成立。

技术方案仍然认可：

- PostgreSQL transaction-level advisory lock。
- 数据库唯一约束作为最终防线。
- 所有结算写入路径采用一致锁协议。
- 使用真实 PostgreSQL 并发测试。

但数据库唯一约束必须等待业务不变量确认。

---

# 五、orders 账户隔离问题

R7-REV-010 可以独立开展只读调查。

方向性建议：

```text
(platform, account_id, client_order_id)
```

需要检查：

- 历史重复数据。
- 外键关系。
- 唯一索引。
- 所有 UPSERT。
- 所有 SELECT 查询。
- 订单与成交投影关系。

后续可考虑通过 Migration 0005 实施。

不得修改或合并不同账户的历史订单。

---

# 六、格式与测试交付记录

已同步写入 `MASTER_TASKS.md` §7.12.4（Formatting Baseline Verification — 2026-11-26）：

- Baseline commit: `6c4370d`
- Baseline worktree: `cargo fmt --check` = 80 hunks
- Current worktree: `cargo fmt --check` = 80 hunks
- Newly introduced formatting hunks: 0
- Previous report count (72): corrected as inaccurate
- Conclusion: No new formatting regression introduced by Round 07 changes.
- Python pytest: Not run; recorded as delivery limitation.
- Verification status: Independently compared.

测试结果必须分别记录，不得混淆：

| 测试 | 当前结果 |
|---|---|
| `cargo test` | 523 passed / 1 ignored |
| `cargo clippy --all-targets` | exit 0，21 条 / 19 条重复 baseline warnings |
| `cargo fmt --check` | exit 1，基线 80 hunk，当前 80 hunk，本轮新增 0 |
| `python db/tests/test_migration_checksums.py` | 通过 |
| `python -m pytest -q` | 未运行 |
| `git diff --check` | 通过 |

---

# 七、下一轮实施顺序

1. T-02：补齐 Fatal Shutdown 和启动隔离测试。
2. T-04：实施方案 A，完成数值规范化和 PostgreSQL 往返测试。
3. T-03、T-05、T-06：继续保留 VERIFIED，不重复实施。
4. T-00：等待上游业务证据，不继续修改业务逻辑。
5. T-08：可以开展独立只读调查，暂不急于实施迁移。
6. T-07、T-09：按照后续审计计划继续整改。

---

# 八、最终审计结论

本次独立基线核实有效消除了 `cargo fmt --check` 的审查争议。

本轮没有新增格式问题，R7-REV-004、R7-REV-005、R7-REV-009 的 VERIFIED 状态不受影响。

当前最重要的资金安全整改仍然是：

1. R7-REV-003：持久化 Halt 失败后的 Fatal Shutdown 和恢复隔离。
2. R7-REV-012：FillProjection 与 Digest 数值规范化一致性。
3. R7-REV-001：等待上游业务证据，确认同 Token 单结算不变量。

**总体判定：CHANGES_REQUESTED**

**实盘状态：LIVE = NO-GO**

本轮整改目标是证明资金事实完整性和系统恢复安全，而不是尽快清空 Finding 数量。
