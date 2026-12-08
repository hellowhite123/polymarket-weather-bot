"""仓位计算器。

两种模式:

  Kelly 分数（T-18 统一语义：price = 目标 token 市价）:
    买 YES: p_win = P(YES),       cost = yes_price
    买 NO : p_win = 1 - P(YES),   cost = no_price
    赔率 b = (1 - cost) / cost
    Kelly 最优比例 f* = (b*p_win - (1-p_win)) / b
    实际仓位 = kelly_fraction * f* * base_capital / cost
    (kelly_fraction 通常取 0.25 ~ 0.5, 防止过拟合和方差爆炸)

  固定比例:
    数量 = base_capital * fixed_fraction * confidence / price
    (更保守, 与置信度线性挂钩)
"""

import logging
from typing import Tuple

from ..models import SignalDirection

logger = logging.getLogger(__name__)


class PositionSizer:
    """下单数量计算器。"""

    def __init__(
        self,
        method: str = "kelly",
        kelly_fraction: float = 0.25,
        fixed_fraction: float = 0.05,
        base_capital: float = 1000.0,
    ):
        """
        Args:
            method: "kelly" 或 "fixed_fraction"
            kelly_fraction: Kelly 缩小倍数 (0.25 = 四分之一 Kelly)
            fixed_fraction: 固定比例模式下的资金比例
            base_capital: 计算仓位的基础资金 (USDC)
        """
        if method not in ("kelly", "fixed_fraction"):
            raise ValueError(f"未知仓位模式: {method}")
        self.method = method
        self.kelly_fraction = kelly_fraction
        self.fixed_fraction = fixed_fraction
        self.base_capital = base_capital

    def size(
        self,
        model_probability: float,
        market_price: float,
        confidence: float = 1.0,
        direction: SignalDirection = SignalDirection.BUY_YES,
    ) -> Tuple[float, dict]:
        """根据模型概率和市场价格计算下单数量。

        Args:
            model_probability: 模型预测概率 P(YES)（0~1）
            market_price: 目标 token 当前市价（BUY_YES→yes_price；BUY_NO→no_price）
            confidence: 模型可靠程度/仓位缩放因子（0~1），仅作保守缩放，
                        不作为概率本身（P0-08 修复）
            direction: 交易方向

        Returns:
            (quantity, details) -- details 含计算过程, 供审计
        """
        if confidence <= 0:
            return 0.0, {"reason": "confidence <= 0"}

        if market_price <= 0 or market_price >= 1:
            return 0.0, {"reason": f"无效市场价格 {market_price}"}

        if self.method == "kelly":
            qty, detail = self._kelly(model_probability, market_price, direction)
            # confidence 仅作为额外的 conservative scaler，不是概率本身
            qty *= confidence
        else:
            qty, detail = self._fixed(confidence, market_price, direction)

        qty = max(0.0, qty)
        detail["method"] = self.method
        detail["model_probability"] = model_probability
        detail["confidence"] = confidence
        detail["market_price"] = market_price
        detail["quantity"] = qty
        return qty, detail

    def _kelly(
        self, p: float, price: float, direction: SignalDirection
    ) -> Tuple[float, dict]:
        """Kelly 公式仓位计算（T-18 统一目标 token 语义）。

        p = P(YES)；price = 目标 token 市价。
        BUY_YES: p_win = p,       cost = price
        BUY_NO : p_win = 1 - p,   cost = price（price 已是 no_price）
        赔率 b = (1 - cost) / cost；f* = (b*p_win - (1-p_win)) / b。
        """
        p_win = p if direction == SignalDirection.BUY_YES else (1.0 - p)
        cost = price
        if cost <= 0.0 or cost >= 1.0:
            return 0.0, {"reason": f"无效目标 token 价格 {cost}"}

        b = (1.0 - cost) / cost
        if b <= 0:
            return 0.0, {"reason": f"赔率 b={b} <= 0"}

        q = 1.0 - p_win
        f_star = (b * p_win - q) / b

        if f_star <= 0:
            detail = {
                "reason": f"Kelly f*={f_star:.4f} <= 0 (预期负收益)",
                "b": b, "p": p, "f_star": f_star,
            }
            if direction == SignalDirection.BUY_NO:
                detail["p_win"] = p_win
            return 0.0, detail

        f = self.kelly_fraction * f_star
        # 数量 = 资金 * f / 目标 token 单位成本
        quantity = self.base_capital * f / cost

        detail = {
            "b": b, "p": p, "f_star": f_star,
            "kelly_fraction": self.kelly_fraction,
            "f_applied": f, "cost": cost,
        }
        if direction == SignalDirection.BUY_NO:
            detail["p_win"] = p_win
        return quantity, detail

    def _fixed(
        self,
        confidence: float,
        price: float,
        direction: SignalDirection,
    ) -> Tuple[float, dict]:
        """固定比例仓位计算（T-18 统一目标 token 语义）。

        price = 目标 token 市价；BUY_YES=yes_price，BUY_NO=no_price。
        """
        cost = price
        quantity = (
            self.base_capital
            * self.fixed_fraction
            * confidence
            / cost
        )
        return quantity, {
            "fixed_fraction": self.fixed_fraction,
            "base_capital": self.base_capital,
            "unit_cost": cost,
        }
