//! NEX-002：启动前 allowance 双通道预检（fail-closed）
//!
//! 只读核验：
//! 1. 链上 `eth_call`：pUSD `allowance(owner, spender)` 对三个 spender 均为 `uint256::MAX`；
//!    PositionManager `isApprovedForAll(owner, ExchangeV3)` 为 `true`。
//! 2. CLOB `GET /balance-allowance`：`COLLATERAL` 缓存三个 spender 均为 MAX 且与链上一致；
//!    `CONDITIONAL-V2` 每个 token 必须存在 ExchangeV3 缓存项；阈值语义未证实前
//!    [`ConditionalCachePolicy::Unverified`] 始终 fail-closed。
//!
//! 本模块不发送任何链上写交易、不调用 `/balance-allowance/update`，仅生成人工修复指引文本。
//! L2 签名严格 path-only：query 只放 URL，绝不拼进 `request_path`。

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use ethers::signers::{LocalWallet, Signer};
use ethers::types::U256;
use reqwest::Client;
use serde_json::Value;

use crate::clob::auth::{create_l2_headers, L2HeaderArgs};
use crate::clob::constants::{
    CTF_EXCHANGE_V2_ADDRESS, EXCHANGE_V3_ADDRESS, NEG_RISK_EXCHANGE_V2_ADDRESS,
    POSITION_MANAGER_ADDRESS, PUSD_ADDRESS,
};
use crate::clob::endpoints::{GET_BALANCE_ALLOWANCE, UPDATE_BALANCE_ALLOWANCE};
use crate::fast::trading_gate::TradingGate;
use crate::types::clob_types::ApiKeyCreds;

/// ERC20 `allowance(address,address)` selector
pub const ERC20_ALLOWANCE_SELECTOR: &str = "0xdd62ed3e";
/// ERC1155 `isApprovedForAll(address,address)` selector
pub const ERC1155_IS_APPROVED_FOR_ALL_SELECTOR: &str = "0xe985e9c5";

/// 三个 pUSD spender（严格按 PLAN / NEX-002 范围；不含 Neg Risk Adapter / 旧 CTF 市场）
const PUSD_SPENDERS: [(&str, &str); 3] = [
    ("Standard CTF Exchange V2", CTF_EXCHANGE_V2_ADDRESS),
    ("NegRisk Exchange V2", NEG_RISK_EXCHANGE_V2_ADDRESS),
    ("ExchangeV3", EXCHANGE_V3_ADDRESS),
];

/// CONDITIONAL-V2 缓存阈值策略。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConditionalCachePolicy {
    /// 默认 / Production：官方未明确 CONDITIONAL-V2 缓存阈值语义，必须 fail-closed。
    Unverified,
    /// 仅用于单元 / 集成测试或未来证据确认后的显式策略。
    RequireAtLeast(U256),
}

impl Default for ConditionalCachePolicy {
    fn default() -> Self {
        Self::Unverified
    }
}

/// 预检配置（由 server 从当前作用域与 env 构造）。
#[derive(Debug, Clone)]
pub struct AllowancePreflightConfig {
    pub chain_id: u64,
    pub clob_host: String,
    pub signature_type: u8,
    pub funder_address: Option<String>,
    pub wallet_address: String,
    pub polygon_rpc_url: Option<String>,
    pub token_ids_raw: Option<String>,
    pub conditional_policy: ConditionalCachePolicy,
}

/// 预检错误：任何 blocker 即 `Err`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowancePreflightError {
    pub blockers: Vec<String>,
    pub guidance: String,
}

impl AllowancePreflightError {
    pub fn blockers(&self) -> &[String] {
        &self.blockers
    }

    pub fn guidance(&self) -> &str {
        &self.guidance
    }
}

impl fmt::Display for AllowancePreflightError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "allowance preflight 失败（{} 个 blocker）: {}",
            self.blockers.len(),
            self.blockers.join(" | ")
        )?;
        if !self.guidance.is_empty() {
            write!(f, "\n{}", self.guidance)?;
        }
        Ok(())
    }
}

impl std::error::Error for AllowancePreflightError {}

/// 预检通过报告。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AllowancePreflightReport {
    pub owner: String,
    pub signature_type: u8,
    pub spenders_checked: usize,
    pub token_ids_checked: usize,
    pub position_manager_approved: bool,
    pub collateral_cache_verified: bool,
}

/// 严格解析 ASCII 十进制 uint256（拒绝空串、符号、0x、非数字、溢出）。
pub fn parse_decimal_u256(raw: &str) -> Result<U256, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("十进制 uint256 为空".to_string());
    }
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!(
            "十进制 uint256 非法 {raw:?}: 仅允许 ASCII 数字（拒绝 0x/符号/非数字）"
        ));
    }
    let mut value = U256::zero();
    let ten = U256::from(10u64);
    for b in s.bytes() {
        let digit = U256::from((b - b'0') as u64);
        value = value
            .checked_mul(ten)
            .ok_or_else(|| format!("十进制 uint256 溢出: {raw:?}"))?;
        value = value
            .checked_add(digit)
            .ok_or_else(|| format!("十进制 uint256 溢出: {raw:?}"))?;
    }
    Ok(value)
}

