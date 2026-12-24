//! NEX-002：启动前 allowance 双通道预检（离线 wiremock 集成测试）。
//!
//! 所有网络调用都指向本地 wiremock：JSON-RPC `eth_call` 与 CLOB `GET /balance-allowance`。
//! 不联网、不发送 approve / 交易、不调用 `/balance-allowance/update`。

use std::collections::HashMap;
use std::time::Duration;

use ethers::signers::{LocalWallet, Signer};
use ethers::types::U256;
use polymarket_rust::clob::constants::{
    CTF_EXCHANGE_V2_ADDRESS, EXCHANGE_V3_ADDRESS, NEG_RISK_EXCHANGE_V2_ADDRESS,
    POSITION_MANAGER_ADDRESS, PUSD_ADDRESS,
};
use polymarket_rust::clob::endpoints::GET_BALANCE_ALLOWANCE;
use polymarket_rust::fast::preflight_allowance::{
    enforce_allowance_preflight, run_allowance_preflight, AllowancePreflightConfig,
    ConditionalCachePolicy, ERC1155_IS_APPROVED_FOR_ALL_SELECTOR, ERC20_ALLOWANCE_SELECTOR,
};
use polymarket_rust::fast::trading_gate::{TradingGate, TradingGateState};
use polymarket_rust::types::ApiKeyCreds;
use serde_json::{json, Value};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, Request, Respond, ResponseTemplate};

const TEST_PK: &str = "0xbd8024c85d743569c738586185ca743b40af25c0144f8bf1cc7c719bd987a56b";
const TEST_SECRET: &str = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=";
const TOKEN_IDS: &str = " 123456789 , 987654321 ";

fn test_wallet() -> LocalWallet {
    TEST_PK.parse().expect("测试私钥解析失败")
}

/// config 的 wallet_address/owner 必须来自真实测试钱包地址（signer==wallet_address==owner）。
fn test_owner() -> String {
    format!("{:?}", test_wallet().address()).to_ascii_lowercase()
}

fn test_creds() -> ApiKeyCreds {
    ApiKeyCreds {
        key: "test-key".to_string(),
        secret: TEST_SECRET.to_string(),
        passphrase: "test-pass".to_string(),
    }
}

fn http_client() -> reqwest::Client {
    reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()
        .expect("构建测试 HTTP 客户端失败")
}

fn max_word() -> String {
    format!("0x{}", "f".repeat(64))
}

fn word_u64(n: u64) -> String {
    format!("0x{n:064x}")
}

fn max_decimal() -> String {
    U256::MAX.to_string()
}

fn allowances_json(entries: &[(&str, String)]) -> Value {
    let mut map = serde_json::Map::new();
    for (key, value) in entries {
        map.insert((*key).to_string(), Value::String(value.clone()));
    }
    Value::Object(map)
}

fn ok_collateral_json() -> Value {
    let max = max_decimal();
    let neg_risk_lower = NEG_RISK_EXCHANGE_V2_ADDRESS.to_lowercase();
    json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (CTF_EXCHANGE_V2_ADDRESS, max.clone()), // 混合大小写 key 也应规范化匹配
            (neg_risk_lower.as_str(), max.clone()),
            (EXCHANGE_V3_ADDRESS, max),
        ]),
    })
}

fn ok_conditional_json() -> Value {
    let max = max_decimal();
    let exchange_lower = EXCHANGE_V3_ADDRESS.to_lowercase();
    json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (exchange_lower.as_str(), max),
        ]),
    })
}

#[derive(Clone, Copy)]
enum RpcMode {
    Normal,
    Http500,
    RpcError,
    Malformed,
    IdMismatch,
    MissingId,
    WrongJsonrpc,
}

#[derive(Clone)]
struct RpcMock {
    low_spender: Option<String>,
    erc1155_approved: bool,
    mode: RpcMode,
    expected_owner: String,
}

impl RpcMock {
    fn ok() -> Self {
        Self {
            low_spender: None,
            erc1155_approved: true,
            mode: RpcMode::Normal,
            expected_owner: test_owner().trim_start_matches("0x").to_string(),
        }
    }

