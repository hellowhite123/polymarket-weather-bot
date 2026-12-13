# POC-1 样本 B — Gamma 对账引用证据（复审方归档）

- **归档方**：WorkBuddy（独立复审）
- **日期**：2026-12-13
- **性质**：Human 侧 PowerShell 直查补证。**非实施者自证**，不改变任何 Finding 状态；`LIVE = NO-GO` 不变。
- **背景**：OpenCode 脚本侧 `gamma-api.polymarket.com:443` 受本机 DNS/网络栈限制返回 `ERROR`（见 `docs/samples/poc1/B/b_summary.json` → `gamma`）。按 R1 定稿口径「脚本 ERROR 时如实记录、可用 Human 侧直查作引用证据、不得反推」，由 Human 在浏览器/PowerShell 侧执行同一查询补证。

## 1. 查询

```
GET https://gamma-api.polymarket.com/markets?closed=true&condition_ids=0x3d246ca4f2f932241bcd82d1e07cfd326c8b856af83cdb37c0ddb79edc20243c
```

## 2. 返回与链上比对（MATCH 5/5）

| Gamma 字段 | 返回 | 链上证据（`docs/samples/poc1/B/`） | 判定 |
|---|---|---|---|
| `closed` | `True` | `08_resolution_event.json` 命中 block 66960333 | ✅ MATCH |
| `outcomePrices` | `["0","1"]` | `res_decode.payout_numerators=[0,1]`、`payout_denominator=1` → winner `[1]` | ✅ MATCH |
| `umaResolutionStatus` | `resolved` | ConditionResolution 事件存在 | ✅ MATCH |
| `negRisk` | `False` | 非 NegRisk 市场，事件结构为单 conditionId | ✅ MATCH |
| `questionID` | `0x156526fa2e6d3d9890e725d10ddfc30f27d6675cc7e82d4028cb0171d3442ca6` | `prep_log.topics[3]` 同值 | ✅ **逐字节一致** |

## 3. 结论层级

- 脚本侧：`ERROR`（如实记录，未反推、未填占位值）
- Human 侧直查：`MATCH 5/5`（本文件为引用证据）
- 两样本双侧证据汇总：A 样本 `MATCH 5/5`（见 A 报告 §10.3）；B 样本 `MATCH 5/5`（本文件）
- 赢家来源红线不变：链上 payouts 仅作一致性证据，**不升格为赢家权威**；唯一合法来源仍为 CLOB `winner` / v2 `final_price`（T12-08 P1/OPEN）
- 不产生任何 `VERIFIED` / `CLOSED`；`LIVE = NO-GO` 不变
