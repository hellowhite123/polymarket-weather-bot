"""城市管线端到端验证 (N1-4)。

三个场景 (任一失败 => 非零退出码):
  S1  白名单城市 (New York, tier=1/enabled): 发现 -> 预报匹配 -> 策略 -> 聚合 -> 风控,
      必须产出 status=open 的 AggregatedOrder (不是"生成了一个信号"就算过)。
  S2  非白名单城市 (Berlin): 被扫描器白名单过滤, 不进注册表, 不触发回调, 无信号/无指令。
  S3  Tier-2 城市 (enabled=false): 采集端 (default_enabled_locations / _sources_for_city)
      零采集任务, 且扫描器不接受它。

纯离线: 无网络 / 无凭据 / 无实时服务; 假 Gamma 客户端只实现 fetch_weather_markets()。
所有写入都在 tempfile 临时目录 (注册表 / 预报 JSON / tracker), 不触碰仓库 data/ 目录。

与 verify_aggregator_e2e.py / verify_nowcast_e2e.py 的差别: 本脚本会真正判定成败并
设置退出码 (sys.exit(0 if failed == 0 else 1))。
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import sys
import tempfile
from datetime import datetime, timedelta, timezone
from pathlib import Path
from typing import List, Optional, Tuple

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))

try:  # 强制 UTF-8 输出, 避免管道/重定向时被控制台 cp936 编码搞成乱码
    sys.stdout.reconfigure(encoding="utf-8", errors="replace")
    sys.stderr.reconfigure(encoding="utf-8", errors="replace")
except AttributeError:  # pragma: no cover - 老解释器没有 reconfigure
    pass

from market_discovery.models import MarketInfo
from market_discovery.scanner import MarketScanner
from strategy_engine.aggregator.models import OrderStatus, RiskState
from strategy_engine.city_registry import enabled_location_names_normalized
from strategy_engine.config import StrategyConfig
from strategy_engine.models import DeviationRecord, EventType
from strategy_engine.pipeline import StrategyPipeline
from strategy_engine.statistics.deviation_tracker import DeviationTracker
from weather_data_ingestion.config import (
    Location,
    PipelineConfig,
    default_enabled_locations,
)
from weather_data_ingestion.models import (
    ForecastPeriod,
    Precipitation,
    SourceMeta,
    Temperature,
    WeatherForecast,
    Wind,
)
from weather_data_ingestion.pipeline import IngestionPipeline
from weather_data_ingestion.sources import (
    CaiyunDataSource,
    ECMWFDataSource,
    JMADataSource,
    NOAADataSource,
)

# ----------------------------------------------------------------
# 固定常量 (确定性: 不依赖随机数)
# ----------------------------------------------------------------

FIXED_END_TS = 9999999999.0          # 远期截止时间, 避免"已过期"分支
FIXED_SEED_TS = datetime(2026, 12, 1, tzinfo=timezone.utc)  # 历史偏差记录时间戳
WHITELIST_CITY = "New York"
BLOCKED_CITY = "Berlin"
TIER2_CITY = "Seoul"
TIER2_CITIES = ("Seoul", "Tokyo", "Singapore", "London", "Hong Kong")

# 场景 1 的确定性数值
S1_YES_PRICE = 0.30       # 市场对 YES 的定价 (隐含概率)
S1_PRECIP_PROB = 0.80     # 气象模型降水概率
S1_HIST_DEVIATIONS = (
    -0.024, -0.018, -0.012, -0.006, 0.0, 0.0,
    0.0, 0.006, 0.012, 0.018, 0.024, 0.006,
)


# ----------------------------------------------------------------
# 场景结果容器
# ----------------------------------------------------------------

class Scenario:
    """收集单个场景的检查项, 输出 PASS/FAIL + 原因。"""

    def __init__(self, sid: str, title: str):
        self.sid = sid
        self.title = title
        self.checks: List[Tuple[str, bool, str]] = []
        self.notes: List[str] = []

    def check(self, name: str, ok: bool, detail: str = "") -> bool:
        self.checks.append((name, bool(ok), detail))
        return bool(ok)

    def note(self, line: str = "") -> None:
        self.notes.append(line)

    @property
    def failures(self) -> List[Tuple[str, bool, str]]:
        return [c for c in self.checks if not c[1]]

    def report(self) -> int:
        failed = self.failures
        status = "PASS" if not failed else "FAIL"
        print(f"\n[{self.sid}] {self.title}")
        print(f"  => {status}  (检查 {len(self.checks)} 项, 失败 {len(failed)} 项)")
        for name, ok, detail in self.checks:
            mark = "OK  " if ok else "FAIL"
            suffix = f"   [{detail}]" if detail else ""
            print(f"      {mark} {name}{suffix}")
        if failed:
            print("  失败原因: " + "; ".join(
                f"{name} ({detail})" for name, _, detail in failed
            ))
        for line in self.notes:
            print(f"      {line}")
        return len(failed)


# ----------------------------------------------------------------
# 测试替身 / 构造辅助
# ----------------------------------------------------------------

class _StaticGammaClient:
    """假 Gamma 客户端: 固定返回给定天气盘, 不触网。"""

    def __init__(self, markets: List[MarketInfo]):
        self._markets = list(markets)

    async def fetch_weather_markets(self) -> List[MarketInfo]:
        return list(self._markets)


def _mk_market(city: str, cid: str, yes_price: float) -> MarketInfo:
    """构造一个确定性 mock 天气盘 (event_type 由问题文本推断为 rain)。"""
    return MarketInfo(
        condition_id=cid,
        yes_token_id=f"{cid}-yes",
        no_token_id=f"{cid}-no",
        question=f"Will it rain in {city} on 12-28?",
        outcomes=["Yes", "No"],
        outcome_prices=[yes_price, round(1.0 - yes_price, 6)],
        end_date_utc=FIXED_END_TS,
        start_date_utc=FIXED_END_TS - 86400.0,
        active=True,
        closed=False,
        volume=1234.5,
        liquidity=567.8,
        location=city,
        is_mock=True,
    )


def _write_forecast(path: str, location_name: str, precip_prob: float) -> None:
    """写一份确定性预报 JSON (走生产 WeatherForecast.to_dict/from_dict 往返)。

    valid_time 取 "运行时刻 + 2h": 生产 extract_probability 只取 [now, now+24h] 窗口内的
    周期, 固定绝对时间会随时间漂移出窗口, 故按运行时刻相对生成 (始终落在窗口内, 不抖动)。
    """
    now = datetime.now(timezone.utc)
    valid = (now + timedelta(hours=2)).strftime("%Y-%m-%dT%H:%M:%SZ")
    period = ForecastPeriod(
        valid_time=valid,
        temperature=Temperature(value_c=20.0, high_c=22.0, low_c=18.0),
        precipitation=Precipitation(probability=precip_prob, amount_mm=1.0, type="rain"),
        wind=Wind(speed_kph=10.0, direction_deg=0.0),
        humidity=0.6,
    )
    forecast = WeatherForecast(
        location_name=location_name,
        lat=40.7128,
        lon=-74.006,
        timezone="America/New_York",
        source=SourceMeta(source="noaa"),
        periods=[period],
    )
    Path(path).write_text(
        json.dumps(forecast.to_dict(), ensure_ascii=False), encoding="utf-8"
    )


def _seed_deviation_tracker(path: str, market: MarketInfo, location: str) -> None:
    """写入 12 条历史偏差记录 (生产默认路径 DeviationTracker.save/load)。

    生产逻辑: DeviationTracker.is_extreme 要求样本数 >= 10 (is_significant) 才判定异常,
    空 tracker 永远不会出信号。这里只补齐"历史样本"这一状态, 不改任何阈值。
    """
    tracker = DeviationTracker(window_size=100)
    for dev in S1_HIST_DEVIATIONS:
        tracker.record(
            DeviationRecord(
                timestamp=FIXED_SEED_TS,
                model_prob=0.5 + dev,
                market_prob=0.5,
                deviation=dev,
                event_type=EventType.RAIN,
                location=location,
                token_id=market.yes_token_id,
                model_source="noaa",
            )
        )
    tracker.save(path)


def _make_strategy_config(tmpdir: str, tag: str) -> StrategyConfig:
    """策略配置: 追踪器/信号输出全部指向临时目录 (不写仓库 data/)。"""
    return StrategyConfig(
        tracker_storage_path=os.path.join(tmpdir, f"{tag}_tracker"),
        signal_output_path=os.path.join(tmpdir, f"{tag}_signals"),
    )


async def _drive_scanner(scanner: MarketScanner) -> Tuple[List[MarketInfo], bool]:
    """启动常驻扫描 -> 完成一次扫描 -> 停止; 返回 (回调收到的盘, 是否完成扫描)。

    不依赖真实时钟等待: 用事件循环让出次数判定"扫描已完成"。
    """
    seen: List[MarketInfo] = []

    async def on_new_markets(new_markets: List[MarketInfo]) -> None:
        seen.extend(new_markets)

    task = asyncio.create_task(scanner.start(on_new_markets=on_new_markets))
    scanned = False
    for _ in range(5000):
        if scanner.scan_count >= 1:
            scanned = True
            break
        if task.done():
            break
        await asyncio.sleep(0)
    for _ in range(20):  # 给回调一次执行机会
        await asyncio.sleep(0)
    scanner.stop()
    try:
        await asyncio.wait_for(task, timeout=5)
    except asyncio.TimeoutError:  # pragma: no cover
        task.cancel()
    return seen, scanned


# ----------------------------------------------------------------
# 场景 1: 白名单城市全链路
# ----------------------------------------------------------------

async def scenario_1(tmpdir: str) -> Scenario:
    sc = Scenario(
        "S1",
        "白名单城市 (New York): 发现 -> 预报匹配 -> 策略 -> 聚合 -> 风控 => status=open 指令",
    )

    whitelist = enabled_location_names_normalized()
    sc.check(
        "白名单来自城市注册表 (未传 whitelist= 覆盖), 且含 New York",
        "newyork" in whitelist,
        f"whitelist={sorted(whitelist)}",
    )

    registry_path = os.path.join(tmpdir, "s1_registry.json")
    market = _mk_market(WHITELIST_CITY, "s1-nyc-rain", S1_YES_PRICE)
    scanner = MarketScanner(
        interval_seconds=3600,
        registry_path=registry_path,
        client=_StaticGammaClient([market]),
        graceful_delay=0.0,
    )

    seen, scanned = await _drive_scanner(scanner)
    sc.check("扫描器完成一次扫描", scanned, f"scan_count={scanner.scan_count}")
    sc.check(
        "新盘回调被触发且只含 New York 盘",
        len(seen) == 1 and seen[0].condition_id == market.condition_id,
        f"callback_count={len(seen)}",
    )
    sc.check(
        "注册表已收录该盘 (发现落库)",
        scanner.registry.count() == 1
        and market.condition_id in scanner.registry.known_market_ids(),
        f"registry_count={scanner.registry.count()}",
    )
    sc.check(
        "注册表文件写在临时目录 (未触碰 data/)",
        os.path.exists(registry_path) and registry_path.startswith(tmpdir),
        registry_path,
    )

    # -- 策略段 --
    forecast_path = os.path.join(tmpdir, "s1_forecast.json")
    _write_forecast(forecast_path, WHITELIST_CITY, S1_PRECIP_PROB)

    config = _make_strategy_config(tmpdir, "s1")
    tracker_path = os.path.join(config.tracker_storage_path, "deviation_tracker.json")
    _seed_deviation_tracker(tracker_path, market, WHITELIST_CITY)

    pipeline = StrategyPipeline(config)
    loaded_mu, loaded_sigma, loaded_n = pipeline.tracker.stats(
        EventType.RAIN, WHITELIST_CITY, market.yes_token_id
    )
    sc.check(
        "偏差追踪器载入 12 条历史样本 (生产 save/load 路径)",
        loaded_n == len(S1_HIST_DEVIATIONS),
        f"n={loaded_n} mu={loaded_mu:.6f} sigma={loaded_sigma:.6f}",
    )

    signals = await pipeline.run(
        forecast_files=[forecast_path],
        market_mode="registry",
        registry_path=registry_path,
        target_hours=24,
        output_signals=False,
    )
    sc.check("策略产出 1 个信号", len(signals) == 1, f"n={len(signals)}")
    if not signals:
        sc.check("信号来自注册表真实市场 (非占位快照)", False, "无信号可查")
        return sc

    signal = signals[0]
    sc.check(
        "信号匹配到注册表里的真实市场 (token/condition 均一致, 非 unmatched_* 占位)",
        signal.token_id == market.yes_token_id
        and signal.condition_id == market.condition_id,
        f"token={signal.token_id} cond={signal.condition_id}",
    )
    sc.check(
        "信号方向/偏差符合预期 (模型 0.80 vs 市场 0.30 => BUY_YES)",
        signal.direction.value == "BUY_YES" and abs(signal.deviation - 0.5) < 1e-6,
        f"dir={signal.direction.value} dev={signal.deviation}",
    )
    sc.check(
        "信号置信度达到生产阈值 0.5",
        signal.confidence >= 0.5,
        f"conf={signal.confidence}",
    )

    # -- 聚合 + 风控 --
    orders = pipeline.aggregate_signals(signals, RiskState())
    sc.check("聚合产出 1 条指令", len(orders) == 1, f"n={len(orders)}")
    if not orders:
        sc.check("指令 status=open", False, "无指令可查")
        return sc

    order = orders[0]
    sc.check(
        "指令 status=open (OrderStatus.OPEN)",
        order.status == OrderStatus.OPEN,
        f"status={order.status.value}",
    )
    sc.check(
        "指令 is_actionable (status=open 且 quantity>0 且 confidence>0)",
        order.is_actionable,
        f"qty={order.quantity:.2f} conf={order.confidence:.4f}",
    )
    sc.check(
        "指令数量为正", order.quantity > 0, f"qty={order.quantity:.2f}"
    )
    sc.check(
        "指令指向白名单城市的真实 token",
        order.token_id == market.yes_token_id and order.location == WHITELIST_CITY,
        f"token={order.token_id} loc={order.location}",
    )
    sc.check(
        "全部风控检查通过 (global_halt/settlement_window/daily_loss/position_limit/global_exposure)",
        bool(order.risk_checks) and all(r.passed for r in order.risk_checks),
        "; ".join(f"{r.rule}={'ok' if r.passed else r.reason}" for r in order.risk_checks),
    )

    sc.note("-- 指令明细 --")
    sc.note(f"token={order.token_id}  status={order.status.value}")
    sc.note(f"direction={order.direction.value}  qty={order.quantity:.2f}")
    sc.note(f"target={order.target_price:.4f}  market={order.market_price:.4f}")
    sc.note(
        f"confidence={order.confidence:.4f}  "
        f"策略={order.contributing_strategies}"
    )
    for r in order.risk_checks:
        sc.note(f"risk[{r.rule}] passed={r.passed} {r.reason}")

    return sc


# ----------------------------------------------------------------
# 场景 2: 非白名单城市
# ----------------------------------------------------------------

async def scenario_2(tmpdir: str) -> Scenario:
    sc = Scenario(
        "S2",
        "非白名单城市 (Berlin): 扫描器过滤 -> 不进注册表 -> 不触发回调 -> 无信号/无指令",
    )

    whitelist = enabled_location_names_normalized()
    sc.check(
        "白名单不含 Berlin (未注册城市)",
        "berlin" not in whitelist,
        f"whitelist={sorted(whitelist)}",
    )

    registry_path = os.path.join(tmpdir, "s2_registry.json")
    market = _mk_market(BLOCKED_CITY, "s2-berlin-rain", 0.55)
    scanner = MarketScanner(
        interval_seconds=3600,
        registry_path=registry_path,
        client=_StaticGammaClient([market]),
        graceful_delay=0.0,
    )

    seen, scanned = await _drive_scanner(scanner)
    sc.check("扫描器完成一次扫描", scanned, f"scan_count={scanner.scan_count}")
    sc.check(
        "新盘回调未被触发 (回调计数器为 0)",
        len(seen) == 0,
        f"callback_count={len(seen)}",
    )
    sc.check(
        "Berlin 盘未进入注册表",
        scanner.registry.count() == 0
        and market.condition_id not in scanner.registry.known_market_ids(),
        f"registry_count={scanner.registry.count()}",
    )
    sc.check(
        "扫描器未把任何新盘交给下游 (total_new_markets=0)",
        scanner.total_new_markets == 0,
        f"total_new_markets={scanner.total_new_markets}",
    )

    # -- 策略段: 即使把 Berlin 预报喂进管线, 也没有可用市场 -> 无信号/无指令 --
    forecast_path = os.path.join(tmpdir, "s2_forecast.json")
    _write_forecast(forecast_path, BLOCKED_CITY, 0.90)

    config = _make_strategy_config(tmpdir, "s2")
    pipeline = StrategyPipeline(config)

    index = pipeline._build_registry_index(registry_path)
    sc.check(
        "注册表索引为空, 不含 Berlin 条目",
        index == {} and ("berlin", "rain") not in index,
        f"index={index}",
    )

    forecasts = pipeline._load_forecasts([forecast_path])
    matched = pipeline._registry_market_for(
        forecasts[0], EventType.RAIN, index
    ) if forecasts else None
    sc.check(
        "策略层找不到 Berlin 的真实市场 (匹配返回 None, 不会用占位快照下单)",
        matched is None,
        f"matched={matched}",
    )

    signals = await pipeline.run(
        forecast_files=[forecast_path],
        market_mode="registry",
        registry_path=registry_path,
        target_hours=24,
        output_signals=False,
    )
    sc.check("未产生任何交易信号", len(signals) == 0, f"n={len(signals)}")

    orders = pipeline.aggregate_signals(signals, RiskState())
    sc.check("未产生任何交易指令", len(orders) == 0, f"n={len(orders)}")

    referenced = {s.token_id for s in signals} | {o.token_id for o in orders}
    sc.check(
        "任何信号/指令都未引用 Berlin 盘的 token",
        market.yes_token_id not in referenced and market.no_token_id not in referenced,
        f"referenced={sorted(referenced)}",
    )
    sc.note(
        "说明: Berlin 从未进入注册表 -> 策略层无真实市场可用 (匹配返回 None),"
    )
    sc.note(
        "      管线内部只会走'占位快照'分支, 且追踪器无 Berlin 历史样本, 故无信号。"
    )

    return sc


# ----------------------------------------------------------------
# 场景 3: Tier-2 (enabled=false) 城市
# ----------------------------------------------------------------

def _make_ingestion_pipeline(source_classes) -> IngestionPipeline:
    """最小轻量接入管线实例: 只注入未初始化的数据源替身 (保留真实 SOURCE_NAME)。

    不创建真实 HTTP 会话, 不联网, 不落盘。
    """
    pipeline = IngestionPipeline.__new__(IngestionPipeline)
    pipeline.config = PipelineConfig()
    pipeline._sources = [object.__new__(cls) for cls in source_classes]
    pipeline._cache = None
    return pipeline


async def scenario_3(tmpdir: str) -> Scenario:
    sc = Scenario(
        "S3",
        "Tier-2 城市 (enabled=false): 采集端零任务 + 扫描器不接受",
    )

    whitelist = enabled_location_names_normalized()
    sc.check(
        "白名单不含任何 Tier-2 城市 (enabled=false 不进白名单)",
        all(c.lower().replace(" ", "") not in whitelist for c in TIER2_CITIES),
        f"whitelist={sorted(whitelist)}",
    )

    # -- 3a. default_enabled_locations() --
    locs = default_enabled_locations()
    names = [loc.name for loc in locs]
    sc.check(
        "default_enabled_locations() 不含任何 Tier-2 城市",
        all(c not in names for c in TIER2_CITIES),
        f"locations={names}",
    )
    sc.check(
        "default_enabled_locations() 只含注册表 enabled 城市 (10 个)",
        len(locs) == 10 and "New York" in names,
        f"n={len(locs)}",
    )

    # -- 3b. _sources_for_city(): 生产默认启用源 (noaa + caiyun) --
    prod_sources = (NOAADataSource, CaiyunDataSource)
    prod_pipeline = _make_ingestion_pipeline(prod_sources)
    routed = {
        city: [s.SOURCE_NAME for s in prod_pipeline._sources_for_city(
            Location(city, 0.0, 0.0, "UTC")
        )]
        for city in TIER2_CITIES
    }
    sc.check(
        "_sources_for_city() 对全部 Tier-2 城市返回空 (零采集任务)",
        all(v == [] for v in routed.values()),
        f"routed={routed}",
    )

    # -- 3c. run(): Tier-2 城市不产生任何采集任务 --
    calls: List[Tuple[str, str]] = []

    async def _no_init() -> None:
        return None

    async def _record(source, location):
        calls.append((source.SOURCE_NAME, location.name))
        return None

    prod_pipeline._init = _no_init
    prod_pipeline._fetch_and_clean = _record

    tier2_locations = [Location(c, 0.0, 0.0, "UTC") for c in TIER2_CITIES]
    forecasts = await prod_pipeline.run(locations=tier2_locations, save_to_disk=False)
    sc.check(
        "接入管线对 Tier-2 城市产生零采集任务",
        calls == [] and forecasts == [],
        f"calls={calls} forecasts={len(forecasts)}",
    )

    # 补充: 即便把 JMA/ECMWF 也算作启用源, 路由表仅含声明性兜底 open_meteo 的
    # Tier-2 城市 (Singapore/London/Hong Kong) 仍然零任务。
    all_sources = (NOAADataSource, CaiyunDataSource, ECMWFDataSource, JMADataSource)
    all_pipeline = _make_ingestion_pipeline(all_sources)
    pure_fallback = {c: all_pipeline._sources_for_city(Location(c, 0.0, 0.0, "UTC"))
                     for c in ("Singapore", "London", "Hong Kong")}
    sc.check(
        "全源启用时, 路由表仅含 open_meteo 的 Tier-2 城市仍零任务",
        all(v == [] for v in pure_fallback.values()),
        f"routed={ {k: [s.SOURCE_NAME for s in v] for k, v in pure_fallback.items()} }",
    )

    # -- 3d. 扫描器不接受 Tier-2 城市 --
    registry_path = os.path.join(tmpdir, "s3_registry.json")
    market = _mk_market(TIER2_CITY, "s3-seoul-rain", 0.45)
    scanner = MarketScanner(
        interval_seconds=3600,
        registry_path=registry_path,
        client=_StaticGammaClient([market]),
        graceful_delay=0.0,
    )
    seen, scanned = await _drive_scanner(scanner)
    sc.check("扫描器完成一次扫描", scanned, f"scan_count={scanner.scan_count}")
    sc.check(
        "Tier-2 城市未触发新盘回调",
        len(seen) == 0,
        f"callback_count={len(seen)}",
    )
    sc.check(
        "Tier-2 城市未进入注册表",
        scanner.registry.count() == 0
        and market.condition_id not in scanner.registry.known_market_ids(),
        f"registry_count={scanner.registry.count()}",
    )

    return sc


# ----------------------------------------------------------------
# 生产缺陷 P1-PIPELINE-001: strategy_engine.pipeline 模块级函数名不一致
# (进程内补齐别名, 不改文件)
# ----------------------------------------------------------------

def ensure_pipeline_alias() -> Optional[str]:
    """补齐 strategy_engine.pipeline 缺失的 _normalize_location_safe 别名。

    生产缺陷 P1-PIPELINE-001 (N1-4 S2 发现):
      strategy_engine/pipeline.py:50  在**模块级**定义为
      ``__normalize_location_safe`` (双下划线);
      :1085 / :1109 却以 ``_normalize_location_safe`` (单下划线) 调用。

    根因说明 (更正): 模块级的双下划线标识符**不受** Python 名字改写
    (name mangling) 影响 —— 名字改写只发生在类体内部; 因此本缺陷与
    "market_discovery 是否可导入"**无关**, 也不是导入失败引起的。
    缺陷性质单纯是**定义名与调用名不一致** (双下划线 vs 单下划线):
    模块内查找 ``_normalize_location_safe`` 找不到, 于是"注册表无匹配市场
    -> 占位快照"分支必然抛 NameError。

    这里只在当前进程内补一个别名 (不改文件 / 不改阈值 / 不改任何模块常量),
    以便 S2 能跑完"预报 -> 策略 -> 聚合"整条链路。生产修复应由 MASTER_TASKS
    授权后把 pipeline.py 内的函数定义名改为单下划线 (与调用点一致)。
    该别名在 P1-PIPELINE-001 修复后必须移除, 并重跑三个场景。
    """
    import strategy_engine.pipeline as se_pipeline

    if hasattr(se_pipeline, "_normalize_location_safe"):
        return None
    helper = getattr(se_pipeline, "__normalize_location_safe", None)
    if helper is None:
        return "strategy_engine.pipeline 既无 _normalize_location_safe 也无 __normalize_location_safe"
    setattr(se_pipeline, "_normalize_location_safe", helper)
    return (
        "strategy_engine/pipeline.py:50 定义 __normalize_location_safe, "
        ":1085/:1109 以 _normalize_location_safe 调用 -> 进程内补齐别名"
    )


# ----------------------------------------------------------------
# 阈值登记 (透明披露)
# ----------------------------------------------------------------

def print_threshold_register(config: StrategyConfig) -> None:
    print("  阈值放宽清单 (Threshold-Loosening Register)")
    print("  " + "-" * 62)
    print("  (无) 本脚本未放宽任何阈值 / 风控参数; 场景 1 使用全部生产默认值。")
    print("       下面列出场景 1 实际生效的生产默认值 (均未修改):")
    dev, agg = config.deviation, config.aggregator
    rows = [
        ("DeviationStrategyParams.deviation_threshold_sigma", dev.deviation_threshold_sigma),
        ("DeviationStrategyParams.min_deviation_abs", dev.min_deviation_abs),
        ("DeviationStrategyParams.min_confidence", dev.min_confidence),
        ("AggregatorParams.min_aggregated_confidence", agg.min_aggregated_confidence),
        ("AggregatorParams.conflict_threshold", agg.conflict_threshold),
        ("AggregatorParams.position_sizing", agg.position_sizing),
        ("AggregatorParams.kelly_fraction", agg.kelly_fraction),
        ("AggregatorParams.base_capital", agg.base_capital),
        ("AggregatorParams.max_position_per_market", agg.max_position_per_market),
        ("AggregatorParams.max_global_exposure", agg.max_global_exposure),
        ("AggregatorParams.settlement_lock_hours", agg.settlement_lock_hours),
        ("AggregatorParams.daily_loss_limit", agg.daily_loss_limit),
    ]
    for name, value in rows:
        print(f"       - {name} = {value}   (生产默认, 未修改)")
    print("       - RiskState() 默认: 无持仓 / 无结算窗口 / daily_pnl=0 (未修改)")
    print()
    print("  状态注入 (非阈值放宽)")
    print("  " + "-" * 62)
    print("  - DeviationTracker 历史样本 12 条 (|deviation| <= 0.024, mu~0, sigma~0.015)")
    print("    原因: 生产逻辑 DeviationTracker.is_extreme 要求样本数 >= 10 (is_significant)")
    print("          才会判定偏差异常; 空追踪器永远不产生信号。脚本通过生产")
    print("          DeviationTracker.save/load 路径把这 12 条历史偏差写入临时目录,")
    print("          作为追踪器初始状态载入 —— 阈值本身一个都没改。")
    print()


# ----------------------------------------------------------------
# 已知偏差披露 (Known deviations / 状态注入)
# ----------------------------------------------------------------

def print_known_deviations() -> None:
    """打印本次验证的全部已知偏差 / 状态注入项 (四项, 逐条披露)。

    目的: 读者必须知道本脚本哪些地方偏离了"完全生产链路"的状态, 以免把
    本次 PASS 误读为"生产链路无补丁全通过"。
    """
    print("  已知偏差 / 状态注入 (Known deviations)")
    print("  " + "-" * 62)
    print("  [1] S1 状态注入 —— DeviationTracker 历史样本 12 条")
    print("      内容: 通过生产 DeviationTracker.save/load 路径, 把 12 条历史偏差")
    print("            写入临时目录, 作为追踪器的初始状态载入。")
    print("      原因: 生产 DeviationTracker.is_extreme() 要求样本数 n >= 10")
    print("            (is_significant), 空追踪器永远不可能产生信号。")
    print("      说明: **没有修改任何阈值** —— 仅补齐初始状态, 阈值与生产默认值")
    print("            完全一致 (见上方阈值登记)。")
    print()
    print("  [2] 预报 valid_time = now + 2h —— 相对时间, 非固定绝对时间")
    print("      原因: 生产 extract_probability 只取 [now, now+24h] 窗口内的周期;")
    print("            若写死绝对时间戳, 运行时间一漂移就会掉出窗口, 用例变得")
    print("            不确定 (甚至误判为 '过期')。")
    print("      说明: 这是**相对**取值以便始终落在窗口内, **不是**阈值/窗口放宽。")
    print()
    print("  [3] S3 测试替身 (test doubles)")
    print("      - IngestionPipeline.__new__        (跳过真实 __init__, 不建 HTTP 会话)")
    print("      - 实例级替换 _init / _fetch_and_clean (只记录调用, 不触网)")
    print("      - _StaticGammaClient                (只实现 fetch_weather_markets())")
    print("      - FIXED_END_TS                      (固定远期截止时间, 避开 '已过期' 分支)")
    print("      以上全部**仅在当前进程内生效**: 未修改任何文件, 未发起任何网络请求,")
    print("      未落盘到仓库 data/ 目录 (写入全部在临时目录)。")
    print()
    print("  [4] S2 依赖 —— 进程内别名 ensure_pipeline_alias()")
    print("      S2 之所以能跑通, **仅**因为进程内补了一个别名, 绕开了尚未修复的")
    print("      生产缺陷 P1-PIPELINE-001: strategy_engine/pipeline.py:50 定义")
    print("      __normalize_location_safe (双下划线), 而 :1085 / :1109 以")
    print("      _normalize_location_safe (单下划线) 调用 -> NameError。")
    print("      (模块级双下划线标识符不受 Python 名字改写影响; 缺陷纯粹是")
    print("       定义名与调用名不一致, 与 market_discovery 是否可导入无关。)")
    print("      因此: **本脚本不代表 '未经任何补丁的生产全链路通过'**。")
    print("      P1-PIPELINE-001 修复后, 该别名将被移除, 并重跑三个场景。")
    print()


# ----------------------------------------------------------------
# 主流程
# ----------------------------------------------------------------

async def main() -> int:
    print("=" * 66)
    print("  城市管线端到端验证 (N1-4)")
    print("  离线 mock | 临时目录写入 | 无网络 / 无凭据 / 无实时服务")
    print("=" * 66)

    # 日志只保留 CRITICAL+, 保证脚本输出确定、可读 (断言信息由本脚本自行打印)
    logging.getLogger().setLevel(logging.CRITICAL)

    with tempfile.TemporaryDirectory(prefix="city_pipeline_e2e_") as tmpdir:
        print(f"  临时工作目录: {tmpdir}")
        print()

        print_threshold_register(_make_strategy_config(tmpdir, "register"))

        print_known_deviations()

        alias_note = ensure_pipeline_alias()
        if alias_note:
            print("  [生产缺陷 P1-PIPELINE-001 / 进程内补齐]")
            print(f"    {alias_note}")
            print("    根因: 模块级双下划线标识符不受 Python 名字改写影响; 缺陷纯粹是")
            print("          定义名 (双下划线) 与调用名 (单下划线) 不一致, 与 market_discovery")
            print("          是否可导入无关。")
            print("    未修改任何文件 / 阈值 / 模块常量; 生产修复需 MASTER_TASKS 授权。")
            print("    P1-PIPELINE-001 修复后本别名将被移除, 并重跑三个场景。")
            print()

        failed = 0
        total = 0
        for factory in (scenario_1, scenario_2, scenario_3):
            sc = await factory(tmpdir)
            total += 1
            failed += sc.report()

    print()
    print("-" * 66)
    print(f"  汇总: {total} 个场景, 失败 {failed} 个")
    if failed:
        print("  结论: FAIL —— 存在未通过的城市管线断言")
    else:
        print("  结论: PASS —— 三个场景的城市门禁与全链路断言全部成立 (S2 依赖进程内")
        print("         别名 ensure_pipeline_alias(), 详见上方 '已知偏差 / 状态注入')")
    print("=" * 66)

    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(asyncio.run(main()))