/// 解析 `NEX_PREFLIGHT_TOKEN_IDS`：逗号分隔、逐项 trim、每项 ASCII 十进制 uint256；
/// 拒绝空串/空项/重复/0x/非数字/溢出；返回按解析值去重后的 uint256 列表。
pub fn parse_token_ids(raw: &str) -> Result<Vec<U256>, String> {
    if raw.trim().is_empty() {
        return Err("NEX_PREFLIGHT_TOKEN_IDS 为空".to_string());
    }
    let mut out = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for (idx, item) in raw.split(',').enumerate() {
        let item = item.trim();
        if item.is_empty() {
            return Err(format!("NEX_PREFLIGHT_TOKEN_IDS 第 {} 项为空", idx + 1));
        }
        let value = parse_decimal_u256(item)
            .map_err(|e| format!("NEX_PREFLIGHT_TOKEN_IDS 第 {} 项非法: {e}", idx + 1))?;
        let canonical = value.to_string();
        if !seen.insert(canonical.clone()) {
            return Err(format!("NEX_PREFLIGHT_TOKEN_IDS 存在重复项: {canonical}"));
        }
        out.push(value);
    }
    Ok(out)
}

fn parse_address_20(raw: &str, label: &str) -> Result<[u8; 20], String> {
    let trimmed = raw.trim();
    let hex_part = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    if hex_part.len() != 40 || !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "{label} 地址非法 {raw:?}: 期望 40 位 hex（可带 0x 前缀）"
        ));
    }
    let bytes = hex::decode(hex_part).map_err(|e| format!("{label} 地址解码失败: {e}"))?;
    let mut out = [0u8; 20];
    out.copy_from_slice(&bytes);
    Ok(out)
}

/// 地址规范化：`0x` + 40 位小写 hex。
pub fn normalize_address(raw: &str) -> Result<String, String> {
    let bytes = parse_address_20(raw, "address")?;
    Ok(format!("0x{}", hex::encode(bytes)))
}

fn encode_address_pair_call(selector: &str, first: &[u8; 20], second: &[u8; 20]) -> String {
    let selector_hex = selector.strip_prefix("0x").expect("selector 常量带 0x 前缀");
    let selector_bytes = hex::decode(selector_hex).expect("selector 常量合法 hex");
    let mut data = Vec::with_capacity(4 + 32 + 32);
    data.extend_from_slice(&selector_bytes);
    let mut first_word = [0u8; 32];
    first_word[12..].copy_from_slice(first);
    data.extend_from_slice(&first_word);
    let mut second_word = [0u8; 32];
    second_word[12..].copy_from_slice(second);
    data.extend_from_slice(&second_word);
    format!("0x{}", hex::encode(data))
}

/// 编码 ERC20 `allowance(owner, spender)` calldata。
pub fn encode_erc20_allowance_call(owner: &[u8; 20], spender: &[u8; 20]) -> String {
    encode_address_pair_call(ERC20_ALLOWANCE_SELECTOR, owner, spender)
}

/// 编码 ERC1155 `isApprovedForAll(owner, operator)` calldata。
pub fn encode_erc1155_is_approved_for_all_call(owner: &[u8; 20], operator: &[u8; 20]) -> String {
    encode_address_pair_call(ERC1155_IS_APPROVED_FOR_ALL_SELECTOR, owner, operator)
}

/// 解码严格 32 字节 ABI uint256 返回值（必须 `0x` + 64 位 hex）。
pub fn decode_abi_uint256_word(raw: &str) -> Result<U256, String> {
    let trimmed = raw.trim();
    let hex_part = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .ok_or_else(|| format!("ABI 返回值缺少 0x 前缀: {raw:?}"))?;
    if hex_part.len() != 64 {
        return Err(format!(
            "ABI uint256 返回值长度非法: 期望 32 bytes（64 hex chars），实际 {} chars: {raw:?}",
            hex_part.len()
        ));
    }
    if !hex_part.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("ABI 返回值含非法 hex: {raw:?}"));
    }
    let bytes = hex::decode(hex_part).map_err(|e| format!("ABI 返回值 hex 解码失败: {e}"))?;
    Ok(U256::from_big_endian(&bytes))
}

/// 解码严格 ABI bool（仅接受规范 0/1）。
pub fn decode_abi_bool_word(raw: &str) -> Result<bool, String> {
    let value = decode_abi_uint256_word(raw)?;
    if value == U256::zero() {
        Ok(false)
    } else if value == U256::from(1u64) {
        Ok(true)
    } else {
        Err(format!(
            "ABI bool 返回值非法（仅接受 0/1）: 观察值={value}, raw={raw:?}"
        ))
    }
}

/// 校验 ERC20 allowance 返回值必须为 `uint256::MAX`；错误包含 spender / 观察值 / 期望值。
pub fn validate_erc20_allowance_word(
    spender_label: &str,
    spender_addr: &str,
    raw: &str,
) -> Result<U256, String> {
    let observed = decode_abi_uint256_word(raw).map_err(|e| {
        format!(
            "ERC20 allowance 返回值解析失败: spender={spender_label} ({spender_addr}): {e}"
        )
    })?;
    if observed != U256::MAX {
        return Err(format!(
            "ERC20 allowance 不足: spender={spender_label} ({spender_addr}) 观察值={observed} 期望值={}",
            U256::MAX
        ));
    }
    Ok(observed)
}

