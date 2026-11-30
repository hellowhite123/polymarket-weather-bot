# DEC-0012 送 GPT 交叉复审（2026-11-30）

- **编制**：WorkBuddy（旺财，独立审计方）
- **目的**：供 GPT 对 DEC-0012（settlement_id 派生方案，草案）做交叉复审；您只需把本文件全文转给 GPT 即可
- **背景自包含**：Polymarket 天气预测市场量化交易系统。Rust 执行层 + Python 策略引擎，PostgreSQL 持久化。`settlement_id` 是结算事实的唯一标识，将进入 migration 0004 建立的唯一索引 `(account_id, token_id, settlement_id)`，实盘数据一旦写入难回退。
- **证据等级声明**：本方案基于官方文档镜像与公开资料交叉核实（二手，多处一致）；一手样本因本机网络不可达 Polymarket 待补（见文末采样作业）。GPT 复审时请考虑此证据等级。

---

## 一、待裁决事项

批准或驳回 settlement_id 派生方案（DEC-0012）：

```
settlement_id = "stl-" + sha256("PMSET1" | condition_id | winning_asset_id)[..32]
```

即：域名分隔版本号 `PMSET1`、竖线分隔、sha256 取前 32 个十六进制字符（128 bit），前缀 `stl-`。

## 二、设计依据

**双源互备的事件源**：

1. 主：CLOB websocket market 频道 opt-in `market_resolved` 事件，字段含 `market`（=condition_id）、`winning_asset_id`、`winning_outcome`；
2. 备：gamma-api 轮询 `closed=true&resolved=true` 且本地未结算的市场（幂等读，抗重放、补漏）。

**派生而非上游提供的原因**：市场结算事件不含 settlement_id 字段，需本地生成稳定标识。

**验收要求对照**：

| 要求 | 满足方式 |
|---|---|
| 字段来源确认 | condition_id + winning_asset_id，两源同字段互相印证 |
| 唯一性范围 | 每 (condition_id, 获胜 token) 唯一；每次裁决至多一个获胜 token |
| 同事件重放 ID 稳定 | 派生自确定性字段，与传输次数/时间无关；ws 重推、重复轮询、重启重放均产出同一 ID |
| 不同结算周期 ID 不同 | condition_id 或 winning_asset_id 任一不同 → ID 不同 |

**UMA 争议改判风险备案**：争议改判可能使同一市场 `winning_asset_id` 翻转 → 派生出**新** settlement_id，而 0004 唯一索引会拒绝对同 `(account, token)` 的第二笔结算 → 系统 fail-closed（Halt + 人工介入，Runbook 写明处置：人工冲正或接受拒结）。业务不变量「同 token 单结算」（DEC-0010）不含争议改判豁免，本备案不修改 DEC-0010。

**配套对账设计（P0-02 解除路径，供参考）**：data-api `/trades` 公共分页（无需凭证，bot 已在消费该 feed）按 transaction_hash 与 WAL 比对；kill 测试改走 paper + SIGKILL，不再依赖生产凭证。

## 三、请 GPT 重点挑战的问题

1. **碰撞域**：`sha256[..32]`（128 bit 截断）对 settlement_id 的碰撞风险是否可接受？是否有必要用全 64 字符？结算量级的增长是否改变你的判断？
2. **分隔与编码**：`"PMSET1" | condition_id | winning_asset_id` 的分隔方式是否存在歧义拼接风险（如字段本身含 `|`）？condition_id / winning_asset_id 的字符集是否有保证（是否恒为 0x 前缀 64 位十六进制）？
3. **版本号必要性**：`PMSET1` 域名分隔是否足以支持未来算法变更？变更时的迁移策略是否成立（老 ID 不变，新结算用新算法）？
4. **改判备案完备性**：UMA 改判 → 新 ID → 0004 拒单 fail-closed 这条链路是否有漏洞？是否可能引入"市场已拒结但策略层认为已结算"的状态不一致？Runbook 需要覆盖哪些情形？
5. **双源冲突**：主源（ws 事件）与备源（gamma 轮询）若给出不同 `winning_asset_id`（如轮询命中改判前的缓存），以谁为准？是否需要"先到的稳定 ID + 后到的差异触发告警"而非静默覆盖？
6. **证据等级**：在仅二手文档证据（无一手样本）的情况下批准 DEC-0012 是否过早？签署后是否应保留 feature-flag 关闭直到一手样本补登？

## 四、复审输出格式（请 GPT 按此回复）

- 每项问题：【成立 / 不成立 / 需补充】+ 理由
- 总结论：【无实质异议，可签署】/【有实质异议，待解决后复审】（异议须列出）

## 五、附：一手采样作业（补齐证据等级用）

```bash
curl -s "https://gamma-api.polymarket.com/markets?closed=true&resolved=true&limit=1"
curl -s "https://data-api.polymarket.com/trades?limit=2"
curl -s "https://docs.polymarket.com/api-reference/account/get-trade-history" | head -c 2000
```
