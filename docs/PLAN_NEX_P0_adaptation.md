# NEX-P0 — NEX 引擎升级 P0 四项适配（正式立项）

> **性质**：外部强制变更适配（Polymarket NEX 引擎，切流日 2026-12-14），独立于 N1/N2 系列。
> **来源**：伯森先生下达的《3 个硬性变更清单》+ 多源外部交叉验证（eventmarkets.ai / TradingTechnology / Finance Magnates / Chainwire 通稿，2026-12-16 检索）。
> **硬截止**：2026-12-29（NEX 维护窗口 10:00–11:00 ET：订单簿 `hash` 置空 + 钱包非全额授权开始拒单）。
> **VERIFIED 由非实施者（伯森先生）判定**。红线不变：不改交易语义 / RiskConfig 阈值含义 / 聚合器与 gRPC 契约 / 签名与 cold_wallet 标准实现（NEX-001B 若立项需单独授权）。
> **状态**：✅ **正式入册（2026-12-18，Human 批准）** — D1/D2/D3/D4 四项决策全部裁决完毕，正式决策见 `DECISIONS.md` DEC-0015，任务登记见 `MASTER_TASKS.md` §7.15.7。范围锁定：**P0 四项保 12-29 硬截止；NEX-001B 质询后下周期启动**。详见文末「决策记录」。
> **实施授权边界（2026-12-18，含补充授权）**：NEX-001 Step 1 只读探测已完成待审（后于 2026-12-25 经重跑 + 独立 review + Human 接受记 🟢 VERIFIED，仅 Step 1；NEX-001 整体未关闭）；Human 进一步批准在独立 worktree / 本地分支 `omos/nex-p0-repair` 按 **NEX-004 → NEX-002 → NEX-003** 实施文档既定修复及测试。NEX-001 Step 2 与 NEX-001B 仍未授权，严禁挂单、撤单、approve、签名发送及任何资金相关操作；不合并、不推送，不覆盖既有 N1 工作区改动。
> **Step 1 状态（2026-12-25 更新）**：🟢 **VERIFIED（仅 Step 1；2026-12-25 重跑 + 独立 review APPROVE WITH COMMENTS + Human 接受（2026-12-25））**——证据：`docs/NEX_001_STEP1_RERUN_2026-12-25.md`、`docs/samples/nex001/`；旧报告 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` 原样保留作为 2026-12-18 历史证据。**NEX-001 整体不关闭，Step 2 与 NEX-001B 仍 `TODO（未授权）`、未执行；`LIVE = NO-GO` 不变。**（2026-12-18 执行时点状态 `FIXED_PENDING_REVIEW` 已由本状态取代。）
> **NEX-003 状态（2026-12-25）**：🟢 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`）——reviewed commit `7cb1bf4` + follow-up `2a047f5` / `bdd29a4` / `d3a0e75` / `c23383e`（末提交为 D6-B 审计回放/幂等修复）；独立 review 已接受并裁决 D1-A～D9-A，follow-up 独立 diff review APPROVE WITH COMMENTS（major 审计回放项已由 `c23383e` 修复）；非实施者 2026-12-25 独立门禁：Rust `cargo check` exit 0、`cargo test` 704 passed / 0 failed / 1 ignored（lib 655 + server 14 + p2p 34 + doctest 1），Python gate `pytest -q --ignore=db/tests` 163 passed，checksum 测试 1 passed（16/16 LF 哈希；全量 `pytest -q` 的 `db/tests` 仍为本地 `testing.postgresql`/`initdb.exe` 环境项，不声称通过）；主 checkout 未跟踪旧 `docs/NEX_003_REVIEW_2026-12-25.md` 已备份至 `C:\Users\32389\AppData\Local\Temp\opencode\main_stale_NEX_003_REVIEW_2026-12-25.md` 并移除，Human 接受 review 并授权合入后已合入本地 `feature/trading-database`（`fc9c611..3e8bbfb` fast-forward，6 commits；状态文档提交 `79b4f64`；`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`）；未 CLOSED；`LIVE = NO-GO` 不变。

## 背景与目标

2026-12-14 Polymarket 撮合引擎切换至 NEX（Rust 重写）。经全库盘点（2026-12-16）：
清单 3 大项对本代码库的真实差距**远小于表面**——本系统为 HTTP 轮询架构（无 WS book/price_change 消费、无 `deny_unknown_fields`、无 `hash` 比对），REST 参数项全部天然合规（`/data/orders` 不带过滤参数、无 `/orders` GET、无 `/v1/trade/open-orders` 调用），`tradeIDs` 从不解析（成交走 `/data/trades` 逐笔 + `maker_orders` 归属，P0-013）。

**真正的 P0 是盘点新发现的两项风险 + 清单中两项适用项**，共四项，编号 NEX-001 ~ NEX-004。

**清单外已确认的外部事实**（交叉验证一致，实施时以此为准）：
1. trade 生命周期改为 `MATCHED → CONFIRMED / FAILED`（无 MINED）；
2. `cancel-all` 响应在撤单作业**完成后**才返回（不再提前确认）；
3. 2026-12-01 起新建市场（含全部 weather 新盘）走 **Polymarket Protocol V2**，官方要求集成同时支持 V2 与旧 CTF；
4. NEX 自成交规则：incoming order 触及同 trader 的 resting order 时，取消 incoming 剩余量（保留已完成 fills）；
5. `/orders` 与 `/v1/trade/open-orders` 下线的是 `asset_id` **和** `token_id` 过滤（非仅 token）。

**合约版本区分（2026-12-16 Human 校准 + 外部佐证：poltrack 官方合约注册表 / go-polymarket / substreams / 独立链上取证，多源一致）**：

