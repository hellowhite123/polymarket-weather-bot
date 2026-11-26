# BUG_TRACKER 更新建议（Round 07 独立审计产出）

- **来源**：WorkBuddy 独立审计（2026-11-26），对应 `PHASE3_ROUND07_FINDINGS.md`
- **规则**：不得自动升级 FIXED_PENDING_REVIEW → VERIFIED；每项含状态、证据、解除条件

---

## 一、建议新增登记（§二-M 追加）

### R7-REV-001｜P0｜OPEN（T-01 已解锁，DEC-0010）

- **同 token 不同 settlement_id 并发结算缺数据库级串行化；双 sid 并发测试不存在**
- 证据：settlement_repo.rs token 守卫为 check-then-act（旁路证据：diff 归档 5769-5787）；0001 schema 无 (account_id, token_id) 唯一约束（直读 :327/:352）；现有测试只覆盖同 sid 并发 / 串行双 sid（diff 归档 7082-7110、7756-7777；test_trading_schema.py:923-969）
- ~~缓解：~~ 不变量已由 **DEC-0010（Human 确认 2026-11-26）** 锁定 → 实施路径：advisory lock（一致锁键 hash(account_id:token_id)）+ 双 sid 真实 PG 并发测试 + migration 0004 唯一约束（测试通过后）+ 违例映射 Conflict 语义
- 解除条件：T-01 完成（锁协议 + 并发测试 + 0004）并独立复审
- 实盘影响：是（准入前置）

### R7-REV-003｜P1｜IN_PROGRESS（GPT 裁决 2026-11-26 晚）

- **durable Halt 已落地（service.rs:1196-1215）且审计方独立复跑通过；但 GPT 要求 DEC-0007 两层保护未实施完成：进程层 fatal shutdown（fatal error 传播至生命周期层，禁底层 `std::process::exit`）+ 启动层人工恢复隔离（交易所对账未解决前不得自动解除）**
- 证据：审计方复审 2026-11-26 晚（diff 直读 + 独立复跑）；GPT 交叉复审
- 解除条件：DEC-0007 实施 + 6 项验收测试（持久化成功/持久化失败→致命关闭/fsync 失败→致命关闭/重启 Halt 存在→拒 READY/无法证明完整性→拒 READY/全通过→正常门禁）

### R7-REV-004｜P1｜VERIFIED（2026-11-26 晚复审）

- **轮转饱和 fail-closed 拒写（fill_wal.rs:603-614）；审计方独立复跑 `test_wal_rotation_refuses_to_overwrite_unprojected_archive` ok**
- 证据：审计方复审（diff 直读 + 独立复跑）；残余"自动清理接线"归 MT-P3-04，不在本 Finding 范围

### R7-REV-005｜P2｜VERIFIED（2026-11-26 晚复审）

- **字符集校验 `validate_identity_charset`（settlement_repo.rs:788-796）+ 5 反例测试；审计方独立复跑 1 passed**
- 证据：审计方复审；编码风格差异（`\|` 拼接 vs 长度前缀）按原审计建议接受，不强制改编码

### R7-REV-006｜P0（审计基础设施）｜VERIFIED（2026-11-26，审计方判定）

- **DACL 损坏已修复（takeown/icacls）+ 终验对拍差异为零 + Round 06/07 全部整改 commit 入库（6 个分项 commit，2026-11-26）**
- 证据三重：① 源码证据——4 文件全文直读（终验 §1b）；② 测试/构建证据——`cargo check --workspace --all-targets` exit 0（2026-11-26）；③ 路径证据——`git status` 清零，HEAD 9efbef1，6 个分项 commit 链
- 判定人：旺财（WorkBuddy，独立审计方，非实施者）——符合 VERIFIED 红线

### R7-REV-007｜P1｜OPEN（= P0-02 组成部分）

- **`reconcile_token_completeness` 生产零接线；`Lagged` 丢事件仅靠不还原逐笔成交的 StateSync 兜底**
- 证据：直读（grep 零生产调用；service.rs:1603-1608；server.rs:159-163）
- 解除条件：随 P0-02 的外部 API + 水位方案落地后一并关闭

### R7-REV-008｜P2｜OPEN

- **fill_projection 已存在 fill 冲突校验不比较 limit_price/fee_rate_bps/direction/filled_at（settlement 路径比较 11 字段，投影路径仅 8）**
- 证据：直读 fill_projection.rs:290-348
- 解除条件：M-R7-006a + 4 反例测试

### R7-REV-009｜P2｜VERIFIED（2026-11-26 晚复审）

- **CHECKSUMS.txt 中 0001_init.up.sql 登记值已修正为 e1402c25…（审计方独立复算一致）；新增纯标准库对拍脚本 6/6 OK**
- 证据：审计方复审（独立复算 + 脚本运行，2026-11-26 晚）
- 解除条件：已完成（f84b30d）

### R7-REV-012｜P2｜OPEN（GPT 复审登记，2026-11-26 晚）

