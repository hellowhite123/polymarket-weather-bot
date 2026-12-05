-- ============================================================
-- Migration 0006 生产预检（只读，禁写）
-- 对应 T11-GPT-005：六行预检报告，全部执行后贴回结果
-- 期望基线：settlements 历史总数 = 0（系统 LIVE=NO-GO 未上线）
--            若非零，逐行核对 ③④⑤，无法映射清单交审计方，禁推测回填
-- 执行：在【生产库】运行，非测试库
-- ============================================================

-- ① 历史 Settlement 总数
SELECT count(*) AS settlements_total FROM settlements;

-- ② 可可靠映射记录数（来源按仓库既有 settlement 登记字段映射，占位——
--    实施方提交回填来源 SQL 后本行替换为具体 JOIN；映射来源未定义前视为 0）
SELECT 0 AS mappable_count;  -- TODO(T-11 交付时替换为真实映射查询）

-- ③ 无法映射记录数 = ① - ②（人工算出行数差并列出 settlement_id 清单）
SELECT settlement_id FROM settlements;  -- 若 ①>0，本清单逐行核对

-- ④ 重复逻辑身份（account_id, condition_id）——历史数据若含该信息
--    （0006 前 settlements 无此列时，本检查在 ①② 回填阶段执行；先跑兜底重复检查）
SELECT account_id, token_id, count(*)
FROM accounting_effects
GROUP BY account_id, token_id
HAVING count(*) > 1;

-- ⑤ 同一逻辑身份不同 Winner —— 同上，0006 前置检查以 settlements 回填中间表执行；
--    此处为 accounting 层同 token 多结算防线复核（应为 0 行，0004 索引保证）
SELECT account_id, token_id, count(DISTINCT settlement_id) AS distinct_sids
FROM accounting_effects
GROUP BY account_id, token_id
HAVING count(DISTINCT settlement_id) > 1;

-- ⑥ 缺失来源记录：settlements 表结构现状（确认回填来源列是否存在）
SELECT column_name FROM information_schema.columns
WHERE table_name = 'settlements' ORDER BY ordinal_position;