| 合约 | 地址 | EIP-712 Domain version | 用途 |
|---|---|---|---|
| CTF Exchange V1 | `0x4bFb41d5B3570DeFd03C39a9A4D8dE6Bd8B8982E` | "1" | 旧版（本地当前唯一实现） |
| CTF Exchange V2 | `0xE111180000d2663C0091e4f400237545B87B996B` | "2" | 4 月上线 |
| NegRisk V2 | `0xe2222d279d744050d28e00520010520000310F59` | "2" | 4 月上线 |
| **ExchangeV3（Protocol V2）** | **`0xe3333700cA9d93003F00f0F71f8515005F6c00Aa`** | **"3"** | **11 月起新建市场（含全部天气盘）统一路由至此** |

- ExchangeV3 为单一 exchange（proxy），**忽略 neg-risk flag**；其 token_id 语义为 **PositionManager position ids**（官方要求按 Gamma `version` 选择字段；2026-12-18 的 3 个 v2 样本中 `positionIds` 与 `clobTokenIds` 数值相同，不能外推为全局保证）。
- PositionManager（ERC-1155）= `0x006F54F7f9A22e0000CC2AB60031000000ae9fEF`；pUSD = `0xC011a7E12a19f7B1f670d46F03B03f3342E82DFB`（Human 提供；2026-12-18 已经官方合约文档直连复核，未做链上复核）。
- **V2/V3 签名 Order struct 为 11 字段**（与 V1 文档版完全不同；2026-12-18 已经官方迁移文档直连复核）：
  `Order(uint256 salt,address maker,address signer,uint256 tokenId,uint256 makerAmount,uint256 takerAmount,uint8 side,uint8 signatureType,uint256 timestamp,bytes32 metadata,bytes32 builder)`
  —— `taker/expiration/nonce/feeRateBps` **不存在于签名**；wire JSON 携带的 `taker`（零地址）/`expiration`（"0"）**不参与签名**；salt 以 JSON number 传输时精度须 < 2^53。V2 与 V3 签同一 struct，仅 version 与合约不同。

---

## NEX-001 V2 签名链路只读探测（含 D3 裁决：两步实测）

**Goal**：验证现有 L1 EIP-712 签名链路能否对 V2 天气盘下单。V2（pUSD 唯一抵押品、单仓位合约架构）与 V1 签名**完全向后不兼容**，旧参数签名会被撮合引擎直接拒单。

**现状（代码已确认，2026-12-16 二次复核——本地三重不兼容实证）**：
- **4 类签名不兼容点**已定位；2026-12-18 Step 1 复核确认生产地址取用点实际为 **8 处**：
  1. `clob/constants.rs:34-45`：`exchange = 0x4bFb41d5...982E`（**V1** CTF Exchange）、`neg_risk_exchange = 0xC5d563A3...f80a`（V1 NegRisk）；`get_exchange_address(chain, neg_risk)` 在 `client.rs:716/730/803/857`、`order_builder.rs:86`、`executor.rs:358/608/777` 共 8 处生产源码取用——无 V2（`0xE111...`/`0xe222...`）与 V3（`0xe333...`）路由；
  2. `fast/signing_cache.rs:39 ORDER_TYPE_STR` 为 **V1 文档版 12 字段**（含 `taker/expiration/nonce/feeRateBps`，缺 `timestamp/metadata/builder`）——与链上实测 11 字段 struct 不符，**签出的 digest 必错**；
  3. `clob/constants.rs:16 PROTOCOL_VERSION = "1"`——V3 市场 domain version 应为 "3"；
  4. `types/enums.rs:60-68`：`SignatureType` 仅 0/1/2；**signatureType=3（EIP-1271）为链上当前主导类型**，但其密钥注册机制不公开，本立项不支持（保留 EOA=0 / POLY_PROXY=1 路径）；pUSD 授权地址未配置（并入 NEX-002）。
- **Step 1 复核结论（2026-12-18；2026-12-25 重跑刷新证据并经独立 review + Human 接受记 🟢 VERIFIED，仅 Step 1；NEX-001 整体未关闭）**：100 条最新天气市场全部为 v2，3 个真实样本的生产 `/book` 均返回 `version=v2`；官方文档确认 ExchangeV3 + domain `"3"` + 11 字段 struct，本地链路三项核心签名要素均不兼容。官方另明确 legacy V1-signed orders 已不再受生产支持。3 个详细样本的 `positionIds` 与 `clobTokenIds` 数值相同，但是否全局成立仍待更大样本确认。证据见上述 Step 1 报告；Step 2 仍未授权、未执行。

**实施步骤（D3 裁决：静态比对 + Post-Only 实测）**：

- **Step 1 静态元数据比对**（只读，无资金）：
  拉取 12-01 后新建天气盘的 `GET /book` 响应（**2026-12-18 官方文档直连校正：生产统一使用 `https://clob.polymarket.com`；原预切换测试域名 `clob-v2.polymarket.com` 已退役，不再作为集成目标**），打印 tick size、最小下单量、token id 形态（positionIds vs clobTokenIds）；实测 `/book` 不返回合约地址，合约地址须另以官方合约文档/链上只读证据复核。随后与本地配置**逐字段比对**：`constants.rs` 双地址表、`signing_cache.rs` 的 `ORDER_TYPE_STR`/`PROTOCOL_VERSION`、`clob_types.rs::Order` 字段集。
