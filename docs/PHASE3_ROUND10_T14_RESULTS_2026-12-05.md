# Round 10 / T-14 采集结果（第一批可独立项，2026-12-05）

- **执行**：OpenCode（只读；经系统代理 `127.0.0.1:7897`）
- **范围**：A4/A5、B2/B3/B5、C1/C2/C4（8 项）
- **状态**：采集完成；**未改生产代码**；未关闭 `P0-02`/`P0-03`；未标 `VERIFIED`；`LIVE = NO-GO`。
- **样本**：`docs/samples/t14-*`（原始响应保留，旧样本未删改）
- **基线**：HEAD `c2c3974`

> 说明：本机 DNS 对 Polymarket 污染、直连 TLS 重置；全部请求经代理完成。所有结论按「已证实 / 未证实 / 待样本」标注，HTTP 200 不等于数据完整。

---

## A4 EOA vs proxy 地址语义

**采集**
```bash
curl -sS "https://data-api.polymarket.com/v2/positions?user=0x53dd3be0a0d863fa5dbe9a5bdd006e33d19a7db2&limit=100"
curl -sS "https://data-api.polymarket.com/v2/positions?user=0x1937269e1f4b7513425a788645bcae74f850f93b&limit=100"
# 链上 owner()
eth_call to 0x53dd... data=0x8da5cb5b (owner())
```

**证据路径**：`t14-a4-proxy-positions.json`、`t14-a4-eoa-owner-positions.json`、`t14-a4-proxy-owner.json`、`t14-a4-eoa-positions.json`（早期 name 后缀候选，非 owner，保留为反例）

| 查询 | HTTP | 行数 | 分页 |
|---|---|---|---|
| `/v2/positions?user=<proxy 0x53dd…>` | 200 | **82**（全部 `REDEEMABLE`，`archived=0`） | `has_more=false` |
| `/v2/positions?user=<EOA 0x1937…>`（链上 `owner()`） | 200 | **0** | `has_more=false` |
| `/v2/positions?user=0x6E47…`（来自 `name` 后缀，非 owner） | 200 | 0 | `has_more=false` |

**结论（已证实）**：该账户的链上 proxy 为 `0x53dd…`，其 owner EOA 为 `0x1937…`；`user=` 用 proxy 有 82 条、用 EOA 为 0 条 → **proxy/EOA 地址语义不同，传错地址会得到空集合**。
**未证实**：生产 `state_sync` 传入的 `wallet_address` 是 proxy 还是 EOA（需启动配置核实）。
**T12-10**：地址错配机制成立；维持 `PROPOSED`（尚未证明实际传错）。

---

## A5 链上余额基准

**采集**：对 A4 proxy 的前 20 条仓位，调用 CTF `balanceOf(address,uint256)`（`0x00fdd58e`）：
`eth_call to 0x4D97DCd97eC945f40cF65F87097ACe5EA0476045`，逐 token。

**证据**：`t14-a5-onchain-balances.json`

| 项 | 结果 |
|---|---|
| 20 条链上余额 vs `/v2/positions.current_size` | **20/20 一致**（链上 6dp；v2 显示 4dp 舍入，例：14.632352 → 14.6323） |
| 不一致 | 0 |

**结论（已证实）**：链上余额可作为已上报仓位的独立基准；v2 `current_size` 存在 **4 位小数舍入**。
**限制（未证实）**：仅校验 v2 已返回的 token，**未枚举全量链上 token**，因此不能据此证明“远端缺失=漏报”。

---

## B2 `base_fee` ↔ `feeSchedule.rate`

**采集**：gamma 近 500 个已结算市场 + `/clob-markets/{condition_id}`。

**证据**：`t14-b2-fee-compare.json`、`t14-b2-clob-markets-025.json`、`t14-c1-gamma-recent-0..4.json`

| rate | 样本数 | `makerBaseFee`/`takerBaseFee` | CLOB `mbf`/`tbf` | `fd.rate` |
|---|---|---|---|---|
| 0.01 | 354 | 1000 | 1000 | 0.01 |
| 0.05 | 87 | 1000 | 1000 | 0.05 |
| **0.25** | **6** | 1000 | 1000 | **0.25** |

**结论（已证实）**：
- 假设 `base_fee = rate × 1e5` **不成立**（0.05 应为 5000，实测 1000；0.25 应为 25000，实测 1000）。
- `maker_base_fee/taker_base_fee = 1000` 在三个费率档位均为常量，**不能反推 rate**；权威费率应取 `feeSchedule.rate`（CLOB `fd.r` / Gamma `feeSchedule.rate`）。
- **费率表非穷尽**：存在 `feeType=crypto_fees`、`rate=0.25`、`exponent=2` 的市场（6 个）；不得仅按类别表硬编码。

---

## B3 `exponent` 语义

**证据**：同一批 gamma 市场 `feeSchedule` 分布：

| exponent | 市场数 | 备注 |
|---|---|---|
| 1 | 441 | 与官方 `p(1-p)` 示例一致 |
| **2** | **6** | `feeType=crypto_fees`，`rate=0.25`，`rebateRate=0.2`，样本问题如 “Nebula3 FDV above $…?” |

