//! 成交身份规范化与集合摘要（Round 06：P0-01 / P1-01）
//!
//! 目标：同一笔成交在 **WAL**、**FillLedger**、**PostgreSQL** 三处使用同一套
//! 规范化字段与精度，从而可以稳定比较「本次请求的成交集合」与「数据库已持久化
//! 的成交集合」。
//!
//! ## 编码（v2）
//!
//! Digest 使用**长度前缀编码**，不依赖分隔符：
//!
//! ```text
//! "FILLS" | version:u16 | count:u32 |
//!   trade_id:str | order_id:str |
//!   client_order_id:opt_str | direction:opt_str |
//!   token_id:str | side:str |
//!   limit_price:str | filled_price:str | size:str | fee:str |
//!   fee_rate_bps:opt_str | filled_at:i64
//! ```
//!
//! - `str` = `len:u32` + UTF-8 bytes；
//! - `opt_str` = `tag:u8`（0=NULL，1=SOME）+（SOME 时 `str`）；
//! - 整数使用大端定长；小数使用字段级 scale 的定点十进制文本；
//! - 集合按全部字段稳定排序；空/重复 `trade_id` 直接拒绝；
//! - 版本号写入哈希输入，未来升级可识别。

use std::collections::BTreeSet;

use crate::fast::fill_wal::{sha256_hex, FillFact};

/// `fills.limit_price` / `filled_price`：`NUMERIC(10,6)`。
pub const PRICE_SCALE: u32 = 6;
/// `fills.size` / `orders.requested_size`：`NUMERIC(20,6)`。
pub const SIZE_SCALE: u32 = 6;
/// `fills.fee`：`NUMERIC(20,6)`。
pub const FEE_SCALE: u32 = 6;
/// `settlements.outcome` / `accounting_effects.outcome`：`NUMERIC(6,4)`。
pub const OUTCOME_SCALE: u32 = 4;
/// `accounting_effects.pnl_delta`：`NUMERIC(20,6)`。
pub const PNL_SCALE: u32 = 6;
/// `fills.fee_rate_bps`：`NUMERIC(10,4)`。
pub const FEE_RATE_SCALE: u32 = 4;

/// Digest 编码版本。
pub const DIGEST_VERSION: u16 = 2;

/// 规范化后的一笔成交（可比较、可排序、可摘要）。
///
/// `client_order_id` / `direction` / `fee_rate_bps` 保留 `None`，
/// **不得**把 NULL 折叠成空串或 0。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct CanonicalFill {
    pub trade_id: String,
    /// 交易所订单 ID（DB `fills.exchange_order_id`）。
    pub order_id: String,
    pub client_order_id: Option<String>,
    /// `BUY_YES` / `BUY_NO`；`None` 表示未知。
    pub direction: Option<String>,
    pub token_id: String,
    pub side: String,
    pub limit_price: String,
    pub filled_price: String,
    pub size: String,
    pub fee: String,
    /// 原始费率（bps），`None` 表示未知。
    pub fee_rate_bps: Option<String>,
    pub filled_at: i64,
}

impl CanonicalFill {
    pub fn from_fact(fact: &FillFact) -> Result<Self, String> {
        Ok(Self {
            trade_id: fact.trade_id.clone(),
            order_id: fact.exchange_order_id.clone(),
            client_order_id: fact.client_order_id.clone(),
            direction: fact.direction.clone(),
            token_id: fact.token_id.clone(),
            side: fact.side.clone(),
            limit_price: quantize(fact.limit_price, PRICE_SCALE, "limit_price")?,
            filled_price: quantize(fact.filled_price, PRICE_SCALE, "filled_price")?,
            size: quantize(fact.size, SIZE_SCALE, "size")?,
            fee: quantize(fact.fee, FEE_SCALE, "fee")?,
            fee_rate_bps: fact
                .fee_rate_bps
                .map(|v| quantize(v as f64, FEE_RATE_SCALE, "fee_rate_bps"))
                .transpose()?,
            filled_at: i64::try_from(fact.filled_at)
                .map_err(|_| format!("filled_at 超出 i64: {}", fact.filled_at))?,
        })
    }

    /// 从数据库文本构造（NUMERIC::text / TIMESTAMPTZ epoch）。
    #[allow(clippy::too_many_arguments)]
    pub fn from_db_parts(
        trade_id: &str,
        order_id: &str,
        client_order_id: Option<&str>,
        direction: Option<&str>,
        token_id: &str,
        side: &str,
        limit_price: &str,
        filled_price: &str,
        size: &str,
        fee: &str,
        fee_rate_bps: Option<&str>,
        filled_at: i64,
    ) -> Result<Self, String> {
        Ok(Self {
            trade_id: trade_id.to_string(),
            order_id: order_id.to_string(),
            client_order_id: client_order_id.map(str::to_string),
            direction: direction.map(str::to_string),
            token_id: token_id.to_string(),
            side: side.to_string(),
            limit_price: quantize_text(limit_price, PRICE_SCALE, "limit_price")?,
            filled_price: quantize_text(filled_price, PRICE_SCALE, "filled_price")?,
            size: quantize_text(size, SIZE_SCALE, "size")?,
            fee: quantize_text(fee, FEE_SCALE, "fee")?,
            fee_rate_bps: fee_rate_bps
                .map(|v| quantize_text(v, FEE_RATE_SCALE, "fee_rate_bps"))
                .transpose()?,
            filled_at,
        })
    }
}

