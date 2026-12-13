# von-neumann — v0 实施规格（冻结版）

- **状态**：`V0_FROZEN`（2026-12-13，决策已对齐；实现未启动）
- **代码状态**：不创建代码、不接真钱、不改旧仓库
- **启动条件**：当前阶段验收 + 接口/数据口径冻结后启动；不等旧系统 `LIVE = GO`
- **旧仓库关系**：只读参考；新仓库不 import 旧 `strategy_engine` / `polymarket-rust`
- **一句话**：用官方 METAR 与双源预报算出日最高温分布，只在“可执行价仍有净边际”时做方向性 taker，先证明正期望，再让真钱进场。

---

## 1. 范围

### 1.1 证明阶段启用

- 城市：**纽约（NYC）**、**上海（Shanghai）**
- 事件：**日最高温（daily high temperature）**
- 站点：纽约 `KLGA`；上海 `ZSPD`（逐市场确认，`ZSSS` 为可能的系列变体）
- 交易：Polymarket CLOB，方向性 taker；不做中性双边做市
- 资金：先 paper；证据通过后 $100 级 live

### 1.2 后置

- 日最低温（daily low）：日最高温双城证据包通过后启动
- 其余四城（伦敦、首尔、亚特兰大、洛杉矶）：接口与配置预留，证明阶段不启用
- 6 城并行、组合套利、做市、UI：不在 v0 范围

### 1.3 非目标

- 不做中性双边做市、库存管理、Quote Skew
- 不做互斥事件多腿组合套利
- 不做前端 UI
- 不把链上 payouts / `cse_id` 升格为赢家权威
- 不在证据门槛通过前接真钱

---

## 2. 成功标准与证据门槛

### 2.1 结算标签复现（硬门槛）

对 NYC / Shanghai 各 **60–90 天**逐日：

1. 从 `aviationweather.gov` 拉取官方 routine METAR；
2. 按官方规则计算当日最高温与档位；
3. 与 Polymarket 已结算 outcome 全量对账。

通过条件：**100% 一致**，或每个差异都能用官方规则解释并留证。未通过不得进入回测。

### 2.2 历史 walk-forward

- 只用当时可见的 forecast vintage；禁止 lookahead。
- 扣实际费率与盘口滑点后，walk-forward 净期望为正。
- Brier / CRPS / 可靠性图达标；校准必须 out-of-sample。
- 同时记录 +20 bps、+50 bps 成本压力情景。

### 2.3 Paper 前瞻

- 每城 **≥30 笔闭合交易**，且 **≥4 周**。
- 覆盖盈利日/亏损日、至少一次模型大幅修正或数据异常。
- 压力成本下仍为正期望。

### 2.4 $100 live 验证

- 每城/整体 **≥2 周**、**≥10 笔闭合交易**。
- 净 PnL 为正；最大回撤在预设范围内；无 P0 数据/执行事故。
- 通过后才从固定小额切到权益比例（D 阶段）。

---

## 3. 市场与站点

### 3.1 站点是市场属性，不是城市常量

每个市场必须落：

- `city_id`
- `event_type`（`daily_high` / `daily_low`）
- `station_icao`
- `resolution_source`
- `resolution_rules_hash`（规则文本哈希）
- `unit`（`F` / `C`）
- `bin_scheme`

站点从市场 `resolutionSource` / 规则解析，例如 `ids=KLGA`、`ids=ZSPD`。

### 3.2 Fail-closed

- 只接受唯一 4 位 ICAO。
- 多站（如 `ids=ZSPD,ZSSS`）、缺站、格式变化：市场标记 `unresolved_station`，不生成信号，进告警队列。
- 城市默认站只用于核对，不用于结算兜底。

### 3.3 多城市接口

从第一天使用通用 schema：

```text
CityConfig(city_id, timezone, default_station, unit, slug_pattern, enabled_event_types)
WeatherMarket(city_id, station_icao, event_type, resolution_source, bins, ...)
```

证明阶段只启用 NYC + Shanghai；其余四城为 `enabled=false` 配置占位。

---

## 4. 数据层