    fn low_erc20(spender: &str) -> Self {
        Self {
            low_spender: Some(spender.to_ascii_lowercase()),
            ..Self::ok()
        }
    }
}

impl Respond for RpcMock {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        match self.mode {
            RpcMode::Http500 => {
                return ResponseTemplate::new(500).set_body_string("rpc http boom");
            }
            RpcMode::RpcError => {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "error": {"code": -32000, "message": "rpc boom"}
                }));
            }
            RpcMode::Malformed => {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": 1,
                    "result": "0x1234"
                }));
            }
            RpcMode::IdMismatch => {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "id": 2,
                    "result": max_word()
                }));
            }
            RpcMode::MissingId => {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "2.0",
                    "result": max_word()
                }));
            }
            RpcMode::WrongJsonrpc => {
                return ResponseTemplate::new(200).set_body_json(json!({
                    "jsonrpc": "1.0",
                    "id": 1,
                    "result": max_word()
                }));
            }
            RpcMode::Normal => {}
        }

        let body: Value = serde_json::from_slice(&request.body).unwrap_or(Value::Null);
        let rpc_method = body.get("method").and_then(Value::as_str).unwrap_or("");
        if rpc_method != "eth_call" {
            return ResponseTemplate::new(400)
                .set_body_string(format!("unexpected rpc method: {rpc_method}"));
        }
        let params0 = body.get("params").and_then(|p| p.get(0));
        let to = params0
            .and_then(|p| p.get("to"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let data = params0
            .and_then(|p| p.get("data"))
            .and_then(Value::as_str)
            .unwrap_or("");
        if data.len() != 138 || !data.starts_with("0x") || !data.is_ascii() {
            return ResponseTemplate::new(400)
                .set_body_string(format!("invalid eth_call data: {data}"));
        }
        let owner_word = &data[34..74];
        let arg_word = &data[98..138];
        if owner_word != self.expected_owner {
            return ResponseTemplate::new(400).set_body_string(format!(
                "unexpected owner in calldata: {owner_word}"
            ));
        }

        let result = if data.starts_with(ERC20_ALLOWANCE_SELECTOR) {
            if to != PUSD_ADDRESS.to_ascii_lowercase() {
                return ResponseTemplate::new(400)
                    .set_body_string(format!("ERC20 eth_call to != pUSD: {to}"));
            }
            let arg_lower = format!("0x{arg_word}");
            let spenders = [
                CTF_EXCHANGE_V2_ADDRESS.to_ascii_lowercase(),
                NEG_RISK_EXCHANGE_V2_ADDRESS.to_ascii_lowercase(),
                EXCHANGE_V3_ADDRESS.to_ascii_lowercase(),
            ];
            if !spenders.contains(&arg_lower) {
                return ResponseTemplate::new(400)
                    .set_body_string(format!("unexpected ERC20 spender: {arg_lower}"));
            }
            if self.low_spender.as_deref() == Some(arg_lower.as_str()) {
                word_u64(1)
            } else {
                max_word()
            }
        } else if data.starts_with(ERC1155_IS_APPROVED_FOR_ALL_SELECTOR) {
            if to != POSITION_MANAGER_ADDRESS.to_ascii_lowercase() {
                return ResponseTemplate::new(400).set_body_string(format!(
                    "ERC1155 eth_call to != PositionManager: {to}"
                ));
            }
            let exchange_lower = EXCHANGE_V3_ADDRESS
                .trim_start_matches("0x")
                .to_ascii_lowercase();
            if arg_word != exchange_lower {
                return ResponseTemplate::new(400).set_body_string(format!(
                    "ERC1155 operator != ExchangeV3: {arg_word}"
                ));
            }
            if self.erc1155_approved {
                word_u64(1)
            } else {
                word_u64(0)
            }
        } else {
            return ResponseTemplate::new(400)
                .set_body_string(format!("unexpected selector in calldata: {data}"));
        };
        ResponseTemplate::new(200).set_body_json(json!({
            "jsonrpc": "2.0",
            "id": 1,
            "result": result
        }))
    }
}

