"""Migration checksum 对拍（R7-REV-009 / T-05）。

纯文件检查：不连接数据库、不依赖 psycopg2 / testing.postgresql，
因此可在最小 Python 环境直接运行：

    python db/tests/test_migration_checksums.py

也可被 pytest 收集（`python -m pytest db/tests/test_migration_checksums.py -q`）。

校验规则：
1. `CHECKSUMS.txt` 每行格式：`<sha256-lowerhex> *<filename>`；
2. 每个登记值与文件实际字节的 SHA-256 必须一致；
3. `db/migrations/` 下每个 `.sql` 必须被登记（防止新增迁移漏登记）。

不得修改已应用迁移内容来迁就登记值；只允许修正清单。
"""

from __future__ import annotations

import hashlib
from pathlib import Path

MIGRATIONS_DIR = Path(__file__).resolve().parents[1] / "migrations"
MANIFEST = MIGRATIONS_DIR / "CHECKSUMS.txt"


def _parse_manifest() -> dict[str, str]:
    entries: dict[str, str] = {}
    for raw in MANIFEST.read_text(encoding="utf-8").splitlines():
        line = raw.strip()
        if not line or line.startswith("#"):
            continue
        # GNU coreutils 格式：<hash> *<file> 或 <hash>  <file>
        digest, _, name = line.partition(" ")
        name = name.lstrip("*").strip()
        assert len(digest) == 64, f"非法 SHA-256 行: {raw!r}"
        assert name, f"缺少文件名: {raw!r}"
        entries[name] = digest.lower()
    return entries


def _sha256(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def test_migration_checksums_match_manifest() -> None:
    entries = _parse_manifest()
    assert entries, "CHECKSUMS.txt 为空"

    actual_files = {p.name for p in MIGRATIONS_DIR.glob("*.sql")}
    assert actual_files == set(entries), (
        f"登记集合与文件集合不一致: 未登记={sorted(actual_files - set(entries))}, "
        f"登记但缺失={sorted(set(entries) - actual_files)}"
    )

    mismatches = []
    for name, expected in sorted(entries.items()):
        actual = _sha256(MIGRATIONS_DIR / name)
        if actual != expected:
            mismatches.append((name, expected, actual))

    assert not mismatches, "Migration checksum 不一致: " + "; ".join(
        f"{name}: 登记={expected[:12]}… 实际={actual[:12]}…"
        for name, expected, actual in mismatches
    )


if __name__ == "__main__":
    test_migration_checksums_match_manifest()
    print("OK: migration checksums match manifest")