- **Step 2 极端限价 Post-Only 探测**（含真实挂撤单，见授权约束）：
  在低流动性冷门天气盘（生产环境）挂远离盘口、无法成交的 Post-Only 最小额买单（价格 0.01、数量 5 shares）。签名有误 → 网关入队前返回明确错误；若返回 LIVE 后**立即撤单**，即零资金损耗验证整条签名链路。`postOnly` 字段已支持（`clob_types.rs:90`）。
- 产出探测报告（含 NEX-001B 范围界定）。

**Allowed Files**：`scripts/`（探测脚本）、`docs/`（探测报告）。**不改 `src/` 任何文件**。
**Forbidden**：Step 2 属资金相关操作——**每次执行前须 Human 逐次显式确认**（复述目标市场、价格、数量、预期撤单行为），本立项不构成对任何单次挂单的预授权。
**Required Tests**：探测脚本自检（样本拉取失败 → 明确报错退出，不静默）。
**Acceptance**：报告含 Step 1 逐字段比对表 + Step 2 证据（或网关错误原文）；结论无歧义。
**复杂度**：中（2 天）。**依赖**：无。

**NEX-001B（V2/V3 签名适配，交易语义变更——须单独质询后立项，此处仅范围草案）**：
1. `Order` struct 重构为 11 字段（`taker/expiration/nonce/feeRate_bps` 移出签名、`timestamp/metadata/builder` 加入；wire JSON 保留 `taker`/`expiration` 透传不签名）；
2. verifyingContract 按**市场版本路由**：V1 双地址（现状保留）+ V2 `0xE111...`/`0xe222...` + V3 `0xe333...`（V3 忽略 neg-risk flag）；domain version "1"/"2"/"3" 随之；
3. token_id 来源按市场版本切换（V3 市场 = positionIds）；
4. salt 精度约束（JSON number < 2^53）；
5. signatureType 维持 0/1（EIP-1271=3 不支持，密钥机制不公开）。
外部参考（go-polymarket）：V2/V3 签同一 struct 仅差 version 与合约 → 适配一次覆盖两代。

## NEX-002 启动前 allowance 预检（fail-closed）

**Goal**：启动序列增加 pre-flight 检查（fail-closed）。检查范围（2026-12-16 Human 校准）：
1. **ERC-20 allowance**：钱包对 **CTF V2（`0xE111...`/`0xe222...`）与 ExchangeV3（`0xe333...`）** 的 pUSD（`0xC011a7E12a19f7B1f670d46F03B03f3342E82DFB`）allowance，未达 `uint256::MAX` → halt；
2. **ERC-1155 集合授权**：若策略涉及卖出持仓，**PositionManager（`0x006F54F7...ae9fEF`）对 ExchangeV3 的 `isApprovedForAll`** 必须为 true——否则**买单能过、卖单在清算时报错**，此项漏检会在实盘卖单路径才暴露。

**现状（代码已确认）**：
- `GET_BALANCE_ALLOWANCE` 端点常量已存在（`clob/endpoints.rs:37`），`state_sync.rs` 用它做持仓对账（L2 签名路径可复用）；
- 启动序列挂载点：`startup_gate.rs::evaluate_early_startup` / `evaluate_startup`，失败路径已有 `trading_gate.halt(...)` 惯例（`server.rs:203/209/236/280` 等）。

**实施步骤**：
1. **链上只读核验**（`eth_call`，无资金）：pUSD 对 ExchangeV3（及 CTF V2）的 ERC-20 allowance ≥ `uint256::MAX`；PositionManager 对 ExchangeV3 的 ERC-1155 `isApprovedForAll` = true；
2. **CLOB 网关缓存核验**：`GET /balance-allowance` 返回同样达标；两路**同时核验，任一不达标即 fail-closed**（D2 定稿：链上与缓存双通道，防缓存陈旧造成误放行）；
3. 未达标 → 输出明确修复指引（合约对象 + 人工授权步骤 + 缓存刷新命令）并**中止启动**；授权操作**只由人工通过独立运维脚本手动执行**，执行后刷新缓存（`GET /balance-allowance/update`）；**严禁主交易引擎自动代发 approve 交易**；
4. 查询失败（网络/认证错误）同样 halt（fail-closed，不静默跳过）。
5. **2026-12-18 Human 补充**：Production 必须配置 `NEX_PREFLIGHT_TOKEN_IDS`，对每个 V2 positionId 执行 `CONDITIONAL-V2&token_id=...` 缓存授权检查；缺失、无法解析或阈值语义未证实均 fail-closed，不得用链上检查替代 CLOB 通道静默放行。

**Allowed Files**：`polymarket-rust/src/fast/startup_gate.rs`（或新建 `fast/preflight_allowance.rs` + 在 `fast/mod.rs` 注册）、`src/bin/server.rs`（仅接线）、`src/clob/endpoints.rs` / `src/clob/constants.rs`（合约地址常量）、对应测试文件。
**Forbidden**：**严禁主交易引擎自动代发任何链上 approve 交易**（D2 定稿红线）；不改现有对账逻辑；缓存刷新（`GET /balance-allowance/update`）只出指引、不由引擎代调。
**Required Tests**：单元（ERC-20：max / 部分 / 零 / 查询失败；ERC-1155：approved / not-approved / 查询失败；缓存与链上一致 / 不一致 / 缓存查询失败）；启动序列集成（任一通道不达标 → halt 且不进入交易态）。
**Acceptance**：`cargo test --target x86_64-pc-windows-msvc` 全绿（基线 ≥ 576）；本地演练「低 allowance → 启动 halt」+「缓存陈旧 → 启动 halt」证据；确认代码库无任何 `approve` 交易发送路径。
**复杂度**：中（2 天）。**依赖**：NEX-001 Step 1 结论（确认合约地址清单与 pUSD 地址）。

