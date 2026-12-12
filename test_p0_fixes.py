"""P0 修复回归测试 — 概率语义 + 回测防泄漏。

覆盖：
  - P0-05: 市场快照不选未来数据（look-ahead 防护）
  - P0-06: 回测不用 actual_data 当 oracle 概率
  - P0-07: 天气原始值转事件概率（normal_cdf / probability_above）
"""

import sys
import os
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from strategy_engine.probability import (
    normal_cdf,
    probability_above,
    probability_below,
    EventProbability,
)
from strategy_engine.strategies.forecast_utils import (
    extract_probability,
    TEMPERATURE_STD_C,
    WIND_STD_KPH,
    HUMIDITY_STD_PCT,
)
from strategy_engine.models import MarketSnapshot
from strategy_engine.backtest.market_simulator import MarketSimulator
from strategy_engine.backtest.models import HistoricalEvent, EventOutcome
from market_discovery.models import MarketInfo
from weather_data_ingestion.models import (
    WeatherForecast,
    ForecastPeriod,
    Temperature,
    Precipitation,
    Wind,
)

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


def test_probability_functions():
    print("\n== P0-07: 概率转换 ==")
    # normal_cdf(0) = 0.5
    check("normal_cdf(0)=0.5", abs(normal_cdf(0.0) - 0.5) < 1e-9)
    # P(X > 0) = 0.5 (mean=0, std=1)
    check("probability_above(0,1,0)=0.5",
          abs(probability_above(0.0, 1.0, 0.0) - 0.5) < 1e-9)
    # P(X < 0) = 0.5
    check("probability_below(0,1,0)=0.5",
          abs(probability_below(0.0, 1.0, 0.0) - 0.5) < 1e-9)
    # 温度阈值：mean=32.2, std=1.5, threshold=32.2 → P(>32.2)=0.5
    p = probability_above(32.2, 1.5, 32.2)
    check("P(T>32.2)=0.5", abs(p - 0.5) < 1e-9, str(p))
    # mean 远高于阈值 → 概率接近 1
    p = probability_above(40.0, 1.5, 32.2)
    check("P(T>32.2|mean=40)≈1", p > 0.99, str(p))
    # mean 远低于阈值 → 概率接近 0
    p = probability_above(20.0, 1.5, 32.2)
    check("P(T>32.2|mean=20)≈0", p < 0.01, str(p))
    # std <= 0 退化为阶跃
    check("std=0 阶跃", probability_above(35.0, 0.0, 32.2) == 1.0)
    check("std=0 阶跃(不超)", probability_above(30.0, 0.0, 32.2) == 0.0)


def test_event_probability():
    print("\n== P0-07: EventProbability ==")
    ep = EventProbability(probability=1.5, uncertainty=0.1, source="noaa")
    check("clamped 裁剪到 1.0", ep.clamped().probability == 1.0)
    ep2 = EventProbability(probability=-0.3)
    check("clamped 裁剪到 0.0", ep2.clamped().probability == 0.0)
    d = EventProbability(probability=0.7).to_dict()
    check("to_dict 含 probability", d["probability"] == 0.7)


def _make_event(market_history, forecast_history=None):
    return HistoricalEvent(
        token_id="bt_test",
        location="NewYork",
        event_type="rain",
        deadline=datetime.now(timezone.utc) + timedelta(days=1),
        outcome=EventOutcome.PENDING,
        market_history=market_history,
        forecast_history=forecast_history or [],
        actual_data={"prob": 0.9},  # oracle 值，信号生成不得使用
    )


def test_no_future_snapshot():
    print("\n== P0-05: 未来快照防护 ==")
    now = datetime(2026, 8, 1, 12, 0, tzinfo=timezone.utc)
    history = [
        {"timestamp": "2026-08-01T11:00:00+00:00", "yes_price": 0.60,
         "no_price": 0.40, "spread": 0.01},
        {"timestamp": "2026-08-01T13:00:00+00:00", "yes_price": 0.80,
         "no_price": 0.20, "spread": 0.01},  # 未来快照
    ]
    sim = MarketSimulator()
    event = _make_event(history)
    prices = sim.get_market_price(event, now)
    check("当前 12:00 应取 11:00 快照", prices is not None and prices[0] == 0.60,
          str(prices))
    check("不应取 13:00 未来快照", prices is not None and prices[0] != 0.80,
          str(prices))


def test_no_future_snapshot_all_future():
    print("\n== P0-05b: 全未来快照返回 None ==")
    now = datetime(2026, 8, 1, 10, 0, tzinfo=timezone.utc)
    history = [
        {"timestamp": "2026-08-01T11:00:00+00:00", "yes_price": 0.60,
         "no_price": 0.40, "spread": 0.01},
    ]
    sim = MarketSimulator()
    event = _make_event(history)
    prices = sim.get_market_price(event, now)
    check("全是未来快照返回 None", prices is None, str(prices))


