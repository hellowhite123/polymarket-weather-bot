# Round 10 / T-13 交付 — 审计方全量复审（2026-12-04）

- **复审方**：WorkBuddy（旺财，独立审计方）
- **被复审**：OpenCode commit `c2c3974`（T-13 核查/设计交付，7 files +605/−1）
- **方法**：`git show`/`git status` 核验 diff 真实性 + 逐份读 5 份交付文档 + openapi 核对关键参数 + 源码核对调用链/清零链路。
- **总体结论**：🟢 **全部通过，交付质量高**。5 份文档结论与审计方独立实证一致，且补充了 3 项审计方遗漏的细节。`LIVE = NO-GO` 不变。

---

## 1. Git 真实性核验

| 项 | 声明 | 实测 | 判定 |
|---|---|---|---|
| HEAD | `c2c3974` | `c2c3974`（`feature/trading-database`） | ✓ |
| 文件数 | 7 files | `BUG_TRACKER`/`MASTER_TASKS` + 5 文档，+605/−1 | ✓ |
| 审计方文件不被改动 | `T12_FIRSTHAND_REVIEW`/`T13_GPT_REVIEW`/`T13_REMEDIATION`/`fees_official_live` 未跟踪未改动 | `git status` 显示 4 文件均 `??`，未入 commit | ✓ |
| 无代码改动 | 仅文档 | 7 文件全为 `.md`，无 `.rs` | ✓ |

> 注：审计方在 `c2c3974` 之后又新增了 `BUG_TRACKER` §19 / `MASTER_TASKS` §7.12.17（当前 `M` 未提交），不影响对本 commit 的复审。

## 2. 5 份交付文档逐份核验

| 文档 | 核验结论 |
|---|---|
| `T13-01_DATA_API_V2_AUDIT` | ✅ 全仓清单**比审计方更全**（含 `market_events.rs:358` CLOB `/data/trades`，正确区分 Data API 与 CLOB）；调用链 + 清零链路准确；v1/v2 差异表正确 |
| `T13-04_POSITIONS_COMPLETENESS` | ✅ A/B/C 分类准确；B1–B10 覆盖全面；正确维持 PROPOSED；**新增 B9（`user` 参数 EOA vs proxy）为审计方遗漏项** |
| `T13-03_FEES_REVISION` | ✅ 正确费率表（明确拒绝 0.07/0.04）；公式/舍入 5dp/min 0.00001 USDC 正确；Taker/Maker/Net 口径区分正确；未验证项显式列出 |
| `T12-08_NEGRISK_REDLINE` | ✅ P1；六条禁止 + 三层区分 + 失败语义枚举 + 反例测试，准确引用样本 |
| `T12_FIRSTHAND` §9 | ✅ 9.1–9.5 覆盖 T12-10/T12-08/archive 措辞/手续费/证据缺口，与审计方一致 |

## 3. 关键细节独立核实

| 细节 | 核实结果 |
|---|---|
| v2 分页请求参数名 | openapi 确认 `/v2/positions` 参数 = `cursor`（非 `next_cursor`），OpenCode 正确 |
| v2 过滤参数 | openapi 确认含 `status`/`include_archived`/`filter_type`/`filter_amount`，佐证 B1/B2/B4 机制 |
| 清零链路 | `build_recovery_plan`(:1095-1104)→`apply_recovery`(:1512-1529)→`positions.remove`，与审计方 §19 一致 |
| 分页静默截断风险 | `parse_paginated` 读顶层 `next_cursor`，v2 嵌套 `pagination.next_cursor`，两种失败模式 OpenCode 均准确识别 |

## 4. 审计方新增确认：B9（`user` 参数语义）风险成立

- `server.rs:56`：`address = env::var("WALLET_ADDRESS")`，`:322` 传入 `StateSync::new` 作为 `wallet_address`。
- `fetch_positions`（`state_sync.rs:420`）用该地址拼 `user={wallet_address}`。
- v2 样本（`v2_positions.json`）显示 `user` 查询与响应 `proxy_wallet` 为同一地址（proxy wallet）。
- **若 `WALLET_ADDRESS` 配置为 EOA（funding wallet）而持仓挂在 proxy wallet 下，v2 返回空集合 → 触发「本地有远端无 → 清零」**。
- 这是 OpenCode 补充、审计方此前遗漏的实质风险（B 类，待部署配置实证）。已纳入 T12-10 的 B 类清单。

## 5. 复审裁决

| Finding | 状态 | 复审结论 |
|---|---|---|
| `T12-07` | P1 / OPEN | CONFIRMED；迁移方案（URL+envelope+snake_case+字段映射+`pagination.next_cursor`+`cursor` 参数+默认过滤+完整性门禁）完整准确；实施 NOT AUTHORIZED |
| `T12-08` | P1 / OPEN | 设计红线准确完整；Adapter NOT AUTHORIZED |
| `T12-09` / `P1-02` | P2 / P1 / OPEN | 费率表/公式/舍入已确证；剩余映射/扣取/rebate 待样本；不得 VERIFIED |
| `T12-10` | P1 候选 / PROPOSED | 维持 PROPOSED；机制存在（代码）+ 官方默认过滤存在（文档）+ 无实际触发证据；新增 B9 风险 |
| `P0-02` / `P0-03` | OPEN | 未关闭 |
| `LIVE` | NO-GO | 不变 |

## 6. 下一步

1. T12-07 迁移 + T12-03 adapter + T12-04 接线：均需**审计方另行授权**，未授权。
2. T12-10 升级证据缺口：需「v2 漏报真实持仓」的实测（dust/archived/redeemable 账户对拍）或「EOA≠proxy 导致空集合」的部署配置实证。
3. P1-02 关闭缺口：需 1 笔收费成交样本对账 base_fee↔rate / exponent / 扣取方式。
4. 争议/改判/负风险多 outcome/真实 market_resolved WS 样本：仍待采集。