#[derive(Clone)]
struct ClobMock {
    collateral: Value,
    conditional: Value,
    collateral_status: u16,
    conditional_status: u16,
    fail_conditional_token: Option<String>,
    malformed: bool,
}

impl ClobMock {
    fn ok() -> Self {
        Self {
            collateral: ok_collateral_json(),
            conditional: ok_conditional_json(),
            collateral_status: 200,
            conditional_status: 200,
            fail_conditional_token: None,
            malformed: false,
        }
    }
}

impl Respond for ClobMock {
    fn respond(&self, request: &Request) -> ResponseTemplate {
        let pairs: HashMap<String, String> = request.url.query_pairs().into_owned().collect();
        let asset_type = pairs.get("asset_type").map(String::as_str).unwrap_or("");
        if asset_type != "COLLATERAL" && asset_type != "CONDITIONAL-V2" {
            return ResponseTemplate::new(400)
                .set_body_string(format!("invalid asset_type: {asset_type}"));
        }
        if self.malformed {
            return ResponseTemplate::new(200).set_body_string("{not-json");
        }
        if asset_type == "COLLATERAL" {
            if self.collateral_status != 200 {
                return ResponseTemplate::new(self.collateral_status).set_body_string("clob boom");
            }
            return ResponseTemplate::new(200).set_body_json(self.collateral.clone());
        }
        if let Some(token) = &self.fail_conditional_token {
            if pairs.get("token_id") == Some(token) {
                return ResponseTemplate::new(500).set_body_string("token boom");
            }
        }
        if self.conditional_status != 200 {
            return ResponseTemplate::new(self.conditional_status).set_body_string("clob boom");
        }
        ResponseTemplate::new(200).set_body_json(self.conditional.clone())
    }
}

async fn mount_rpc(server: &MockServer, rpc: RpcMock) {
    Mock::given(method("POST"))
        .and(path("/rpc"))
        .respond_with(rpc)
        .mount(server)
        .await;
}

async fn mount_clob(server: &MockServer, clob: ClobMock) {
    Mock::given(method("GET"))
        .and(path(GET_BALANCE_ALLOWANCE))
        .respond_with(clob)
        .mount(server)
        .await;
}

fn config(
    server: &MockServer,
    policy: ConditionalCachePolicy,
    token_ids_raw: Option<&str>,
    rpc_url: Option<String>,
) -> AllowancePreflightConfig {
    AllowancePreflightConfig {
        chain_id: 137,
        clob_host: server.uri(),
        signature_type: 0,
        funder_address: None,
        wallet_address: test_owner(),
        polygon_rpc_url: rpc_url.or_else(|| Some(format!("{}/rpc", server.uri()))),
        token_ids_raw: token_ids_raw.map(str::to_string),
        conditional_policy: policy,
    }
}

fn default_config(server: &MockServer, policy: ConditionalCachePolicy) -> AllowancePreflightConfig {
    config(server, policy, Some(TOKEN_IDS), None)
}

fn assert_no_forbidden_requests(reqs: &[Request]) {
    for req in reqs {
        let p = req.url.path();
        assert!(
            !p.contains("/balance-allowance/update"),
            "不得调用 update 端点: {p}"
        );
        if req.method.as_str() == "POST" {
            let body: Value = serde_json::from_slice(&req.body).unwrap_or(Value::Null);
            let rpc_method = body.get("method").and_then(Value::as_str).unwrap_or("");
            assert_eq!(rpc_method, "eth_call", "RPC 只允许 eth_call，实际 {rpc_method}");
            assert_ne!(rpc_method, "eth_sendRawTransaction");
            assert_ne!(rpc_method, "eth_sendTransaction");
        }
    }
}

