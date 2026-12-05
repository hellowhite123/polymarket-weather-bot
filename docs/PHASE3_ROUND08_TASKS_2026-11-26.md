# Phase 3 / Round 08 任务指令（OpenCode 实施）

- **编制**：WorkBuddy（旺财，独立审计方）——本文件只下达任务与验收标准，不实施代码改动
- **日期**：2026-11-26
- **执行者**：OpenCode（唯一工程实施者）
- **前置状态**：HEAD `4188e94`；DEC-0007/0008/0009 已 Human 追认；**DEC-0010 Human 确认同 token 单结算不变量，T-01 全量解锁**
- **全局约束**：任何提交不得关闭 Finding、不得改台账状态语义；`LIVE = NO-GO` 维持；禁止 `git add .` / `git reset` / `git clean` / `git rebase`；分项 commit

---

## §0 实施顺序（ROI 排序）

| 序 | 任务 | Finding | 严重度 | 依赖 |
|---|---|---|---|---|
| 1 | T-01 同 token 并发结算串行化（全量） | R7-REV-001 | **P0** | DEC-0010 ✅ 已解锁 |
| 2 | T-02 收尾：Fatal Shutdown + 启动隔离 | R7-REV-003 | P1 | DEC-0007 ✅ 已追认 |
| 3 | T-04 投影规范化统一 quantize | R7-REV-012 | P2 | DEC-0008 ✅ 已追认 |
| 4 | T-08 orders 账户隔离只读调查 | R7-REV-010 | P2 | 无（只读） |
| — | T-07 / migration 0005 / P0-02 / P0-03 / P1-02 / P1-13 | — | — | **未解锁，禁止实施**（见 §6） |

T-01 / T-02 收尾 / T-04 三者互不依赖，可并行分支实施；T-08 随时穿插。

---

## §1 T-01：同 token 并发结算串行化（R7-REV-001，P0）

**依据**：DEC-0010（Human 确认业务不变量）+ GPT Q3 技术方案。

### 1.1 实施步骤（严格按序）

1. **Advisory lock（第一步，可独立提交）**
   - 修改文件：`src/fast/settlement_repo.rs` → `commit_settlement`
   - 在事务获取后、token 守卫 SELECT 之前加锁：
     `SELECT pg_advisory_xact_lock(hashtextextended($1 || ':' || $2, 0))`（锁键 = `account_id:token_id`）
   - 锁协议要求：全仓所有写 `accounting_effects` 的路径必须同键同序（先核实除 `commit_settlement` 外是否还有写入点，报告列出）。

2. **双 settlement_id 并发测试（第二步，先于唯一约束）**
   - 真实 PG（`TRADING_DATABASE_URL`，失败即 panic，不允许静默 SKIP）
   - 两个并发任务同一 `(account_id, token_id)` 不同 `settlement_id` 提交：
     - 恰一个 `Applied`，另一个 `Conflict`（不得 Both Applied / Both Error / 死锁超时放任）；
     - 终态 `accounting_effects` 中 `(account_id, token_id)` 行数 ≤ 1；
     - 无孤儿 `pnl_records`（关联到失败 sid 的行必须随事务回滚）；
     - 重复运行 N=20 次无穿透（借 Round 05 Order Dedup 的并发测试模式）。
   - 位置：优先 `src/fast/settlement_repo.rs` 测试模块（Rust，复用 pg_test_support）；`db/tests/test_trading_schema.py` 的 Python 并发用例可同步补，但 Rust 用例为准。

3. **Migration 0004 唯一约束（第三步，仅在第 2 步测试通过后）**
   - 新增 `db/migrations/0004_account_token_unique.up.sql` / `.down.sql`：
     `CREATE UNIQUE INDEX uq_accounting_effects_account_token ON accounting_effects (account_id, token_id);`
     （`accounting_effects` 写入即结算生效语义，全表唯一；若核实存在非结算写入路径，改为部分索引并在报告说明）
   - `CHECKSUMS.txt` 登记（跑 `db/tests/test_migration_checksums.py` 必须过）
   - 唯一索引违例在 `commit_settlement` 中映射为 `SettlementRepoError::Conflict`（不得向上抛裸 PG 错误/500）。

### 1.2 禁止

- 不得删除或放宽现有 token 守卫 check-then-act（三层防御纵深：守卫 + advisory lock + 唯一索引）；
- 不得用 `ON CONFLICT DO NOTHING` 吞掉唯一违例；
- 不得在测试通过前应用 migration 0004。

### 1.3 验收