## NEX-003 双轨状态机：解耦「风险敞口」与「真实头寸」（D1 已裁决）

**Goal**：NEX 下 trade 生命周期 `MATCHED → CONFIRMED / FAILED`。纯「MATCHED 入账」遇链上 FAILED（Polygon 拥堵 / 对手方冲突致 matchOrders 回滚）产生幽灵仓位与账实偏离；纯「CONFIRMED 入账」在链上确认窗口内丧失仓位可见性，做市引擎会单边重复挂单超限。**Human 裁决（2026-12-16）：双轨模型**——可用余额/库存扣减在 MATCHED，真实账本与已实现 PnL 入账在 CONFIRMED，FAILED 自动冲销。

**架构设计（裁决原文的工程化）**：

```text
去重逻辑重构（破除静默丢弃）：
  BoundedTradeIdSet（单 trade_id 首见去重）
    → BoundedTradeStateMap<TradeId, TradeStatus>（复合键 (trade_id, status) + 状态序）
  - 允许跃迁：MATCHED → CONFIRMED / MATCHED → FAILED；首见 CONFIRMED / FAILED 合法（不伪造 MATCHED）
  - 拦截乱序回退：CONFIRMED 后收到延迟 MATCHED → 幂等丢弃 + warn；
    CONFIRMED→FAILED / FAILED→CONFIRMED / FAILED→MATCHED = Conflict fail-closed
  - 重复同态（同 status 重传）→ 幂等丢弃（保持现有去重语义）

MATCHED 到达（乐观风控占位）：
  - 写入 pending_fills
  - 立即更新 RiskEngine 净敞口（Net Exposure）与可用库存
    （防链上结算前重复报价 / 卖出未结算份额——CLOB 未结算前卖全额份额常报错）
  - 浮动未确认 PnL 计算与监控看板：D5-A 豁免/延后（NEX-003 不实施，不得声称已实现）
CONFIRMED 到达（正式账本落库）：
  - pending_fills → confirmed_ledger 正式转入
  - 更新真实资产负债表与已实现 PnL
FAILED 到达（自动冲销，Human 已批准无需人工介入）：
  - 立即释放 pending_fills 占用的风控敞口与资金/份额冻结
  - 撤销关联在途挂单（2026-12-16 Human 校准：FAILED 冲销须联动撤单，
    防止释放后的敞口被旧挂单立即重新占用）
  - 触发告警通知策略层重新评估挂单（D4-A/D6-B：结构化 warn
    `alert="strategy_reevaluate_pending_orders"` + `system_events` durable 审计行）
```

**改造面（代码坐标已确认；D2-A 定稿）**：
- `fast/trade_lifecycle.rs`（新增，D2-A）：`BoundedTradeStateMap`，复合键 `(trade_id, status)`，状态跃迁规则与 `parse_trade_status` fail-closed；
- `fast/market_events.rs`：`BoundedTradeIdSet` → `BoundedTradeStateMap`（状态跃迁机内嵌）；
- `grpc/service.rs::on_market_trade`（:1229）：按 `TradeEvent.status` 分流三态处理；
- `fast/risk_engine.rs::on_fill`（:1223）：单一入口拆为 matched/confirmed/failed 三语义（或等价参数化）；
- `fast/fill_records.rs` + `fast/fill_wal.rs`：pending/confirmed 双态持久化（WAL 记录含 status）；独立生命周期 WAL `TradeLifecycleWal`（D2-A）；
- `fast/fill_projection.rs`（D2-A，取代草案 `fills.status` / `pending_fills`）：新增独立 PG 表 `fill_lifecycle`（migration `0008_fill_lifecycle.up/down.sql`：PK `(platform, account_id, trade_id)`，`status CHECK IN ('matched','confirmed','failed')`，索引 `idx_fill_lifecycle_account`）；仅 confirmed 复用既有 `fills` 投影；既有 fills 12 字段比对不变（lifecycle 状态另经 `fill_lifecycle` 校验）；
- `fast/startup_gate.rs`：崩溃恢复语义——kill -9 后 WAL 重放遇到 MATCHED 未确认 → 恢复为 pending 态（不自动转正、不自动冲销），等待下一轮 `/data/trades` 观测收敛；恢复后 pending 超龄（可配置阈值，D3-A 默认 300 秒）→ 告警进 Halt 通道。

**崩溃恢复与对账约束**：
- 与 P2-1/P2-2 的 12 字段完整性比对（WAL↔PG）兼容：既有 fills 12 字段比对不变；lifecycle 状态另经 `fill_lifecycle` 独立校验，WAL↔PG 状态不一致 → Halt 不覆盖（沿用现有 fail-closed 惯例）；
- 冲销幂等：同一 trade_id 的 FAILED 重复到达只冲销一次（复合键去重天然保证）；
- 冲销可审计：FAILED 冲销事件写 WAL + 留痕日志（审计可回放）；D4-A/D6-B：FAILED 已应用路径写结构化告警（`alert="strategy_reevaluate_pending_orders"` warn 字段）与既有 `system_events` durable 审计行（component `fill_lifecycle`，event_type `trade_failed_reversal`，severity `warning`，payload 含 account/trade/order/token/side/size/outcome/status/action/freed_size/freed_notional）。**代码库内无策略层消费者**，外部策略层须消费日志/查询 `system_events` 完成实际重新评估（follow-up）。D6-B 回放/幂等（`c23383e`）：`system_events` 写入改为事务内 `pg_advisory_xact_lock`（按 account_id+trade_id）+ `INSERT ... WHERE NOT EXISTS`（按 component/event_type/payload account_id/trade_id 去重）；Duplicate FAILED 重投补写（`source='duplicate_backfill'`，不发告警）与启动时从 lifecycle WAL Failed 终态回放补齐（`source='replay'`）；`source=live|duplicate_backfill|replay`；不可得 `freed_size`/`freed_notional` 等字段及回放专有字段写 JSON `null`（回放非空字段仅 `account_id`/`trade_id`/`status`/`source`）；启动回放/审计写库失败 fail-closed（Halt + 启动 Err）；无新 migration、无 DB unique index。**边界**：崩溃窗口靠 Duplicate 重投或下次启动回放补齐；若既无重投且 lifecycle WAL 丢失则无法重构。