#[tokio::test]
async fn preflight_allowance_ok_with_test_policy() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    mount_clob(&server, ClobMock::ok()).await;

    let report = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect("全链上+CLOB 达标且测试策略应通过");

    assert_eq!(report.owner, test_owner());
    assert_eq!(report.signature_type, 0);
    assert_eq!(report.spenders_checked, 3);
    assert_eq!(report.token_ids_checked, 2);
    assert!(report.position_manager_approved);
    assert!(report.collateral_cache_verified);

    let reqs = server.received_requests().await.expect("应记录请求");
    assert_no_forbidden_requests(&reqs);

    let rpc_calls: Vec<&Request> = reqs
        .iter()
        .filter(|r| r.method.as_str() == "POST" && r.url.path() == "/rpc")
        .collect();
    // 3 个 ERC20 allowance + 1 个 ERC1155 isApprovedForAll
    assert_eq!(rpc_calls.len(), 4, "链上只读调用次数应为 4");
    let mut targets = std::collections::HashSet::new();
    let owner_no_prefix = test_owner().trim_start_matches("0x").to_string();
    let mut erc20_spenders = std::collections::HashSet::new();
    let mut erc1155_seen = false;
    for req in &rpc_calls {
        let body: Value = serde_json::from_slice(&req.body).unwrap();
        let to = body["params"][0]["to"].as_str().unwrap().to_ascii_lowercase();
        let data = body["params"][0]["data"].as_str().unwrap();
        targets.insert(to.clone());
        assert_eq!(data.len(), 138, "calldata 应为 0x + selector + 2×32 bytes");
        assert_eq!(&data[34..74], owner_no_prefix, "calldata owner 应为测试钱包地址");
        if data.starts_with(ERC20_ALLOWANCE_SELECTOR) {
            assert_eq!(
                to,
                PUSD_ADDRESS.to_ascii_lowercase(),
                "ERC20 eth_call 必须指向 pUSD"
            );
            erc20_spenders.insert(format!("0x{}", &data[98..138]));
        } else if data.starts_with(ERC1155_IS_APPROVED_FOR_ALL_SELECTOR) {
            assert_eq!(
                to,
                POSITION_MANAGER_ADDRESS.to_ascii_lowercase(),
                "ERC1155 eth_call 必须指向 PositionManager"
            );
            assert_eq!(
                &data[98..138],
                EXCHANGE_V3_ADDRESS.trim_start_matches("0x").to_ascii_lowercase(),
                "ERC1155 operator 必须为 ExchangeV3"
            );
            erc1155_seen = true;
        } else {
            panic!("未知 selector: {data}");
        }
    }
    assert!(targets.contains(&PUSD_ADDRESS.to_ascii_lowercase()));
    assert!(targets.contains(&POSITION_MANAGER_ADDRESS.to_ascii_lowercase()));
    assert!(erc1155_seen, "应包含一次 ERC1155 isApprovedForAll 调用");
    assert_eq!(erc20_spenders.len(), 3, "应有 3 个不同 spender 的 ERC20 调用");
    for expected in [
        CTF_EXCHANGE_V2_ADDRESS,
        NEG_RISK_EXCHANGE_V2_ADDRESS,
        EXCHANGE_V3_ADDRESS,
    ] {
        assert!(
            erc20_spenders.contains(&expected.to_ascii_lowercase()),
            "缺少 spender {expected} 的 ERC20 allowance 调用"
        );
    }

    let clob_calls: Vec<&Request> = reqs
        .iter()
        .filter(|r| r.url.path() == GET_BALANCE_ALLOWANCE)
        .collect();
    assert_eq!(clob_calls.len(), 3, "1 个 COLLATERAL + 2 个 CONDITIONAL-V2");
    let mut asset_types = std::collections::HashMap::new();
    for req in &clob_calls {
        let pairs: HashMap<String, String> = req.url.query_pairs().into_owned().collect();
        let asset_type = pairs.get("asset_type").cloned().unwrap_or_default();
        *asset_types.entry(asset_type).or_insert(0usize) += 1;
        assert_eq!(pairs.get("signature_type").map(String::as_str), Some("0"));
        assert!(
            req.headers.contains_key("POLY_SIGNATURE"),
            "CLOB 请求应带 L2 签名头"
        );
        assert!(req.headers.contains_key("POLY_ADDRESS"));
    }
    assert_eq!(asset_types.get("COLLATERAL").copied(), Some(1));
    assert_eq!(asset_types.get("CONDITIONAL-V2").copied(), Some(2));
}

