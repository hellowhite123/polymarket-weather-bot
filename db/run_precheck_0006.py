#!/usr/bin/env python3
"""Migration 0006 生产预检执行器（强制只读）

用法：
  python db/run_precheck_0006.py "host=127.0.0.1 port=5432 user=app dbname=trading"
  $env:TRADING_DATABASE_URL = "host=..."; python db/run_precheck_0006.py

安全：逐条解析 SQL，任何非 SELECT 语句直接拒绝执行（fail-closed）。
输出：六节结果原样打印，供贴回审计方。
"""
import re
import sys

import psycopg


def is_readonly(stmt: str) -> bool:
    s = re.sub(r"--[^\n]*", "", stmt)  # 去行注释
    s = re.sub(r"/\*.*?\*/", "", s, flags=re.S)
    s = s.strip().rstrip(";").strip()
    if not s:
        return True  # 纯注释段
    return s.upper().startswith("SELECT") or s.upper().startswith("WITH")


def main() -> int:
    dsn = sys.argv[1] if len(sys.argv) > 1 else __import__("os").environ.get("TRADING_DATABASE_URL")
    if not dsn:
        print("ERROR: 缺少 DSN。参数传入或设置 TRADING_DATABASE_URL", file=sys.stderr)
        return 2

    with open("db/production_precheck_0006.sql", encoding="utf-8") as f:
        sql_file = f.read()

    # 按分号切语句（本文件无函数体/字符串内分号）
    stmts = [s.strip() for s in sql_file.split(";") if s.strip()]

    with psycopg.connect(dsn) as conn:
        conn.read_only = True  # 会话级只读，双保险
        with conn.cursor() as cur:
            idx = 0
            for raw in stmts:
                body = re.sub(r"--[^\n]*", "", raw).strip()
                if not body:
                    continue
                if not is_readonly(raw):
                    print(f"REFUSED: 非只读语句，拒绝执行：\n{body[:120]}...")
                    return 3
                idx += 1
                print(f"\n===== 查询 {idx} =====")
                try:
                    cur.execute(raw)
                    cols = [d.name for d in cur.description] if cur.description else []
                    if cols:
                        print(" | ".join(cols))
                    for row in cur.fetchall() if cur.description else []:
                        print(" | ".join("" if v is None else str(v) for v in row))
                except Exception as e:  # noqa: BLE001
                    print(f"ERROR: {e}")
        conn.rollback()  # 只读会话兜底
    print("\n===== 预检执行完毕（只读，未做任何写入） =====")
    return 0


if __name__ == "__main__":
    sys.exit(main())