**Allowed Files（D2-A 定稿，含 follow-up 追加）**：现有 NEX-003 文件 `fast/{trade_lifecycle, market_events, fill_records, fill_wal, fill_projection, risk_engine, startup_gate, state_sync}.rs`、`fast/mod.rs`、`fast/pg_test_support.rs`、`grpc/service.rs`、`src/bin/server.rs`（仅接线/配置解析）、`db/migrations/`（`0008_fill_lifecycle.up/down.sql`、`CHECKSUMS.txt`）、对应测试；follow-up 追加：`fast/settlement_repo.rs`、`examples/fill_recovery_harness.rs`、`.gitattributes`、`.env.example`。（`state_sync.rs` 为 2026-12-18 Human 补充授权，仅读取/透传真实 trade.status 及必要恢复接线；不改 proto / RiskConfig 阈值含义 / `cancel_all`。）
**Forbidden**：不引入 MINED；不改 gRPC proto 契约（TradeEvent.status 已透传，无需协议变更）；不触碰 RiskConfig 阈值含义；confirmed 转正/FAILED 冲销不得绕过 WAL（先写 WAL 再改内存，沿用 MT-P3-01 惯例）。FAILED 仅允许撤销 `trade.order_id` 对应且仍活动的本方订单，失败即 Halt，远端确认后才改本地状态；**禁止 `cancel_all`**，本环境不得执行真实撤单。
**Required Tests**：MATCHED→CONFIRMED 转正；MATCHED→FAILED 冲销 + 重复 FAILED 幂等；CONFIRMED 后延迟 MATCHED 拦截；崩溃恢复（kill -9 后 pending 态还原，24 笔样本复用 P2-2 基准）；12 字段比对含 status 零回归；现有 fill 幂等/并发测试零回归。
**Acceptance**：`cargo test` 全绿（基线 576）；FAIL-CLOSED 演练（注入 FAILED → 冲销 + 告警 + 账本一致）；migration 有 up/down 或等效回滚脚本。

**定稿补充（2026-12-25 Human 裁决 D1-A～D9-A，commit refs：`7cb1bf4` / `2a047f5` / `bdd29a4` / `d3a0e75` / `c23383e`）**：
- **状态机契约（review 接受口径）**：MATCHED→CONFIRMED/FAILED；首见 CONFIRMED/FAILED 合法（不伪造 MATCHED）；CONFIRMED 后迟到 MATCHED 幂等丢弃 + warn；CONFIRMED→FAILED / FAILED→CONFIRMED / FAILED→MATCHED = Conflict fail-closed；重复同 status 幂等。
- **D3-A**：`NEX003_PENDING_MAX_AGE_SECS` 默认 300 秒（仅未设置时生效）；显式空/0/负数/非整数/溢出 → fail-closed Halt（不静默回落默认）；已登记 `.env.example`。
- **D5-A 豁免**：pending/unrealized PnL 计算与监控看板在 NEX-003 延后/豁免，不实施、不得声称已实现；pending trade 仅保留风控/敞口/库存占用、`pending_trades` 跟踪与 pending 超龄告警。
- **D7-A 基准与边界**：`examples/fill_recovery_harness.rs` reset 列表已纳入 `0008_fill_lifecycle`；24 笔基准复跑结果 `SUMMARY no_duplicates=true pnl_not_double_counted=true all_snapshots_equal=true`（failures 用例均 true）。已知边界：harness `recover_once` 仍为 legacy confirmed 路径，不覆盖 pending 崩溃恢复。
- **D8-A 行尾**：`.gitattributes` 增 `*.sql text eol=lf`；worktree 迁移为 LF，checksum 测试 16/16 通过。
- **D6-B 审计回放/幂等（`c23383e`）**：写 `system_events` 事务内 `pg_advisory_xact_lock`（key `fill_lifecycle:trade_failed_reversal:{account_id}:{trade_id}`）+ `INSERT ... WHERE NOT EXISTS`（按 `component='fill_lifecycle'` / `event_type='trade_failed_reversal'` / `payload->>'account_id'` / `payload->>'trade_id'` 去重）；Duplicate FAILED 重投补写（`source='duplicate_backfill'`，不发告警）与启动时 lifecycle WAL Failed 终态回放（`source='replay'`），`source=live|duplicate_backfill|replay`；不可得 `freed_size`/`freed_notional` 等字段及回放专有字段写 JSON `null`（回放非空字段仅 `account_id`/`trade_id`/`status`/`source`）；启动回放/审计写库失败 fail-closed（Halt + 启动 Err）；无新 migration、无 DB unique index。边界：崩溃窗口靠 Duplicate 重投或下次启动回放补齐；若既无重投且 lifecycle WAL 丢失则无法重构。

