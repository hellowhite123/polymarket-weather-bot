//! DEC-0012 v4 / Round 09 T-11：settlement_id 派生（纯函数，无副作用）。
//!
//! **门禁状态**：设计阶段代码。migration 0006 与 settlements 写入路径仍受
//! DEC-0012 v4 签署门禁约束，本模块当前**无任何生产调用方**。
//!
//! 规则来源：`DECISIONS.md` DEC-0012 v4（修正 2/3/4/5）。
//! - `condition_id`：仅 ASCII、无前后/内部空白、至多一个 `0x`/`0X`、
//!   去前缀后恰 64 hex、小写归一。
//! - `winning_asset_id`：仅 ASCII 数字、原始 ≤128 字节、拒绝 `+/-/.`/科学计数、
//!   去前导零、全零拒绝、uint256 上界（78 位十进制字典序）。
//! - `settlement_id = "stl-" + sha256(u32be(len)‖field …)`，ver 固定 `"PMSET1"`。
//!
//! 所有非法输入一律返回 `Err`，**不产生 ID**（fail-closed）。

use crate::fast::fill_wal::sha256_hex;

/// 算法版本字符串（恰 6 字节 ASCII）。
pub const ALGO_VER_STR: &str = "PMSET1";
/// 与 `ALGO_VER_STR` 固定的数据库映射（`settlements.id_algo_version`）。
pub const ALGO_VER_INT: i32 = 1;
/// 去前导零后允许的最长十进制位数（uint256 上限为 78 位）。
const UINT256_MAX_DIGITS: usize = 78;
/// `2^256 - 1` 的十进制表示（与 DEC-0012 v4 逐字一致）。
pub const UINT256_MAX_DEC: &str =
    "115792089237316195423570985008687907853269984665640564039457584007913129639935";