- [ ] 锁键与锁协议全写入路径一致（报告列出所有写入点）
- [ ] 双 sid 并发测试：恰一 Applied / 一 Conflict，N=20 无穿透，(account,token) ≤ 1，无孤儿 pnl_records
- [ ] migration 0004 + CHECKSUMS + 违例 → Conflict 语义
- [ ] `cargo test`（真实 PG）全绿；`git diff --check` 干净
- [ ] 完成后状态：R7-REV-001 `OPEN → FIXED_PENDING_REVIEW`，交审计方复审

---

## §2 T-02 收尾：Fatal Shutdown + 启动层人工隔离（R7-REV-003，P1）

**依据**：DEC-0007（两层保护，已 Human 追认）。

### 2.1 必做行为

1. **进程层**：`halt_persisted` 返回 `MemoryOnly` 时，生成 fatal error 并**传播至服务生命周期管理层**——由它负责：停止消费、关闭交易入口、受控进程退出（非零退出码）、保留故障日志。**禁止在 `settlement_repo.rs` / 底层库直接 `std::process::exit()`**。
2. **Sidecar 痕迹**：退出前 best-effort 写 `halt_sidecar.json`（工作目录，含 trade_id/原因/时间戳）；写失败不阻断退出，但须日志记录。
3. **启动层**（已有机制，核实并在报告确认）：重启后 Recovery Gate 重新执行；持久化 Halt 存在 → 拒 READY；`settlement_gate_state` 不可读 → 拒 READY。**交易所完整性对账（P0-02）未解决前，不得自动解除隔离**——当前 `wal_step` 恒 Unavailable 已天然满足，报告需显式声明这一点。

### 2.2 六项验收测试

| # | 场景 | 预期 |
|---|---|---|
| 1 | WAL append 失败，Halt 持久化成功 | 持久化 Halt；禁新单；`settlement_gate_state.halted=true`（已有，回归确认） |
| 2 | WAL append 失败，Halt 返回 MemoryOnly | 进程进入致命关闭流程（生命周期层收到 fatal；可用测试断言"关闭流程被触发"而非真 exit） |
| 3 | WAL fsync 失败，Halt 返回 MemoryOnly | 同 #2 |
| 4 | 重启后持久化 Halt 存在 | Recovery Gate 拒 READY |
| 5 | 重启后无法证明成交完整性 | 拒 READY（`wal_step` Unavailable 声明） |
| 6 | 恢复检查全部通过 | 按正常门禁继续 |

### 2.3 验收

- [ ] fatal error 传播路径代码审查通过（无底层 exit）
- [ ] sidecar 文件写入 + 测试
- [ ] 6 项测试全过（真实 PG 部分不得 SKIP）
- [ ] 完成后：R7-REV-003 `IN_PROGRESS → FIXED_PENDING_REVIEW`，交审计方复审

---

## §3 T-04：投影规范化统一 quantize（R7-REV-012，P2）

**依据**：DEC-0008（方案 A + GPT 约束）。

### 3.1 前置核实（先写核实结论，再动代码）

在报告中逐项给出结论与证据：
1. `quantize` 缩放因子与各字段有效精度（PRICE_SCALE=6 / SIZE_SCALE=6 / FEE_SCALE=6 / FEE_RATE_SCALE=4 与 DB 列 NUMERIC(10,6)/NUMERIC(20,6)/NUMERIC(20,6)/NUMERIC(10,4) 对齐确认）；
2. 负数舍入行为（half-away-from-zero 一致性）；
3. 最大/最小值边界（DB NUMERIC(20,6) 上限 ~9.9×10¹³ vs quantize 1e12 guard——guard 更严，无越界，需显式确认）；
4. `1e12` guard 适用字段清单；
5. f64 → 十进制文本的精度损失点（fact.fee_rate_bps `v as f64` 转换等，列出即可，不在本轮扩范围）；
6. **红线确认**：规范化后文本长度/精度不超过 PG 列存储能力——已确认则引用，不足则先提迁移方案（本轮预期：不需要迁移）。

### 3.2 实施

- `src/fast/fill_projection.rs`：`num()` 弃用 `format!("{:.6}")`，改调 `fill_identity::quantize`（按字段选 scale：price→6、size/fee→6、fee_rate_bps→4）。
- 不得通过放宽冲突比较解决差异；不得静默增加小数位。

### 3.3 八类必测