### 4.1 观测

- 主源：`aviationweather.gov` METAR（与 Polymarket resolution source 对齐）。
- 上海辅助：彩云，仅用于 nowcast/临近修正，不参与结算口径。
- 纽约预报：NOAA NWS + ECMWF/Open-Meteo。
- 上海预报：彩云 + ECMWF/Open-Meteo。

### 4.2 时区

- 原始观测存 `observed_at_utc`。
- 同时存 `station_local_date`，用 IANA 时区（`America/New_York`、`Asia/Shanghai`）。
- 聚合与回测只认 `station_local_date`；不手写 UTC offset。
- 纽约自动处理 EST/EDT。

### 4.3 单位与取整

- 内部统一 `temp_c_tenths`（整数十分之一摄氏度）。
- 输出层按市场规则：
  - 纽约：`°C → °F`，half-up 到整 °F；
  - 上海：`°C`，half-up 到整 °C。
- 禁止在数据入口提前取整；只在 `bin_mapper` 最后一步取整。

### 4.4 METAR 解析规则

- 只计 routine 观测；`SPECI` 不计。
- 优先 T 组（`T` + 8 位，十分之一 °C）；无 T 组则用 body 温度（整 °C）。
- 按站点本地日期归属。
- 精确 half-up；`.5` 向上。
- 记录原始 METAR 行、解析字段、来源 URL、抓取时间。

### 4.5 新鲜度

- METAR 轮询 60 秒；新报触发事件。
- 预报按源更新节奏拉取；另设 5–15 分钟兜底。
- 所有抓取失败进入显式状态，不用旧数据静默顶替。

---

## 5. 概率模型

### 5.1 融合

- 每城双源；先等权/分歧加权 ensemble。
- 源间分歧超过阈值：不交易，记录 `source_divergence`。
- 样本足够后，启用滚动 out-of-sample isotonic 校准；校准版本号落库。

### 5.2 分布与档位

- 输出完整分布：所有可交易档位 + `unavailable` + 首尾开区间。
- `unavailable` 不得设为 0 后强行归一化；给保守先验并持续校准。
- 首尾开区间用分布尾部积分。
- `bin_mapper` 输出：`bin_id / probability / lower / upper / unit / is_open_tail`。

### 5.3 不确定度

- 每个档位带不确定区间/半宽。
- 入场阈值使用“模型不确定半宽”，不是只看点估计。

---

## 6. 信号层

### 6.1 市场基准价

- `BUY_YES`：可执行 `ask`。
- `BUY_NO`：`1 - bid`。
- mid 只展示，不参与信号。
- 费用按市场实际费率；滑点按盘口。

### 6.2 净边际

```text
net_edge = p_model - executable_price - fee - slippage_buffer
```

入场条件：

```text
net_edge >= max(0.05, 0.5 * uncertainty_halfwidth)
net_edge / executable_price >= 0.10
```

### 6.3 选档

- 每个事件只选 `max(net_edge)` 的一档。
- 不因“多档都正”而多腿下单；多档留到证明阶段之后。
- `unavailable` 不交易，但保留概率质量。

### 6.4 触发

- 事件驱动：新 METAR / 预报更新 / 盘口显著变化。
- 5–15 分钟兜底轮询。
- 去抖：同一 `(market, observation_id)` 只触发一次。
- 冷却：同市场同方向 30 分钟。
- 同一事件每天最多 1 笔新开仓。

### 6.5 信号记录

```text
signal_id, city_id, station_icao, market_id, event_id, bin_id,
p_model, executable_price, fee, slippage_buffer, net_edge,
uncertainty_halfwidth, source_divergence, created_at, observation_id
```

---

## 7. 执行层

### 7.1 订单类型

- `marketable limit`（taker）：价格穿过对手价，保护最坏成交价。
- `GTD = now + 60s`；未成交部分到期，本地再发一次撤单做双保险。
- 不做被动挂单、不做 maker 排队。

### 7.2 部分成交

- 不追价；成交多少算多少。
- 剩余立即撤销。
- 记录 `requested_qty / filled_qty / avg_price / unfilled_reason`。