/// 规范化一组成交并校验 `trade_id` 唯一，返回摘要。
pub fn fill_set_digest(fills: &mut [CanonicalFill]) -> Result<String, String> {
    fills.sort();
    let mut seen = BTreeSet::new();
    for f in fills.iter() {
        if f.trade_id.trim().is_empty() {
            return Err("成交集合包含空 trade_id".into());
        }
        if !seen.insert(f.trade_id.as_str()) {
            return Err(format!("成交集合包含重复 trade_id: {}", f.trade_id));
        }
    }
    Ok(digest_sorted(fills))
}

fn push_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    buf.extend_from_slice(bytes);
}

fn push_opt_str(buf: &mut Vec<u8>, value: &Option<String>) {
    match value {
        None => buf.push(0),
        Some(s) => {
            buf.push(1);
            push_str(buf, s);
        }
    }
}

/// 已排序集合的摘要（调用方保证排序与唯一性）。
fn digest_sorted(fills: &[CanonicalFill]) -> String {
    let mut buf = Vec::with_capacity(64 + fills.len() * 192);
    buf.extend_from_slice(b"FILLS");
    buf.extend_from_slice(&DIGEST_VERSION.to_be_bytes());
    buf.extend_from_slice(&(fills.len() as u32).to_be_bytes());
    for f in fills {
        push_str(&mut buf, &f.trade_id);
        push_str(&mut buf, &f.order_id);
        push_opt_str(&mut buf, &f.client_order_id);
        push_opt_str(&mut buf, &f.direction);
        push_str(&mut buf, &f.token_id);
        push_str(&mut buf, &f.side);
        push_str(&mut buf, &f.limit_price);
        push_str(&mut buf, &f.filled_price);
        push_str(&mut buf, &f.size);
        push_str(&mut buf, &f.fee);
        push_opt_str(&mut buf, &f.fee_rate_bps);
        buf.extend_from_slice(&f.filled_at.to_be_bytes());
    }
    sha256_hex(&buf)
}

/// 集合差异提示（用于 Conflict 日志；不做逐字段全量 diff）。
pub fn digest_hint(db: &[CanonicalFill], req: &[CanonicalFill]) -> String {
    let db_ids: BTreeSet<&str> = db.iter().map(|f| f.trade_id.as_str()).collect();
    let req_ids: BTreeSet<&str> = req.iter().map(|f| f.trade_id.as_str()).collect();
    let missing: Vec<&str> = req_ids.difference(&db_ids).take(5).copied().collect();
    let extra: Vec<&str> = db_ids.difference(&req_ids).take(5).copied().collect();
    format!(
        "db_count={}, req_count={}, missing_in_db=[{}], extra_in_db=[{}]",
        db.len(),
        req.len(),
        missing.join(","),
        extra.join(",")
    )
}

/// 金额规范化：乘以 10^scale 后四舍五入（half away from zero），定点渲染。
pub fn quantize(value: f64, scale: u32, field: &str) -> Result<String, String> {
    if !value.is_finite() {
        return Err(format!("{field} 非有限: {value}"));
    }
    // DB 列宽上限远小于 1e12；超出即视为非法，避免 i128 溢出与精度失真。
    if value.abs() >= 1e12 {
        return Err(format!("{field} 超出可规范化范围: {value}"));
    }
    let factor = 10f64.powi(scale as i32);
    let scaled = (value * factor).round();
    let scaled = if scaled == 0.0 { 0.0 } else { scaled };
    Ok(render_scaled(scaled as i128, scale))
}

/// 规范化数据库 NUMERIC 文本。
pub fn quantize_text(text: &str, scale: u32, field: &str) -> Result<String, String> {
    let v: f64 = text
        .trim()
        .parse()
        .map_err(|e| format!("{field} 解析失败 ({text}): {e}"))?;
    quantize(v, scale, field)
}