def test_forecast_asof():
    print("\n== P0-06: as-of 预报概率 ==")
    now = datetime(2026, 8, 1, 12, 0, tzinfo=timezone.utc)
    forecast = [
        {"timestamp": "2026-08-01T11:00:00+00:00", "prob": 0.55},
        {"timestamp": "2026-08-01T13:00:00+00:00", "prob": 0.90},  # 未来预报
    ]
    event = _make_event([], forecast)
    p = event.get_forecast_probability_at(now)
    check("取 11:00 预报概率 0.55", p is not None and abs(p - 0.55) < 1e-9, str(p))
    check("不取 13:00 未来预报", p is not None and abs(p - 0.90) > 0.1, str(p))

    # 无可用预报返回 None
    event2 = _make_event([])
    check("无预报返回 None", event2.get_forecast_probability_at(now) is None)


def test_r2_yes_no_routing():
    print("\n== R2-P0-01: YES/NO token 路由 ==")
    from strategy_engine.models import MarketSnapshot, SignalDirection
    market = MarketSnapshot(
        condition_id="c1",
        yes_token_id="YES123",
        no_token_id="NO456",
        yes_price=0.70,
        no_price=0.30,
    )
    # token_for：方向 → 正确 outcome token
    check("BUY_YES → YES token",
          market.token_for(SignalDirection.BUY_YES) == "YES123")
    check("BUY_NO → NO token",
          market.token_for(SignalDirection.BUY_NO) == "NO456")
    # price_for：方向 → 对应价格
    check("BUY_YES → yes_price",
          abs(market.price_for(SignalDirection.BUY_YES) - 0.70) < 1e-9)
    check("BUY_NO → no_price",
          abs(market.price_for(SignalDirection.BUY_NO) - 0.30) < 1e-9)
    # token_id 兼容 property 返回 YES token
    check("token_id 兼容 = YES token", market.token_id == "YES123")


def _make_forecast(
    temp_c: float = 23.5,
    rain_prob: float = 0.7,
    wind_kph: float = 45.0,
    humidity: float = 0.80,   # 0~1 比例（ForecastPeriod.humidity 口径，NOAA/彩云源一致）
):
    now = datetime.now(timezone.utc)
    period = ForecastPeriod(
        valid_time=(now + timedelta(hours=1)).isoformat(),
        temperature=Temperature(value_c=temp_c),
        precipitation=Precipitation(probability=rain_prob),
        wind=Wind(speed_kph=wind_kph),
        humidity=humidity,
    )
    return WeatherForecast(location_name="New York", periods=[period])


def test_forecast_probability_contract():
    print("\n== T17-01: extract_probability 概率契约 ==")
    fc = _make_forecast()

    expected_temp = probability_above(23.5, TEMPERATURE_STD_C, 30.0)
    p = extract_probability(
        fc, "temperature", 24,
        market_question="Will the high temperature exceed 30°C?",
    )
    check("temperature 概率化",
          p is not None and abs(p - expected_temp) < 1e-9,
          f"{p} vs {expected_temp}")
    check("temperature 在 [0,1]",
          p is not None and 0.0 <= p <= 1.0, str(p))

    p_f = extract_probability(
        fc, "temperature", 24,
        market_question="Will the high temperature exceed 86°F?",
    )
    check("°F -> °C 转换",
          p_f is not None and abs(p_f - expected_temp) < 1e-6,
          f"{p_f} vs {expected_temp}")

    p_at_least = extract_probability(
        fc, "temperature", 24,
        market_question="Will the high temperature be at least 30°C?",
    )
    check("at least 解析",
          p_at_least is not None and abs(p_at_least - expected_temp) < 1e-9,
          str(p_at_least))

    p_none = extract_probability(
        fc, "temperature", 24,
        market_question="Will it be warm?",
    )
    check("temperature 无阈值 None", p_none is None, str(p_none))

    expected_wind = probability_above(45.0, WIND_STD_KPH, 25.0 * 1.609344)
    p_wind = extract_probability(
        fc, "wind", 24,
        market_question="Will the wind speed exceed 25 mph?",
    )
    check("wind mph 转换",
          p_wind is not None and abs(p_wind - expected_wind) < 1e-9,
          f"{p_wind} vs {expected_wind}")
    check("wind 在 [0,1]",
          p_wind is not None and 0.0 <= p_wind <= 1.0, str(p_wind))

    p_hum = extract_probability(
        fc, "humidity", 24,
        market_question="Will humidity exceed 70%?",
    )
    # T-20（2026-12-10 Human 裁定 HUMIDITY_STD_PCT=0.19）：湿度启用概率化
    # fixture: humidity=0.80（均值），阈值 70% → probability_above(0.80, 0.19, 0.70)
    expected_hum = probability_above(0.80, HUMIDITY_STD_PCT, 0.70)
    check("humidity 概率化",
          p_hum is not None and abs(p_hum - expected_hum) < 1e-9,
          f"{p_hum} vs {expected_hum}")
    check("humidity 在 [0,1]",
          p_hum is not None and 0.0 <= p_hum <= 1.0, str(p_hum))
    # 无 % 符号的问句也能解析
    p_hum2 = extract_probability(
        fc, "humidity", 24,
        market_question="Will humidity exceed 70",
    )
    check("humidity 无%符号解析", p_hum2 is not None and abs(p_hum2 - expected_hum) < 1e-9,
          str(p_hum2))
    # 无阈值 → fail-closed None
    p_hum3 = extract_probability(fc, "humidity", 24, market_question="Will it be humid?")
    check("humidity 无阈值 None", p_hum3 is None, str(p_hum3))

    p_rain = extract_probability(fc, "rain", 24)
    check("rain 回归 0.7",
          p_rain is not None and abs(p_rain - 0.7) < 1e-9, str(p_rain))

    for et in ("rain", "temperature", "wind", "humidity", "snow", "unknown"):
        result = extract_probability(
            fc, et, 24, market_question="exceed 30°C",
        )
        check(f"{et} 返回 [0,1] 或 None",
              result is None or (0.0 <= result <= 1.0), str(result))

    # 无市场问题：非 rain 一律 fail-closed
    check("temperature 无 question None",
          extract_probability(fc, "temperature", 24) is None)
    check("wind 无 question None",
          extract_probability(fc, "wind", 24) is None)


