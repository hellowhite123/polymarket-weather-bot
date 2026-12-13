# T-22 独立复审报告 — MT-P3-04 启动恢复三项接线

- **复审方**：WorkBuddy（独立审计）
- **日期**：2026-12-10
- **被审**：OpenCode T-22 交付（HEAD `d6c84b3`，`b631f1c` + `d6c84b3` 两 commit）
- **方法**：git/迁移红线核验 + 源码逐行 + **审计方亲跑**（有/无 env 全量、T22 六场景、门禁 28 项）+ 红线 grep

---

## 0. 结论

**✅ APPROVE — MT-P3-04 判 FIXED（代码+测试+运行时证据齐备），startup_gate 三项 unavailable 归零，G1 账务门代码侧 100% 清除。**

OpenCode 的 3 个说明点：① 接受；② **裁定按扩展口径整改**（本轮原则性通过，整改列入 T-22-R1 小补丁）；③ 接受（沿用 T-21 裁定）。另发现一处需甄别的红线嫌疑已排除（见 §3.2）。

---

## 1. 迁移与红线核验（全部通过）

| 红线 | 核验 | 结果 |
|---|---|---|
| 0001~0006 零改动 | `git diff --name-only 9d9126d..HEAD -- db/migrations/000{1..6}*` → 空 | ✅ |
| 0007 只新增表 | up：`CREATE TABLE fill_ingest_state`（PK (account_id, token_id)，seq CHECK ≥0）+ schema_migrations 登记；down 成对 | ✅ |
| 启动路径无自动修复 | grep `UPDATE settlements` / `mark_retryable` / `INSERT INTO accounting_effects` → 启动路径零命中（唯一 INSERT 在 `#[tokio::test]` 夹具内，`startup_gate.rs:1363`，已逐行确认） | ✅ |
| 三项 unavailable 归零 | grep "MT-P3-04 未实现" → **零残留** | ✅ |
| `fill_wal.rs` / Python / proto 未动 | 文件清单 | ✅ |

---

## 2. 审计方亲跑（全部与报告一致）

| 项 | OpenCode 报告 | 本审计复跑 | 一致 |
|---|---|---|---|
| T22 六场景 | 6 passed | **6 passed（0.39s）**：all_green / watermark_advanced / conflict_fails_closed / pnl_restored / missing_effect_halts_without_backfill / pending_blocks_and_does_not_retry | ✅ |
| startup_gate 全量 | 28 passed | **28 passed**（20 原有 + T21 2 + T22 6，无回归） | ✅ |
| 有 env 全量 | 574 / 1 / 0 | **544+0+11+18+1 = 574 / 1 / 0**（lib 6.13s） | ✅ |
| 无 env 全量（方案 A） | 487 / 57 failed / 0 SKIP | **FAILED. 487 passed; 57 failed**（4.67s） | ✅ |
| already_applied | 3 passed | 3 passed | ✅ |

**fail-closed 三态实测**：`recovery_steps` 新输出中三项真实 Failed（projection conflict / accounted missing effect / pending settlement）——不再是硬编码字符串。

---

## 3. 三个说明点裁定

### 说明 1：FillFact 无 per-fact seq，改为「水位高于存储即整组幂等 project()」 — **✅ 接受**

核实：`project()` 本身幂等（已存在只校验、仅补缺失），整组调用不会重复写入；重复启动 `inserted=0` 已有测试覆盖。水位仍单调推进，语义正确。

### 说明 2：`next_attempt_at IS NULL` 的 PENDING/RETRYABLE 不纳入扫描 — **⚠️ 原则通过，列入整改**

**本审计核验**：`settlement_repo.rs:816` 谓词为 `next_attempt_at IS NOT NULL AND next_attempt_at <= now()`；0002 的 `idx_settlements_retry_due` 索引谓词只有 `status IN ('PENDING','RETRYABLE')`（无 NOT NULL 条件）——**扫描口径比既有索引口径更窄**。

**裁定**：从账务安全角度，`PENDING/RETRYABLE` 但 `next_attempt_at IS NULL` 的行同样是「未完成 settlement」——启动恢复的职责是**发现并报告**，NULL 行更不该漏。要求 **T-22-R1 小补丁**：谓词改为 `status IN ('PENDING','RETRYABLE') AND (next_attempt_at IS NULL OR next_attempt_at <= now())` + 补 1 条 NULL 行场景测试。单文件单查询级改动。

### 说明 3：「进程级」驱动抽出的装配函数 — **✅ 接受**（沿用 T-21 裁定：main 在恢复段前强制 keystore，spawn 无法到达语义验证；全链路 E2E 另立任务）

### 附：flake 披露 — **✅ 接受**

`test_identity_concurrent_get_or_create` 的 `tuple concurrently updated` 为 PG 并发目录更新的一次性竞态，单测复跑通过、最终全量 0 failed；与本轮改动无关。OpenCode 如实披露而非掩盖，符合治理纪律。

---

## 4. 状态变更

| 项 | 原状态 | 新状态 |
|---|---|---|
| **MT-P3-04** | ⬜ TODO（未批准） | ✅ **FIXED_PENDING_REVIEW → FIXED（本轮复审）**；T-22-R1（NULL 口径）列小补丁 |
| startup_gate 三项 recovery | Unavailable | ✅ 真实接线（Ok/Failed 动态产出） |
| P0-RISK-001 跨重启持久化子项 | BLOCKED | ✅ 解除（生产结算源部分仍卡 UMA） |

**不变**：`LIVE=NO-GO`；P0-RISK-001 PARTIAL（UMA 部分）；P0-RISK-002 / RISK-003[Intraday] OPEN；P0-03[R10] BLOCKED；T12-08 P1/OPEN；DEC-0013 PROPOSED。

---

## 5. 🎯 G1 账务门：代码侧 100% 清除

```text
G1 账务门构成（逐项状态）：
  ✅ FillWal 装配/replay/挂载         P0-02[R10] VERIFIED
  ✅ already_applied 集合身份          P0-01[R10] VERIFIED + PG 运行时证据
  ✅ completeness reconciliation      T-21 接线 + 六场景
  ✅ 启动恢复三项                      MT-P3-04 FIXED（本轮）
  ✅ 持久化 Halt 闩锁                  0002 + 测试锁定
  ⬜ completeness 真实数据验证         待 B5 L2 凭据（Human）
  ⬜ 生产结算源                        待 C 线 UMA 调查（外部）
剩余 Human 输入：B5 凭据 / D2 拍板 / MT-P3-04 已批✅ / 湿度 std 已批✅
```

**历史 P0 保持 8/12**（MT-P3-04 是任务级而非 Finding 级，不计入 P0 计数；P0-RISK-001 需 UMA 解除后才可判）。

---

## 6. 下一步

1. **T-22-R1 小补丁**（可随下轮捎带）：NULL next_attempt_at 口径扩展 + 1 条测试。
2. **Human 输入**：B5 L2 凭据（解锁 completeness 真实数据验证 + P0-03[R10]）；D2 WS 挂机拍板。
3. **C 线 UMA 专项**：P0-RISK-001 生产结算源的唯一剩余依赖，可启动。
4. 治理债：T17-FC-001（None→0.5）待排期。
