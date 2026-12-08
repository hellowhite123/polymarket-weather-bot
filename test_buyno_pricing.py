"""T-18 P0-BUYNO-001 定价链回归测试。

覆盖：
  - BUY_YES 黄金样本（修复前后逐字节一致）
  - BUY_NO Kelly 解析解（p=0.35 / no_price=0.65、0.50）
  - BUY_NO 信号 → AggregatedOrder → proto limit_price 三点一致
  - 多信号融合的是目标 token 价格（NO 价），不是 P(YES)
  - 回测 BUY_NO 入场价仍为 no_price + slippage
"""

import json
import os
import sys
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from strategy_engine.models import (
    TradingSignal,
    SignalDirection,
    EventType,
)
from strategy_engine.aggregator.models import (
    AggregatedOrder,
    OrderStatus,
    ConflictResolution,
)
from strategy_engine.aggregator.position_sizer import PositionSizer
from strategy_engine.aggregator.confidence_fuser import ConfidenceFuser
from strategy_engine.aggregator.aggregator import SignalAggregator, AggregatorParams
from strategy_engine.grpc_bridge import order_to_proto

PASS = 0
FAIL = 0


def check(name, cond, detail=""):
    global PASS, FAIL
    if cond:
        PASS += 1
        print(f"  [PASS] {name}")
    else:
        FAIL += 1
        print(f"  [FAIL] {name}  {detail}")


def test_buy_yes_golden():
    print("\n== T18-05: BUY_YES 黄金样本 ==")
    sizer = PositionSizer()
    cases = [
        # name, p, market_price, confidence, expected qty/target/limit, detail
        (
            "A", 0.65, 0.50, 0.8,
            120.00000000000003, 0.65, 0.50, 0.65,
            {"b": 1.0, "f_star": 0.30000000000000004,
             "f_applied": 0.07500000000000001, "cost": 0.5},
        ),
        (
            "B", 0.70, 0.55, 0.9,
            136.36363636363626, 0.70, 0.55, 0.70,
            {"b": 0.818181818181818, "f_star": 0.3333333333333331,
             "f_applied": 0.08333333333333327, "cost": 0.55},
        ),
    ]
    for name, p, price, conf, exp_qty, exp_target, exp_market, exp_limit, exp_detail in cases:
        qty, detail = sizer.size(
            model_probability=p,
            market_price=price,
            confidence=conf,
            direction=SignalDirection.BUY_YES,
        )
        order = AggregatedOrder(
            order_id=f"golden-{name}",
            token_id="YES_TOKEN",
            direction=SignalDirection.BUY_YES,
            event_type=EventType.RAIN,
            target_price=round(p, 4),
            market_price=price,
            quantity=qty,
            confidence=conf,
            status=OrderStatus.OPEN,
        )
        proto = order_to_proto(order)
        check(f"BUY_YES {name} qty 逐字节", qty == exp_qty, repr(qty))
        check(f"BUY_YES {name} target", order.target_price == exp_target, repr(order.target_price))
        check(f"BUY_YES {name} market", order.market_price == exp_market, repr(order.market_price))
        check(f"BUY_YES {name} proto limit", proto.target_price == exp_limit, repr(proto.target_price))
        for key, expected in exp_detail.items():
            check(f"BUY_YES {name} {key} 逐字节", detail[key] == expected, repr(detail[key]))


def test_buy_no_kelly_analytic():
    print("\n== T18-05: BUY_NO Kelly 解析解 ==")
    sizer = PositionSizer()

    # 公平价：p=0.35, no_price=0.65 → p_win=0.65, b=(1-0.65)/0.65, f*=0
    qty, detail = sizer.size(
        model_probability=0.35,
        market_price=0.65,
        confidence=1.0,
        direction=SignalDirection.BUY_NO,
    )
    check("fair qty=0", qty == 0.0, repr(qty))
    check("fair f*=0", detail["f_star"] == 0.0, repr(detail.get("f_star")))
    check("fair p_win=0.65", detail.get("p_win") == 0.65, repr(detail.get("p_win")))
    check("fair b=0.5384615384615384",
          detail["b"] == 0.5384615384615384, repr(detail.get("b")))

    # 有边际：p=0.35, no_price=0.50 → p_win=0.65, b=1, f*=0.30, f=0.075, qty=150
    qty, detail = sizer.size(
        model_probability=0.35,
        market_price=0.50,
        confidence=1.0,
        direction=SignalDirection.BUY_NO,
    )
    check("edge f*=0.30", detail["f_star"] == 0.30000000000000004,
          repr(detail.get("f_star")))
    check("edge f_applied=0.075", detail["f_applied"] == 0.07500000000000001,
          repr(detail.get("f_applied")))
    check("edge qty=150", abs(qty - 150.0) < 1e-9, repr(qty))
    check("edge b=1", detail["b"] == 1.0, repr(detail.get("b")))
    check("edge cost=0.5", detail["cost"] == 0.5, repr(detail.get("cost")))
    check("edge p_win=0.65", detail.get("p_win") == 0.65, repr(detail.get("p_win")))