def test_t17_fc_001_no_silent_neutral_fallback():
    print("\n== T17-FC-001: 缺数据禁止 0.5 中性回退 ==")
    from strategy_engine.config import StrategyConfig
    from strategy_engine.models import EventType
    from strategy_engine.pipeline import StrategyPipeline

    pipeline = StrategyPipeline(StrategyConfig())

    fc_ok = _make_forecast(rain_prob=0.7)
    markets_ok = pipeline._generate_mock_markets([fc_ok], [EventType.RAIN], 24)
    check(
        "有数据生成 mock 市场",
        len(markets_ok) == 1 and markets_ok[0] is not None,
        str(markets_ok),
    )

    fc_missing = _make_forecast(rain_prob=None)
    markets_missing = pipeline._generate_mock_markets(
        [fc_missing], [EventType.RAIN], 24
    )
    check(
        "缺数据 market 返回 None（不再 0.5）",
        markets_missing == [None],
        str(markets_missing),
    )

    kept_f, kept_t, kept_m, _ = pipeline._filter_probability_aligned(
        [fc_ok, fc_missing],
        [EventType.RAIN, EventType.RAIN],
        [markets_ok[0], None],
        24,
    )
    check(
        "对齐过滤仅保留有数据条目",
        len(kept_f) == 1 and kept_f[0] is fc_ok and len(kept_t) == 1,
        f"forecasts={len(kept_f)}, types={len(kept_t)}",
    )
    check(
        "过滤后 market 非 None",
        len(kept_m) == 1 and kept_m[0] is markets_ok[0],
        str(kept_m),
    )

    multi_missing = pipeline._generate_mock_markets_multi(
        [[fc_missing], [fc_missing]],
        [EventType.RAIN, EventType.RAIN],
        24,
    )
    check(
        "多源缺数据 market 返回 None",
        multi_missing == [None, None],
        str(multi_missing),
    )
    groups, types, ms = pipeline._filter_probability_multi(
        [[fc_missing], [fc_missing]],
        [EventType.RAIN, EventType.RAIN],
        multi_missing,
        24,
    )
    check(
        "多源缺数据全部过滤",
        groups == [] and types == [] and ms == [],
        f"groups={len(groups)}, types={len(types)}, markets={len(ms)}",
    )

    observations = pipeline._generate_mock_observations(
        [fc_missing], [EventType.RAIN], 24
    )
    check("缺数据观测返回 None", observations == [None], str(observations))


def test_market_question_passthrough():
    print("\n== T17-01: MarketSnapshot.question 透传 ==")
    info = MarketInfo(
        condition_id="c1",
        yes_token_id="YES",
        no_token_id="NO",
        question="Will the high temperature exceed 30°C?",
        end_date_utc=9999999999.0,
    )
    snap = MarketSnapshot(**info.to_market_snapshot())
    check("question 透传", snap.question == info.question, snap.question)
    check("question 默认空", MarketSnapshot().question == "")


def main():
    print("P0 修复回归测试开始")
    test_probability_functions()
    test_event_probability()
    test_no_future_snapshot()
    test_no_future_snapshot_all_future()
    test_forecast_asof()
    test_r2_yes_no_routing()
    test_forecast_probability_contract()
    test_t17_fc_001_no_silent_neutral_fallback()
    test_market_question_passthrough()
    print(f"\n结果: {PASS} 通过, {FAIL} 失败")
    return 1 if FAIL else 0


if __name__ == "__main__":
    sys.exit(main())