fn render_scaled(v: i128, scale: u32) -> String {
    let negative = v < 0;
    let abs = v.unsigned_abs();
    let factor = 10u128.pow(scale);
    let int_part = abs / factor;
    let frac_part = abs % factor;
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    out.push_str(&int_part.to_string());
    if scale > 0 {
        out.push('.');
        out.push_str(&format!("{frac_part:0width$}", width = scale as usize));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fact(trade: &str, price: f64, size: f64, filled_at: u64) -> FillFact {
        FillFact {
            account_id: "acct".into(),
            trade_id: trade.into(),
            exchange_order_id: "ex-1".into(),
            client_order_id: Some("cli-1".into()),
            direction: Some("BUY_YES".into()),
            token_id: "tok".into(),
            side: "BUY".into(),
            limit_price: 0.5,
            filled_price: price,
            size,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at,
        }
    }

    #[test]
    fn quantize_rounds_half_away_from_zero() {
        assert_eq!(quantize(0.1234565, 6, "x").unwrap(), "0.123457");
        assert_eq!(quantize(-0.1234565, 6, "x").unwrap(), "-0.123457");
        assert_eq!(quantize(1.0, 6, "x").unwrap(), "1.000000");
        assert_eq!(quantize(-0.0, 6, "x").unwrap(), "0.000000");
        assert!(quantize(f64::NAN, 6, "x").is_err());
        assert!(quantize(f64::INFINITY, 6, "x").is_err());
    }

    #[test]
    fn quantize_uses_field_scale_for_outcome() {
        assert_eq!(quantize(1.0, OUTCOME_SCALE, "outcome").unwrap(), "1.0000");
        assert_eq!(
            quantize(0.12345, OUTCOME_SCALE, "outcome").unwrap(),
            "0.1235"
        );
        assert_eq!(quantize(0.5, OUTCOME_SCALE, "outcome").unwrap(), "0.5000");
    }

    #[test]
    fn quantize_text_matches_numeric_rendering() {
        assert_eq!(quantize_text("0.500000", 6, "p").unwrap(), "0.500000");
        assert_eq!(quantize_text("5", 6, "p").unwrap(), "5.000000");
        assert!(quantize_text("abc", 6, "p").is_err());
    }

    #[test]
    fn digest_is_order_independent() {
        let a = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
        let b = CanonicalFill::from_fact(&fact("tr-2", 0.3, 4.0, 100)).unwrap();
        let mut x = vec![a.clone(), b.clone()];
        let mut y = vec![b, a];
        assert_eq!(
            fill_set_digest(&mut x).unwrap(),
            fill_set_digest(&mut y).unwrap()
        );
    }

    #[test]
    fn digest_detects_each_identity_field() {
        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
        let mut base_vec = vec![base.clone()];
        let d0 = fill_set_digest(&mut base_vec).unwrap();

        let mut price = base.clone();
        price.filled_price = "0.200001".into();
        assert_ne!(fill_set_digest(&mut [price]).unwrap(), d0);

        let mut size = base.clone();
        size.size = "3.000001".into();
        assert_ne!(fill_set_digest(&mut [size]).unwrap(), d0);

        let mut ts = base.clone();
        ts.filled_at = 101;
        assert_ne!(fill_set_digest(&mut [ts]).unwrap(), d0);

        let mut direction = base.clone();
        direction.direction = None;
        assert_ne!(fill_set_digest(&mut [direction]).unwrap(), d0);

        let mut token = base;
        token.token_id = "tok-2".into();
        assert_ne!(fill_set_digest(&mut [token]).unwrap(), d0);
    }

    /// P0-01：字段内容包含分隔符时不得产生结构性碰撞。
    #[test]
    fn digest_is_delimiter_collision_resistant() {
        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
        let mut d0v = vec![base.clone()];
        let d0 = fill_set_digest(&mut d0v).unwrap();

        let mut a = base.clone();
        a.trade_id = "x|y".into();
        let mut b = base.clone();
        b.trade_id = "x".into();
        b.order_id = "y|ex-1".into();
        assert_ne!(fill_set_digest(&mut [a]).unwrap(), d0);
        assert_ne!(
            fill_set_digest(&mut [b]).unwrap(),
            fill_set_digest(&mut [base.clone()]).unwrap()
        );

        let mut semicolon = base;
        semicolon.trade_id = "x;y".into();
        assert_ne!(fill_set_digest(&mut [semicolon]).unwrap(), d0);
    }

    /// P0-01：NULL 与空串必须区分；fee_rate_bps 参与身份。
    #[test]
    fn digest_distinguishes_null_empty_and_fee_rate() {
        let base = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();

        let mut null_client = base.clone();
        null_client.client_order_id = None;
        let mut empty_client = base.clone();
        empty_client.client_order_id = Some(String::new());
        assert_ne!(
            fill_set_digest(&mut [null_client]).unwrap(),
            fill_set_digest(&mut [empty_client]).unwrap()
        );

        let mut no_rate = base.clone();
        no_rate.fee_rate_bps = None;
        let mut zero_rate = base.clone();
        zero_rate.fee_rate_bps = Some("0.0000".into());
        assert_ne!(
            fill_set_digest(&mut [no_rate]).unwrap(),
            fill_set_digest(&mut [zero_rate]).unwrap()
        );

        let mut other_rate = base;
        other_rate.fee_rate_bps = Some("10.0000".into());
        assert_ne!(
            fill_set_digest(&mut [other_rate]).unwrap(),
            fill_set_digest(&mut [CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap()])
                .unwrap()
        );
    }

    #[test]
    fn duplicate_trade_ids_are_rejected() {
        let a = CanonicalFill::from_fact(&fact("tr-1", 0.2, 3.0, 100)).unwrap();
        let b = CanonicalFill::from_fact(&fact("tr-1", 0.3, 3.0, 100)).unwrap();
        assert!(fill_set_digest(&mut [a, b]).is_err());
    }
}