正负 half-way 边界 / 六位以上价格 / 六位以上数量 / 极小值（0.0000005 类）/ 1e12 guard 边界（含超限明确拒绝）/ **真实 PG 写入-读取往返** / Digest 与 Projection 同输入同输出 / 不同原始事实不得因舍入相同被错误合并（如 0.1234565 与 0.1234564 各自独立入账）。

### 3.4 验收

- [ ] 前置核实 6 项结论入报告
- [ ] 8 类测试全过（含 PG 往返）
- [ ] 完成后：R7-REV-012 `OPEN → FIXED_PENDING_REVIEW`，交审计方复审

---

## §4 T-08：orders 账户隔离只读调查（R7-REV-010，P2）

- **只读，零代码改动**：输出调查报告（新增 docs 文件即可），覆盖——历史重复数据查询（若库可用）、外键关系、唯一索引、**所有** UPSERT 路径、**所有**按 `client_order_id` 查询的路径、订单↔成交投影关系、多账户测试缺口清单。
- 结论给出 migration 0005 设计草案（`(platform, account_id, client_order_id)`），标注实施前置检查清单。
- **migration 0005 实施需 Human 批准，本轮禁止。**

---

## §5 通用交付要求（每任务必守）

1. 报告格式沿用 §13 模板（修改文件/函数/原因/语义变化/迁移/配置/新增测试/命令/退出码/结果/未解决/外部依赖/状态）。
2. 测试分列记录，不得混淆：`cargo test` / `cargo clippy --all-targets` / `cargo fmt --check`（**基线 80 hunk，新增必须为 0**）/ `python db/tests/test_migration_checksums.py` / `python -m pytest -q`（**未运行须保留声明**，不得用 Rust 结果替代）。
3. 真实 PG 测试：无 DSN 必须 panic，不得静默 SKIP（R7 审计规则）。
4. 每项任务单独 commit；commit message 不得写 "close/fix finding #ID 完成"，状态变更由审计方在复审后改。
5. 实施中如发现本指令与代码事实冲突（如存在第二个 accounting_effects 写入路径），**停下来报告**，不得自行变更方案。

## §6 未解锁事项（禁止实施）

| 事项 | 解锁条件 |
|---|---|
| T-07（`MARKET_EVENTS_ENABLED` production 默认值） | Human 裁决（默认开启 vs 显式配置+部署清单） |
| migration 0005（orders 唯一键） | Human 批准（T-08 报告后） |
| P0-02 交易所对账 / P0-03 settlement_id 来源 / P1-02 手续费口径 / P1-13 TLS | 外部依赖，维持 BLOCKED 登记 |
| R7-REV-008（投影校验补 4 字段） | 排在 T-04 之后（同一文件，避免冲突）；本指令暂不启动 |

— 编制：旺财（WorkBuddy），2026-11-26

---

# §7 追加指令：migration 0005（R7-REV-010，2026-11-26 夜，DEC-0011 已解锁）

**批准**：Human 批准 migration 0005（T-08 调查已交付）。预检与回滚演练由审计方在测试库完成（见下），实施归 OpenCode。

## 7.1 审计方预检与演练结论（测试库 127.0.0.1:55433，只读 + 单事务 ROLLBACK）

| 项 | 结果 |
|---|---|
| (platform, client_order_id) 重复组 | **0**（47 行 orders） |
| 跨账户同 client_order_id 冲突组 | **0** |
| NULL / 空 client_order_id | 0 / 0 |
| 现有唯一约束 | `uq_orders_platform_client UNIQUE (platform, client_order_id)` 确认 |
| 事务内 `DROP CONSTRAINT` + `CREATE UNIQUE INDEX`（3 列） | **成功，原子换约束** |
| 新索引放行跨账户同 client_order_id | ✅（A=64/B=65 两行并存） |
| 新索引拒绝同账户重复（SQLSTATE 23505，约束名正确） | ✅ |
| ROLLBACK 后旧约束恢复、演练数据零残留 | ✅ |

**注**：以上为测试库结论；生产库执行前仍须跑同一预检（生产连接就绪后）。

## 7.2 OpenCode 实施要求

1. `db/migrations/0005_orders_account_unique.up.sql`（模式按已验证演练）：
   ```sql
   BEGIN;
   ALTER TABLE orders DROP CONSTRAINT uq_orders_platform_client;
   CREATE UNIQUE INDEX uq_orders_platform_account_client
       ON orders (platform, account_id, client_order_id);
   INSERT INTO schema_migrations (version, name, checksum)
   VALUES (5, 'orders_account_unique', 'sha256:see-db/migrations/CHECKSUMS.txt');
   COMMIT;
   ```
   down.sql 反向（DROP INDEX + 重建原 CONSTRAINT + 删 v5）。0001 的 D-4 注释（"client_order_id 全局唯一"）**不可改**（已应用迁移冻结），在 0005 头注释中声明其已过时。