### 7.3 幂等与冷却

- 使用 `(market_id, direction, observation_id)` 幂等键。
- 同一观测只允许一笔。
- 同市场同方向 30 分钟冷却。
- 同一事件每天最多 1 笔新开仓。
- 不补仓、不摊平。

### 7.4 退出

- 默认持有到官方结算。
- 早退只允许：
  - 官方 METAR 使持仓档位数学上不可能（`bin_impossible`）；
  - 风控 Halt；
  - 数据源失效/无法确认。
- 早退必须记录触发观测的原始 METAR 行。

### 7.5 执行边界

- CLOB-only；v0 不实现链上 redeem/claim。
- 不在本规格内做多腿原子单、negRisk 组合执行。
- 私钥/API key 走环境或密钥管理，不进仓库。

---

## 8. 风控与仓位

### 8.1 证明阶段（A）

- 单笔成本 **$10–$20**（默认 $15）。
- 最多 **5 笔并发**；单市场 ≤$20。
- 日亏上限 **$20**（已实现、UTC 日、不含浮亏）；触达后只禁止新开仓，已有持仓持有到结算。
- 日亏上限只约束新开仓；已有持仓的结算损失仍可能超过 $20，因此同时受单笔/并发/总敞口约束。
- 不补仓、不摊平、不做马丁格尔。

### 8.2 后期（D）

- 单笔 ≤5% 权益。
- 总敞口 ≤20%。
- 单市场 ≤5%。
- 同日同气候区合计 ≤10%。
- 相关性桶按配置分组，不按城市名硬编码。

### 8.3 临近结算

- 主策略：结算/停止交易前 2 小时禁止新开仓。
- 收敛模式：独立开关、独立仓位、独立归因；只做官方 METAR 已确认的极值窗口。
- 两种模式不得共享同一笔归因。

### 8.4 Kill Switch

- 日亏、数据失效、WS/API 断线、结算身份异常、手工 Halt：Rust 侧强制拒绝新单。
- Python 侧无论发什么，Rust 端都必须拦截超额/超限订单。

---

## 9. 回测、Paper 与 Live

### 9.1 Paper 成交

- 只按 ask 成交。
- 受 top-of-book 数量限制；超出不成交。
- 计实际费率与盘口滑点。
- 记录 `gross_edge / fee / slippage / net_edge`。

### 9.2 成本压力

- 基础：实际费率 + 盘口滑点。
- 压力：+20 bps、+50 bps。
- 只有压力情景下仍正期望，才进入 $100 live。

### 9.3 回测纪律

- 只用当时可见 forecast vintage。
- 结算标签来自第 2.1 节的 METAR 复现，不用 Polymarket outcome 直接回填。
- 记录 `train / validation / test` 切分与校准版本。
- 禁止在同一段数据上拟合又评估。

### 9.4 复盘库

- v0 可用 SQLite 记录：
  - 预测概率 vs 可执行价 vs 成交价 vs 官方结算价
  - 信号、订单、费用、滑点、退出原因
- 能直接查询胜率、期望、回撤、按城市/档位拆分。

---

## 10. 市场发现

### 10.1 新模块边界

新建 `weather_markets` 作为天气市场门面：

- 复用 `GammaClient` / `MarketRegistry`；
- 拥有 `WeatherMarket`、城市/事件/站点解析；
- 不复制 Gamma 分页/重试/mock/registry。

### 10.2 流程

1. 拉取 Gamma 市场；
2. 过滤 `target_cities = [NYC, Shanghai]`、`event_type = daily_high`；
3. 解析 `resolutionSource` → `station_icao`；
4. 失败/多站 → `unresolved_station`，告警，不生成信号；
5. 写入 registry，供信号层读取。

### 10.3 多城市预留

- 配置中保留 6 城 `CityConfig`；仅两城 `enabled=true`。
- 新增城市 = 配置 + 站点解析测试，不改 schema。

---

## 11. 架构与仓库

### 11.1 Monorepo