- **投影路径 `format!("{:.6}")`（half-even）与 Digest 路径 quantize（half-away）舍入分歧：0.1234565 → 0.123456 vs 0.123457；0.0000005 → 0.000000 vs 0.000001。分歧进入事实比较/幂等判定 → Conflict+Halt**
- 证据：OpenCode T-04 精度核实文档（2026-11-26）+ GPT 复审；审计方此前观察项"num() 六位小数格式化"现正式登记
- 解除条件：DEC-0008 实施——num() 复用 quantize + 前置核实清单（缩放因子/负数/边界/1e12 guard/PG 列 precision/scale/f64 损失）+ 8 类测试（含 PG 写入读取往返）+ 精度不超 PG 存储能力红线

### R7-REV-010｜P2｜OPEN

- **orders 唯一键 (platform, client_order_id) 不含 account_id；多账户同 client_order_id 挂错订单；orders 无多账户测试**
- 证据：直读 0001:182、fill_projection.rs:194；测试清单核对
- 解除条件：暴露性测试 + （批准后）migration 0005 唯一键改 (platform, account_id, client_order_id)

### R7-REV-011｜P2｜OPEN（治理）

- **成交摄取链路挂在 MARKET_EVENTS_ENABLED=1 之后；生产漏配即无成交入账**
- 证据：直读 server.rs:666-742
- 解除条件：M-R7-007 或 Human 裁决 production 默认开启

## 二、既有条目状态建议（§二-M 对应更新）

| ID | 现状态 | 建议 | 理由 |
|---|---|---|---|
| P0-01 | FIXED_PENDING_REVIEW | **维持**，备注"独立审计旁路证据支持（digest/关联/空Preview），3 文件终验已于 2026-11-26 完成（对拍一致）；不得标 VERIFIED" | 三证据之测试证据未独立复跑 |
| P0-02 | IN_PROGRESS | 维持 | R7-REV-007 证实 reconciliation 零接线；WAL↔Ledger 部分直读证实 |
| P0-03 | BLOCKED | 维持 | mark_settled 固定 None（market_events.rs:706-712）直读证实 |
| P1-01 | FIXED_PENDING_REVIEW | 维持 | 直读证据支持（fact_mismatches/from_fact/WAL-first）；终验同上 |
| P1-02 | BLOCKED | 维持，**补记新证据**：feeRateBps 解析后于 TradeEvent 转换丢弃（market_events.rs:483-497）；fee=0 硬编码 service.rs:1178-1179 | 部分整改（字段贯穿）待口径裁决 |
| P1-05 | FIXED_PENDING_REVIEW | 维持，备注"独立证据支持 fail-closed（production 无法 READY）" | REQUIRED_STEPS 3 项恒 Unavailable |
| P1-13 | BLOCKED | 维持 | NoTls 硬编码直读证实（fill_projection.rs:16,106） |
| P2-01~P2-08 | FIXED_PENDING_REVIEW | 维持 | 未逐项复审（本轮范围外，已在审计限制中注明） |

## 三、Round 07 审计限制（写入 §14 执行记录）

1. ~~4 个核心文件经 diff 归档旁路审计（DACL BLOCKED），证据等级降级，终验待修复~~ **已终验（2026-11-26）：DACL 修复后直读对拍一致，差异为零，证据等级恢复直读级**；
2. 按委托方指示未运行任何测试命令：520 passed / clippy / fmt / pytest 全部"待验证"；
3. P2-01~P2-08 未逐项独立复审（本轮聚焦 P0/P1 与专项任务）；
4. ~~`pg_test_support.rs` 未审计~~ 已于 2026-11-26 补读终验（42 行：DROP SCHEMA + 0001/0002/0003，与归档一致）。

## 四、汇总统计（本轮审计后）

- P0：OPEN 1（R7-REV-001）；VERIFIED 1（R7-REV-006，2026-11-26 审计方判定：DACL 修复+终验一致+入库三证据齐全）
- P1：OPEN 2（R7-REV-007 + R7-REV-003 GPT 裁决 IN_PROGRESS）；VERIFIED 1（R7-REV-004）；BLOCKED 维持：P0-02（部分）/P0-03/P1-02/P1-13
- P2：OPEN 4（R7-REV-008/010/011 + R7-REV-012 GPT 新增）；VERIFIED 2（R7-REV-005、R7-REV-009，2026-11-26 晚复审）
- FIXED_PENDING_REVIEW 维持 22 项（独立审计支持 P0-01/P1-01/P1-05 的修复有效性证据，均不可升 VERIFIED）
- 第二轮复审（2026-11-26 晚）：OpenCode 执行 T-02/T-03/T-05/T-06（92a4986/17ef82e/f84b30d/61ae84f/f9cf7ef）；审计方独立复跑 3 项新测试全部通过 + 独立复算 checksum MATCH；DEC-0007（MemoryOnly 进程退出）/DEC-0008（quantize 统一）已裁决，T-01 仍 BLOCKED 待用户业务证据
- **LIVE = NO-GO 维持；最终判定 CHANGES_REQUESTED**