2. **两处 `ON CONFLICT` 同步改三列目标**：`fill_projection.rs:198`、`settlement_repo.rs:1118`（先 git grep 复核只有这两处）。
3. **多账户测试**（真实 PG）：同 client_order_id 跨两账户投影/结算 → 各挂各单互不冲突；同账户重复 → 幂等不挂错。Python `test_trading_schema.py` 补 orders 多账户用例。
4. `pg_test_support.rs` 与 Python `UP_MIGRATIONS` 加入 0005；`test_migration_checksums.py` 9/9。
5. 回滚演练（测试库）：应用 0005 → 验证新约束行为 → 执行 down.sql → 验证旧约束恢复——作为交付证据写入报告。
6. **禁止**：修改/合并不同账户历史订单；改已应用迁移；ON CONFLICT 语义静默放宽。

## 7.3 验收

- [ ] 0005 up/down + CHECKSUMS 9/9；两 UPSERT 点三列化；多账户用例通过；回滚演练证据
- [ ] 全量 `cargo test` 绿；fmt 80 基线新增 0；`git diff --check` 干净
- [ ] 完成后 R7-REV-010 `OPEN → FIXED_PENDING_REVIEW`，交审计方复审（复审含独立复跑 + 生产预检 SQL 复核）

## 7.4 锁窗口评估（审计方实测，2026-11-26 夜）

同构 100 万行基准：`DROP CONSTRAINT` ~0s（ACCESS EXCLUSIVE）+ `CREATE UNIQUE INDEX` 1.94s（SHARE），单事务合计锁窗口 **1.94s（读写全阻塞）**；CONCURRENTLY 对照 2.69s 不阻塞。**维持原子单事务版本**，不采用 CONCURRENTLY（不能跑在迁移事务内、中断留 INVALID 索引）。时长近似线性（约 2s/百万行）；执行选低活跃窗口，阻塞期间新单排队、释放后 flush（下单幂等键在，重试安全）。**例外**：生产 orders 超 1000 万行时须重做 CONCURRENTLY 两步编排方案。

---

# §8 Round 09 追加指令：P0-02 / P0-03（2026-11-30，依据证据包 PHASE3_P0-02_P0-03_EVIDENCE_2026-11-30.md）

## 8.1 T-11：settlement_id 生产者（P0-03，等 DEC-0012 Human 签署后启动生产写入）

1. market 频道订阅增加 `market_resolved` opt-in；解析 `market`/`winning_asset_id`/时间戳；按 DEC-0012 派生 settlement_id。
2. gamma-api 兜底轮询器：对本地未结算且 `closed&resolved` 的 market 拉取结算态，同规则派生（双源同 ID 天然幂等，先到为准）。
3. 接线 `mark_settled_with_identity(token_id, outcome, settled_at, Some(settlement_id))` → service `apply_settlement`（现有 fail-closed 路径不动）。
4. 测试：同事件重放 ID 稳定（100 次派生一致）；ws 重推幂等（重复 settlement 走 AlreadyApplied）；gamma 双源一致；缺失字段拒绝。
5. **门禁**：DEC-0012 未签署前，代码可合并但 production 走派生 ID 的路径保持 feature-flag 关闭（默认 None 现状）。

## 8.2 T-10：交易所完整性对账 + 进程级 kill 测试（P0-02 缺口）

1. 接线 `reconcile_token_completeness`：对账器按 token 水位线（PG 持久化）增量拉 data-api `/trades`（复用 market_events 现有解析/分页），与 WAL 集合按 transaction_hash 比对；Gap/Unknown 三态沿用现有语义；Gap → 告警 + Halt 策略按现有 fail-closed 体系接线（不许自动补账）。
2. kill 测试（paper）：脚本化 `TRADING_ENV=paper` + 本地 PG + 本地 WAL；注入 N 笔成交 → SIGKILL → 重启 → 断言：WAL replay 事实数=N、Ledger 一致、Recovery Gate 按既有语义放行 paper。
3. 测试证据：对账差集注入用例（伪造交易所多一笔/少一笔）；kill 测试前后日志。

## 8.3 通用（同 §5）

分项 commit；真实 PG 测试禁静默 SKIP；fmt 80 基线新增 0；pytest 未运行声明保留；不得借 commit 关闭 Finding。
