# T-22-R1 指令 — 未完成 settlement 扫描 NULL 口径补齐（2026-12-10）

> **性质**：审计方（WorkBuddy）出指令，OpenCode 执行。
> **依据**：T-22 复审（`docs/PHASE3_ROUND12_T22_REVIEW_2026-12-10.md`）说明点 2 裁定——`due_unfinished_settlements` 谓词比 0002 索引口径窄，漏掉「PENDING/RETRYABLE 且 `next_attempt_at IS NULL`」的行。
> **生产依据（审计方已实锤）**：`commit_settlement` 初建 INSERT（`settlement_repo.rs:343`）`status='PENDING'` 且**不含 `next_attempt_at` 列 → 该列为 NULL**。即「PENDING + NULL」是**生产写入的真实初始态**，当前扫描漏掉的正是最新入库、尚未排期的 settlement——最不该漏的一批。

---

## 0. 授权边界

| 项 | 规定 |
|---|---|
| **允许** | `src/fast/settlement_repo.rs`（仅 `due_unfinished_settlements` 一个查询的 WHERE 谓词）、测试文件（仅补 1~2 条用例） |
| **禁止** | 不改其他任何文件；不改 `mark_retryable` / `next_attempt_at` 写入逻辑；不改 0002 索引定义（扫描谓词与索引谓词口径不必一致——索引优化是另一回事，扫描正确性优先）；禁止顺手重构 |
| 状态 | 单 commit，标 `FIXED_PENDING_REVIEW` |
| 总闸 | `LIVE = NO-GO` |

---

## 1. T22R1-01（P0）谓词补齐

**位置**：`src/fast/settlement_repo.rs:815-817`

**现状**：

```sql
WHERE account_id = $1
  AND status IN ('PENDING', 'RETRYABLE')
  AND next_attempt_at IS NOT NULL        -- ← 漏掉 NULL 行
  AND next_attempt_at <= now()
```

**改为**：

```sql
WHERE account_id = $1
  AND status IN ('PENDING', 'RETRYABLE')
  AND (next_attempt_at IS NULL OR next_attempt_at <= now())
```

**语义**：未完成 settlement 的启动扫描 = 该账户所有 PENDING/RETRYABLE 行，无论是否已排期。NULL（尚未排期）同样视为「未完成」→ 启动报告必须暴露。

---

## 2. T22R1-02（P0）补 1 条测试

**用例**：`t22_r1_null_next_attempt_settlement_is_reported`

- 夹具：INSERT 一行 `status='PENDING'`、`next_attempt_at` 不赋值（NULL）；
- 断言：`due_unfinished_settlements` 返回包含该行（COUNT ≥ 1）；
- 对照断言：启动扫描后该行 `status` 仍为 `PENDING`、`attempt_count` 仍为 0（**不自动重试**红线复验）。

**回归**：有 env 全量 `cargo test` 0 failed（574+1 新增）；无 env failed 数如实报告（方案 A）。

---

## 3. 交付要求

1. 单 commit：`fix(mt-p304): T-22-R1 未完成 settlement 扫描补 NULL next_attempt_at 口径`。
2. 附：新用例输出（`--nocapture`）+ 有/无 env 全量对照 + `git show --name-only`（**恰好 2 个文件**）。
3. 标 `FIXED_PENDING_REVIEW`。

---

## 4. 复审重点（供 WorkBuddy）

1. 文件数恰好 2（repo + 测试）。
2. 谓词精确符合 §1（`IS NULL OR <= now()`）。
3. 新用例含「不自动重试」对照断言。
4. 全量无回归。

---

## 5. 终态

`LIVE = NO-GO`；T-22-R1 闭合后 T-22 复审的说明点 2 整改完成，MT-P3-04 的 FIXED 状态不受影响（本补丁为其扫尾）。其余 Finding 不变。