```text
von-neumann/
  python/
    data/          # METAR, forecast, timezone, settlement replay
    markets/       # weather_markets facade
    probability/   # ensemble, calibration, bin_mapper
    signals/       # edge, trigger, cooldown
    risk/          # sizing, exposure, kill switch
    ops/           # Feishu, logging, metrics
  rust/
    clob/          # EIP-712, order submit/cancel
    execution/     # marketable limit, GTD, idempotency
    risk/          # hard limits
  proto/           # minimal Signal / OrderIntent / Fill contracts
  configs/         # cities, stations, thresholds
  tests/
```

### 11.2 依赖纪律

- 不 import 旧仓库 `strategy_engine` / `polymarket-rust`。
- 可参考旧实现的协议/常量，但新代码独立。
- `proto/` 只定义最小契约；不提前做多腿/组合订单。

### 11.3 启动条件

- 当前阶段验收完成；
- 接口/数据口径冻结；
- 不要求旧系统 `LIVE = GO`；
- 新库先跑 paper/shadow，再切 CLOB。

---

## 12. 告警与可观测性

- 飞书自定义机器人 Webhook V2。
- 开启签名校验；secret 走环境变量。
- 频率限制 100 次/分钟、5 次/秒；消息体 ≤20 KB。
- 只推四类：
  - `signal`
  - `order`
  - `risk_halt`
  - `daily_summary`
- 飞书失败：本地日志 + `alert_delivery=failed`，不阻塞主循环。
- 告警只出站，不做控制入口。

---

## 13. 里程碑

| 里程碑 | 内容 | 通过条件 |
|---|---|---|
| M0 | 本 spec 冻结 | 评审确认 |
| M1 | NYC/Shanghai daily high paper 纵切 | METAR→概率→bin→信号→paper 账本跑通 |
| M2 | 结算复现 + 历史 walk-forward | 60–90 天 100% 一致；扣费后正期望 |
| M3 | Paper 前瞻 | 每城 ≥30 笔、≥4 周；压力成本下正 |
| M4 | Rust CLOB GTD 执行 | 签名、挂单、撤单、部分成交、断线重连通过 |
| M5 | $100 live | 每城/整体 ≥2 周、≥10 笔；净正、无 P0 |
| M6 | 切 D + 日最低温 | 证据包通过后按配置扩展 |

---

## 14. 验收清单

- [ ] 站点逐市场解析；多站/缺站 fail-closed
- [ ] UTC + `station_local_date` 落库；纽约 DST 通过
- [ ] 内部 `temp_c_tenths`；输出 half-up 正确
- [ ] METAR 复现 60–90 天 100% 一致
- [ ] `unavailable` 与开区间概率闭合
- [ ] 只认可执行 ask/`1-bid`
- [ ] 事件驱动 + 去抖 + 30 分钟冷却
- [ ] 单事件只打一档
- [ ] marketable limit + GTD 60s + 不追价
- [ ] 日亏 $20 停新开仓
- [ ] paper 每城 ≥30 笔/≥4 周
- [ ] 压力成本下仍正期望
- [ ] 飞书四类告警可用
- [ ] 旧仓库零改动、零 import

---

## 15. 未决默认值（实现前确认）

以下不阻塞 v0，但实现时必须落默认值：

- GTD 60 秒是否按市场微调
- 日亏上限是否随 D 阶段调整
- paper 滑点缓冲的默认值
- 预报轮询间隔与缓存 TTL
- 飞书消息模板与 @all 触发条件
- 新仓库 CI/部署方式

---

## 16. 红线

- 不接真钱，直到第 2 节证据门槛全部通过。
- 不做中性双边做市、不做组合套利、不做 UI。
- 不把 `cse_id` / 链上 payouts 当作赢家权威；T12-08 不变。
- 不用旧数据静默顶替新数据；解析失败必须显式告警。
- 不把 `settlement_id`（DEC-0012 账本标识）与 `chain_settlement_event_id`（`cse_id`）混用。
- 不改写已归档审计证据；实现只在新仓库进行。

---

**v0 状态**：`FROZEN`。下一步是评审本 spec；评审通过后才创建 `von-neumann` 代码库。
