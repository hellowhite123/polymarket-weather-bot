"""预报概率提取公共工具。

从 WeatherForecast 对象中提取目标时间窗口内的天气概率,
被预报偏差策略和多源验证策略共同复用。

P0-FORECAST-001 / T-17：temperature / wind 走 probability.py 概率化；
humidity 因 std 未裁定，本轮 fail-closed 返回 None。
"""

import logging
import re
from datetime import datetime, timedelta, timezone
from typing import Optional

from ..probability import probability_above

logger = logging.getLogger(__name__)

# 经验标准差：沿用 nowcast_correction.py:362 / :374 现有值。
# 经验常量，待预报模型提供 sigma 后替换；不得视为科学依据。
TEMPERATURE_STD_C = 1.5  # 沿用 nowcast_correction.py:362；待模型 sigma 接入后替换
WIND_STD_KPH = 5.0       # 沿用 nowcast_correction.py:374；经验常量
# 湿度 std：Human 裁定（2026-12-10）取实况端值 0.19（更宽）。
# 阶段1估算依据：预报端 std=0.0935（NOAA 07-29 存档 182h）/ 实况端 std=0.1925（KNYC 近 7 天 170 条）；
# 30 天 as-of 样本积累后重校准（阶段2）。
HUMIDITY_STD_PCT = 0.19

_ABOVE_WORDS = r"\b(?:exceed|above|over|higher\s+than|at\s+least)\b"
_TEMP_THRESHOLD_RE = re.compile(
    _ABOVE_WORDS + r"\s+(-?\d+(?:\.\d+)?)\s*(?:°\s*)?([CF])\b",
    re.IGNORECASE,
)
_WIND_THRESHOLD_RE = re.compile(
    _ABOVE_WORDS + r"\s+(-?\d+(?:\.\d+)?)\s*(mph|kph|km/h|kmh)\b",
    re.IGNORECASE,
)
# 湿度：数值 + 可选 %/%RH/rh 后缀（真实问句常无 % 符号，如 "exceed 70"）
_HUM_THRESHOLD_RE = re.compile(
    _ABOVE_WORDS + r"\s+(-?\d+(?:\.\d+)?)\s*(?:%|percent|rh|relative\s+humidity)?\b",
    re.IGNORECASE,
)


def _parse_threshold(question: str, event_type_str: str) -> Optional[float]:
    """从市场问题解析事件阈值，统一到预报量纲（°C / kph）。

    覆盖：exceed / above / over / higher than / at least；
    单位：°C / °F / mph / kph。
    解析不到返回 None（由调用方 fail-closed）。
    """
    if not question:
        return None

    if event_type_str == "temperature":
        m = _TEMP_THRESHOLD_RE.search(question)
        if not m:
            return None
        value = float(m.group(1))
        unit = m.group(2).upper()
        if unit == "F":
            # °F -> °C: (F - 32) * 5 / 9
            value = (value - 32.0) * 5.0 / 9.0
        return value

    if event_type_str == "wind":
        m = _WIND_THRESHOLD_RE.search(question)
        if not m:
            return None
        value = float(m.group(1))
        unit = m.group(2).lower()
        if unit == "mph":
            # mph -> km/h: 1 mph = 1.609344 km/h
            value = value * 1.609344
        return value

    if event_type_str == "humidity":
        m = _HUM_THRESHOLD_RE.search(question)
        if not m:
            return None
        value = float(m.group(1))
        # 量纲统一到预报湿度（0~1 比例）：阈值 70/70% 均视为百分数
        if value > 1.0:
            value /= 100.0
        return min(1.0, max(0.0, value))

    return None


