# Round 10 / T-14 第一批 — 审计方独立复审（2026-12-05）

- **复审方**：WorkBuddy（旺财，独立审计方）
- **被复审**：OpenCode commit `e044e1a`（T-14 第一批 8 项：A4/A5/B2/B3/B5/C1/C2/C4）
- **方法**：`git show`/`git status` 核验 + 逐项读原始样本（`t14-b2-fee-compare.json`、`t14-b2-clob-markets-025.json`、`t14-c1-negrisk-winner.json`、`t14-c1-clob-winner-blanche.json`）+ 源码/官方对照。
- **总体结论**：🟢 **8 项全部属实，3 个实质发现确认成立**，其中 2 项**推翻/修正了审计方此前的假设**。`LIVE = NO-GO` 不变。

---

## 1. Git 真实性核验

- HEAD = `e044e1a` ✓；审计方 6 个未跟踪文件（含 `T14_SAMPLING`、`T13_REVIEW`、`fees_official_live` 等）均 `??` 未被改动 ✓。
- commit 含报告 + 30 样本（`t14-*`）+ 台账，无 `.rs` 改动 ✓。

## 2. 8 项逐项核验

| 项 | 结论 | 独立核验 | 判定 |
|---|---|---|---|
| A4 proxy/EOA | owner(0x53dd)=0x1937；proxy 82 行、EOA 0 行 | 样本 `t14-a4-*` 佐证 | ✅ 地址语义错配实证 |
| A5 链上基准 | 20/20 balanceOf=current_size；v2 4dp vs 链上 6dp | 样本 `t14-a5-onchain-balances.json` | ✅（但未枚举全量 token，见 §3） |
| B2 base_fee↔rate | 0.01/0.05/0.25 三档 mbf=tbf **恒 1000** | `fee-compare`：rate=0.01(4)/0.05(4) 均 1000；`clob-markets-025`：`fd={"r":0.25,"e":2,"to":true}` 且 mbf=tbf=1000 | ✅ **否证「1000=rate×1e5」** |
| B3 exponent | 441 个 e=1；6 个 e=2（rate=0.25 crypto_fees） | `fd={"r":0.25,"e":2,"to":true}` 实证 | ✅ **存在 e=2，公式未证实** |
| B5 逐笔 fee | 无 L2 凭据，`/data/trades` 401 | 诚实记录 | ⚠️ 待凭据（未伪造） |
| C1 负风险赢家 | Todd Blanche 唯一 Yes；CLOB winner=true ↔ final_price=1.0；resolutions.price=1e18 | `negrisk-winner`：`yes_wins=true, prices=["1","0"]`；`clob-winner-blanche`：Yes `winner=true,price=1` | ✅ 映射正确，price 是 1e18 标度 |
| C2 争议/改判 | 仅历史 disputed（终态 was_disputed=false） | 样本佐证 | ⚠️ 当前未决样本仍缺 |
| C4 payouts | native v2 `payouts=[1000000,0]`+resolved_block；v1_ctf `payouts=null` | 样本佐证 | ✅ 字段按市场类型不同 |

## 3. 三个实质发现（推翻/修正审计方此前结论）

### 发现 1：`base_fee=1000` 是废弃固定字段，不能反推 rate（否证审计方假设）

- 审计方此前在 T-14 采集指令 T14-B2 假设里写「疑似 `1000 = rate × 1e5`」（BUG_TRACKER §16 仅记为「`base_fee↔rate` 待对账」中性表述，未作该换算断言）。
- OpenCode 实证：rate=0.01 / 0.05 / 0.25 三档 `maker_base_fee=taker_base_fee=1000` **恒等**。
- **权威费率在 CLOB `fd` 字段**：`fd.r`（rate）、`fd.e`（exponent）、`fd.to`（takerOnly）。
- **结论**：`base_fee↔rate` 换算**无需进行**；P1-02 的费率来源应以 `feeSchedule.fd` 为准，废弃 `maker_base_fee/taker_base_fee`。

### 发现 2：官方类别费率表非穷尽，存在 rate=0.25 / exponent=2（新发现）

- 6 个 `feeType=crypto_fees` 市场 `fd={"r":0.25,"e":2,"to":true}`（问题形如「Nebula3 FDV above $…?」）。
- **结论**：P1-02 的费率**不能靠官方类别表硬编码**，必须逐市场读 `fd.r/e/to`；且 exponent 有 `=2` 的情况，公式不能只按 `e=1` 实现。

### 发现 3：`resolutions.price` 是 UMA 1e18 标度定点数（修正「索引编码」表述）

- 此前审计方称 `resolutions.price` 是「负风险组内索引编码」。更准确的表述：它是 **UMA 1e18 标度定点数**（`price=1e18` 表示 1.0；`reproposed="69"` 是原始整数）。
- T12-08 红线不变：`resolutions.price` **无论标度如何都不得直接当 0/1 winner**，赢家只认 CLOB `winner` / v2 `final_price`。

## 4. 状态更新

| Finding | 更新 |
|---|---|
| `T12-10` | B9（地址语义）从「设计风险」→「**已实证：地址传错会空集合**」；但「生产 `WALLET_ADDRESS` 实际传的是 EOA 还是 proxy」仍未证明 → **维持 PROPOSED**，风险强度提升 |
| `P1-02` | `base_fee↔rate` 待验证项**已否证解决**（base_fee 固定 1000，读 `fd`）；**新增**「费率表非穷尽，须逐市场读 `fd.r/e/to`」+「exponent=2 公式」两项 |
| `T12-08` | 补充「price 是 1e18 标度」表述修正；红线不变 |
| 其余 | T12-07/T12-09/P0-02/P0-03 不变；迁移/Adapter/接线 NOT AUTHORIZED；LIVE NO-GO |

## 5. 下一步

1. B5 逐笔 fee：待伯森先生提供 L2 凭据（或确认无逐笔 fee 字段，走 `fd`+公式兜底）。
2. C2 当前未决争议样本：仍缺。
3. A5 全量 token 枚举：需链上 `balanceOf` 全量枚举才能证明「缺失=漏报」。
4. P1-02 实现前置：确认逐笔 fee 来源（`fd`+公式）后，才能写手续费核算。