/// 校验 ERC1155 `isApprovedForAll` 返回值必须为 true。
pub fn validate_erc1155_approval_word(raw: &str) -> Result<bool, String> {
    let approved = decode_abi_bool_word(raw)?;
    if !approved {
        return Err("ERC1155 isApprovedForAll 观察值=false 期望值=true".to_string());
    }
    Ok(true)
}

/// 生成人工修复指引文本（只读文本；引擎不执行任何写操作/缓存刷新）。
pub fn build_manual_remediation_guidance(
    owner: &str,
    signature_type: u8,
    token_ids: &[String],
) -> String {
    let token_hint = if token_ids.is_empty() {
        "（当前未提供合法 NEX_PREFLIGHT_TOKEN_IDS）".to_string()
    } else {
        token_ids.join(",")
    };
    format!(
        "人工修复指引（引擎不发送任何链上授权/交易，也不调用 update 端点）：\n\
1) 核对 owner={owner}（signature_type={signature_type}；当前仅支持 EOA=0 / WALLET_ADDRESS）。\n\
2) 由人工通过独立运维脚本或钱包执行链上授权（本进程只读）：\n\
   - pUSD {PUSD_ADDRESS} 对 Standard CTF Exchange V2 {CTF_EXCHANGE_V2_ADDRESS} 的 ERC20 allowance 设为 uint256::MAX；\n\
   - pUSD {PUSD_ADDRESS} 对 NegRisk Exchange V2 {NEG_RISK_EXCHANGE_V2_ADDRESS} 的 ERC20 allowance 设为 uint256::MAX；\n\
   - pUSD {PUSD_ADDRESS} 对 ExchangeV3 {EXCHANGE_V3_ADDRESS} 的 ERC20 allowance 设为 uint256::MAX；\n\
   - PositionManager {POSITION_MANAGER_ADDRESS} 对 ExchangeV3 {EXCHANGE_V3_ADDRESS} 的 ERC1155 集合授权设为 true。\n\
3) 授权确认后，由人工独立刷新 CLOB 缓存：GET {UPDATE_BALANCE_ALLOWANCE}?asset_type=COLLATERAL&signature_type={signature_type}；\n\
   V2 position 另按 asset_type=CONDITIONAL-V2&token_id=<decimal>&signature_type={signature_type} 人工刷新（token_ids={token_hint}）。\n\
4) 重启服务重新执行 allowance 预检。"
    )
}

/// 校验 CONDITIONAL-V2 单个 token 的缓存授权（缺失 key 直接失败；Unverified 始终失败）。
fn validate_conditional_allowance(
    policy: &ConditionalCachePolicy,
    token_id: &str,
    allowances: &HashMap<String, U256>,
) -> Result<(), String> {
    let exchange_key = normalize_address(EXCHANGE_V3_ADDRESS).expect("静态 ExchangeV3 地址合法");
    let Some(value) = allowances.get(&exchange_key) else {
        return Err(format!(
            "CONDITIONAL-V2 响应缺少 ExchangeV3 allowance key: token_id={token_id} spender=ExchangeV3 ({EXCHANGE_V3_ADDRESS})"
        ));
    };
    match policy {
        ConditionalCachePolicy::Unverified => Err(format!(
            "CONDITIONAL-V2 缓存阈值语义未证实（Unverified）: token_id={token_id} spender=ExchangeV3 ({EXCHANGE_V3_ADDRESS}) 观察值={value}；不猜测 max/1/0 阈值，fail-closed"
        )),
        ConditionalCachePolicy::RequireAtLeast(min) => {
            if *value >= *min {
                Ok(())
            } else {
                Err(format!(
                    "CONDITIONAL-V2 缓存 allowance 不足: token_id={token_id} spender=ExchangeV3 ({EXCHANGE_V3_ADDRESS}) 观察值={value} 期望值>={min}"
                ))
            }
        }
    }
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 构建 `/balance-allowance` 的 L2 头：**path-only**（query 只在 URL，不进入 request_path）。
fn build_balance_allowance_l2_headers(
    wallet: &LocalWallet,
    creds: &ApiKeyCreds,
    timestamp: u64,
) -> Result<HashMap<String, String>, String> {
    let args = L2HeaderArgs {
        method: "GET".to_string(),
        request_path: GET_BALANCE_ALLOWANCE.to_string(),
        body: None,
    };
    create_l2_headers(wallet, creds, &args, timestamp)
        .map_err(|e| format!("L2 签名失败（path-only {GET_BALANCE_ALLOWANCE}）: {e}"))
}

fn sanitized_reqwest_error(e: reqwest::Error) -> String {
    // 禁止携带 RPC/CLOB URL（可能含 path/query/API key）；只保留不含 URL 的错误描述。
    e.without_url().to_string()
}

fn truncate_for_error(text: &str, max_chars: usize) -> String {
    let mut out: String = text.chars().take(max_chars).collect();
    if text.chars().count() > max_chars {
        out.push_str("…");
    }
    out
}

async fn eth_call(
    http: &Client,
    rpc_url: &str,
    to: &str,
    data: &str,
) -> Result<String, String> {
    let body = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "eth_call",
        "params": [{"to": to, "data": data}, "latest"]
    });
    let resp = http
        .post(rpc_url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("eth_call 请求失败 (to={to}): {}", sanitized_reqwest_error(e)))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        format!(
            "eth_call 响应读取失败 (to={to}, status={}): {}",
            status.as_u16(),
            sanitized_reqwest_error(e)
        )
    })?;
    if !status.is_success() {
        return Err(format!(
            "eth_call HTTP {} (to={to}): {}",
            status.as_u16(),
            truncate_for_error(&text, 200)
        ));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "eth_call JSON 解析失败 (to={to}): {e}; body={}",
            truncate_for_error(&text, 200)
        )
    })?;
    let jsonrpc = value.get("jsonrpc").and_then(Value::as_str);
    if jsonrpc != Some("2.0") {
        return Err(format!(
            "eth_call 响应 jsonrpc 非法 (to={to}): 期望 \"2.0\"，实际 {:?}",
            value.get("jsonrpc")
        ));
    }
    let id = value.get("id").and_then(Value::as_u64);
    if id != Some(1) {
        return Err(format!(
            "eth_call 响应 id 非法 (to={to}): 期望数值 1，实际 {:?}",
            value.get("id")
        ));
    }
    if let Some(err) = value.get("error") {
        if !err.is_null() {
            return Err(format!("eth_call RPC error (to={to}): {err}"));
        }
    }
    value
        .get("result")
        .and_then(|v| v.as_str())
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "eth_call 响应缺少 result 字符串 (to={to}): {}",
                truncate_for_error(&text, 200)
            )
        })
}

