# NEX-001 Step 1 只读探测报告（2026-12-18）

> **任务**：`MASTER_TASKS.md` §7.15.7 / NEX-001-S1；决策边界：DEC-0015。
> **Step 1 状态**：**FIXED_PENDING_REVIEW — 真实 Gamma、生产 `/book` 与官方文档直连证据齐备，待 Human Review；不自行判 VERIFIED。**
> **NEX-001 整体状态**：**未关闭**。Step 2 未授权、未执行；不得以 Step 1 证据替代整体 Acceptance 中的 Step 2 证据，后续是否调整该验收口径须由 Human 裁定。
> **授权边界**：仅经 `http://127.0.0.1:7897` 执行公共只读 GET 与本地只读检查。未挂单、撤单、approve、签名发送或触碰资金路径；未修改 Rust / Python 源码。

## 1. 最终结论

1. 经 Human 提供的显式代理，Gamma、生产 CLOB 和官方文档均取得 HTTP 200。天气标签 `tag_id=84` 按 `createdAt` 倒序拉取 100 条，全部 `version="v2"`，创建时间均为 2026-12-17，满足“2026-12-01 后新建”条件。
2. 对 3 个真实 v2 天气市场的 YES id 请求生产 `GET https://clob.polymarket.com/book`，均 HTTP 200，返回 `version="v2"`、`tick_size`、`min_order_size` 等真实字段。`/book` **不返回合约地址**。
3. 官方文档直连确认：生产入口是 `https://clob.polymarket.com`；`clob-v2.polymarket.com` 是已退役的预切换测试域名，不再是生产集成目标。
4. 官方文档直连确认 ExchangeV3 地址、domain version `"3"`、11 字段签名 struct，以及 PositionManager / pUSD 地址。与本地代码逐字段比对后，当前本地链路的 **verifyingContract、Exchange domain version、Order 类型串/字段集均不兼容**。
5. 官方 `/v2-migration.md` 明确写明 legacy V1-signed orders 已不再受生产支持。因此“当前本地签名链路不能直接对生产 v2 天气盘下单”已有代码 + 官方文档 + 真实市场元数据支撑；但具体拒单原文仍属未授权的 Step 2，未实测。
6. 3 个详细样本中 `positionIds` 与 `clobTokenIds` 数值逐位相同，`/book.asset_id` 也等于该值。原计划设想的 Python token 来源改造**可能缩小**，但样本只有 3 盘，不能推广为全局不变量或自行删除 NEX-001B 范围项。

## 2. 网络过程与阻塞解除

| 时间（UTC） | 环境 | 结果 |
|---|---|---|
| 初次探测 | 无显式代理 | Polymarket 域连接失败；`curl exit=28 / HTTP 000`，DNS 异常 |
| 03:11 | VPN 全局模式后第一次复测 | 仍 `exit=28 / HTTP 000`；`api.ipify.org` 为 `exit=35` |
| 03:18 | 第二次复测 | 仍失败，DNS 应答混入 Meta 网段；未获得 TLS 握手 |
| 03:23 起 | **显式代理 `http://127.0.0.1:7897`** | Gamma、`https://clob.polymarket.com/time`、官方文档、`api.ipify.org` 均 HTTP 200；BLOCKED 解除 |
| 03:26 | 经代理访问 `clob-v2.polymarket.com` | TLS 握手失败（curl exit 35 / Python EOF）；官方文档随后确认该测试域名已退役，不构成生产探测阻塞 |

主会话独立复核：

- 样本 A `/book` 再请求：`curl exit=0`，返回 `version="v2"`、`tick_size="0.01"`、`min_order_size="5"`。
- 样本 C Gamma `/markets/7878371` 与 `/book` 再请求：均 `curl exit=0`，返回 `version="v2"`、`tick_size="0.001"`、`min_order_size="5"`、`neg_risk=true`。
- 订单簿 `hash` 会随时间变化；两次样本 C 观测值不同，不把 hash 当作稳定身份。

## 3. 真实 Gamma 样本

主查询：

```text
GET https://gamma-api.polymarket.com/markets?tag_id=84&limit=100&order=createdAt&ascending=false
HTTP 200；100 条全部 version=v2；createdAt 均为 2026-12-17
```

