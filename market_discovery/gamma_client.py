"""市场发现模块 -- Gamma API 客户端。

真实模式: 轮询 Polymarket Gamma API 按天气标签 tag_id=84 拉取天气盘，
          并校验响应类别（tag_id=84 响应可能不含 tags，退回关键词判定）。
Mock 模式: 生成模拟天气盘（无外网 / 手动指定时使用），每次扫描会随机新增新盘，
           用于本地验证增量发现逻辑。

设计:
  - 默认尝试真实 API，超时/异常自动降级 mock 并给出日志（与项目 mock/live 惯例一致）。
  - fetch_weather_markets() 返回 List[MarketInfo]。
"""

from __future__ import annotations

import asyncio
import json
import logging
import os
import random
import re
from datetime import datetime, timedelta, timezone
from typing import List, Optional

import aiohttp

from .models import MarketInfo, WEATHER_EVENT_TYPES

logger = logging.getLogger(__name__)

GAMMA_API_BASE = "https://gamma-api.polymarket.com"
DEFAULT_TIMEOUT = 15  # 秒

# Gamma 天气标签 ID。NEX-001 2026-12-18 只读实测（docs/NEX_001_STEP1_READ_ONLY_2026-12-18.md §7.4）：
# `tag=weather` / `tag_slug=weather` 均 HTTP 200 但返回足球盘，`tag_id=84` 才返回天气盘。
WEATHER_TAG_ID = 84

# 响应类别兜底关键词。2026-12-25 实测 /markets?tag_id=84 的响应项不含 tags 字段，
# 只能从 question / slug 判定类别；词表按实测样本（hottest / hurricane / earthquake /
# volcano / meteor / natural disaster）与常规天气盘（WEATHER_EVENT_TYPES + weather /
# forecast / climate 等）整理。按词首边界匹配，允许复数/派生（volcanic 等需显式列出）。
_WEATHER_KEYWORDS = (
    *WEATHER_EVENT_TYPES,  # rain / temperature / snow / wind / humidity
    "weather", "forecast", "climate",
    "hottest", "coldest", "heat", "cold", "freeze", "freezing", "frost",
    "humid", "blizzard", "monsoon", "drought", "flood", "air quality",
    "storm", "thunder", "hurricane", "typhoon", "cyclone", "tornado",
    "wildfire", "earthquake", "volcano", "volcanic", "meteor", "disaster",
)
_WEATHER_KEYWORD_RE = re.compile(
    r"\b(?:" + "|".join(re.escape(k) for k in _WEATHER_KEYWORDS) + r")",
    re.IGNORECASE,
)
_TAG_WEATHER_TOKENS = ("weather", "climate")


def _raw_tags(raw: dict) -> list:
    """容错取出 raw["tags"]：支持 list/tuple、JSON 字符串或单值。"""
    tags = raw.get("tags")
    if isinstance(tags, str):
        try:
            tags = json.loads(tags)
        except (ValueError, TypeError):
            tags = [tags]
    if not isinstance(tags, (list, tuple)):
        return []
    return list(tags)


def _tag_is_weather(tag) -> bool:
    """单个 tag（dict/str/int）是否指向天气标签：id==84 或 slug/label/name 含 weather/climate。"""
    if isinstance(tag, dict):
        if str(tag.get("id", "")).strip() == str(WEATHER_TAG_ID):
            return True
        text = " ".join(str(tag.get(k) or "") for k in ("slug", "label", "name"))
    else:
        text = str(tag or "")
    text = text.strip().lower()
    if not text:
        return False
    if text == str(WEATHER_TAG_ID):
        return True
    return any(token in text for token in _TAG_WEATHER_TOKENS)


def _is_weather_market_raw(raw) -> bool:
    """判断 Gamma 市场 raw 是否属于天气类别（响应类别断言，fail-closed）。

    1. raw 显式带 tags：以 tags 为准，id==84 或 slug/label/name 含 weather/climate
       才放行；显式非天气标签（如 sports）即使 question 含关键词也拒绝。
    2. raw 无 tags（Gamma /markets?tag_id=84 实测形态）：按 question/slug 的天气/
       气候/灾害关键词判定。不单独用城市名：models.extract_location 对任意大写开头词
       （如 "Will"）有兜底返回，且足球俱乐部名可能含已知城市名（如 Kansas City）。
    """
    if not isinstance(raw, dict):
        return False
    tags = _raw_tags(raw)
    if tags:
        return any(_tag_is_weather(t) for t in tags)
    text = f"{raw.get('question') or ''} {raw.get('slug') or ''}"
    return bool(_WEATHER_KEYWORD_RE.search(text))