struct BalanceAllowanceResponse {
    #[allow(dead_code)]
    balance: U256,
    allowances: HashMap<String, U256>,
}

fn parse_balance_allowance_response(value: &Value) -> Result<BalanceAllowanceResponse, String> {
    let obj = value
        .as_object()
        .ok_or_else(|| "CLOB 响应不是 JSON object".to_string())?;
    let balance_raw = obj
        .get("balance")
        .and_then(|v| v.as_str())
        .ok_or_else(|| "CLOB 响应缺少字符串字段 balance".to_string())?;
    let balance = parse_decimal_u256(balance_raw)
        .map_err(|e| format!("CLOB 响应 balance 非法: {e}"))?;
    let allowances_obj = obj
        .get("allowances")
        .and_then(|v| v.as_object())
        .ok_or_else(|| "CLOB 响应缺少 object 字段 allowances".to_string())?;
    let mut allowances = HashMap::new();
    for (key, val) in allowances_obj {
        let key_norm = normalize_address(key)
            .map_err(|e| format!("CLOB allowances key 非法 {key:?}: {e}"))?;
        let val_raw = val
            .as_str()
            .ok_or_else(|| format!("CLOB allowances[{key}] 不是字符串"))?;
        let parsed = parse_decimal_u256(val_raw)
            .map_err(|e| format!("CLOB allowances[{key}] 非法: {e}"))?;
        if allowances.contains_key(&key_norm) {
            return Err(format!(
                "CLOB allowances 存在规范化后重复的 spender key: {key_norm}（原始 key={key:?}）"
            ));
        }
        allowances.insert(key_norm, parsed);
    }
    Ok(BalanceAllowanceResponse {
        balance,
        allowances,
    })
}

async fn fetch_balance_allowance(
    http: &Client,
    url: &str,
    wallet: &LocalWallet,
    api_creds: &ApiKeyCreds,
) -> Result<BalanceAllowanceResponse, String> {
    let timestamp = now_secs();
    let headers = build_balance_allowance_l2_headers(wallet, api_creds, timestamp)?;
    let mut req = http.get(url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("CLOB GET {GET_BALANCE_ALLOWANCE} 请求失败: {}", sanitized_reqwest_error(e)))?;
    let status = resp.status();
    let text = resp.text().await.map_err(|e| {
        format!(
            "CLOB GET {GET_BALANCE_ALLOWANCE} 响应读取失败 (status={}): {}",
            status.as_u16(),
            sanitized_reqwest_error(e)
        )
    })?;
    if !status.is_success() {
        return Err(format!(
            "CLOB GET {GET_BALANCE_ALLOWANCE} HTTP {}: {}",
            status.as_u16(),
            truncate_for_error(&text, 200)
        ));
    }
    let value: Value = serde_json::from_str(&text).map_err(|e| {
        format!(
            "CLOB GET {GET_BALANCE_ALLOWANCE} JSON 解析失败: {e}; body={}",
            truncate_for_error(&text, 200)
        )
    })?;
    parse_balance_allowance_response(&value)
}

