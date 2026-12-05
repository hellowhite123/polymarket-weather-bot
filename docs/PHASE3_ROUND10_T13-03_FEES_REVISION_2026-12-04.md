# T13-03 手续费章节修订版（2026-12-04）

- **性质**：DOCUMENTATION ONLY；不改代码
- **权威来源**：`https://docs.polymarket.com/trading/fees.md`（2026-12-04 一手采样 `docs/samples/fees.md`）
- **结论**：**费率表与公式已一手确认**；舍入 = **5 位小数**、最小手续费 = **0.00001 USDC**（官方 `fees.md`）；“手续费完整核算”仍未通过，剩余映射/扣取方式需验证。
- **状态**：`P1-02` 由 `BLOCKED` 升级为 **OPEN**（有权威口径，待实现与对账）；不得标 `VERIFIED`。

---

## 1. 官方费率表（采用 2026-12-04 采样值）

| Category | Taker Fee Rate |
|---|---:|
| Crypto — BTC 5-minute and 15-minute up/down | 0.05 |
| Crypto — all other markets | 0.01 |
| Sports | 0.05 |
| Finance | 0.05 |
| Tech | 0.05 |
| Politics — elections | 0.05 |
| Politics — excluding elections and geopolitics | 0.01 |
| Economics | 0.01 |
| Culture | 0.01 |
| Weather | 0.01 |
| Mentions | 0.01 |
| Geopolitics | 0 |
| Combos | 0.05 |
| Other / General | 0.05 |

- **Maker 费率：0**；**仅 taker 收费**。
- 不得采用任何“Crypto=0.07 / Finance=0.04”等未经官方文档支持的修正。

## 2. 计费公式（官方）

```text
fee = C × feeRate × p × (1 - p)
```

- `C` = 成交份额（shares）；
- `p` = 成交价；
- 费用以 **USDC** 计；
- 价格对称：0.3 与 0.7 的费用相同；
- Combos 使用独立 taker 费率（0.05），不继承 leg 的费率。

## 3. 市场级参数（文档）

新版市场对象暴露：

```json
{
  "feesEnabled": true,
  "feeSchedule": {
    "rate": "0.05",
    "exponent": 1,
    "takerOnly": true,
    "rebateRate": "0.25"
  }
}
```

CLOB 旧字段样本（`docs/samples/clob_market_detail.json`）：`maker_base_fee=1000`、`taker_base_fee=1000`。

### 3.1 接口区分（SDK / REST）

- `get_market(condition_id)`（Gamma 市场对象）≠ `get_clob_market_info(condition_id)`（CLOB 市场对象）；
- `/markets/{id}`（Gamma）≠ `/clob-markets/{id}`（CLOB）；
- 手续费参数只在 **CLOB 市场对象**的 `maker_base_fee/taker_base_fee`（旧字段）或 `trading.feeSchedule`（新字段）中；引用时必须注明来源路径。

### 3.2 成本口径区分

| 口径 | 含义 | 处理 |
|---|---|---|
| Taker Fee | 逐笔手续费（`C × rate × p × (1-p)`，5dp，min 0.00001 USDC） | 计入成交成本 |
| Maker Rebate | 返佣（按 maker 档位/市场 `rebateRate`） | **实际收到后才入账**；不得预抵扣/预估 |
| Net Trading Cost | Taker Fee − 实际 Rebate | 用于绩效/成本分析，不得倒推逐笔 fee |

## 4. 仍未验证（不得视为完成）

| 项 | 状态 | 需要的证据 |
|---|---|---|
| `feeSchedule.rate` 与 `exponent` 的完整计算关系 | 未确认 | 官方公式的 exponent 版本；`exponent≠1` 的样本 |
| CLOB `base_fee=1000` 与 `feeSchedule.rate` 的换算 | 未确认 | 同一市场的两者对照 + 官方说明 |
| `feesEnabled` 的控制语义（关闭时是否仍按类别收费） | 未确认 | 官方说明 + 对照市场 |
| BUY / SELL 的实际扣取方式（成交额扣减/额外扣款） | 未确认 | 资金流水/成交明细对照 |
| Maker rebate 的结算机制 | 未确认 | rebate 发放记录（收到后入账，不得预抵扣） |
| Data API `/v2/trades` 无逐笔 fee 字段时的对账方法 | 未确认 | CLOB 认证成交流水或资金流水 |

> **类别费率表正确 ≠ 手续费核算已通过。** 不得据此把 `P1-02` 标为 `VERIFIED`。

## 5. 已知错误做法（禁止）

1. 用类别费率直接当“每笔费率”而不乘 `p(1-p)`；
2. 把 Maker rebate 未经核实抵扣逐笔 Taker fee；
3. 用 `fee=0` 或估算费率入账；
4. 用 Data API v2 trades 推断 fee（该端点无 fee 字段）；
5. 把 `base_fee=1000` 未经验证当作 `rate=10%` 或 `0.01`。

## 6. 后续实现设计（仅设计，不在本轮）

1. 手续费来源优先级（待裁决）：
   a. 认证 CLOB `/data/trades` 的逐笔 fee 字段（若存在）；
   b. 市场 `feeSchedule` + 官方公式计算；
   c. 资金流水对账兜底。
2. `fee` 计算：`C × rate × p × (1-p)`，按 `FEE_SCALE=6` 规范化，舍入规则需与官方样本对齐。
3. 写入 `fills.fee` / `FillFact.fee` / `fee_rate_bps`（若可得），并进入 WAL/Digest 身份。
4. 净 PnL = 毛 PnL − fee；maker rebate **单独结算**，不冲减逐笔 fee。
5. 测试：
   - 类别费率表逐项；
   - 0 费（Geopolitics）与收费市场；
   - 价格对称（0.3/0.7）；
   - 舍入边界与最小收费；
   - BUY/SELL 两个方向；
   - 缺失 fee 时 fail-closed（不得默认 0）。

## 7. 验收标准（文档层）

- [x] 官方费率表逐项记录，保留原始采样 `docs/samples/fees.md`；
- [x] 公式与“仅 taker”记录；
- [x] 舍入 = 5 位小数、最小手续费 = 0.00001 USDC（官方 `fees.md`）；
- [x] 未验证项显式列出；
- [ ] `feeSchedule.rate/exponent`、`base_fee` 映射、`feesEnabled` 语义、扣取方式、rebate 机制（待一手样本）
- [ ] 收费成交对账样本（待）