**当前状态（2026-12-25）**：🟢 **VERIFIED**（Verified By：WorkBuddy 独立 review + Human 接受（2026-12-25）+ 独立门禁（Rust full 704 passed / 0 failed / 1 ignored；Python gate 163 passed；checksum 16/16 LF hashes）；历史别名 `FIXED_PENDING_REVIEW` ≡ `FIXED`）——reviewed commit `7cb1bf4`（parent `fc9c611`，15 files，+9458/−673）+ follow-up 追加提交 `2a047f5`（D4-A/D6-B/D7-A）、`bdd29a4`（D8-A）、`d3a0e75`（docs 记录）、`c23383e`（D6-B 审计回放/幂等修复）；WorkBuddy 独立 review **APPROVE WITH COMMENTS**（0 Critical / 0 Major / 0 Minor / 4 Nit），Human 2026-12-25 接受并裁决 D1-A～D9-A；follow-up 独立 diff review **APPROVE WITH COMMENTS**（major 审计回放 finding 已由 `c23383e` 修复；剩余 minor/nit 为非阻塞已知边界）。非实施者 2026-12-25 独立门禁：`cargo check --offline --target x86_64-pc-windows-msvc` exit 0；全量 `cargo test --offline --target x86_64-pc-windows-msvc` exit 0 = 704 passed / 0 failed / 1 ignored（lib 655 + server 14 + p2p 34 + doctest 1）；`pytest -q --ignore=db/tests` exit 0 = 163 passed；`pytest -q db/tests/test_migration_checksums.py` exit 0 = 1 passed（16/16 LF 哈希）；全量 `pytest -q` 仍因本地 `testing.postgresql`/`initdb.exe` 路径 CRLF/换行在 `db/tests` setup 报错（环境问题，不声称通过）。**已合入本地 `feature/trading-database`（`fc9c611..3e8bbfb` fast-forward，6 commits；状态文档提交 `79b4f64`）；`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`（`origin/feature/trading-database`）；未 CLOSED**；worktree `nex-p0-repair` 与 `omos/nex-p0-repair` 已快进至主分支最新 tip（含状态文档提交 `79b4f64`）；当前待推送批次为 `c02b2c5`/`8facac0`/`f5b92e2`/`3a9f67d` + 本状态 docs 提交（Human 2026-12-25 批准，尚未推送）。`LIVE = NO-GO` 不变。
**复杂度**：**高（4–5 天）**。**依赖**：无外部阻塞（裁决已落），但建议排在 NEX-004/001/002 之后启动。

## NEX-004 订单终态防回退守卫

**Goal**：补齐 `OrderState` 终态保护缺口：`mark_submitted` / `mark_live` / `update_fill` 在订单已处终态时拒绝回退更新（记 warn/error 审计日志，返回是否生效），禁止状态倒流（Fail-Closed，2026-12-16 Human 校准）。

**终态口径（实施时须区分两层，不得混用）**：
- **订单终态**（`OrderStateStatus` 现有枚举）：Filled / Cancelled / Rejected / Expired；
- **trade 终态**（NEX 语义）：CONFIRMED / FAILED——属 NEX-003 双轨状态机范畴，订单层不新增枚举；
- Human 校准原文的「CONFIRMED、CANCELED、FAILED、REJECTED」在订单层落地为现有四终态；trade 层 CONFIRMED/FAILED 由 NEX-003 承接。

**现状（代码已确认）**：
- 已有保护：`mark_cancelled`（原子终态保护，`test_mark_cancelled_atomic_terminal_protection`）、`mark_rejected`（不覆盖 Filled）；
- **缺口**：`order_state.rs:116 mark_submitted / :123 mark_live / :132 update_fill` 三处无终态检查，终态订单可被覆盖回 Live/PartialFilled；
- NEX 语义变化（异步事件乱序到达概率上升）使该缺口从理论风险变为实际风险。

**Allowed Files**：`fast/order_state.rs` + 其测试。**单点改动，调用方（`grpc/service.rs` 下单路径与事件路径）不动**。
**Forbidden**：不改变状态机拓扑 / 不新增状态 / 不改事件通道契约。
**Required Tests**：Filled 后 mark_live / mark_submitted 拒绝；Cancelled 后 update_fill 拒绝；正常路径（submitted→live→partial→filled）零回归——现有 40+ 生命周期测试即回归网。
**Acceptance**：`cargo test` 全绿；守卫为纯增量（diff 只含终态检查 + 测试）。
**复杂度**：低（0.5 天）。**依赖**：无。**建议第一个实施**（独立、低风险、立即可验证）。

---

## 实施顺序与排期（12-16 → 12-29 倒排）

| 顺序 | 任务 | 工期 | 依赖 | 截止压力 |
|---|---|---|---|---|
| 1 | NEX-004 终态守卫 | 0.5 天 | 无 | 低（乱序风险随 NEX 常态化上升） |
| 2 | NEX-001 V2 探测（Step1+Step2） | 2 天 | 无 | **高**（结论决定 002/001B 范围） |
| 3 | NEX-002 allowance 预检 | 2 天 | NEX-001 | **高**（12-29 外部强制） |
| 4 | NEX-003 双轨状态机 | 4–5 天 | 无（D1 已裁决） | 中（FAILED 账实偏离风险即时存在） |

> 总工期约 9.5 天，12-16 → 12-29 窗口 13 天，含回归 + Human Review 后**紧但可行**；NEX-003 若与 002 并行推进（不同文件域），可再压缩 1–2 天。
> NEX-003 含 PG migration：`db/` 变更须按现有 migration 流程单独走验证（与 N2 SQL 数据层立项无冲突；D2-A 定稿为独立 `fill_lifecycle` 表，取代草案 `fills.status`/`pending_fills`）。