/// `winning_asset_id` 原始输入上限（字节）。
const MAX_ASSET_INPUT_BYTES: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IdentityError {
    Empty(&'static str),
    NonAscii(&'static str),
    Whitespace(&'static str),
    BadLength {
        field: &'static str,
        expected: usize,
        actual: usize,
    },
    NonHex(&'static str),
    NonDigits(&'static str),
    ZeroValue(&'static str),
    TooLong {
        field: &'static str,
        max: usize,
        actual: usize,
    },
    OutOfRange(&'static str),
    /// 派生函数要求传入已规范化值（防止绕过校验直接派生）。
    NotNormalized(&'static str),
}

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty(field) => write!(f, "{field} 为空"),
            Self::NonAscii(field) => write!(f, "{field} 必须是 ASCII"),
            Self::Whitespace(field) => write!(f, "{field} 不得包含前后或内部空白"),
            Self::BadLength {
                field,
                expected,
                actual,
            } => write!(f, "{field} 长度必须为 {expected}，实际 {actual}"),
            Self::NonHex(field) => write!(f, "{field} 必须是 64 位十六进制"),
            Self::NonDigits(field) => write!(f, "{field} 只能是十进制数字"),
            Self::ZeroValue(field) => write!(f, "{field} 不得为 0"),
            Self::TooLong { field, max, actual } => {
                write!(f, "{field} 超过 {max} 字节（实际 {actual}）")
            }
            Self::OutOfRange(field) => write!(f, "{field} 超出 uint256 范围"),
            Self::NotNormalized(field) => write!(f, "{field} 未规范化，拒绝派生"),
        }
    }
}

impl std::error::Error for IdentityError {}

/// 规范化 `condition_id`（DEC-0012 v4 修正 4）。
pub fn normalize_condition_id(raw: &str) -> Result<String, IdentityError> {
    if raw.is_empty() {
        return Err(IdentityError::Empty("condition_id"));
    }
    if !raw.is_ascii() {
        return Err(IdentityError::NonAscii("condition_id"));
    }
    if raw.trim() != raw
        || raw
            .chars()
            .any(|c| c.is_ascii_whitespace() || c.is_ascii_control())
    {
        return Err(IdentityError::Whitespace("condition_id"));
    }

    let body = raw
        .strip_prefix("0x")
        .or_else(|| raw.strip_prefix("0X"))
        .unwrap_or(raw);
    if body.len() != 64 {
        return Err(IdentityError::BadLength {
            field: "condition_id",
            expected: 64,
            actual: body.len(),
        });
    }
    if !body.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(IdentityError::NonHex("condition_id"));
    }
    Ok(body.to_ascii_lowercase())
}

/// 规范化 `winning_asset_id`（DEC-0012 v4 修正 2/4）。
pub fn normalize_winning_asset_id(raw: &str) -> Result<String, IdentityError> {
    if raw.is_empty() {
        return Err(IdentityError::Empty("winning_asset_id"));
    }
    if !raw.is_ascii() {
        return Err(IdentityError::NonAscii("winning_asset_id"));
    }
    if raw.len() > MAX_ASSET_INPUT_BYTES {
        return Err(IdentityError::TooLong {
            field: "winning_asset_id",
            max: MAX_ASSET_INPUT_BYTES,
            actual: raw.len(),
        });
    }
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(IdentityError::NonDigits("winning_asset_id"));
    }

    let trimmed = raw.trim_start_matches('0');
    if trimmed.is_empty() {
        return Err(IdentityError::ZeroValue("winning_asset_id"));
    }
    if trimmed.len() > UINT256_MAX_DIGITS {
        return Err(IdentityError::OutOfRange("winning_asset_id"));
    }
    if trimmed.len() == UINT256_MAX_DIGITS && trimmed > UINT256_MAX_DEC {
        return Err(IdentityError::OutOfRange("winning_asset_id"));
    }
    Ok(trimmed.to_string())
}

/// 规范化载荷：`u32be(len)‖bytes` 依次拼接 ver / cid / wid（len = UTF-8 字节数）。
pub fn canonical_payload(ver: &str, cid: &str, wid: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + ver.len() + cid.len() + wid.len());
    for part in [ver, cid, wid] {
        out.extend_from_slice(&(part.len() as u32).to_be_bytes());
        out.extend_from_slice(part.as_bytes());
    }
    out
}

/// 派生 `settlement_id = "stl-" + hex(sha256(canonical_payload))`。
///
/// 入参必须是已规范化值；本函数再次校验，避免绕过 `normalize_*` 直接派生。
pub fn derive_settlement_id(cid_norm: &str, wid_norm: &str) -> Result<String, IdentityError> {
    if normalize_condition_id(cid_norm)? != cid_norm {
        return Err(IdentityError::NotNormalized("condition_id"));
    }
    if normalize_winning_asset_id(wid_norm)? != wid_norm {
        return Err(IdentityError::NotNormalized("winning_asset_id"));
    }
    let payload = canonical_payload(ALGO_VER_STR, cid_norm, wid_norm);
    Ok(format!("stl-{}", sha256_hex(&payload)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn algo_version_constants_are_fixed() {
        assert_eq!(ALGO_VER_STR, "PMSET1");
        assert_eq!(ALGO_VER_STR.len(), 6);
        assert!(ALGO_VER_STR.is_ascii());
        assert_eq!(ALGO_VER_INT, 1);
    }

    #[test]
    fn uint256_max_constant_is_78_digits_and_equals_2_pow_256_minus_1() {
        assert_eq!(UINT256_MAX_DEC.len(), 78);
        assert!(UINT256_MAX_DEC.bytes().all(|b| b.is_ascii_digit()));
        // 2^256-1 的已知十进制（逐字固定，防止常量被误改）
        assert_eq!(
            UINT256_MAX_DEC,
            "115792089237316195423570985008687907853269984665640564039457584007913129639935"
        );
    }

    #[test]
    fn condition_id_accepts_valid_forms_and_lowercases() {
        assert_eq!(normalize_condition_id(CID).unwrap(), CID);
        let upper = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
        assert_eq!(normalize_condition_id(upper).unwrap(), CID);
        assert_eq!(normalize_condition_id(&format!("0x{CID}")).unwrap(), CID);
        assert_eq!(normalize_condition_id(&format!("0X{CID}")).unwrap(), CID);
    }

    #[test]
    fn condition_id_rejects_invalid_forms() {
        assert!(matches!(
            normalize_condition_id(""),
            Err(IdentityError::Empty(_))
        ));
        // 63 / 65 hex
        assert!(normalize_condition_id(&"a".repeat(63)).is_err());
        assert!(normalize_condition_id(&"a".repeat(65)).is_err());
        // 非 hex
        assert!(normalize_condition_id(&"g".repeat(64)).is_err());
        // 前后/内部空白
        assert!(normalize_condition_id(&format!(" {CID}")).is_err());
        assert!(normalize_condition_id(&format!("{CID} ")).is_err());
        assert!(normalize_condition_id(&format!("{}{}", &CID[..32], &CID[32..])).is_ok());
        // Unicode（全角 a）
        assert!(normalize_condition_id(&"ａ".repeat(64)).is_err());
        // 双重前缀
        assert!(normalize_condition_id(&format!("0x0x{CID}")).is_err());
    }

    #[test]
    fn winning_asset_id_strips_leading_zeros() {
        assert_eq!(normalize_winning_asset_id("000123").unwrap(), "123");
        assert_eq!(normalize_winning_asset_id("123").unwrap(), "123");
        assert_eq!(
            normalize_winning_asset_id(&format!("000{UINT256_MAX_DEC}")).unwrap(),
            UINT256_MAX_DEC
        );
    }

    #[test]
    fn winning_asset_id_rejects_zero_and_non_digits() {
        for raw in ["0", "0000"] {
            assert!(
                matches!(
                    normalize_winning_asset_id(raw),
                    Err(IdentityError::ZeroValue(_))
                ),
                "{raw}"
            );
        }
        for raw in ["+1", "-1", "1.0", "1e5", " 1", "1 ", "12a", "１２３"] {
            assert!(normalize_winning_asset_id(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn winning_asset_id_uint256_boundary() {
        // 恰好等于 2^256-1 → 通过
        assert_eq!(
            normalize_winning_asset_id(UINT256_MAX_DEC).unwrap(),
            UINT256_MAX_DEC
        );

        // 78 位但比最大值大 1 → 拒绝
        let over = "115792089237316195423570985008687907853269984665640564039457584007913129639936";
        assert!(matches!(
            normalize_winning_asset_id(over),
            Err(IdentityError::OutOfRange(_))
        ));

        // 79 位 → 拒绝
        let too_long = format!("1{}", "0".repeat(78));
        assert!(matches!(
            normalize_winning_asset_id(&too_long),
            Err(IdentityError::OutOfRange(_))
        ));

        // 78 位较小值 → 通过
        let smaller = format!("1{}", "0".repeat(77));
        assert_eq!(normalize_winning_asset_id(&smaller).unwrap(), smaller);

        // 原始输入 >128 字节 → 拒绝
        let huge = "1".repeat(129);
        assert!(matches!(
            normalize_winning_asset_id(&huge),
            Err(IdentityError::TooLong { .. })
        ));
    }

    #[test]
    fn canonical_payload_is_length_prefixed() {
        let payload = canonical_payload("PMSET1", CID, "123");
        let expected = {
            let mut v = Vec::new();
            for part in ["PMSET1", CID, "123"] {
                v.extend_from_slice(&(part.len() as u32).to_be_bytes());
                v.extend_from_slice(part.as_bytes());
            }
            v
        };
        assert_eq!(payload, expected);
        // 防止拼接歧义：不同字段边界必须产生不同字节
        assert_ne!(
            canonical_payload("PMSET1", &format!("{CID}0"), "23"),
            canonical_payload("PMSET1", CID, "023")
        );
    }

    #[test]
    fn derive_is_deterministic_and_matches_known_vector() {
        let sid = derive_settlement_id(CID, "123").unwrap();
        assert_eq!(
            sid,
            "stl-ae798c335de962ec17fd0746428a46f51eacafd9709ee5070a49b986723eb6d4"
        );
        assert_eq!(sid.len(), 4 + 64);
        assert!(sid.starts_with("stl-"));
        assert_eq!(sid, derive_settlement_id(CID, "123").unwrap());

        // 不同 condition / winner → 不同 ID
        assert_ne!(sid, derive_settlement_id(CID, "124").unwrap());
        let cid2 = "b".repeat(64);
        assert_ne!(sid, derive_settlement_id(&cid2, "123").unwrap());
    }

    #[test]
    fn derive_rejects_unnormalized_inputs() {
        // 大写 condition_id 未规范化
        assert!(derive_settlement_id(&"A".repeat(64), "123").is_err());
        // 带 0x 前缀未去
        assert!(derive_settlement_id(&format!("0x{CID}"), "123").is_err());
        // winner 带前导零未去
        assert!(derive_settlement_id(CID, "0123").is_err());
        // 空 winner
        assert!(derive_settlement_id(CID, "").is_err());
    }
}
