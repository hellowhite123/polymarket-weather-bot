"""T-19 / T18-FC-002：historical_statistical / nowcast_correction BUY_NO 换算。

锁定：
  - BUY_NO 时 target_price = 1 - P(YES)（NO token 目标价）
  - BUY_YES 时 target_price = P(YES)（不变）
  - market_price 保持 price_for(direction)，不被误改
"""

import os
import sys
from datetime import datetime, timedelta, timezone

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

from strategy_engine.config import HistoricalParams, NowcastParams
from strategy_engine.models import EventType, MarketSnapshot, SignalDirection
from strategy_engine.statistics.climate_tracker import ClimateTracker
from strategy_engine.strategies.historical_statistical import (
    HistoricalStatisticalStrategy,
)
from strategy_engine.strategies.nowcast_correction import NowcastCorrectionStrategy
import strategy_engine.strategies.historical_statistical as hs
from weather_data_ingestion.models import (
    WeatherForecast,
    ForecastPeriod,
    Temperature,
    Precipitation,
    Wind,
    RadarObservation,
    SourceMeta,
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


def _forecast(prob=0.35):
    now = datetime.now(timezone.utc)
    periods = [
        ForecastPeriod(
            valid_time=(now + timedelta(hours=h)).strftime("%Y-%m-%dT%H:%M:%SZ"),
            temperature=Temperature(value_c=20.0),
            precipitation=Precipitation(
                probability=prob,
                type="rain" if prob > 0 else "none",
            ),
            wind=Wind(speed_kph=15.0),
            humidity=0.5,
        )
        for h in (1, 2)
    ]
    return WeatherForecast(
        location_name="New York",
        source=SourceMeta(source="noaa"),
        periods=periods,
    )


def _market(yes_price):
    return MarketSnapshot(
        token_id="tok_rain",
        condition_id="c1",
        yes_token_id="YES",
        no_token_id="NO",
        yes_price=yes_price,
        no_price=round(1.0 - yes_price, 4),
        question="Will it rain?",
    )


def _obs():
    return RadarObservation(
        station_id="KJFK",
        station_name="Test Station",
        timestamp=datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        temperature_c=20.0,
        precip_last_hour_mm=0.0,
        precipitation_type="none",
        wind_speed_kph=15.0,
        visibility_km=10.0,
        humidity=0.5,
    )


def test_historical_target_price():
    print("\n== T19-02: historical_statistical BUY_NO ==")
    original = hs.extract_probability
    hs.extract_probability = lambda *a, **k: 0.35
    try:
        tracker = ClimateTracker()
        tracker.get_smoothed_climatology = lambda *a, **k: (0.35, 0.10, 10)
        strategy = HistoricalStatisticalStrategy(
            tracker,
            HistoricalParams(
                min_deviation_abs=0.01,
                min_confidence=0.0,
                min_climatology_samples=5,
            ),
        )

        no_sig = strategy.evaluate_sync(
            _forecast(), _market(0.50), EventType.RAIN, 24,
            record_data=False,
        )
        check("historical BUY_NO 有信号", no_sig is not None)
        if no_sig:
            check("historical BUY_NO 方向",
                  no_sig.direction == SignalDirection.BUY_NO,
                  str(no_sig.direction))
            check("historical BUY_NO target=0.65",
                  no_sig.target_price == 0.65, repr(no_sig.target_price))
            check("historical BUY_NO market=0.50（未误改）",
                  no_sig.market_price == 0.50, repr(no_sig.market_price))

        yes_sig = strategy.evaluate_sync(
            _forecast(), _market(0.20), EventType.RAIN, 24,
            record_data=False,
        )
        check("historical BUY_YES 有信号", yes_sig is not None)
        if yes_sig:
            check("historical BUY_YES 方向",
                  yes_sig.direction == SignalDirection.BUY_YES,
                  str(yes_sig.direction))
            check("historical BUY_YES target=0.35（不变）",
                  yes_sig.target_price == 0.35, repr(yes_sig.target_price))
            check("historical BUY_YES market=0.20（未误改）",
                  yes_sig.market_price == 0.20, repr(yes_sig.market_price))
    finally:
        hs.extract_probability = original


def test_nowcast_target_price():
    print("\n== T19-02: nowcast_correction BUY_NO ==")
    strategy = NowcastCorrectionStrategy(NowcastParams(
        correction_window_hours=6.0,
        correction_strength=0.45,
        max_correction=0.3,
        min_deviation_abs=0.01,
        min_confidence=0.0,
    ))
    # 固定实况信号为 0.0，使 corrected_prob = 0.5 + (0-0.5)*time_weight*0.45 ≈ 0.35
    strategy._compute_observation_signal = lambda observation, event_type: 0.0
    deadline = datetime.now(timezone.utc) + timedelta(hours=2.0)

    no_sig = strategy.evaluate(
        _forecast(0.5), _obs(), _market(0.65), EventType.RAIN, deadline,
    )
    check("nowcast BUY_NO 有信号", no_sig is not None)
    if no_sig:
        check("nowcast BUY_NO 方向",
              no_sig.direction == SignalDirection.BUY_NO,
              str(no_sig.direction))
        check("nowcast BUY_NO corrected≈0.35",
              no_sig.metadata.get("corrected_prob") == 0.35,
              repr(no_sig.metadata.get("corrected_prob")))
        check("nowcast BUY_NO target=0.65",
              no_sig.target_price == 0.65, repr(no_sig.target_price))
        check("nowcast BUY_NO market=0.35（未误改）",
              no_sig.market_price == 0.35, repr(no_sig.market_price))

    yes_sig = strategy.evaluate(
        _forecast(0.5), _obs(), _market(0.20), EventType.RAIN, deadline,
    )
    check("nowcast BUY_YES 有信号", yes_sig is not None)
    if yes_sig:
        check("nowcast BUY_YES 方向",
              yes_sig.direction == SignalDirection.BUY_YES,
              str(yes_sig.direction))
        check("nowcast BUY_YES target=0.35（不变）",
              yes_sig.target_price == 0.35, repr(yes_sig.target_price))
        check("nowcast BUY_YES market=0.20（未误改）",
              yes_sig.market_price == 0.20, repr(yes_sig.market_price))


def main():
    print("T-19 T18-FC-002 BUY_NO 换算测试开始")
    test_historical_target_price()
    test_nowcast_target_price()
    print(f"\n结果: {PASS} 通过, {FAIL} 失败")
    return 1 if FAIL else 0


if __name__ == "__main__":
    sys.exit(main())