> 说明：变 1（epoch/seq）与变 3 的 REST 参数项经盘点确认不适用（无 WS 消费、无旧参数调用），不立项；epoch/seq 归档为 P2 备案，仅在未来接 WS 增量时另行立项。MINED 注释清理与 `state_sync.rs:1528` mock body 的 `associate_trades` 清理为 P2 文档级任务，随任一 P0 任务顺手提交（不单独立项）。

**P1 备案 — 项 6：自成交规则 STP 对齐（2026-12-16 Human 校准）**
需实测确认 NEX 自成交处理模式：撮合引擎取消的是新进 incoming 订单剩余量（Cancel-Newest / Cancel-Taker）还是盘口已有挂单（Cancel-Maker）。若为前者，本地订单状态机须将 POST /order 或 WS 回报中标记为 STP 取消的剩余量映射为**部分成交 + 部分取消**（映射到现有 Cancelled 终态语义），并释放对应冻结保证金。实测手段并入 NEX-001 Step 2 探测报告（同一次挂撤单观察响应字段），独立实施待 P0 完成后立项。

## 决策记录

| # | 决策点 | 裁决 |
|---|---|---|
| D1 | fill 入账口径（NEX-003） | ✅ **已裁决（2026-12-16）**：双轨状态机——MATCHED 乐观风控占位 / CONFIRMED 正式账本 / FAILED 自动冲销；去重键升级为 (trade_id, status) 复合键 + 单向跃迁拦截 |
| D2 | allowance 预检行为（NEX-002） | ✅ **已裁决（2026-12-16 定稿）**：启动时**只读双通道预检**（链上 `eth_call` + CLOB `GET /balance-allowance`）+ Fail-Closed 阻塞启动；**严禁引擎自动代发 `approve` 交易**；人工独立运维脚本授权后刷新网关缓存（`GET /balance-allowance/update`） |
| D3 | NEX-001 探测深度 | ✅ **已裁决（2026-12-16）**：两步实测——Step 1 静态元数据比对 + Step 2 极端限价 Post-Only 挂撤单（0.01 × 5 shares，LIVE 后立即撤单）；每次 Step 2 执行前须逐次显式确认 |
| D4 | 立项范围 | ✅ **已裁决（2026-12-16 定稿）**：P0 四项保 12-29 硬截止；**NEX-001B 质询后下周期启动**。12-29 前严禁向主干合入任何未过 P0 资金/状态机门禁的交易恢复逻辑；允许 P0-1（R-B 探测）完成后并行开展 NEX-001B 设计质询，确保 12-29 后无缝衔接。 |
| D1-A | NEX-003 冻结 reviewed commit | ✅ **已裁决（2026-12-25）**：冻结 `7cb1bf4`（parent `fc9c611`，15 files，+9458/−673）不可变；后续整改仅叠加提交 `2a047f5`、`bdd29a4`、`d3a0e75`、`c23383e`；合入前「主分支未合入」为时点表述——2026-12-25 Human 授权后主分支 `feature/trading-database` 已 `fc9c611..3e8bbfb` fast-forward 合入 |
| D2-A | NEX-003 架构与范围扩容 | ✅ **已裁决（2026-12-25）**：新增 `fast/trade_lifecycle.rs`（`BoundedTradeStateMap`，复合键 `(trade_id, status)`）+ 独立 lifecycle WAL `TradeLifecycleWal` + 独立 PG 表 `fill_lifecycle`（migration `0008_fill_lifecycle.up/down.sql`，PK `(platform, account_id, trade_id)`，status CHECK matched/confirmed/failed，索引 `idx_fill_lifecycle_account`）；仅 confirmed 复用既有 `fills` 投影；取代草案 `fills.status`/`pending_fills`；既有 fills 12 字段比对不变（lifecycle 状态另经 `fill_lifecycle` 校验）；Allowed Files 追加 `fast/settlement_repo.rs`、`examples/fill_recovery_harness.rs`、`.gitattributes`、`.env.example`；`src/bin/server.rs` 仅接线/配置；不改 proto/RiskConfig/`cancel_all`（`7cb1bf4`；follow-up `2a047f5`/`bdd29a4`） |
| D3-A | pending 超龄阈值 | ✅ **已裁决（2026-12-25）**：`NEX003_PENDING_MAX_AGE_SECS` 默认 300 秒（仅未设置时）；显式空/0/负数/非整数/溢出 → fail-closed Halt；文档化于 PLAN + `.env.example`（`7cb1bf4`） |
| D4-A | FAILED 结构化告警 | ✅ **已裁决并实施（2026-12-25，`2a047f5`）**：FAILED 已应用路径写 warn `alert="strategy_reevaluate_pending_orders"` 字段；代码库无策略层消费者，外部策略层消费日志/查询 `system_events` 为 follow-up |
| D5-A | pending 浮动 PnL | ✅ **已裁决（2026-12-25）**：unrealized/pending PnL 计算与看板在 NEX-003 延后/豁免，不实施、不得声称已实现；pending trade 仅保留风控/敞口/库存占用、`pending_trades` 跟踪与 pending 超龄告警 |
| D6-B | FAILED durable 审计 | ✅ **已裁决并实施（2026-12-25，`2a047f5`）**：既有 `system_events` 写审计行（component `fill_lifecycle`，event_type `trade_failed_reversal`，severity `warning`，payload 含 account/trade/order/token/side/size/outcome/status/action/freed_size/freed_notional）；回放/幂等由 `c23383e` 补齐：事务内 `pg_advisory_xact_lock`（按 account_id+trade_id）+ `INSERT ... WHERE NOT EXISTS`，Duplicate FAILED 补写（`source='duplicate_backfill'`，不发告警）与启动 lifecycle WAL Failed 回放（`source='replay'`），不可得字段写 JSON `null`（回放非空字段仅 account_id/trade_id/status/source），回放/审计写库失败 fail-closed（Halt + 启动 Err）；无新 migration/DB unique index；边界：无重投且 lifecycle WAL 丢失则无法重构 |
| D7-A | harness 0008 与 24 笔基准 | ✅ **已裁决并实施（2026-12-25，`2a047f5`）**：reset 列表纳入 `0008_fill_lifecycle`；24 笔基准复跑 `SUMMARY no_duplicates=true pnl_not_double_counted=true all_snapshots_equal=true`（failures 用例均 true）；`recover_once` 仍为 legacy confirmed 路径（不覆盖 pending 恢复，已知边界） |
| D8-A | SQL 迁移 LF 行尾 | ✅ **已裁决并实施（2026-12-25，`bdd29a4`）**：`.gitattributes` 增 `*.sql text eol=lf`；worktree 迁移 LF，checksum 测试 16/16 通过 |
| D9-A | 状态口径别名 | ✅ **已裁决（2026-12-25）**：canonical `FIXED`；`FIXED_PENDING_REVIEW` = 历史别名 ≡ `FIXED`；`OPEN` ≡ `TODO`；`VERIFIED` 仅非实施者；NEX-003 合入前时为 `FIXED`（非 VERIFIED/CLOSED，未合入/未推送），2026-12-25 合入后当前为 🟢 `VERIFIED`（不标 CLOSED；已 `fc9c611..3e8bbfb` 合入，状态文档提交 `79b4f64`；`fc9c611..79b4f64` 7 commits 已推送至 `79b4f64`） |
| S1-A / G-002 | NEX-001 Step 1 与 P1-GAMMA-002 复审接受 | ✅ **已裁决（2026-12-25）**：**NEX-001-S1 仅 Step 1** 记 🟢 `VERIFIED`（2026-12-25 重跑 + 独立 review APPROVE WITH COMMENTS + Human 接受；证据 `docs/NEX_001_STEP1_RERUN_2026-12-25.md`、`docs/samples/nex001/`；旧报告 `docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md` 原样保留）；NEX-001 整体未关闭；Step 2 与 NEX-001B 仍 `TODO（未授权）`。**P1-GAMMA-002** 记 🟢 `VERIFIED`（独立复审 APPROVE WITH COMMENTS + 独立门禁 `test_market_discovery.py` 20 passed / Python gate 169 passed / checksum 1 passed + Human 接受；不标 CLOSED；残余风险保留）。批准推送 `c02b2c5`/`8facac0`/`f5b92e2`/`3a9f67d` + 本状态 docs 提交（`85afa11`）已于 2026-12-25 推送，`origin == HEAD == 85afa11`；`LIVE = NO-GO` 不变 |