**结论**：
- **已证实**：`exponent=2` 样本存在；不能假设恒为 1。
- **未证实**：`exponent` 的精确公式（`(p(1-p))^e` 还是 `p^e(1-p)^e` 等）官方文档未给出，**不得推导**。
- 影响：`P1-02` 仍 OPEN；逐笔 fee 必须使用市场级 `rate/exponent` 并待官方公式/收费样本对账。

---

## B5 逐笔 fee 字段（L2）

**采集尝试**：本机 `.env` 不存在，`POLYMARKET_API_KEY/SECRET/PASSPHRASE` 环境变量均未设置；无 L2 凭据。
未认证请求 `/data/trades` 此前实测 **401**。

**结论（未证实 / 待凭据）**：无法确认认证 `/data/trades` 是否含逐笔 `fee`/`fee_rate_bps`。
**兜底**：在获得凭据前，只能按「市场 `feeSchedule` + 公式」设计；不得声称 API 提供逐笔 fee。

---

## C1 负风险唯一赢家正面对照

**样本组**：`negRiskMarketID=0x8e650b5d…`（12 个 market，Attorney General 系列）。
**证据**：`t14-c1-negrisk-winner.json`、`t14-c1-clob-winner-blanche.json`

| 市场 | outcomePrices | v2 tokens final_price | CLOB winner | resolutions.price |
|---|---|---|---|---|
| Todd Blanche（`0xa03c…`） | `["1","0"]` | Yes=**1.0**, No=0 | Yes=**true** | `1000000000000000000` |
| 其余 11 个 | `["0","1"]` | Yes=0, No=**1.0** | No=true | `0` |

**结论（已证实）**：
- 组内唯一 Yes 赢家映射正确：CLOB winner ↔ v2 `final_price` 一致；
- `resolutions.price` 为 **1e18 标度**（赢家 `1e18`、输家 `0`），**不是 0/1 winner**，禁止直接映射；
- 该组 `resolutions.payouts` 为 `null`（v1_ctf 市场）。

---

## C2 争议/改判样本

**扫描**：500 个已结算 gamma 市场，命中 1 个历史争议候选：
`condition_id=0xfe28d93c…`，`umaResolutionStatuses` 含多次 `disputed`。

**v2 `/v2/resolutions` 最终字段**：

```text
status="resolved", was_disputed=false,
proposed_price="1e18", reproposed_price="1e18", price="1e18"
```

**结论**：
- **已证实**：存在“历史状态含 disputed、最终 resolved 且 `was_disputed=false`”的样本 → **不得把历史 disputed 当作当前未决**；
- **未证实 / 待样本**：未找到 `was_disputed=true` 或 `reproposed_price≠price` 的“当前未决/改判”样本（500 市场 + 40 次 resolution 查询均未命中）。
- `T12-08` 仍 OPEN；争议/改判边界测试样本不足。

---

## C4 UMA payouts 对照

**证据**：`t14-c4-payouts.json`

| 市场 | 类型 | resolutions 字段 |
|---|---|---|
| BTC 5min（`0x01b9…`，native v2） | `market_type=BINARY` | `payouts=[1000000, 0]`、`resolved_block=98458020`、`reporter=CHAINLINK`、`status=resolved` |
| 旧 Attorney General（`0x7ba0…`，v1_ctf） | 无 `payouts` | `price="0"`、`payouts=null`、无 `settled_price` |

**结论（已证实）**：
- native v2 提供 `payouts`（micro-USDC/份额，1e6=1.0）与 `resolved_block`；
- **v1_ctf 不提供 `payouts`/`settled_price`**，只能用 token `final_price` + 链上事件；
- 因此 `payouts` 不能作为所有市场的统一链上复核字段；需按 `market_type` 分支。

---

## 汇总判定

| 项 | 判定 |
|---|---|
| A4 proxy/EOA 语义 | **已证实**存在地址错配风险（proxy 82 / EOA 0） |
| A5 链上基准 | **已证实**已上报仓位与链上一致；**未证明**远端缺失（未枚举全量） |
| B2 base_fee 映射 | **已证实不存在** `rate×1e5` 换算；base_fee 固定 1000 |
| B3 exponent | **已证实**存在 exponent=2；**未证实**公式 |
| B5 逐笔 fee | **未证实**（无 L2 凭据） |
| C1 负风险赢家 | **已证实**映射与 1e18 price 语义 |
| C2 争议/改判 | **已证实**历史争议≠当前未决；**待样本**当前未决 |
| C4 payouts | **已证实**仅 native v2 提供；v1_ctf 缺失 |

## 未验证 / 风险 / 开放项

- `P0-02` / `P0-03` 仍 OPEN；`T12-07`（v1 退役）仍 OPEN；`T12-08` OPEN；`T12-09/P1-02` OPEN；`T12-10` PROPOSED。
- 未验证：生产 `wallet_address` 语义（proxy/EOA）、v2 全量仓位枚举（链上 token 全集）、`exponent` 公式、逐笔 fee 字段、当前未决争议样本、archive 历史回执。
- 未运行 `cargo`/`pytest`（无代码改动）；`git diff --check` 见交付。