#[tokio::test]
async fn preflight_allowance_fails_on_low_erc20() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::low_erc20(EXCHANGE_V3_ADDRESS)).await;
    mount_clob(&server, ClobMock::ok()).await;

    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("ERC20 allowance 低值必须 fail-closed");

    let text = err.to_string();
    assert!(text.contains("ERC20 allowance 不足"), "{text}");
    assert!(text.contains(EXCHANGE_V3_ADDRESS), "{text}");
    assert!(text.contains("观察值=1"), "{text}");
    assert!(text.contains(&format!("期望值={}", U256::MAX)), "{text}");
    assert!(err.guidance().contains("GET /balance-allowance/update"));
    assert_no_forbidden_requests(&server.received_requests().await.unwrap_or_default());
}

#[tokio::test]
async fn preflight_allowance_fails_on_erc1155_false() {
    let server = MockServer::start().await;
    mount_rpc(
        &server,
        RpcMock {
            erc1155_approved: false,
            ..RpcMock::ok()
        },
    )
    .await;
    mount_clob(&server, ClobMock::ok()).await;

    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("ERC1155 isApprovedForAll=false 必须 fail-closed");
    let text = err.to_string();
    assert!(text.contains("isApprovedForAll"), "{text}");
    assert!(text.contains("false"), "{text}");
    assert!(text.contains(POSITION_MANAGER_ADDRESS), "{text}");
}

#[tokio::test]
async fn preflight_allowance_fails_on_rpc_error_modes() {
    for mode in [RpcMode::Http500, RpcMode::RpcError, RpcMode::Malformed] {
        let server = MockServer::start().await;
        mount_rpc(
            &server,
            RpcMock {
                mode,
                ..RpcMock::ok()
            },
        )
        .await;
        mount_clob(&server, ClobMock::ok()).await;

        let err = run_allowance_preflight(
            &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
            &test_wallet(),
            &test_creds(),
            &http_client(),
        )
        .await
        .expect_err("RPC 错误/畸形响应必须 fail-closed");
        assert!(!err.blockers().is_empty());
        assert_no_forbidden_requests(&server.received_requests().await.unwrap_or_default());
    }
}

#[tokio::test]
async fn preflight_allowance_fails_on_clob_low_or_inconsistent() {
    // 缓存低值 + 与链上 MAX 不一致
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let low = U256::MAX - U256::from(1u64);
    let mut clob = ClobMock::ok();
    let neg_risk_lower = NEG_RISK_EXCHANGE_V2_ADDRESS.to_lowercase();
    clob.collateral = json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (CTF_EXCHANGE_V2_ADDRESS, max_decimal()),
            (neg_risk_lower.as_str(), max_decimal()),
            (EXCHANGE_V3_ADDRESS, low.to_string()),
        ]),
    });
    mount_clob(&server, clob).await;

    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("CLOB 缓存低值/不一致必须 fail-closed");
    let text = err.to_string();
    assert!(text.contains("CLOB collateral 缓存 allowance 不足"), "{text}");
    assert!(text.contains("CLOB collateral 缓存与链上不一致"), "{text}");
    assert!(text.contains(EXCHANGE_V3_ADDRESS), "{text}");
}

#[tokio::test]
async fn preflight_allowance_fails_on_clob_missing_key() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let mut clob = ClobMock::ok();
    let neg_risk_lower = NEG_RISK_EXCHANGE_V2_ADDRESS.to_lowercase();
    clob.collateral = json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (CTF_EXCHANGE_V2_ADDRESS, max_decimal()),
            (neg_risk_lower.as_str(), max_decimal()),
        ]),
    });
    mount_clob(&server, clob).await;

    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("CLOB 缺 spender key 必须 fail-closed");
    let text = err.to_string();
    assert!(text.contains("缺少 spender key"), "{text}");
    assert!(text.contains("ExchangeV3"), "{text}");
}