> **D4 执行红线（定稿）**：NEX-001B（签名适配 / 交易恢复）**不得在 12-29 前合入主干**，只允许在 P0-1 完成后做设计质询（不产出可合入代码）。P0 四项各自完成后按 `git diff` + 测试门禁交 Human Review，四项全过才构成 12-29 合规基线。
>
> 附注（裁决细化的工程提醒）：
> 1. signatureType=3（POLY_1271，2026 新 Deposit Wallet）当前枚举不存在（`enums.rs:60-68` 仅 0/1/2）——若 Step 1/2 判定需要，属 NEX-001B 适配范围，含签名语义变更，需单独质询；
> 2. `constants.rs` 的 verifyingContract 现为静态双地址表（CTF + NegRisk），V2/V3 适配若需「按市场元数据动态读取」，同样落在 NEX-001B。

## 验收门禁（每项提交前）
- `cargo check --target x86_64-pc-windows-msvc` 0 error（PROTOC 环境变量按 AGENTS.md）。
- `cargo test --target x86_64-pc-windows-msvc` 全绿（基线 **≥ 576 passed**）。
- `python -m pytest -q` 全绿（基线 **≥ 150 passed**，`--ignore=db/tests`）。
- **全量 `git diff` 逐行复审**：重点审状态机边界（终态守卫拦截点、状态跃迁合法性、冲销幂等），确保零回归（2026-12-16 Human 校准）。
- `git status` 除本任务 Allowed Files 外无多余改动；改动前 `git status` 确认无在途工作。
- 不触碰 proto / RiskConfig 阈值 / 聚合器与 gRPC 契约 / 资金控制语义（D2 选 A 的前提）。

## 风险与回滚
- NEX-001/002/004 为 fail-closed 增量改动，无 schema 变更 → 回滚 = revert 单提交。
- NEX-003 含 PG migration（独立 `fill_lifecycle` 表，migration `0008_fill_lifecycle.up/down.sql`）→ 回滚 = revert 代码提交 + migration down 脚本；migration 与代码**同提交**交付，禁止只上其一。
- NEX-003 双轨改造触碰 fill 记账主链（WAL/PG/风控三方）：实施期间 P2-2 的 24 笔崩溃恢复基准必须复跑通过，任何幂等/双计回归即停止上线。
- 最大不确定性已收敛（2026-12-16）：本地签名链路对 V2/V3 市场**三重不兼容已坐实**（V1 合约地址 + domain version "1" + 12 字段旧 struct）。**NEX-001B（V2/V3 签名适配）是天气盘交易恢复的前提**，属交易语义变更，须 grill-me 质询 + 单独立项；12-29 前完成 P0 四项 + 001B 存在排期压力，需 Human 在「赶工 001B」与「接受天气盘下单暂不可用」之间排定优先级。signatureType=3（EIP-1271）经外部佐证密钥注册机制不公开，明确不支持（保留 0/1）。