/// 执行 allowance 双通道预检；任何 blocker → `Err`。
pub async fn run_allowance_preflight(
    cfg: &AllowancePreflightConfig,
    wallet: &LocalWallet,
    api_creds: &ApiKeyCreds,
    http: &Client,
) -> Result<AllowancePreflightReport, AllowancePreflightError> {
    let owner_raw = cfg
        .funder_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(cfg.wallet_address.trim());
    let raw_token_list: Vec<String> = cfg
        .token_ids_raw
        .as_deref()
        .map(|raw| {
            raw.split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    let mut blockers: Vec<String> = Vec::new();

    if cfg.chain_id != 137 {
        blockers.push(format!(
            "仅支持 chain_id=137 (Polygon)，当前 chain_id={}",
            cfg.chain_id
        ));
    }
    if cfg.clob_host.trim().is_empty() {
        blockers.push("clob_host 为空，无法查询 CLOB 缓存".to_string());
    }
    if cfg.signature_type != 0 {
        blockers.push(format!(
            "不支持的 signature_type={}：当前预检仅支持 0 (EOA)；POLY_PROXY/POLY_GNOSIS_SAFE/Deposit Wallet 未支持，fail-closed",
            cfg.signature_type
        ));
    }

    let wallet_norm = match normalize_address(&cfg.wallet_address) {
        Ok(addr) => Some(addr),
        Err(e) => {
            blockers.push(format!("wallet_address 非法: {e}"));
            None
        }
    };
    let funder_trimmed = cfg
        .funder_address
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let owner_norm = match funder_trimmed {
        Some(funder) => match normalize_address(funder) {
            Ok(addr) => Some(addr),
            Err(e) => {
                blockers.push(format!("funder_address 非法: {e}"));
                None
            }
        },
        None => wallet_norm.clone(),
    };
    if let (Some(wallet_addr), Some(funder)) = (&wallet_norm, funder_trimmed) {
        if let Ok(funder_addr) = normalize_address(funder) {
            if *wallet_addr != funder_addr {
                blockers.push(format!(
                    "funder_address 与 wallet_address 不一致（signature_type=0/EOA）：funder={funder_addr}, wallet={wallet_addr}；proxy/deposit wallet 未支持，fail-closed"
                ));
            }
        }
    }
    if owner_norm.is_none() {
        blockers.push("owner 地址无法解析（funder_address/wallet_address 均无效）".to_string());
    }

    // 当前仅支持 EOA：signer（钱包实际地址）必须同时等于配置 wallet_address 与 owner；
    // 任何不一致均在发起网络请求前 fail-closed。
    let signer_norm = normalize_address(&format!("{:?}", wallet.address()))
        .expect("本地钱包地址由 ethers 生成，必然合法");
    if let Some(wallet_addr) = &wallet_norm {
        if *wallet_addr != signer_norm {
            blockers.push(format!(
                "signer 地址与 wallet_address 不一致（仅支持 EOA 且 signer==wallet_address==owner）：signer={signer_norm}, wallet_address={wallet_addr}；fail-closed"
            ));
        }
    }
    if let Some(owner_addr) = &owner_norm {
        if *owner_addr != signer_norm {
            blockers.push(format!(
                "signer 地址与 owner 不一致（仅支持 EOA 且 signer==wallet_address==owner）：signer={signer_norm}, owner={owner_addr}；fail-closed"
            ));
        }
    }

    let rpc_url = cfg
        .polygon_rpc_url
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    if rpc_url.is_none() {
        blockers.push(
            "POLYGON_RPC_URL 必须显式配置且非空（production 禁止静默回退默认公共 RPC）"
                .to_string(),
        );
    }

    let token_ids = match cfg.token_ids_raw.as_deref() {
        None => {
            blockers.push("NEX_PREFLIGHT_TOKEN_IDS 必须显式配置且非空".to_string());
            Vec::new()
        }
        Some(raw) => match parse_token_ids(raw) {
            Ok(ids) => ids,
            Err(e) => {
                blockers.push(format!("NEX_PREFLIGHT_TOKEN_IDS 非法: {e}"));
                Vec::new()
            }
        },
    };
    let token_strings: Vec<String> = if token_ids.is_empty() {
        raw_token_list
    } else {
        token_ids.iter().map(|id| id.to_string()).collect()
    };
    let guidance =
        build_manual_remediation_guidance(owner_raw, cfg.signature_type, &token_strings);

    if !blockers.is_empty() {
        return Err(AllowancePreflightError {
            blockers,
            guidance,
        });
    }

    let owner = owner_norm.expect("validated owner");
    let owner_20 = parse_address_20(&owner, "owner").map_err(|e| AllowancePreflightError {
        blockers: vec![e],
        guidance: guidance.clone(),
    })?;
    let rpc_url = rpc_url.expect("validated rpc url");

    // ---- 通道 1：链上只读 eth_call ----
    let mut onchain_allowances: HashMap<String, U256> = HashMap::new();
    for (label, spender_addr) in PUSD_SPENDERS {
        let spender_20 = match parse_address_20(spender_addr, "spender") {
            Ok(addr) => addr,
            Err(e) => {
                blockers.push(format!("静态 spender 地址解析失败 spender={label}: {e}"));
                continue;
            }
        };
        let data = encode_erc20_allowance_call(&owner_20, &spender_20);
        match eth_call(http, &rpc_url, PUSD_ADDRESS, &data).await {
            Ok(raw) => match validate_erc20_allowance_word(label, spender_addr, &raw) {
                Ok(value) => {
                    if let Ok(key) = normalize_address(spender_addr) {
                        onchain_allowances.insert(key, value);
                    }
                }
                Err(e) => blockers.push(format!("链上 ERC20 allowance 检查失败: {e}")),
            },
            Err(e) => blockers.push(format!(
                "链上 ERC20 allowance RPC 调用失败: spender={label} ({spender_addr}): {e}"
            )),
        }
    }

    let exchange_20 = parse_address_20(EXCHANGE_V3_ADDRESS, "ExchangeV3")
        .expect("静态 ExchangeV3 地址合法");
    let position_manager_approved = {
        let data = encode_erc1155_is_approved_for_all_call(&owner_20, &exchange_20);
        match eth_call(http, &rpc_url, POSITION_MANAGER_ADDRESS, &data).await {
            Ok(raw) => match validate_erc1155_approval_word(&raw) {
                Ok(approved) => approved,
                Err(e) => {
                    blockers.push(format!(
                        "链上 ERC1155 isApprovedForAll 检查失败: owner={owner} PositionManager={POSITION_MANAGER_ADDRESS} operator=ExchangeV3 {EXCHANGE_V3_ADDRESS}: {e}"
                    ));
                    false
                }
            },
            Err(e) => {
                blockers.push(format!(
                    "链上 ERC1155 isApprovedForAll RPC 调用失败: owner={owner} PositionManager={POSITION_MANAGER_ADDRESS} operator=ExchangeV3 {EXCHANGE_V3_ADDRESS}: {e}"
                ));
                false
            }
        }
    };

    // ---- 通道 2：CLOB 只读缓存（GET /balance-allowance；L2 path-only） ----
    let clob_base = cfg.clob_host.trim_end_matches('/');
    let collateral_url = format!(
        "{}{}?asset_type=COLLATERAL&signature_type={}",
        clob_base, GET_BALANCE_ALLOWANCE, cfg.signature_type
    );
    let mut collateral_cache_verified = false;
    match fetch_balance_allowance(http, &collateral_url, wallet, api_creds).await {
        Ok(resp) => {
            let mut local_blockers = Vec::new();
            for (label, spender_addr) in PUSD_SPENDERS {
                let key = normalize_address(spender_addr).expect("静态 spender 地址合法");
                match resp.allowances.get(&key) {
                    Some(cached) => {
                        if *cached != U256::MAX {
                            local_blockers.push(format!(
                                "CLOB collateral 缓存 allowance 不足: spender={label} ({spender_addr}) 观察值={cached} 期望值={}",
                                U256::MAX
                            ));
                        }
                        if let Some(chain_value) = onchain_allowances.get(&key) {
                            if chain_value != cached {
                                local_blockers.push(format!(
                                    "CLOB collateral 缓存与链上不一致: spender={label} ({spender_addr}) 链上={chain_value} 缓存={cached}"
                                ));
                            }
                        }
                    }
                    None => local_blockers.push(format!(
                        "CLOB collateral 响应缺少 spender key: spender={label} ({spender_addr}) 期望 key={key}"
                    )),
                }
            }
            if local_blockers.is_empty() && onchain_allowances.len() == PUSD_SPENDERS.len() {
                collateral_cache_verified = true;
            } else {
                blockers.extend(local_blockers);
            }
        }
        Err(e) => blockers.push(format!("CLOB collateral 查询失败: {e}")),
    }

    let mut token_ids_checked = 0usize;
    for token in &token_ids {
        let token_id = token.to_string();
        let url = format!(
            "{}{}?asset_type=CONDITIONAL-V2&token_id={}&signature_type={}",
            clob_base, GET_BALANCE_ALLOWANCE, token_id, cfg.signature_type
        );
        match fetch_balance_allowance(http, &url, wallet, api_creds).await {
            Ok(resp) => {
                token_ids_checked += 1;
                if let Err(e) = validate_conditional_allowance(
                    &cfg.conditional_policy,
                    &token_id,
                    &resp.allowances,
                ) {
                    blockers.push(e);
                }
            }
            Err(e) => blockers.push(format!(
                "CLOB CONDITIONAL-V2 查询失败 token_id={token_id}: {e}"
            )),
        }
    }

    if !blockers.is_empty() {
        return Err(AllowancePreflightError {
            blockers,
            guidance,
        });
    }

    Ok(AllowancePreflightReport {
        owner,
        signature_type: cfg.signature_type,
        spenders_checked: PUSD_SPENDERS.len(),
        token_ids_checked,
        position_manager_approved,
        collateral_cache_verified,
    })
}

/// 执行预检；任一 blocker 时调用 `trading_gate.halt("allowance_preflight: ...")` 并返回 `Err`。
pub async fn enforce_allowance_preflight(
    cfg: &AllowancePreflightConfig,
    wallet: &LocalWallet,
    api_creds: &ApiKeyCreds,
    http: &Client,
    trading_gate: &TradingGate,
) -> Result<AllowancePreflightReport, AllowancePreflightError> {
    match run_allowance_preflight(cfg, wallet, api_creds, http).await {
        Ok(report) => Ok(report),
        Err(err) => {
            trading_gate.halt(format!("allowance_preflight: {err}"));
            Err(err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clob::signing::build_poly_hmac_signature;
    use ethers::signers::Signer;

    const TEST_PK: &str = "0xbd8024c85d743569c738586185ca743b40af25c0144f8bf1cc7c719bd987a56b";
    const TEST_SECRET: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";

    fn test_wallet() -> LocalWallet {
        TEST_PK.parse().expect("测试私钥解析失败")
    }

    fn test_creds() -> ApiKeyCreds {
        ApiKeyCreds {
            key: "test-key".to_string(),
            secret: TEST_SECRET.to_string(),
            passphrase: "test-pass".to_string(),
        }
    }

    fn max_word() -> String {
        format!("0x{}", "f".repeat(64))
    }

    fn word_u64(n: u64) -> String {
        format!("0x{n:064x}")
    }

    #[test]
    fn test_parse_token_ids_accepts_trimmed_decimal_and_max() {
        let max = U256::MAX.to_string();
        let ids = parse_token_ids(&format!(" 1 , 42, {} ", max)).unwrap();
        assert_eq!(
            ids,
            vec![U256::from(1u64), U256::from(42u64), U256::MAX]
        );
        assert_eq!(parse_token_ids("0").unwrap(), vec![U256::zero()]);
        assert_eq!(
            parse_decimal_u256(&format!("  {}  ", U256::MAX)).unwrap(),
            U256::MAX
        );
    }

    #[test]
    fn test_parse_token_ids_rejects_empty_empty_item_duplicate_0x_nondigit_overflow() {
        let overflow = "115792089237316195423570985008687907853269984665640564039457584007913129639936";
        for bad in [
            "",
            "   ",
            "1,,2",
            ",1",
            "1,",
            "1,1",
            "01,1",
            "0x10",
            "0X10",
            "abc",
            "-1",
            "+1",
            "1 2",
            "1.5",
            overflow,
        ] {
            assert!(
                parse_token_ids(bad).is_err(),
                "非法 token_ids 应被拒绝: {bad:?}"
            );
        }
    }

    #[test]
    fn test_selector_and_abi_encoding_shape() {
        let owner =
            parse_address_20("0x00000000000000000000000000000000000000aa", "owner").unwrap();
        let spender = parse_address_20(CTF_EXCHANGE_V2_ADDRESS, "spender").unwrap();
        assert_eq!(ERC20_ALLOWANCE_SELECTOR, "0xdd62ed3e");
        assert_eq!(ERC1155_IS_APPROVED_FOR_ALL_SELECTOR, "0xe985e9c5");

        let data = encode_erc20_allowance_call(&owner, &spender);
        assert!(data.starts_with(ERC20_ALLOWANCE_SELECTOR));
        let bytes = hex::decode(&data[2..]).unwrap();
        assert_eq!(bytes.len(), 4 + 32 + 32);
        assert_eq!(&bytes[4..16], &[0u8; 12]);
        assert_eq!(&bytes[16..36], &owner);
        assert_eq!(&bytes[36..48], &[0u8; 12]);
        assert_eq!(&bytes[48..68], &spender);

        let data_1155 = encode_erc1155_is_approved_for_all_call(&owner, &spender);
        assert!(data_1155.starts_with(ERC1155_IS_APPROVED_FOR_ALL_SELECTOR));
        let bytes_1155 = hex::decode(&data_1155[2..]).unwrap();
        assert_eq!(bytes_1155.len(), 4 + 32 + 32);
        assert_eq!(&bytes_1155[16..36], &owner);
        assert_eq!(&bytes_1155[48..68], &spender);
    }

    #[test]
    fn test_decode_abi_uint256_strict_lengths_and_hex() {
        assert_eq!(decode_abi_uint256_word(&max_word()).unwrap(), U256::MAX);
        assert_eq!(
            decode_abi_uint256_word(&word_u64(0)).unwrap(),
            U256::zero()
        );
        // 短返回 / 超长 / 非法 hex / 缺少 0x 前缀均 fail-closed
        assert!(decode_abi_uint256_word("0x1234").is_err());
        assert!(decode_abi_uint256_word(&format!("0x{}", "f".repeat(66))).is_err());
        assert!(decode_abi_uint256_word(&format!("0x{}", "g".repeat(64))).is_err());
        assert!(decode_abi_uint256_word(&"f".repeat(64)).is_err());
    }

    #[test]
    fn test_erc20_allowance_max_passes_low_and_malformed_fail() {
        let spender = CTF_EXCHANGE_V2_ADDRESS;
        assert_eq!(
            validate_erc20_allowance_word("Standard CTF Exchange V2", spender, &max_word())
                .unwrap(),
            U256::MAX
        );

        let err = validate_erc20_allowance_word(
            "Standard CTF Exchange V2",
            spender,
            &word_u64(1),
        )
        .unwrap_err();
        assert!(err.contains(spender), "错误应包含 spender: {err}");
        assert!(err.contains("观察值=1"), "错误应包含观察值: {err}");
        assert!(
            err.contains(&format!("期望值={}", U256::MAX)),
            "错误应包含期望值: {err}"
        );

        assert!(
            validate_erc20_allowance_word("Standard CTF Exchange V2", spender, "0x1234")
                .is_err()
        );
        assert!(validate_erc20_allowance_word(
            "Standard CTF Exchange V2",
            spender,
            &format!("0x{}", "g".repeat(64))
        )
        .is_err());
    }

    #[test]
    fn test_erc1155_approval_true_false_malformed() {
        assert!(validate_erc1155_approval_word(&word_u64(1)).unwrap());
        let err = validate_erc1155_approval_word(&word_u64(0)).unwrap_err();
        assert!(err.contains("false"), "错误应包含 false: {err}");
        // 畸形：短返回 / 非规范 bool（2） / 非法 hex
        assert!(validate_erc1155_approval_word("0x1234").is_err());
        assert!(validate_erc1155_approval_word(&word_u64(2)).is_err());
        assert!(decode_abi_bool_word(&word_u64(2)).is_err());
        assert!(validate_erc1155_approval_word(&format!("0x{}", "z".repeat(64))).is_err());
    }

    #[test]
    fn test_conditional_policy_default_is_unverified() {
        assert_eq!(
            ConditionalCachePolicy::default(),
            ConditionalCachePolicy::Unverified
        );
    }

    #[test]
    fn test_conditional_unverified_always_fails_even_with_exchange_v3_key() {
        let key = normalize_address(EXCHANGE_V3_ADDRESS).unwrap();
        let mut allowances = HashMap::new();
        allowances.insert(key, U256::MAX);
        let err = validate_conditional_allowance(
            &ConditionalCachePolicy::Unverified,
            "123456",
            &allowances,
        )
        .unwrap_err();
        assert!(err.contains("Unverified"), "{err}");
        assert!(err.contains("123456"), "{err}");
    }

    #[test]
    fn test_conditional_test_policy_missing_low_pass() {
        let policy = ConditionalCachePolicy::RequireAtLeast(U256::MAX);
        let empty = HashMap::new();
        let err = validate_conditional_allowance(&policy, "123456", &empty).unwrap_err();
        assert!(err.contains("缺少 ExchangeV3"), "{err}");

        let key = normalize_address(EXCHANGE_V3_ADDRESS).unwrap();
        let mut low = HashMap::new();
        low.insert(key.clone(), U256::MAX - U256::from(1u64));
        let err = validate_conditional_allowance(&policy, "123456", &low).unwrap_err();
        assert!(err.contains("不足"), "{err}");

        let mut ok = HashMap::new();
        ok.insert(key, U256::MAX);
        assert!(validate_conditional_allowance(&policy, "123456", &ok).is_ok());
    }

    #[test]
    fn test_guidance_contains_manual_objects_and_update_path() {
        let owner = "0x00000000000000000000000000000000000000aa";
        let text =
            build_manual_remediation_guidance(owner, 0, &["123".to_string(), "456".to_string()]);
        for needle in [
            owner,
            PUSD_ADDRESS,
            CTF_EXCHANGE_V2_ADDRESS,
            NEG_RISK_EXCHANGE_V2_ADDRESS,
            EXCHANGE_V3_ADDRESS,
            POSITION_MANAGER_ADDRESS,
            "Standard",
            "NegRisk",
            "GET /balance-allowance/update",
            "人工",
        ] {
            assert!(text.contains(needle), "修复指引缺少 {needle}: {text}");
        }
        assert!(text.contains("123,456"), "应包含 token_ids: {text}");
    }

    #[test]
    fn test_l2_signature_is_path_only_without_query() {
        let wallet = test_wallet();
        let creds = test_creds();
        let timestamp = 1_700_000_000u64;
        let headers = build_balance_allowance_l2_headers(&wallet, &creds, timestamp).unwrap();

        let expected_path_only = build_poly_hmac_signature(
            &creds.secret,
            timestamp,
            "GET",
            "/balance-allowance",
            None,
        )
        .unwrap();
        let expected_with_query = build_poly_hmac_signature(
            &creds.secret,
            timestamp,
            "GET",
            "/balance-allowance?asset_type=COLLATERAL&signature_type=0",
            None,
        )
        .unwrap();

        assert_eq!(
            headers.get("POLY_SIGNATURE").map(String::as_str),
            Some(expected_path_only.as_str()),
            "L2 签名必须对应 path-only /balance-allowance"
        );
        assert_ne!(
            headers.get("POLY_SIGNATURE").map(String::as_str),
            Some(expected_with_query.as_str()),
            "L2 签名不得把 query 拼进 request_path"
        );
        assert_eq!(
            headers.get("POLY_ADDRESS").map(String::as_str),
            Some(format!("{:?}", wallet.address()).as_str())
        );
        assert_eq!(
            headers.get("POLY_API_KEY").map(String::as_str),
            Some("test-key")
        );
    }
}