#[tokio::test]
async fn preflight_allowance_fails_on_clob_non_2xx_and_malformed() {
    for status in [401u16, 500u16] {
        let server = MockServer::start().await;
        mount_rpc(&server, RpcMock::ok()).await;
        let mut clob = ClobMock::ok();
        clob.collateral_status = status;
        mount_clob(&server, clob).await;
        let err = run_allowance_preflight(
            &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
            &test_wallet(),
            &test_creds(),
            &http_client(),
        )
        .await
        .expect_err("CLOB 非 2xx 必须 fail-closed");
        assert!(err.to_string().contains(&format!("HTTP {status}")), "{err}");
    }

    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let mut clob = ClobMock::ok();
    clob.malformed = true;
    mount_clob(&server, clob).await;
    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("CLOB 畸形 JSON 必须 fail-closed");
    assert!(err.to_string().contains("JSON 解析失败"), "{err}");
}

#[tokio::test]
async fn preflight_allowance_fails_on_conditional_missing_or_partial_failure() {
    // 缺 ExchangeV3 key
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let mut clob = ClobMock::ok();
    clob.conditional = json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (CTF_EXCHANGE_V2_ADDRESS, max_decimal()),
        ]),
    });
    mount_clob(&server, clob).await;
    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("CONDITIONAL-V2 缺 ExchangeV3 key 必须 fail-closed");
    assert!(err.to_string().contains("缺少 ExchangeV3 allowance key"), "{err}");

    // 第二个 token 请求失败 → 整体 fail，不部分放行
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let mut clob = ClobMock::ok();
    clob.fail_conditional_token = Some("987654321".to_string());
    mount_clob(&server, clob).await;
    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("任一 CONDITIONAL-V2 请求失败必须整体 fail");
    let text = err.to_string();
    assert!(text.contains("CONDITIONAL-V2 查询失败 token_id=987654321"), "{text}");
}

#[tokio::test]
async fn preflight_allowance_production_default_unverified_blocks_even_if_data_ok() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    mount_clob(&server, ClobMock::ok()).await;

    let cfg = default_config(&server, ConditionalCachePolicy::default());
    assert_eq!(cfg.conditional_policy, ConditionalCachePolicy::Unverified);
    let err = run_allowance_preflight(&cfg, &test_wallet(), &test_creds(), &http_client())
        .await
        .expect_err("Production 默认 Unverified 必须 fail-closed");
    let text = err.to_string();
    assert!(text.contains("Unverified"), "{text}");
    assert!(text.contains("123456789"), "{text}");
    assert!(text.contains("987654321"), "{text}");
}

#[tokio::test]
async fn preflight_allowance_config_missing_or_invalid_token_ids_fails_without_network() {
    let cases: Vec<(Option<&str>, Option<String>)> = vec![
        (None, None),
        (Some(""), None),
        (Some("   "), None),
        (Some("0x10"), None),
        (Some("1,1"), None),
        (Some("1,,2"), None),
        (
            Some("115792089237316195423570985008687907853269984665640564039457584007913129639936"),
            None,
        ),
        (Some(TOKEN_IDS), Some(String::new())), // 显式空 RPC URL
    ];
    for (tokens, rpc_override) in cases {
        let server = MockServer::start().await;
        let cfg = config(
            &server,
            ConditionalCachePolicy::RequireAtLeast(U256::MAX),
            tokens,
            rpc_override,
        );
        let err = run_allowance_preflight(&cfg, &test_wallet(), &test_creds(), &http_client())
            .await
            .expect_err("配置缺失/非法必须在网络前 fail-closed");
        assert!(!err.blockers().is_empty());
        let reqs = server.received_requests().await.unwrap_or_default();
        assert!(reqs.is_empty(), "配置失败不得发起网络请求: {reqs:?}");
    }
}