| 样本 | 市场 / slug | createdAt | version / negRisk | YES positionId | tick / min size |
|---|---|---|---|---|---|
| A | San Antonio 降水；`where-will-it-rain-on-december-18-2026-san-antonio-tx` | `2026-12-17T12:09:03.155191Z` | `v2` / false | `744252076363904424377206100879980503727633508272676581962641928002847375360` | 0.01 / 5 |
| B | Orlando 降水；`where-will-it-rain-on-december-18-2026-orlando-fl` | `2026-12-17T12:09:02.940272Z` | `v2` / false | `822388574047901822227723959759510318214221732294189852921767837273289654272` | 0.01 / 5 |
| C | Panama City 气温；`highest-temperature-in-panama-city-on-december-19-2026-38corhigher` | `2026-12-17T09:57:17.74434Z` | `v2` / true | `1047973232759411514692485857379170318511733210491738684701236612472246372864` | 0.001 / 5 |

补充事实：

- A conditionId：`0x01a53b53cb092d6f4e16824075e242dc06000000000000000000000000000000`。
- B conditionId：`0x01d174979235ed2fdff506e95a4a727915000000000000000000000000000000`。
- C conditionId：`0x025121bf9b68eed169806b76fa355912de000b00000000000000000000000a00`。
- 三盘均 `active=true`、`closed=false`、`acceptingOrders=true`、`enableOrderBook=true`，outcomes 为 Yes/No。
- 三盘 YES/NO 的 `positionIds` 与 `clobTokenIds` 均逐位相同。
- 原始样本侧车：`C:\Users\32389\AppData\Local\Temp\opencode\nex001_samples.json`（含 A/B 及另一 Tampa 样本）；C 由主会话经 `GET /markets/7878371` 独立复核。

## 4. 真实 `/book` 实测

统一形式：`GET https://clob.polymarket.com/book?token_id=<上表真实 YES positionId>`。

| 样本 | HTTP | `market` | `asset_id` | `tick_size` | `min_order_size` | `neg_risk` | `version` |
|---|---|---|---|---|---|---|---|
| A | 200 | 等于 A conditionId | 等于 A YES positionId | `0.01` | `5` | false | `v2` |
| B | 200 | 等于 B conditionId | 等于 B YES positionId | `0.01` | `5` | false | `v2` |
| C | 200 | 等于 C conditionId | 等于 C YES positionId | `0.001` | `5` | true | `v2` |

- 原始响应字段全集（A/B/C 一致，11 个）：`asks, asset_id, bids, hash, last_trade_price, market, min_order_size, neg_risk, tick_size, timestamp, version`。
- **合约地址：响应未提供**；本报告的地址结论来自官方合约文档，不冒充 `/book` 字段。
- 实测 `min_order_size=5` 只属于这三个样本，不设为通用常量；tick size 实测同时存在 0.01 与 0.001。

## 5. 官方文档直连证据

以下均经授权代理 HTTP 200；原始文本侧车位于 `C:\Users\32389\AppData\Local\Temp\opencode\nex001_doc_*.txt`。

| 官方 URL | 已核验内容 |
|---|---|
| `https://docs.polymarket.com/resources/contracts` | CTF Exchange `0xE111180000d2663C0091e4f400237545B87B996B`；Neg Risk CTF Exchange `0xe2222d279d744050d28e00520010520000310F59`；PositionManager `0x006F54F7f9A22e0000CC2AB60031000000ae9fEF`；ExchangeV3 `0xe3333700cA9d93003F00f0F71f8515005F6c00Aa`；pUSD `0xC011a7E12a19f7B1f670d46F03B03f3342E82DFB` |
| `https://docs.polymarket.com/v2-migration.md` | 生产 URL 为 `https://clob.polymarket.com`，`clob-v2` 不再是生产集成目标；签名 struct 删除 `taker/expiration/nonce/feeRateBps`，新增 `timestamp/metadata/builder`；L1 API auth 的 ClobAuthDomain 仍为 version `"1"`；legacy V1-signed orders 不再受生产支持 |
| `https://docs.polymarket.com/migrate/polymarket-v2/api-integrations.md` | V2 Order Domain：version `"3"`、chainId 137、verifyingContract `0xe3333700cA9d93003F00f0F71f8515005F6c00Aa`；tokenId 使用 V2 position ID；CTF orders 使用 domain version `"2"` |
| `https://docs.polymarket.com/resources/onchain-position-data.md` | 必须按 Gamma `version` 选择头寸体系，字段存在性不是可靠判别器；v2 → positionId / PositionManager / Exchange domain `"3"`；v1 → tokenId / Conditional Tokens / domain `"2"` |

官方 struct 字段顺序：

```text
Order(uint256 salt,address maker,address signer,uint256 tokenId,
      uint256 makerAmount,uint256 takerAmount,uint8 side,uint8 signatureType,
      uint256 timestamp,bytes32 metadata,bytes32 builder)
```

## 6. 本地逐字段比对