class GammaUnavailableError(RuntimeError):
    """Gamma API 不可用，且未允许 mock 降级。"""


def _allow_mock_fallback_from_env(default: bool) -> bool:
    """ALLOW_MOCK_FALLBACK=1/true/yes（忽略大小写）= True。

    环境变量存在时优先于构造参数；不存在时使用传入的默认值。
    """
    raw = os.environ.get("ALLOW_MOCK_FALLBACK")
    if raw is None:
        return default
    return raw.strip().lower() in {"1", "true", "yes"}


class GammaClient:
    """Polymarket Gamma API 客户端。

    Parameters:
        base_url: Gamma API 根地址。
        tag_id: Gamma 市场标签 ID，默认 84（WEATHER_TAG_ID，天气标签）。
            Gamma 的 `tag` / `tag_slug` 已不能作为天气过滤（会返回足球盘）。
        timeout: 单次请求超时（秒）。
        force_mock: True 时跳过网络直接返回 mock 数据。
        allow_mock_fallback: True 时 API 异常/空列表/响应类别校验失败降级 mock；
            默认 False（fail-closed）。
            环境变量 ALLOW_MOCK_FALLBACK=1/true/yes 可覆盖。
        mock_seed: mock 数据随机种子（可复现）。
    """

    def __init__(
        self,
        base_url: str = GAMMA_API_BASE,
        tag_id: int = WEATHER_TAG_ID,
        timeout: float = DEFAULT_TIMEOUT,
        force_mock: bool = False,
        mock_seed: Optional[int] = None,
        allow_mock_fallback: bool = False,
    ):
        self.base_url = base_url.rstrip("/")
        self.tag_id = tag_id
        self.timeout = timeout
        self.force_mock = force_mock
        self.allow_mock_fallback = _allow_mock_fallback_from_env(
            allow_mock_fallback
        )
        self._mock_rng = random.Random(mock_seed)
        self._mock_round = 0  # 模拟轮次计数，驱动"新盘出现"
        self._last_mock: List[MarketInfo] = []

    # ----------------------------------------------------------------
    # 公开接口
    # ----------------------------------------------------------------

    async def fetch_weather_markets(self) -> List[MarketInfo]:
        """拉取天气盘列表。

        默认 fail-closed：API 异常、空列表或响应类别校验失败抛 GammaUnavailableError。
        仅当 allow_mock_fallback=True（或 ALLOW_MOCK_FALLBACK=1/true/yes）时降级 mock。
        force_mock=True 时直接返回 mock（测试/本地回放）。
        """
        if self.force_mock:
            return self.fetch_mock_markets()

        try:
            markets = await self._fetch_from_gamma()
        except Exception as e:
            if self.allow_mock_fallback:
                logger.error("Gamma API 请求失败 (%s)，返回 mock 假数据", e)
                return self.fetch_mock_markets()
            raise GammaUnavailableError(f"Gamma API 请求失败: {e}") from e

        if not markets:
            if self.allow_mock_fallback:
                logger.error("Gamma API 返回空列表，返回 mock 假数据")
                return self.fetch_mock_markets()
            raise GammaUnavailableError("Gamma API 返回空列表")

        return markets

    async def is_api_reachable(self) -> bool:
        """探测真实 API 是否可达（供启动时提示模式）。"""
        if self.force_mock:
            return False
        try:
            async with aiohttp.ClientSession(
                timeout=aiohttp.ClientTimeout(total=self.timeout)
            ) as session:
                async with session.get(f"{self.base_url}/markets?limit=1") as resp:
                    return resp.status == 200
        except Exception:
            return False

    # ----------------------------------------------------------------
    # 真实 API
    # ----------------------------------------------------------------

    async def _fetch_from_gamma(self) -> List[MarketInfo]:
        """翻页拉取 Gamma API 天气盘，校验响应类别后转成 MarketInfo 列表。"""
        markets: List[MarketInfo] = []
        offset = 0
        page_size = 100

        # 只拉未结束、可交易的盘；天气过滤用 tag_id=84（P1-GAMMA-002：
        # tag=weather / tag_slug=weather 会返回足球盘，不能再用）。
        params = {
            "tag_id": self.tag_id,
            "limit": page_size,
            "offset": offset,
            "active": "true",
            "closed": "false",
        }
        timeout = aiohttp.ClientTimeout(total=self.timeout)
        headers = {"User-Agent": "Mozilla/5.0 (PolymarketWeatherBot/1.0)"}

        skipped = 0
        async with aiohttp.ClientSession(timeout=timeout, headers=headers) as session:
            while True:
                async with session.get(
                    f"{self.base_url}/markets", params=params
                ) as resp:
                    resp.raise_for_status()
                    page = await resp.json()

                if not isinstance(page, list) or not page:
                    break

                weather_on_page = 0
                for raw in page:
                    if not _is_weather_market_raw(raw):
                        skipped += 1
                        q = raw.get("question") if isinstance(raw, dict) else raw
                        logger.warning(
                            "跳过非天气类别市场 (tag_id=%s): %s",
                            self.tag_id, str(q)[:80],
                        )
                        continue
                    weather_on_page += 1
                    try:
                        m = MarketInfo.from_gamma(raw)
                        if not m.closed and not m.is_expired:
                            markets.append(m)
                    except (ValueError, TypeError) as e:
                        logger.debug("跳过无效市场: %s", e)

                # 非空页却没有任何天气盘 = 上游类别契约已变（HTTP 200 不代表查询正确），
                # fail-closed 抛错：默认由 fetch_weather_markets 转 GammaUnavailableError，
                # 仅显式 allow_mock_fallback 时降级 mock。
                if weather_on_page == 0:
                    raise GammaUnavailableError(
                        f"Gamma API 响应类别校验失败: 本页 {len(page)} 条均非天气市场 "
                        f"(tag_id={self.tag_id})"
                    )

                if len(page) < page_size:
                    break
                params["offset"] += page_size
                await asyncio.sleep(0.1)  # 温和节流

        logger.info(
            "Gamma API 返回 %d 个天气盘（跳过非天气 %d 条）", len(markets), skipped
        )
        return markets

    # ----------------------------------------------------------------
    # Mock 数据
    # ----------------------------------------------------------------

    def fetch_mock_markets(self) -> List[MarketInfo]:
        """生成模拟天气盘列表。

        模拟"市场滚动上新"：第 0 轮生成 6 个基础盘，之后每轮以 60% 概率
        新增 1~2 个新盘（不同城市/日期），用于验证增量发现。
        """
        cities = [
            "New York", "Chicago", "Miami", "Houston", "Denver",
            "Seattle", "Boston", "Phoenix", "Minneapolis", "Atlanta",
            "Dallas", "Portland",
        ]
        base = ["New York", "Chicago", "Miami", "Houston", "Denver", "Seattle"]

        self._mock_round += 1
        markets: List[MarketInfo] = []
        now = datetime.now(timezone.utc)

        def make(city: str, day_offset: int, event: str, idx: int) -> MarketInfo:
            end = now + timedelta(days=day_offset, hours=self._mock_rng.randint(0, 20))
            if event == "temperature":
                question = (
                    f"Will the high temperature in {city} on "
                    f"{(now + timedelta(days=day_offset)).strftime('%m-%d')} exceed 30°C?"
                )
            else:
                question = (
                    f"Will it {event} in {city} on "
                    f"{(now + timedelta(days=day_offset)).strftime('%m-%d')}?"
                )
            return MarketInfo(
                condition_id=f"mock-{event}-{city.lower().replace(' ', '-')}-{idx}",
                yes_token_id=f"mock-yes-token-{idx}",
                no_token_id=f"mock-no-token-{idx}",
                question=question,
                end_date_utc=end.timestamp(),
                outcome_prices=[
                    round(self._mock_rng.uniform(0.30, 0.75), 4),
                ],
                volume=round(self._mock_rng.uniform(5000, 120000), 2),
                liquidity=round(self._mock_rng.uniform(2000, 30000), 2),
                tags=["weather", event],
                is_mock=True,
            )

        # 第 0 轮: 固定基础盘
        if self._mock_round == 1:
            for i, city in enumerate(base):
                event = WEATHER_EVENT_TYPES[i % len(WEATHER_EVENT_TYPES)]
                markets.append(make(city, 1 + (i % 5), event, i + 1))
        else:
            # 后续轮次: 沿用上一轮全部 + 随机新增
            prev = self._last_mock or []
            markets.extend(prev)
            if self._mock_rng.random() < 0.6:
                new_n = self._mock_rng.randint(1, 2)
                used = {m.location for m in prev}
                fresh = [c for c in cities if c not in used] or cities
                for j in range(new_n):
                    city = self._mock_rng.choice(fresh)
                    event = self._mock_rng.choice(WEATHER_EVENT_TYPES)
                    idx = self._mock_round * 100 + j
                    markets.append(make(city, 1 + self._mock_rng.randint(0, 6), event, idx))

        self._last_mock = markets
        logger.debug("mock 生成 %d 个天气盘 (round=%d)", len(markets), self._mock_round)
        return markets