#[tokio::test]
async fn preflight_allowance_enforce_halts_trading_gate() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::low_erc20(EXCHANGE_V3_ADDRESS)).await;
    mount_clob(&server, ClobMock::ok()).await;

    let gate = TradingGate::new();
    gate.set_state(TradingGateState::Ready);
    assert!(gate.ensure_ready().is_ok());

    let err = enforce_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
        &gate,
    )
    .await
    .expect_err("enforce 预检失败必须返回 Err");

    assert!(!err.blockers().is_empty());
    assert_eq!(gate.state(), TradingGateState::Halted);
    let reason = gate.reason().expect("应记录 halt reason");
    assert!(
        reason.starts_with("allowance_preflight: "),
        "halt reason 前缀不符: {reason}"
    );
    assert!(gate.ensure_ready().is_err(), "Halted 后不得放行交易");
    assert_no_forbidden_requests(&server.received_requests().await.unwrap_or_default());
}

#[tokio::test]
async fn preflight_allowance_handles_clob_host_trailing_slash() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    mount_clob(&server, ClobMock::ok()).await;

    let mut cfg = default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX));
    cfg.clob_host = format!("{}/", server.uri());

    let report = run_allowance_preflight(&cfg, &test_wallet(), &test_creds(), &http_client())
        .await
        .expect("clob_host 尾斜杠不应导致 //balance-allowance");
    assert_eq!(report.token_ids_checked, 2);

    let reqs = server.received_requests().await.unwrap_or_default();
    let clob_paths: Vec<String> = reqs
        .iter()
        .filter(|r| r.url.path().contains("balance-allowance"))
        .map(|r| r.url.path().to_string())
        .collect();
    assert_eq!(clob_paths.len(), 3);
    for path in clob_paths {
        assert_eq!(path, GET_BALANCE_ALLOWANCE, "CLOB path 不应含双斜杠");
        assert!(!path.starts_with("//"), "CLOB path 不应以 // 开头: {path}");
    }
}

#[tokio::test]
async fn preflight_allowance_fails_on_duplicate_case_insensitive_allowance_keys() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    let mut clob = ClobMock::ok();
    let neg_risk_lower = NEG_RISK_EXCHANGE_V2_ADDRESS.to_lowercase();
    let ctf_lower = CTF_EXCHANGE_V2_ADDRESS.to_lowercase();
    // 同一 spender 的混合大小写 key 同时出现：一个低值、一个 MAX，不得 last-wins 洗白
    clob.collateral = json!({
        "balance": "0",
        "allowances": allowances_json(&[
            (CTF_EXCHANGE_V2_ADDRESS, "1".to_string()),
            (ctf_lower.as_str(), max_decimal()),
            (neg_risk_lower.as_str(), max_decimal()),
            (EXCHANGE_V3_ADDRESS, max_decimal()),
        ]),
    });
    mount_clob(&server, clob).await;

    let err = run_allowance_preflight(
        &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
        &test_wallet(),
        &test_creds(),
        &http_client(),
    )
    .await
    .expect_err("规范化后重复的 allowances key 必须 fail-closed");
    let text = err.to_string();
    assert!(text.contains("重复"), "{text}");
    assert!(text.contains(&ctf_lower), "{text}");
}

#[tokio::test]
async fn preflight_allowance_fails_on_jsonrpc_id_or_version_mismatch() {
    for (mode, needle) in [
        (RpcMode::IdMismatch, "id 非法"),
        (RpcMode::MissingId, "id 非法"),
        (RpcMode::WrongJsonrpc, "jsonrpc 非法"),
    ] {
        let server = MockServer::start().await;
        mount_rpc(
            &server,
            RpcMock {
                mode,
                ..RpcMock::ok()
            },
        )
        .await;
        mount_clob(&server, ClobMock::ok()).await;

        let err = run_allowance_preflight(
            &default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX)),
            &test_wallet(),
            &test_creds(),
            &http_client(),
        )
        .await
        .expect_err("jsonrpc/id 缺失或不匹配必须 fail-closed");
        let text = err.to_string();
        assert!(text.contains(needle), "期望包含 {needle}，实际: {text}");
    }
}