> 实际源码根目录为 `polymarket-rust/polymarket-rust/src/`；计划中的 `polymarket-rust/src/` 少一层目录。

| 项目 | 本地证据 | 实测/官方目标 | 结论 |
|---|---|---|---|
| exchange 地址 | `clob/constants.rs:33-38` 仅旧 V1 双地址 | v2 盘 ExchangeV3 `0xe333…00Aa` | **不兼容** |
| 路由维度 | `clob/constants.rs:59-66` 仅 `chain, neg_risk: bool` | 按 Gamma `version` 选择头寸/域 | **无版本维度** |
| 生产调用点 | `clob/client.rs:716,730,803,857`；`order/order_builder.rs:86`；`fast/executor.rs:358,608,777` | 全部需纳入改造评审 | **实际 8 处，非计划所写 4 处** |
| Exchange domain version | `clob/constants.rs:16` 为 `"1"`；`fast/signing_cache.rs:68-71` 全局使用 | v2 → `"3"`；现行 CTF → `"2"` | **不兼容；L1 auth version `"1"` 是另一域，不得混淆** |
| domain 缓存键 | `fast/signing_cache.rs:73-87` 为 `(chain_id, verifying_contract)` | 多版本隔离 | **缺 version 或等价维度** |
| Order 类型串 | `fast/signing_cache.rs:39` 为旧 12 字段 | 官方 11 字段 | **类型哈希/digest 不兼容** |
| Rust `Order` | `types/clob_types.rs:58-71` 为旧 12 字段 | 官方 11 字段 + wire 透传边界 | **字段集不兼容** |
| SignatureType | `types/enums.rs:60-68` 仅 0/1/2 | 当前计划不支持 EIP-1271=3 | 范围一致，未改 |
| token id 来源 | `market_discovery/models.py:208-211` 只读 `clobTokenIds` / `tokenIds` | 官方要求按 Gamma version 选 positionId | 3 样本数值相同，**现实风险降低但未证明全局无风险** |
| tick 支持 | 本地支持 0.1 / 0.01 / 0.001 / 0.0001 | 实测 0.01 / 0.001 | 当前可表示 |
| `/book` 响应模型 | `types/clob_types.rs:124-137` 无 `version`，有 `hash`；无 `deny_unknown_fields` | 实测新增 `version` | 默认忽略未知字段，不因此反序列化失败；hash 仅存储 |

## 7. 新发现与未决事项（均不构成本轮实施授权）

1. **计划路径修正**：后续 NEX 只读探测使用生产 `https://clob.polymarket.com`，不再使用已退役的 `clob-v2` 测试域名。
2. **NEX-001B 排期冲突需 Human 注意**：官方已明确 legacy V1-signed orders 不受生产支持，签名适配不是“仅未来天气盘增强”。是否调整 D4/排期，须另行走决策与质询，本报告不自动修改 DEC-0015。
3. **token 来源范围不能立即删除**：3 样本两字段等值是有利证据，但仍需更大样本或官方明确保证；当前不改 Python。
4. **独立 bug 候选，尚未入 BUG_TRACKER**：Gamma 实测 `tag=weather` 与 `tag_slug=weather` 均返回足球盘，天气查询使用 `tag_id=84`；本地 `market_discovery/gamma_client.py:133-139` 正发送 `"tag": self.tag`。若 `self.tag="weather"`，市场扫描可能拉错类别。该问题属于 NEX 之外，需 Human 决定是否登记和授权修复。
5. **旧 V1 口径需重新界定**：计划的旧 V1 domain `"1"` 与现行官方 CTF domain `"2"` 不同；结合“legacy V1-signed orders 不再支持”，不得按旧假设改代码或宣称向后兼容。
6. **Step 2 仍未授权**：本轮没有真实拒单原文，也没有执行任何挂撤单。是否仍需 Step 2、或由 Human 依据现有证据调整验收，等待裁定。

## 8. 验证与变更记录

- 未新增项目探测脚本；所有 inline 请求均记录 URL / HTTP / exit，失败未静默判成功。
- 未使用 `--insecure`，未修改系统 DNS/代理/环境变量，未安装依赖，未读取秘密。
- 未运行 Rust 编译或测试：本轮无 Rust 改动。N1 Python 验证另行完成：`150 passed / 0 failed / 0 error / 0 skip`；市场发现脚本 `80 通过 / 0 失败`，不是 NEX 兼容性证据。
- NEX lane 未改 Rust/Python 源码；仅主会话更新任务/计划/报告文档。既有 N1 工作区改动原样保留，未暂存、未提交、未推送。