def extract_probability(
    forecast,
    event_type_str: str,
    target_hours_ahead: int = 24,
    market_question: str = "",
) -> Optional[float]:
    """从 WeatherForecast 中提取目标时间窗口的气象概率。

    Args:
        forecast: WeatherForecast 对象
        event_type_str: 事件类型 "rain"/"temperature"/"wind"/"humidity"
        target_hours_ahead: 目标时间窗口（小时），从当前时间起算
        market_question: 市场问题文本；用于解析 temperature/wind 的事件阈值

    Returns:
        概率值 (0.0~1.0)，或 None（无数据/无法概率化）
    """
    now = datetime.now(timezone.utc)
    window_end = now + timedelta(hours=target_hours_ahead)

    # 过滤目标窗口内的预报周期
    target_periods = []
    for period in forecast.periods:
        try:
            valid_time = datetime.fromisoformat(
                period.valid_time.replace("Z", "+00:00")
            )
        except (ValueError, AttributeError):
            continue

        if now <= valid_time <= window_end:
            target_periods.append(period)

    if not target_periods:
        logger.debug(
            "预报 %s 在窗口 [%s, %s] 内无数据",
            getattr(forecast, "location_name", "unknown"),
            now.isoformat(),
            window_end.isoformat(),
        )
        return None

    if event_type_str == "rain":
        probs = [
            p.precipitation.probability
            for p in target_periods
            if p.precipitation is not None
            and p.precipitation.probability is not None
        ]
        if not probs:
            return None
        # 取窗口内最大降水概率（最悲观估计）
        return max(probs)

    elif event_type_str == "temperature":
        temps = [
            p.temperature.value_c
            for p in target_periods
            if p.temperature is not None
            and p.temperature.value_c is not None
        ]
        if not temps:
            return None
        mean = sum(temps) / len(temps)
        threshold = _parse_threshold(market_question, "temperature")
        if threshold is None:
            logger.warning(
                "temperature 无法从市场问题解析阈值，返回 None: question=%r",
                market_question,
            )
            return None
        return probability_above(
            mean=mean, std=TEMPERATURE_STD_C, threshold=threshold
        )

    elif event_type_str == "wind":
        speeds = [
            p.wind.speed_kph
            for p in target_periods
            if p.wind is not None
            and p.wind.speed_kph is not None
        ]
        if not speeds:
            return None
        mean = sum(speeds) / len(speeds)
        threshold = _parse_threshold(market_question, "wind")
        if threshold is None:
            logger.warning(
                "wind 无法从市场问题解析阈值，返回 None: question=%r",
                market_question,
            )
            return None
        return probability_above(
            mean=mean, std=WIND_STD_KPH, threshold=threshold
        )

    elif event_type_str == "humidity":
        # 湿度在 ForecastPeriod 顶层（0~1 比例，NOAA/彩云源均如此），不在 temperature 内。
        humidities = [
            p.humidity
            for p in target_periods
            if p.humidity is not None
        ]
        if not humidities:
            return None
        mean = sum(humidities) / len(humidities)
        threshold = _parse_threshold(market_question, "humidity")
        if threshold is None:
            logger.warning(
                "humidity 无法从市场问题解析阈值，返回 None: question=%r",
                market_question,
            )
            return None
        return probability_above(
            mean=mean, std=HUMIDITY_STD_PCT, threshold=threshold
        )

    else:
        # 默认：降水概率
        probs = [
            p.precipitation.probability
            for p in target_periods
            if p.precipitation is not None
            and p.precipitation.probability is not None
        ]
        if not probs:
            return None
        return max(probs)


def get_location(forecast) -> str:
    """从 WeatherForecast 提取位置标识。"""
    if hasattr(forecast, "location_name") and forecast.location_name:
        return forecast.location_name
    if hasattr(forecast, "lat") and hasattr(forecast, "lon"):
        return f"{forecast.lat:.2f},{forecast.lon:.2f}"
    return "unknown"


def get_source_name(forecast) -> str:
    """从 WeatherForecast 提取数据源名称。"""
    if hasattr(forecast, "source") and hasattr(forecast.source, "source"):
        return forecast.source.source
    return "unknown"