#[tokio::test]
async fn preflight_allowance_rejects_signer_wallet_owner_mismatch_and_bad_config_without_network() {
    let server = MockServer::start().await;
    mount_rpc(&server, RpcMock::ok()).await;
    mount_clob(&server, ClobMock::ok()).await;

    let other = format!("0x{}", "1".repeat(40));
    let signer = test_owner();
    assert_ne!(signer, other);

    let mut cases: Vec<(&str, AllowancePreflightConfig)> = Vec::new();

    // signer != wallet_address / owner
    let mut cfg = default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX));
    cfg.wallet_address = other.clone();
    cases.push(("wallet_address != signer", cfg));

    // funder_address Some 且 != wallet_address
    let mut cfg = default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX));
    cfg.funder_address = Some(other.clone());
    cases.push(("funder_address != wallet_address", cfg));

    // signature_type != 0
    let mut cfg = default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX));
    cfg.signature_type = 1;
    cases.push(("signature_type != 0", cfg));

    // chain_id != 137
    let mut cfg = default_config(&server, ConditionalCachePolicy::RequireAtLeast(U256::MAX));
    cfg.chain_id = 80002;
    cases.push(("chain_id != 137", cfg));

    for (label, cfg) in cases {
        let err = run_allowance_preflight(&cfg, &test_wallet(), &test_creds(), &http_client())
            .await
            .expect_err(label);
        assert!(!err.blockers().is_empty(), "{label} 应产生 blocker");
    }

    let reqs = server.received_requests().await.unwrap_or_default();
    assert!(
        reqs.is_empty(),
        "配置/地址不一致必须在网络前 fail-closed，实际收到 {} 个请求",
        reqs.len()
    );
}

#[tokio::test]
async fn preflight_allowance_errors_do_not_leak_rpc_or_clob_secrets() {
    // RPC 连接失败：URL 中带敏感 key，不得泄漏到 error/blockers/guidance
    let clob_server = MockServer::start().await;
    mount_clob(&clob_server, ClobMock::ok()).await;
    let rpc_cfg = AllowancePreflightConfig {
        chain_id: 137,
        clob_host: clob_server.uri(),
        signature_type: 0,
        funder_address: None,
        wallet_address: test_owner(),
        polygon_rpc_url: Some("http://127.0.0.1:1/v2/SECRET_RPC_KEY".to_string()),
        token_ids_raw: Some(TOKEN_IDS.to_string()),
        conditional_policy: ConditionalCachePolicy::RequireAtLeast(U256::MAX),
    };
    let err = run_allowance_preflight(&rpc_cfg, &test_wallet(), &test_creds(), &http_client())
        .await
        .expect_err("RPC 连接失败必须 fail-closed");
    let rendered = format!("{err}\n{}\n{}", err.blockers().join("\n"), err.guidance());
    assert!(
        !rendered.contains("SECRET_RPC_KEY"),
        "RPC URL 凭据不得泄漏到错误信息: {rendered}"
    );
    assert!(
        !rendered.contains("127.0.0.1:1"),
        "RPC URL 不得泄漏到错误信息: {rendered}"
    );

    // CLOB 连接失败：clob_host path 带敏感 token，同样不得泄漏
    let rpc_server = MockServer::start().await;
    mount_rpc(&rpc_server, RpcMock::ok()).await;
    let clob_cfg = AllowancePreflightConfig {
        chain_id: 137,
        clob_host: "http://127.0.0.1:1/SECRET_CLOB_KEY".to_string(),
        signature_type: 0,
        funder_address: None,
        wallet_address: test_owner(),
        polygon_rpc_url: Some(format!("{}/rpc", rpc_server.uri())),
        token_ids_raw: Some(TOKEN_IDS.to_string()),
        conditional_policy: ConditionalCachePolicy::RequireAtLeast(U256::MAX),
    };
    let err = run_allowance_preflight(&clob_cfg, &test_wallet(), &test_creds(), &http_client())
        .await
        .expect_err("CLOB 连接失败必须 fail-closed");
    let rendered = format!("{err}\n{}\n{}", err.blockers().join("\n"), err.guidance());
    assert!(
        !rendered.contains("SECRET_CLOB_KEY"),
        "CLOB URL 凭据不得泄漏到错误信息: {rendered}"
    );
    assert!(
        !rendered.contains("127.0.0.1:1"),
        "CLOB URL 不得泄漏到错误信息: {rendered}"
    );
}