def test_buy_no_full_chain():
    print("\n== T18-05: BUY_NO 全链三点一致 ==")
    signal = TradingSignal(
        strategy="test_buy_no",
        direction=SignalDirection.BUY_NO,
        token_id="NO_TOKEN",
        event_type=EventType.RAIN,
        location="New York",
        condition_id="c1",
        yes_token_id="YES_TOKEN",
        no_token_id="NO_TOKEN",
        target_price=0.65,   # 目标 token（NO）价格
        market_price=0.50,   # 目标 token 当前市价
        quantity=100.0,
        confidence=0.8,
        expires_at=datetime.now(timezone.utc) + timedelta(hours=1),
    )
    aggregator = SignalAggregator(AggregatorParams())
    orders = aggregator.aggregate([signal])
    check("聚合器返回 1 单", len(orders) == 1, f"n={len(orders)}")
    if orders:
        order = orders[0]
        check("AggregatedOrder.target_price=NO 价",
              order.target_price == 0.65, repr(order.target_price))
        check("AggregatedOrder.market_price=NO 价",
              order.market_price == 0.50, repr(order.market_price))
        proto = order_to_proto(order)
        check("proto limit_price=NO 价",
              proto.target_price == 0.65, repr(proto.target_price))


def test_fusion_direction_aware():
    print("\n== T18-05: 多信号融合方向感知 ==")
    fuser = ConfidenceFuser({"a": 1.0, "b": 1.0}, min_aggregated_confidence=0.0)
    s1 = TradingSignal(
        strategy="a", direction=SignalDirection.BUY_NO, token_id="NO_TOKEN",
        target_price=0.60, market_price=0.50, confidence=0.8,
    )
    s2 = TradingSignal(
        strategy="b", direction=SignalDirection.BUY_NO, token_id="NO_TOKEN",
        target_price=0.70, market_price=0.55, confidence=0.6,
    )
    res = ConflictResolution(
        token_id="NO_TOKEN",
        direction=SignalDirection.BUY_NO,
        contributing_signals=[s1, s2],
    )
    conf, target, strategies, market = fuser.fuse(res)
    expected = (1.0 * 0.8 * 0.60 + 1.0 * 0.6 * 0.70) / (1.0 * 0.8 + 1.0 * 0.6)
    check("融合 target=NO 价加权", abs(target - expected) < 1e-12,
          f"{target} vs {expected}")
    check("融合不是 1-加权（未二次取反）", abs(target - (1.0 - expected)) > 0.1,
          f"target={target} inverted={1.0 - expected}")
    check("融合市场价=NO 价", market == 0.50, repr(market))


def test_backtest_buy_no_entry_price():
    print("\n== T18-05: 回测 BUY_NO 入场价 ==")
    path = "data/backtest/backtest_result.json"
    if not os.path.exists(path):
        print("  [SKIP] 无回测结果")
        return
    with open(path, encoding="utf-8") as f:
        data = json.load(f)
    bad = []
    checked = 0
    for trade in data.get("trades", []):
        if trade.get("action") != "open" or trade.get("direction") != "BUY_NO":
            continue
        no_price = (trade.get("metadata") or {}).get("no_price")
        if no_price is None:
            continue
        quantity = trade.get("quantity", 0.0)
        if not quantity:
            continue
        # trade.slippage 是该笔总滑点（USDC），换算为每股滑点
        expected = no_price + trade.get("slippage", 0.0) / quantity
        checked += 1
        if abs(trade.get("price", 0.0) - expected) > 1e-9:
            bad.append((trade.get("token_id"), trade.get("price"), expected))
    check("回测 BUY_NO entry=no_price+slippage",
          not bad, f"checked={checked} bad={bad[:3]}")


def main():
    print("T-18 P0-BUYNO-001 定价链测试开始")
    test_buy_yes_golden()
    test_buy_no_kelly_analytic()
    test_buy_no_full_chain()
    test_fusion_direction_aware()
    test_backtest_buy_no_entry_price()
    print(f"\n结果: {PASS} 通过, {FAIL} 失败")
    return 1 if FAIL else 0


if __name__ == "__main__":
    sys.exit(main())
