//! gRPC 执行层服务入口。
//!
//! 启动 gRPC server, 监听 Python 策略引擎的连接。
//!
//! 用法:
//!   cargo run --bin server
//!   WALLET_ADDRESS=0x... WALLET_PASSWORD=xxx cargo run --bin server
//!
//! 环境变量:
//!   GRPC_ADDR       - 监听地址 (默认 127.0.0.1:50051)
//!   KEYSTORE_PATH   - 密钥库路径 (默认 keystore.json)
//!   WALLET_ADDRESS  - 钱包地址
//!   WALLET_PASSWORD - 钱包密码
//!   CLOB_HOST       - CLOB API 主机 (默认 https://clob.polymarket.com)
//!   CHAIN_ID        - 链 ID (默认 137)

use std::env;
use std::sync::Arc;

use tracing_subscriber::EnvFilter;

use polymarket_rust::clob::client::ClobConfig;
use polymarket_rust::fast::executor::FastExecutor;
use polymarket_rust::fast::fill_projection::FillProjectionRepo;
use polymarket_rust::fast::fill_records::FillLedger;
use polymarket_rust::fast::fill_wal::{
    replay_lifecycle_wal, FillWal, LifecycleWalReplayReport, WalReplayReport,
};
use polymarket_rust::fast::market_events::MarketEventPoller;
use polymarket_rust::fast::preflight_allowance::{
    enforce_allowance_preflight, AllowancePreflightConfig, ConditionalCachePolicy,
};
use polymarket_rust::fast::risk_engine::{BreachLevel, RiskConfig, RiskEngine};
use polymarket_rust::fast::settlement_repo::SettlementRepo;
use polymarket_rust::fast::startup_gate::{
    evaluate_early_startup, evaluate_startup, open_and_replay_fill_wal, reconcile_wal_completeness,
    recovery_steps, run_startup_recovery_with_lifecycle, DeploymentEnv, EarlyStartupInputs,
    ExchangeTradesProvider, StartupError, StartupInputs, StartupRecoveryInput, StepStatus,
    UnavailableExchangeTradesProvider, DEFAULT_PENDING_MAX_AGE_SECS,
};
use polymarket_rust::fast::state_sync::StateSync;
use polymarket_rust::fast::trading_gate::{TradingGate, TradingGateState};
use polymarket_rust::grpc::service::gate_after_reconcile;
use polymarket_rust::grpc::{consume_trade_events, serve, ExecutionServiceImpl};
use polymarket_rust::order::OrderFlow;
use polymarket_rust::types::Chain;
use polymarket_rust::wallet::WalletManager;

struct FillWalBootstrapOutcome {
    wal: Option<Arc<FillWal>>,
    step: StepStatus,
    /// T-22：WAL replay 报告，供后续 fill_projection recovery 使用。
    report: Option<WalReplayReport>,
    /// NEX-003 Stage 2C-2：独立 lifecycle WAL replay 报告，供启动恢复/生命周期投影对账使用。
    lifecycle_report: Option<LifecycleWalReplayReport>,
}

impl std::fmt::Debug for FillWalBootstrapOutcome {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FillWalBootstrapOutcome")
            .field("has_wal", &self.wal.is_some())
            .field("step", &self.step)
            .field("has_report", &self.report.is_some())
            .field("has_lifecycle_report", &self.lifecycle_report.is_some())
            .finish()
    }
}

/// P0-02 / T-21：FillWal 启动装配（open → replay → 校验 → 恢复 → completeness）。
///
/// - production：任一步失败返回 `Err`，调用方必须 Halt + 拒绝 READY；
/// - paper/test：返回 `step=Failed/Unavailable`，允许继续但不得视为完整。
fn bootstrap_fill_wal(
    path: Option<&str>,
    ledger: &FillLedger,
    provider: &dyn ExchangeTradesProvider,
    env: DeploymentEnv,
) -> Result<FillWalBootstrapOutcome, StartupError> {
    let Some(path) = path else {
        if env.is_production() {
            return Err(StartupError::WalUnavailable(
                "production 缺少 TRADING_FILL_WAL_PATH（禁止无 WAL 运行）".into(),
            ));
        }
        return Ok(FillWalBootstrapOutcome {
            wal: None,
            step: StepStatus::Unavailable("TRADING_FILL_WAL_PATH 未配置".into()),
            report: None,
            lifecycle_report: None,
        });
    };

    let boot = match open_and_replay_fill_wal(path) {
        Ok(boot) => boot,
        Err(e) => {
            if env.is_production() {
                return Err(e);
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(format!("{e}")),
                report: None,
                lifecycle_report: None,
            });
        }
    };

    // NEX-003 Stage 2C-2：独立生命周期 WAL sidecar（与 service::set_fill_wal 同一路径约定：
    // `wal.path().with_extension("lifecycle.wal")`）。
    let lifecycle_path = boot.wal.path().with_extension("lifecycle.wal");
    let lifecycle_report = match replay_lifecycle_wal(&lifecycle_path) {
        Ok(rep) => rep,
        Err(e) => {
            let detail = format!(
                "生命周期 WAL replay 校验失败 path={}: {e}",
                lifecycle_path.display()
            );
            if env.is_production() {
                return Err(StartupError::WalUnavailable(detail));
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(detail),
                report: None,
                lifecycle_report: None,
            });
        }
    };

    if !lifecycle_report.records.is_empty() {
        if let Err(e) = ledger.rebuild_from_wal_with_lifecycle(
            &boot.report.facts,
            &lifecycle_report.latest_statuses,
        ) {
            let detail = format!("FillWal/lifecycle replay 事实恢复失败（疑似冲突）: {e}");
            if env.is_production() {
                return Err(StartupError::WalUnavailable(detail));
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(detail),
                report: None,
                lifecycle_report: None,
            });
        }
        if let Err(e) = ledger.verify_lifecycle_matches_wal(
            &boot.report.facts,
            &lifecycle_report.latest_statuses,
        ) {
            let detail = format!("WAL/lifecycle 与 FillLedger 恢复状态不一致: {e}");
            if env.is_production() {
                return Err(StartupError::WalUnavailable(detail));
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(detail),
                report: None,
                lifecycle_report: None,
            });
        }
    } else {
        // 无 lifecycle 记录：保持旧 WAL v1 legacy 行为（facts 全部视为 confirmed）。
        if let Err(e) = ledger.rebuild_from_wal_facts(&boot.report.facts) {
            let detail = format!("FillWal replay 事实恢复失败（疑似冲突）: {e}");
            if env.is_production() {
                return Err(StartupError::WalUnavailable(detail));
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(detail),
                report: None,
                lifecycle_report: None,
            });
        }

        if let Err(e) = ledger.verify_matches_wal(&boot.report.facts) {
            let detail = format!("WAL/FillLedger 恢复集合不一致: {e}");
            if env.is_production() {
                return Err(StartupError::WalUnavailable(detail));
            }
            return Ok(FillWalBootstrapOutcome {
                wal: None,
                step: StepStatus::Failed(detail),
                report: None,
                lifecycle_report: None,
            });
        }
    }

    let completeness = reconcile_wal_completeness(&boot.report, provider);
    let step = completeness.status();
    if let StepStatus::Failed(ref detail) = step {
        if env.is_production() {
            return Err(StartupError::WalUnavailable(detail.clone()));
        }
        tracing::warn!("{detail}");
    } else {
        tracing::info!(
            "completeness reconciliation 通过: groups={}, complete={}, facts={}",
            completeness.groups,
            completeness.complete,
            boot.report.facts.len()
        );
    }

    Ok(FillWalBootstrapOutcome {
        wal: Some(boot.wal),
        step,
        report: Some(boot.report),
        lifecycle_report: Some(lifecycle_report),
    })
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    dotenvy::dotenv().ok();
    // 初始化日志
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    // SRV-001：显式部署环境（默认 production，fail-closed）；不得由 DB URL 是否存在推断。
    let deployment_env = DeploymentEnv::parse(env::var("TRADING_ENV").ok().as_deref())?;
    tracing::info!("部署环境: {:?}", deployment_env);

    let addr = env::var("GRPC_ADDR").unwrap_or_else(|_| "127.0.0.1:50051".to_string());
    let keystore_path = env::var("KEYSTORE_PATH").unwrap_or_else(|_| "keystore.json".to_string());
    // P0-002 / P1-11：优先读 WALLET_PASSWORD_FILE（Docker secret）；**已配置但读取失败/为空 → 启动失败**，
    // 只有未配置时才回退 WALLET_PASSWORD。
    let password = load_wallet_password()?;
    let address = env::var("WALLET_ADDRESS").unwrap_or_default();
    let clob_host =
        env::var("CLOB_HOST").unwrap_or_else(|_| "https://clob.polymarket.com".to_string());
    let chain_id: u64 = env::var("CHAIN_ID")
        .unwrap_or_else(|_| "137".to_string())
        .parse()?;
    let trading_gate = Arc::new(TradingGate::new());
    trading_gate.set_state(TradingGateState::Initializing);

    // NEX-003 Stage 2C-2：pending trade 最大滞留秒数（默认 DEFAULT_PENDING_MAX_AGE_SECS=300）。
    // 若显式设置但为空/非法/0 → 统一 fail-closed（error + Halt + 退出，不静默回落默认值）。
    let pending_max_age_secs =
        match parse_pending_max_age_secs(env::var("NEX003_PENDING_MAX_AGE_SECS").ok().as_deref()) {
            Ok(v) => v,
            Err(e) => {
                tracing::error!("NEX003_PENDING_MAX_AGE_SECS 配置非法（FAIL-CLOSED）: {e}");
                trading_gate.halt(format!("pending_max_age_config: {e}"));
                return Err(e.into());
            }
        };
    tracing::info!("NEX-003 pending 最大滞留秒数: {}", pending_max_age_secs);

    tracing::info!("Trading Gate initialized: {:?}", trading_gate.state());

    tracing::info!("启动 gRPC 执行层服务...");
    tracing::info!("  监听地址: {}", addr);
    tracing::info!("  密钥库: {}", keystore_path);
    tracing::info!("  CLOB: {}", clob_host);
    tracing::info!("  Chain ID: {}", chain_id);

    // 加载钱包
    let wallet_mgr = Arc::new(WalletManager::load(&keystore_path)?);
    tracing::info!("钱包密钥库已加载");

    // 创建 CLOB 配置
    let chain = match chain_id {
        137 => Chain::Polygon,
        80002 => Chain::Amoy,
        other => return Err(format!("Unsupported chain id: {}", other).into()),
    };
    let clob_config = ClobConfig {
        host: clob_host.clone(),
        chain,
        ..Default::default()
    };

    // 创建下单流程
    let mut order_flow = OrderFlow::new(wallet_mgr.clone(), clob_config.clone());

    // 初始化 API Key（P1-001：失败 FAIL-CLOSED，闸门 halt + 退出）
    if !address.is_empty() && !password.is_empty() {
        match order_flow.init_api_key(&address, &password).await {
            Ok(_) => tracing::info!("API Key 已初始化"),
            Err(e) => {
                tracing::error!("API Key 初始化失败: {}", e);
                trading_gate.halt(format!("api_key_init_failed: {e}"));
                return Err(format!("API Key 初始化失败: {e}").into());
            }
        }
    } else {
        tracing::error!("未提供 WALLET_ADDRESS/WALLET_PASSWORD, API Key 未初始化");
        trading_gate.halt("api_key_credentials_missing");
        return Err("未提供 WALLET_ADDRESS/WALLET_PASSWORD".into());
    }

    // 创建执行服务
    let mut service = ExecutionServiceImpl::new(
        order_flow,
        wallet_mgr.clone(),
        address.clone(),
        password.clone(),
        trading_gate.clone(),
    );

    // T12-05：结算身份门禁（默认关闭；非法配置 fail-closed）。
    match parse_require_settlement_identity(
        env::var("TRADING_REQUIRE_SETTLEMENT_IDENTITY")
            .ok()
            .as_deref(),
    ) {
        Ok(true) => {
            service.set_require_settlement_identity(true);
            tracing::warn!(
                "结算身份门禁已启用：缺少 condition_id/winning_asset_id 的结算事件将 fail-closed"
            );
        }
        Ok(false) => {}
        Err(e) => {
            trading_gate.halt("invalid_settlement_identity_flag");
            return Err(e.into());
        }
    }

    // ★ R2-P0-08 接入风控引擎：place_order 强制走 RiskEngine.pre_check
    let risk_engine = Arc::new(RiskEngine::new(RiskConfig::default()));
    service.set_risk_engine(risk_engine.clone());
    tracing::info!("RiskEngine 已接入 place_order pre-check");

    // ★ P0-02 / T-21：FillWal 启动装配（open → replay → 校验 → 恢复 → completeness → 挂载）。
    // production 必须有 WAL；任一步失败不得 READY。
    let wal_path = env::var("TRADING_FILL_WAL_PATH")
        .ok()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty());
    let exchange_provider = UnavailableExchangeTradesProvider;
    let (wal_step, wal_report, lifecycle_report) = match bootstrap_fill_wal(
        wal_path.as_deref(),
        service.fill_ledger().as_ref(),
        &exchange_provider,
        deployment_env,
    ) {
        Ok(outcome) => {
            let FillWalBootstrapOutcome {
                wal,
                step,
                report,
                lifecycle_report: boot_lifecycle_report,
            } = outcome;
            if let Some(wal) = wal {
                // service.set_fill_wal 会自动打开/挂载同一 sidecar（lifecycle.wal）；
                // 打开失败时 on_market_trade fail-closed。
                service.set_fill_wal(wal);
            }
            match &step {
                StepStatus::Ok => {
                    tracing::info!("FillWal 启动装配完成：completeness 通过");
                }
                StepStatus::Failed(e) => {
                    tracing::warn!("FillWal 启动装配未通过（非 production 继续）: {e}");
                }
                StepStatus::Unavailable(e) => {
                    tracing::warn!("FillWal 未启用: {e}");
                }
            }
            (step, report, boot_lifecycle_report)
        }
        Err(e) => {
            tracing::error!("FillWal 启动失败: {e}");
            trading_gate.halt(format!("fill_wal_bootstrap: {e}"));
            return Err(e.into());
        }
    };
    service.set_require_fill_wal(deployment_env.is_production());

    // ★ MT-P3-03/04：结算 D1 仓储。production 缺失/初始化失败/Halt 不可读 → fail-closed。
    let db_url = env::var("TRADING_DATABASE_URL")
        .ok()
        .filter(|u| !u.trim().is_empty());
    let mut repository_ready = false;
    let mut gate_state_readable = false;
    let settlement_repo = match db_url.as_deref() {
        Some(url) => match SettlementRepo::from_conn_str(url, 8) {
            Ok(repo) => {
                let repo = Arc::new(repo);
                service.set_settlement_repo(repo.clone());
                repository_ready = true;
                tracing::info!("SettlementRepo 已接入（PG D1；POC-3 前生产结算仍 fail-closed）");
                match repo.load_gate_state(&address.to_lowercase()).await {
                    Ok(state) => {
                        gate_state_readable = true;
                        if let Some(st) = state {
                            if st.halted {
                                trading_gate.halt(format!(
                                    "持久化 Halt 恢复: {} (source={})",
                                    st.reason, st.source
                                ));
                                tracing::error!(
                                    "启动检测到持久化 Halt，保持 Halted（普通对账不可恢复）: {}",
                                    st.reason
                                );
                            }
                        }
                    }
                    Err(e) => {
                        trading_gate.halt(format!("读取持久化 Halt 失败（FAIL-CLOSED）: {e}"));
                        tracing::error!("读取 settlement_gate_state 失败，FAIL-CLOSED: {e}");
                    }
                }
                Some(repo)
            }
            Err(e) => {
                tracing::error!("SettlementRepo 初始化失败，禁止 D1 结算: {e}");
                None
            }
        },
        None => {
            if deployment_env.is_production() {
                tracing::error!("production 缺少 TRADING_DATABASE_URL：禁止静默退化为内存结算");
            } else {
                tracing::warn!("TRADING_DATABASE_URL 未配置：结算仅内存模式（非 production）");
            }
            None
        }
    };

    // NEX-003 D6-B follow-up：启动时从 lifecycle WAL FAILED 终态幂等补齐缺失的
    // trade_failed_reversal 审计行（覆盖崩溃/审计失败导致的窗口）。不发告警。
    // 回放/写库失败必须 fail-closed：Halt + 启动失败返回 Err（生产不得继续）。
    if let (Some(repo), Some(report)) = (settlement_repo.as_ref(), lifecycle_report.as_ref()) {
        match repo
            .backfill_failed_reversal_audits_from_lifecycle(report)
            .await
        {
            Ok(restored) => {
                if restored > 0 {
                    tracing::warn!(
                        "FAILED 审计启动回放补齐完成：restored={}（source=replay）",
                        restored
                    );
                } else {
                    tracing::debug!("FAILED 审计启动回放：无缺失行");
                }
            }
            Err(e) => {
                let detail = format!("FAILED 审计启动回放补齐失败（FAIL-CLOSED）: {e}");
                tracing::error!("{detail}");
                trading_gate.halt(format!("failed_audit_replay: {e}"));
                return Err(detail.into());
            }
        }
    }

    // T-22-01：FillProjectionRepo（投影恢复用）。初始化失败时由 recovery 步骤 fail-closed。
    let projection_repo = db_url.as_deref().and_then(|url| {
        match FillProjectionRepo::from_conn_str(url, 4) {
            Ok(repo) => Some(repo),
            Err(e) => {
                tracing::error!("FillProjectionRepo 初始化失败（投影恢复将 fail-closed）: {e}");
                None
            }
        }
    });

    // P1-05：Early Gate 只检查恢复所需基础设施，不要求恢复步骤已完成。
    if deployment_env.is_production() {
        let early = EarlyStartupInputs {
            env: deployment_env,
            db_url_configured: db_url.is_some(),
            repository_ready,
            gate_state_readable,
        };
        if let Err(e) = evaluate_early_startup(&early) {
            tracing::error!("早期启动门禁拒绝（SRV-001）: {e}");
            trading_gate.halt(format!("startup_gate: {e}"));
            return Err(e.into());
        }
    }

    // ★ P0：初始化 FastExecutor，并完成 API Key / 钱包 / 网络预热。
    let mut fe = FastExecutor::new(wallet_mgr.clone(), clob_config.clone())?;

    if let Err(e) = fe.init_api_key(&address, &password).await {
        tracing::error!("FastExecutor API Key 初始化失败: {}", e);
        trading_gate.halt(format!("fast_executor_api_key_failed: {e}"));
        return Err(format!("FastExecutor API Key 初始化失败: {e}").into());
    }

    // P1-002：CLOB 网络健康检查，失败 FAIL-CLOSED
    if let Err(e) = fe.clob_client().health_check().await {
        tracing::error!("CLOB 网络健康检查失败: {}", e);
        trading_gate.halt(format!("clob_health_check_failed: {e}"));
        return Err(format!("CLOB 网络健康检查失败: {e}").into());
    }
    tracing::info!("CLOB 网络健康检查通过");

    // 获取 L2 API 凭证
    let api_creds = fe
        .clob_client()
        .api_creds()
        .ok_or("FastExecutor API Key missing")?
        .clone();

    tracing::info!("FastExecutor API Key、签名域、HTTP 连接、热钱包预热完成");

    // 解锁钱包用于 StateSync L2 请求签名
    let wallet = wallet_mgr.unlock(&address, &password)?;

    // NEX-002：production 启动前 allowance 双通道预检（fail-closed）。
    // 非 production（Paper/Test）跳过并明确告警；production 不得静默跳过。
    if deployment_env.is_production() {
        let preflight_cfg = AllowancePreflightConfig {
            chain_id,
            clob_host: clob_host.clone(),
            signature_type: clob_config.signature_type as u8,
            funder_address: clob_config.funder_address.clone(),
            wallet_address: address.clone(),
            polygon_rpc_url: env::var("POLYGON_RPC_URL").ok(),
            token_ids_raw: env::var("NEX_PREFLIGHT_TOKEN_IDS").ok(),
            // Production 只能使用 Unverified（官方未明确 CONDITIONAL-V2 缓存阈值，不猜阈值）。
            conditional_policy: ConditionalCachePolicy::Unverified,
        };
        match enforce_allowance_preflight(
            &preflight_cfg,
            &wallet,
            &api_creds,
            fe.clob_client().http_client(),
            &trading_gate,
        )
        .await
        {
            Ok(report) => {
                tracing::info!(
                    "allowance 预检通过: owner={}, signature_type={}, spenders_checked={}, token_ids_checked={}",
                    report.owner,
                    report.signature_type,
                    report.spenders_checked,
                    report.token_ids_checked
                );
            }
            Err(e) => {
                // enforce_allowance_preflight 已在内部调用 trading_gate.halt("allowance_preflight: ...")，此处不重复 halt。
                tracing::error!("allowance 预检失败（FAIL-CLOSED）: {e}");
                return Err(format!("allowance 预检失败: {e}").into());
            }
        }
    } else {
        tracing::warn!(
            "非 production 环境（{:?}）跳过 allowance 启动预检（NEX-002）；production 不可跳过",
            deployment_env
        );
    }

    // 保存 FastExecutor
    service.set_fast_executor(Arc::new(fe));

    tracing::info!("FastExecutor 已接入（亚秒级执行路径）");

    // StateSync 使用同一套认证上下文
    let state_sync = StateSync::new(
        &clob_host,
        "https://data-api.polymarket.com",
        &address,
        wallet.clone(),
        api_creds.clone(),
    );
    // ★ 获取启动时本地仓位与远端活动订单快照
    let local_positions = service.snapshot_positions().await;
    let local_pending_orders = service.snapshot_pending_exchange_order_ids();

    // ★ 4B：启动时执行一次完整远端状态对账 + 自动恢复（P0-007B）
    let (_, _, recovery) = state_sync
        .full_reconcile_with_recovery(&local_positions, &local_pending_orders)
        .await
        .map_err(|e| format!("启动 StateSync reconciliation 失败: {}", e))?;

    // 应用恢复计划，修复本地状态（成交补记 / 订单终态 / 仓位重建）
    if recovery.has_actions() {
        let report = service.apply_recovery(&recovery).await;
        tracing::info!(
            "StateSync 启动恢复计划: applied={}, skipped={}, failed={}",
            report.applied,
            report.skipped,
            report.failed
        );
        if report.failed > 0 {
            let detail = format!("启动恢复存在 {} 项失败（FAIL-CLOSED）", report.failed);
            tracing::error!("{detail}");
            trading_gate.halt(detail);
        }
        if report.applied == 0 && report.failed == 0 {
            tracing::warn!("启动恢复计划无实际应用项（全部 skipped），后续对账将复核");
        }
    }
    if recovery.has_unresolved() {
        tracing::error!(
            "StateSync 启动对账存在 {} 个无法分类的消失订单，保持 FAIL-CLOSED",
            recovery.unresolved_orders.len()
        );
    }

    // B2 / P1-009：in-doubt（下单结果未知）订单解析 —— 与 P1-031 预留重建共用一次拉取。
    // 绑定必须先于预留重建：绑定后订单进入 pending 集合，重建才按 exchange id 正确计额。
    // 启动时 OrderStore 为内存空态，in_doubt 正常为空；非空走同一解析路径（测试可注入）。
    let in_doubt = service.snapshot_in_doubt_orders();
    let mut in_doubt_unresolved = 0usize;
    let fetched_open_orders: Option<Vec<serde_json::Value>> = if !in_doubt.is_empty() {
        match state_sync.fetch_open_orders().await {
            Ok(open_orders) => Some(open_orders),
            Err(e) => {
                in_doubt_unresolved = in_doubt.len();
                tracing::error!(
                    "B2: 拉取 open orders 解析 in-doubt 失败，全部保持 unresolved（FAIL-CLOSED）: {e}"
                );
                None
            }
        }
    } else {
        None
    };
    if let Some(open_orders) = &fetched_open_orders {
        let known = service.snapshot_pending_exchange_order_ids();
        let resolution = state_sync.resolve_in_doubt_orders(&in_doubt, open_orders, &known);
        in_doubt_unresolved = resolution.unresolved.len();
        let bound = service.apply_in_doubt_resolution(&resolution);
        if bound > 0 {
            tracing::info!("B2: 启动 in-doubt 订单绑定远端 open order {bound} 项");
        }
        if in_doubt_unresolved > 0 {
            tracing::error!(
                "B2: 启动有 {in_doubt_unresolved} 个 in-doubt 订单无法唯一匹配，保持 unresolved（FAIL-CLOSED）"
            );
        }
    }

    // P1-031 / A2：重建远端仍 open 订单的预留额度（sync_position 清空 reserved 后）。
    // A2：重建失败必须 fail-closed —— 不得在预留不一致时进入 READY。
    let mut reserve_rebuild_ok = true;
    let rebuild_open_orders: Option<Vec<serde_json::Value>> = match fetched_open_orders {
        Some(o) => Some(o),
        None => match state_sync.fetch_open_orders().await {
            Ok(o) => Some(o),
            Err(e) => {
                reserve_rebuild_ok = false;
                tracing::error!(
                    "StateSync 重建 open 订单预留失败 —— FAIL-CLOSED，保持 TradingGate=Reconciling: {e}"
                );
                None
            }
        },
    };
    if let Some(open_orders) = &rebuild_open_orders {
        service.rebuild_open_order_reserves(open_orders);
        tracing::info!(
            "StateSync 已按 {} 个远端 open 订单重建预留额度",
            open_orders.len()
        );
    }

    // NEX-003 Stage 2C-3：把 lifecycle WAL 重放恢复的 FillLedger pending 恢复到
    // RiskEngine pending 暴露与 risk_state 净仓位（仅启动恢复；reserve_release=None，
    // 不写 WAL、不改 confirmed ledger、不调用 cancel）。
    // 放在 rebuild_open_order_reserves 之后、最终权威对账快照之前，让恢复的 pending
    // 暴露/净仓位进入随后的 StateSync 复核对账与 TradingGate 判定；失败 fail-closed Halt。
    match service.restore_pending_risk_from_ledger().await {
        Ok(n) => {
            tracing::info!(
                "Restored pending risk from lifecycle ledger: restored={}, pending_trades={}",
                n,
                service.fill_ledger().pending_len()
            );
        }
        Err(e) => {
            tracing::error!("恢复 pending 风控失败（FAIL-CLOSED）: {e}");
            trading_gate.halt(format!("pending_risk_restore: {e}"));
            return Err(e.into());
        }
    }

    // 恢复后再快照并重新对账，得到权威同步结论（驱动 TradingGate）
    let local_positions = service.snapshot_positions().await;
    let local_pending_orders = service.snapshot_pending_exchange_order_ids();
    let (pos_report, order_report) = state_sync
        .full_reconcile(&local_positions, &local_pending_orders)
        .await
        .map_err(|e| format!("启动 StateSync 恢复后复核对账失败: {}", e))?;

    tracing::info!(
    "StateSync 启动对账完成: positions_in_sync={}, orders_in_sync={}, position_diffs={}, order_diffs={}",
    pos_report.in_sync,
    order_report.in_sync,
    pos_report.diffs.len(),
    order_report.diffs.len(),
);
    // ★ 只有持仓和订单都完全同步，才允许进入 READY（决策逻辑见 TradingGate::reconcile_complete，可单测）。
    // A2：预留重建失败时**强制**不进入 READY（fail-closed）。
    // B2：存在 unresolved（含 in-doubt 未唯一命中）→ 订单视为未同步，同样不进入 READY。
    let unresolved_total = recovery.unresolved_orders.len() + in_doubt_unresolved;
    let (pos_ok, ord_ok) =
        gate_after_reconcile(pos_report.in_sync, order_report.in_sync, reserve_rebuild_ok, unresolved_total);
    trading_gate.reconcile_complete(pos_ok, ord_ok);
    if !reserve_rebuild_ok {
        tracing::error!("StateSync 启动预留重建失败，TradingGate 保持 Reconciling（FAIL-CLOSED）");
    } else if unresolved_total > 0 {
        tracing::error!(
            "StateSync 启动存在 {unresolved_total} 个 unresolved 订单（含 in-doubt），TradingGate 保持非 READY（FAIL-CLOSED）"
        );
    }
    if trading_gate.state() == TradingGateState::Ready {
        tracing::info!("StateSync 启动对账通过，TradingGate -> READY");
    } else {
        tracing::error!(
        "StateSync 启动对账未通过，保持 TradingGate=Reconciling: positions_in_sync={}, orders_in_sync={}",
        pos_report.in_sync,
        order_report.in_sync,
    );
    }

    // SRV-002：READY 前的完整恢复门禁。T-22 / MT-P3-04 起，WAL/投影/PnL/未完成
    // settlement 恢复均来自真实检查；任一步 Failed → production fail-closed。
    let state_sync_ok = pos_report.in_sync
        && order_report.in_sync
        && reserve_rebuild_ok
        && unresolved_total == 0
        && trading_gate.state() != TradingGateState::Halted;
    let state_sync_detail = format!(
        "positions_in_sync={}, orders_in_sync={}, reserve_rebuild_ok={}, unresolved={}",
        pos_report.in_sync, order_report.in_sync, reserve_rebuild_ok, unresolved_total
    );

    // T-22 / MT-P3-04 / NEX-003 Stage 2C-2：启动恢复三项（含 lifecycle 状态对账/pending 超龄 Halt）。
    let account_id = address.to_lowercase();
    let recovery_input = StartupRecoveryInput {
        wal_report: wal_report.as_ref(),
        projection_repo: projection_repo.as_ref(),
        settlement_repo: settlement_repo.as_deref(),
        account_id: &account_id,
    };
    let recovery_result = run_startup_recovery_with_lifecycle(
        &recovery_input,
        lifecycle_report.as_ref(),
        Some(pending_max_age_secs),
        None,
    )
    .await;
    if let Some(total) = recovery_result.daily_pnl {
        let level = risk_engine.report_pnl(total);
        tracing::info!("runtime_pnl_recovery: 恢复当日 PnL={total:.6}, breach={level:?}");
        if level == BreachLevel::Halted {
            trading_gate.halt(format!(
                "runtime_pnl_recovery: 恢复后日亏达到 Halt 阈值 (daily_pnl={total:.6})"
            ));
        }
    }
    let steps = recovery_steps(
        state_sync_ok,
        &state_sync_detail,
        wal_step,
        recovery_result.fill_projection,
        recovery_result.runtime_pnl,
        recovery_result.settlement,
    );
    if !deployment_env.is_production() {
        for step in &steps {
            if !matches!(step.status, StepStatus::Ok) {
                tracing::warn!("非 production：启动步骤 {} 未通过/未实现", step.name);
            }
        }
    }
    let recovery = StartupInputs {
        env: deployment_env,
        db_url_configured: db_url.is_some(),
        repository_ready,
        gate_state_readable,
        halted: trading_gate.state() == TradingGateState::Halted,
        steps,
    };
    if let Err(e) = evaluate_startup(&recovery) {
        tracing::error!("启动恢复门禁拒绝（SRV-002）: {e}");
        trading_gate.halt(format!("startup_recovery_gate: {e}"));
        return Err(e.into());
    }

    // P1-007：StateSync 后台周期对账（每 30s），断线/差异自动告警
    let service = Arc::new(service);

    // DEC-0007 / T-02：致命关闭的生命周期管理层。
    // 顺序：TradingGate 已在 halt_persisted 中关闭 → 置 fatal（消费循环退出）
    //      → best-effort sidecar → 非零退出。底层库不得自行 exit。
    {
        let svc = service.clone();
        tokio::spawn(async move {
            let event = svc.fatal_shutdown().wait().await;
            let path = std::env::var("TRADING_HALT_SIDECAR_PATH")
                .ok()
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(|| "halt_sidecar.json".to_string());
            if let Err(e) = polymarket_rust::fast::fatal_shutdown::write_sidecar(
                std::path::Path::new(&path),
                &event,
            ) {
                tracing::error!("FATAL: 写 sidecar 失败（继续退出）path={path}: {e}");
            }
            tracing::error!(
                "FATAL: durable Halt 无法确认，停止交易并退出（code=70）trade_id={} reason={}",
                event.trade_id,
                event.reason
            );
            std::process::exit(70);
        });
    }

    let state_sync = Arc::new(state_sync);
    {
        let svc = service.clone();
        let ss = state_sync.clone();
        let tg = trading_gate.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(std::time::Duration::from_secs(30));
            loop {
                tick.tick().await;
                let local_positions = svc.snapshot_positions().await;
                let local_orders = svc.snapshot_pending_exchange_order_ids();
                match ss
                    .full_reconcile_with_recovery(&local_positions, &local_orders)
                    .await
                {
                    Ok((pos, ord, recovery)) => {
                        // B2 / P1-009：in-doubt（下单结果未知）订单解析 —— 与预留重建共用一次拉取。
                        // 绑定先于 apply_recovery / 预留重建：绑定不改变预留，重建按 pending 集合计额。
                        let in_doubt = svc.snapshot_in_doubt_orders();
                        let mut in_doubt_unresolved = 0usize;
                        let mut fetched_open_orders: Option<Vec<serde_json::Value>> = None;
                        if !in_doubt.is_empty() {
                            match ss.fetch_open_orders().await {
                                Ok(open_orders) => fetched_open_orders = Some(open_orders),
                                Err(e) => {
                                    in_doubt_unresolved = in_doubt.len();
                                    tracing::error!(
                                        "B2: 拉取 open orders 解析 in-doubt 失败，全部保持 unresolved（FAIL-CLOSED）: {e}"
                                    );
                                }
                            }
                        }
                        if let Some(open_orders) = &fetched_open_orders {
                            let known = svc.snapshot_pending_exchange_order_ids();
                            let resolution =
                                ss.resolve_in_doubt_orders(&in_doubt, open_orders, &known);
                            in_doubt_unresolved = resolution.unresolved.len();
                            let bound = svc.apply_in_doubt_resolution(&resolution);
                            if bound > 0 {
                                tracing::info!("B2: in-doubt 订单绑定远端 open order {bound} 项");
                            }
                            if in_doubt_unresolved > 0 {
                                tracing::error!(
                                    "B2: {in_doubt_unresolved} 个 in-doubt 订单无法唯一匹配，保持 unresolved（FAIL-CLOSED）"
                                );
                            }
                        }

                        // P1-032：后台对账发现差异 → 先降级 TradingGate 停新单（FAIL-CLOSED）。
                        // reconcile_complete 不会覆盖 Halted（halt 是闩锁），差异时把 Ready→Reconciling。
                        // B2：in-doubt 未唯一命中同样停新单（状态未知不放行新单）。
                        if !pos.in_sync || !ord.in_sync || in_doubt_unresolved > 0 {
                            tg.reconcile_complete(false, false);
                            tracing::warn!(
                                "StateSync 后台对账发现差异，TradingGate -> Reconciling（停新单）: positions_in_sync={}, orders_in_sync={}, in_doubt_unresolved={}",
                                pos.in_sync,
                                ord.in_sync,
                                in_doubt_unresolved,
                            );
                        }

                        // P0-007B：后台对账自动恢复（成交补记 / 订单终态 / 仓位重建）
                        let mut applied = 0usize;
                        // A2：预留重建失败标记（fail-closed，不进入 READY）
                        let mut rebuild_failed = false;
                        if recovery.has_actions() {
                            let report = svc.apply_recovery(&recovery).await;
                            applied = report.applied;
                            tracing::info!(
                                "StateSync 后台对账恢复: applied={}, skipped={}, failed={}",
                                report.applied,
                                report.skipped,
                                report.failed
                            );
                            if report.failed > 0 {
                                rebuild_failed = true;
                                tracing::error!(
                                    "StateSync 后台恢复存在 {} 项失败，保持 FAIL-CLOSED",
                                    report.failed
                                );
                            }
                        }
                        if recovery.has_unresolved() {
                            tracing::warn!(
                                "StateSync 后台对账存在 {} 个无法分类的消失订单",
                                recovery.unresolved_orders.len()
                            );
                        }

                        // G4 / P1-RISK-007：若发生仓位重建（sync_position 清空了这些 token
                        // 的 reserved），按远端 open 订单**只重建这些 token** 的预留，
                        // 避免对未清空 token 重复累加（rebuild_reserve 为累加语义）。
                        let rebuilt_tokens: std::collections::HashSet<String> = recovery
                            .actions
                            .iter()
                            .filter_map(|a| match a {
                                polymarket_rust::fast::state_sync::RecoveryAction::RebuildPosition {
                                    token_id,
                                    ..
                                } => Some(token_id.clone()),
                                _ => None,
                            })
                            .collect();
                        if !rebuilt_tokens.is_empty() {
                            // B2：优先复用 in-doubt 解析时拉取的 open orders（同一份远端快照）
                            let open_orders = match fetched_open_orders.take() {
                                Some(o) => Some(o),
                                None => match ss.fetch_open_orders().await {
                                    Ok(o) => Some(o),
                                    Err(e) => {
                                        rebuild_failed = true;
                                        tracing::error!(
                                            "StateSync 后台重建 open 订单预留失败 —— FAIL-CLOSED，保持 TradingGate=Reconciling: {e}"
                                        );
                                        None
                                    }
                                },
                            };
                            if let Some(open_orders) = &open_orders {
                                svc.rebuild_open_order_reserves_filtered(
                                    open_orders,
                                    Some(&rebuilt_tokens),
                                );
                            }
                        }

                        // P1-032：发生过差异或恢复动作后，复核对账确认一致才回 Ready。
                        // apply_recovery 改了本地状态，需重新快照后再对账，否则拿的是旧快照。
                        // B2：in_doubt_unresolved>0 同样触发复核且不得回 Ready。
                        if !pos.in_sync
                            || !ord.in_sync
                            || applied > 0
                            || recovery.has_unresolved()
                            || rebuild_failed
                            || in_doubt_unresolved > 0
                        {
                            let local_positions = svc.snapshot_positions().await;
                            let local_orders = svc.snapshot_pending_exchange_order_ids();
                            match ss.full_reconcile(&local_positions, &local_orders).await {
                                Ok((pos2, ord2)) => {
                                    // A2 + B2 统一闸门决策（fail-closed，可单测）：
                                    // 预留重建失败 → (false,false)；unresolved>0 → 订单不进 READY。
                                    let unresolved_total = recovery.unresolved_orders.len()
                                        + in_doubt_unresolved;
                                    let (p_ok, o_ok) = gate_after_reconcile(
                                        pos2.in_sync,
                                        ord2.in_sync,
                                        !rebuild_failed,
                                        unresolved_total,
                                    );
                                    tg.reconcile_complete(p_ok, o_ok);
                                    if rebuild_failed {
                                        tracing::error!(
                                            "StateSync 后台预留重建失败，TradingGate 保持 Reconciling（FAIL-CLOSED）"
                                        );
                                    } else if unresolved_total > 0 {
                                        tracing::warn!(
                                            "StateSync 后台存在 {unresolved_total} 个 unresolved 订单（含 in-doubt），TradingGate 保持非 READY"
                                        );
                                    }
                                    if p_ok && o_ok {
                                        tracing::info!(
                                            "StateSync 后台对账复核一致，TradingGate -> Ready"
                                        );
                                    } else {
                                        tracing::warn!(
                                            "StateSync 后台对账复核仍不一致，保持 Reconciling: positions_in_sync={}, orders_in_sync={}, unresolved={}",
                                            pos2.in_sync,
                                            ord2.in_sync,
                                            unresolved_total,
                                        );
                                    }
                                }
                                Err(e) => {
                                    tracing::error!("StateSync 后台恢复后复核对账失败: {e}");
                                    // 复核失败 FAIL-CLOSED：保持/降级 Reconciling，不擅自回 Ready
                                    tg.reconcile_complete(false, false);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        tracing::error!("StateSync 后台对账失败: {e}");
                        // P1-032：后台对账本身失败（网络/认证），同样 FAIL-CLOSED 降级停新单，
                        // 避免在「状态未知」时继续放行新单。
                        tg.reconcile_complete(false, false);
                    }
                }
            }
        });
    }

    // P0-014：MarketEventPoller → ExecutionService 事件消费链接线。
    // 默认禁用：sandbox 无外网，且需先确认「路径 A/B 记账归属」决策（见 MASTER_TASKS.md）。
    // 启用：MARKET_EVENTS_ENABLED=1
    if matches!(
        env::var("MARKET_EVENTS_ENABLED").as_deref(),
        Ok("1") | Ok("true")
    ) {
        // P0-EXEC-004：监控 token 列表来源（env 覆盖优先，其次 MarketDiscovery 注册表）
        let token_ids: Vec<String> = match env::var("MARKET_EVENTS_TOKEN_IDS") {
            Ok(csv) => csv
                .split(',')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect(),
            Err(_) => {
                let registry_path = env::var("MARKET_EVENTS_REGISTRY")
                    .unwrap_or_else(|_| "./data/market_registry.json".to_string());
                match MarketEventPoller::load_token_ids_from_registry(&registry_path) {
                    Ok(ids) => ids,
                    Err(e) => {
                        tracing::error!(
                            "MarketEventPoller: 读取监控 token 注册表失败（禁止空列表启动）: {e}"
                        );
                        return Err(format!(
                            "MarketEventPoller 已启用但注册表读取失败 ({registry_path}): {e}"
                        )
                        .into());
                    }
                }
            }
        };
        if token_ids.is_empty() {
            return Err(
                "MarketEventPoller 已启用但监控 token 列表为空（禁止启动）".into(),
            );
        }
        tracing::info!("MarketEventPoller 监控 token 数: {}", token_ids.len());

        // P0-EXEC-004：挂载 L2 认证（/data/trades、/data/orders 需 HMAC 头）
        // P0-RISK-004 / Phase 1：Poller 是**纯事件生产者**，不再持有 FillLedger。
        // 结算事实只能经 `consume_trade_events` → `apply_settlement` 唯一入口消费。
        let poller = Arc::new(
            MarketEventPoller::new(&clob_host)
                .with_l2_auth(wallet.clone(), api_creds.clone())
                .with_owner_address(address.clone()),
        );

        // 消费循环：Trade 事件 → on_market_trade
        {
            let svc = service.clone();
            let rx = poller.subscribe();
            tokio::spawn(consume_trade_events(svc, rx));
        }

        // 轮询循环：每 2s tick 一次；轮询失败 FAIL-CLOSED 降级 TradingGate
        {
            let p = poller.clone();
            let tg = trading_gate.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(2));
                loop {
                    tick.tick().await;
                    let outcome = p.tick(&token_ids).await;
                    if outcome.should_degrade() {
                        tracing::error!(
                            "MarketEventPoller 轮询失败 {} 次（{} tokens），FAIL-CLOSED 降级 TradingGate",
                            outcome.poll_errors,
                            outcome.tokens
                        );
                        tg.reconcile_complete(false, false);
                    }
                }
            });
        }

        tracing::info!("MarketEventPoller 已接线（MARKET_EVENTS_ENABLED=1）");
    }

    // 启动 gRPC server
    serve(service, &addr).await?;

    Ok(())
}

/// 解析钱包密码（P1-11）。
///
/// - 文件已配置：读取失败或内容为空 **必须失败**（不得静默回退 env）；
/// - 文件未配置：回退 `WALLET_PASSWORD`（可为空，由上层 fail-closed）。
///
/// 抽为纯函数便于单测（不触碰全局环境变量）。
fn resolve_password(
    file_content: Option<Result<String, String>>,
    env_password: String,
) -> Result<String, String> {
    match file_content {
        Some(Ok(content)) => {
            let trimmed = content.trim();
            if trimmed.is_empty() {
                return Err("WALLET_PASSWORD_FILE 已配置但内容为空".into());
            }
            Ok(trimmed.to_string())
        }
        Some(Err(e)) => Err(e),
        None => Ok(env_password.trim().to_string()),
    }
}

/// 读取钱包密码（P0-002 / P1-11）。
///
/// 仅当 `WALLET_PASSWORD_FILE` **未配置**时才回退 `WALLET_PASSWORD`；
/// 已配置但读取失败/为空 → 启动失败。
fn load_wallet_password() -> Result<String, String> {
    let file = env::var("WALLET_PASSWORD_FILE")
        .ok()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .map(|path| {
            std::fs::read_to_string(&path)
                .map_err(|e| format!("WALLET_PASSWORD_FILE 已配置但读取失败 ({path}): {e}"))
        });
    resolve_password(file, env::var("WALLET_PASSWORD").unwrap_or_default())
}

/// T12-05：`TRADING_REQUIRE_SETTLEMENT_IDENTITY` 解析（默认 false）。
///
/// 接受 `1/true`（忽略大小写）与 `0/false`/空；其他值返回错误（启动失败）。
fn parse_require_settlement_identity(raw: Option<&str>) -> Result<bool, String> {
    match raw.map(str::trim) {
        None | Some("") | Some("0") => Ok(false),
        Some(v) if v.eq_ignore_ascii_case("false") => Ok(false),
        Some(v) if v == "1" || v.eq_ignore_ascii_case("true") => Ok(true),
        Some(v) => Err(format!(
            "TRADING_REQUIRE_SETTLEMENT_IDENTITY 非法值: {v}（允许 0/1/true/false）"
        )),
    }
}

/// NEX-003 Stage 2C-2：`NEX003_PENDING_MAX_AGE_SECS` 解析（未设置用默认 300 秒）。
///
/// 显式设置为空/非数字/0/overflow → 返回 Err（调用方 fail-closed：error + Halt + 启动退出），
/// 绝不静默回落默认值。
fn parse_pending_max_age_secs(raw: Option<&str>) -> Result<u64, String> {
    match raw {
        None => Ok(DEFAULT_PENDING_MAX_AGE_SECS),
        Some(v) => {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                return Err(
                    "NEX003_PENDING_MAX_AGE_SECS 已设置但为空（允许不设置以使用默认值）".into(),
                );
            }
            match trimmed.parse::<u64>() {
                Ok(secs) if secs > 0 => Ok(secs),
                Ok(_) => Err("NEX003_PENDING_MAX_AGE_SECS 必须 > 0".into()),
                Err(e) => Err(format!("NEX003_PENDING_MAX_AGE_SECS 解析失败: {e}")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        bootstrap_fill_wal, parse_pending_max_age_secs, parse_require_settlement_identity,
        resolve_password,
    };
    use polymarket_rust::fast::fill_records::FillLedger;
    use polymarket_rust::fast::fill_wal::{
        FillFact, FillWal, TradeLifecycleFact, TradeLifecycleWal, LIFECYCLE_WAL_SCHEMA_VERSION,
    };
    use polymarket_rust::fast::startup_gate::{
        evaluate_startup, recovery_steps, DeploymentEnv, ExchangeTrades, ExchangeTradesProvider,
        StartupError, StartupInputs, StepStatus,
    };
    use polymarket_rust::fast::state_sync::RemoteTrade;

    #[test]
    fn require_settlement_identity_flag_semantics() {
        assert!(!parse_require_settlement_identity(None).unwrap());
        assert!(!parse_require_settlement_identity(Some("")).unwrap());
        assert!(!parse_require_settlement_identity(Some("0")).unwrap());
        assert!(!parse_require_settlement_identity(Some("FALSE")).unwrap());
        assert!(parse_require_settlement_identity(Some("1")).unwrap());
        assert!(parse_require_settlement_identity(Some(" True ")).unwrap());
        assert!(parse_require_settlement_identity(Some("yes")).is_err());
        assert!(parse_require_settlement_identity(Some("2")).is_err());
    }

    #[test]
    fn secret_file_takes_priority_and_trims() {
        assert_eq!(
            resolve_password(
                Some(Ok("  supersecret\n".to_string())),
                "env-pass".to_string()
            )
            .unwrap(),
            "supersecret"
        );
    }

    #[test]
    fn secret_missing_falls_back_to_env() {
        assert_eq!(
            resolve_password(None, "env-pass".to_string()).unwrap(),
            "env-pass"
        );
    }

    #[test]
    fn secret_configured_read_error_fails_without_fallback() {
        let err = resolve_password(
            Some(Err("permission denied".to_string())),
            "env-pass".to_string(),
        )
        .unwrap_err();
        assert!(err.contains("permission denied"), "{err}");
    }

    #[test]
    fn secret_configured_empty_fails_without_fallback() {
        assert!(resolve_password(Some(Ok("   \n\t".to_string())), "env-pass".to_string()).is_err());
    }

    #[test]
    fn both_missing_returns_empty_for_upper_layer_fail_closed() {
        assert_eq!(resolve_password(None, String::new()).unwrap(), "");
    }

    // ========================================================================
    // T-21 / P0-02：FillWal completeness 接线 + 启动门禁
    // ========================================================================

    fn t21_fact(trade_id: &str, token_id: &str, price: f64, size: f64) -> FillFact {
        FillFact {
            account_id: "acct-t21".into(),
            trade_id: trade_id.into(),
            exchange_order_id: format!("ex-{trade_id}"),
            client_order_id: Some(format!("cli-{trade_id}")),
            direction: Some("BUY_YES".into()),
            token_id: token_id.into(),
            side: "BUY".into(),
            limit_price: price,
            filled_price: price,
            size,
            fee: 0.0,
            fee_rate_bps: Some(0),
            filled_at: 1_700_000_000,
        }
    }

    fn t21_remote(trade_id: &str, token_id: &str, price: f64, size: f64) -> RemoteTrade {
        RemoteTrade {
            id: trade_id.into(),
            taker_order_id: format!("ex-{trade_id}"),
            maker_order_id: String::new(),
            side: "BUY".into(),
            price: serde_json::json!(price.to_string()),
            size: serde_json::json!(size.to_string()),
            asset_id: token_id.into(),
            // NEX-003 Stage 2A：RemoteTrade 新增 status 字段（测试构造最小适配）。
            status: "MATCHED".into(),
        }
    }

    fn t21_wal(facts: &[FillFact]) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        let wal = FillWal::open(&path).unwrap();
        for fact in facts {
            wal.append_fill(fact).unwrap();
        }
        (dir, path)
    }

    struct T21MockProvider {
        result: Result<Vec<RemoteTrade>, String>,
    }

    impl ExchangeTradesProvider for T21MockProvider {
        fn fetch_trades(
            &self,
            _account_id: &str,
            _token_id: &str,
        ) -> Result<ExchangeTrades, String> {
            match &self.result {
                Ok(trades) => Ok(ExchangeTrades {
                    trades: trades.clone(),
                    history_complete: true,
                }),
                Err(err) => Err(err.clone()),
            }
        }
    }

    fn t21_bootstrap(
        path: Option<&str>,
        provider: &T21MockProvider,
        env: DeploymentEnv,
    ) -> Result<super::FillWalBootstrapOutcome, StartupError> {
        let ledger = FillLedger::new();
        bootstrap_fill_wal(path, &ledger, provider, env)
    }

    #[test]
    fn t21_complete_wal_yields_ok_step_and_gate_can_continue() {
        let fact = t21_fact("tr-ok", "tok-1", 0.5, 10.0);
        let (_dir, path) = t21_wal(&[fact]);
        let provider = T21MockProvider {
            result: Ok(vec![t21_remote("tr-ok", "tok-1", 0.5, 10.0)]),
        };
        let outcome = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Production,
        )
        .expect("complete WAL should bootstrap");
        assert_eq!(outcome.step, StepStatus::Ok);
        assert!(outcome.wal.is_some());

        let steps = recovery_steps(
            true,
            "",
            outcome.step,
            StepStatus::Ok,
            StepStatus::Ok,
            StepStatus::Ok,
        );
        let input = StartupInputs {
            env: DeploymentEnv::Production,
            db_url_configured: true,
            repository_ready: true,
            gate_state_readable: true,
            halted: false,
            steps,
        };
        // T-22 后三项 recovery 已接线；本测试只证明 completeness 通过时
        // fill_wal_replay 不再是 blocker（其余步骤以 Ok 注入）。
        assert_eq!(
            evaluate_startup(&input),
            Ok(()),
            "completeness 通过且其余恢复步骤 Ok 时应允许进入 READY"
        );
    }

    #[test]
    fn t21_completeness_gap_blocks_production_and_fails_paper() {
        let fact = t21_fact("tr-1", "tok-1", 0.5, 10.0);
        let (_dir, path) = t21_wal(&[fact]);
        let provider = T21MockProvider {
            result: Ok(vec![
                t21_remote("tr-1", "tok-1", 0.5, 10.0),
                t21_remote("tr-missing", "tok-1", 0.5, 5.0),
            ]),
        };

        let err = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Production,
        )
        .expect_err("gap must block production");
        match err {
            StartupError::WalUnavailable(detail) => {
                assert!(detail.contains("tr-missing"), "{detail}");
            }
            other => panic!("expected WalUnavailable, got {other:?}"),
        }

        let paper = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Paper,
        )
        .expect("paper should continue with Failed step");
        match paper.step {
            StepStatus::Failed(detail) => assert!(detail.contains("tr-missing"), "{detail}"),
            other => panic!("expected Failed step, got {other:?}"),
        }
        assert!(paper.wal.is_some(), "paper 应仍挂载 WAL 以便继续");
    }

    #[test]
    fn t21_completeness_unknown_blocks_production_and_fails_paper() {
        let fact = t21_fact("tr-1", "tok-1", 0.5, 10.0);
        let (_dir, path) = t21_wal(&[fact]);
        let provider = T21MockProvider {
            result: Err("401 unauthorized".into()),
        };

        let err = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Production,
        )
        .expect_err("unknown must block production");
        match err {
            StartupError::WalUnavailable(detail) => assert!(detail.contains("401"), "{detail}"),
            other => panic!("expected WalUnavailable, got {other:?}"),
        }

        let paper = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Paper,
        )
        .expect("paper should continue with Failed step");
        match paper.step {
            StepStatus::Failed(detail) => assert!(detail.contains("401"), "{detail}"),
            other => panic!("expected Failed step, got {other:?}"),
        }
    }

    #[test]
    fn t21_corrupt_wal_blocks_production() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fills.wal");
        {
            let wal = FillWal::open(&path).unwrap();
            wal.append_fill(&t21_fact("tr-corrupt", "tok-1", 0.5, 10.0))
                .unwrap();
        }
        // 篡改已写入事实但不更新 sha256 → checksum 不匹配，必须 fail-closed。
        let content = std::fs::read_to_string(&path).unwrap();
        let tampered = content.replace("\"size\":10.0", "\"size\":99.0");
        assert_ne!(content, tampered, "篡改必须命中 size 字段");
        std::fs::write(&path, tampered).unwrap();
        let provider = T21MockProvider {
            result: Ok(vec![]),
        };

        let err = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Production,
        )
        .expect_err("corrupt WAL must block production");
        match err {
            StartupError::WalUnavailable(detail) => {
                assert!(detail.contains("checksum"), "{detail}")
            }
            other => panic!("expected WalUnavailable, got {other:?}"),
        }

        let paper = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Paper,
        )
        .expect("paper should continue with Failed step");
        match paper.step {
            StepStatus::Failed(detail) => assert!(detail.contains("checksum"), "{detail}"),
            other => panic!("expected Failed step, got {other:?}"),
        }
    }

    #[test]
    fn t21_missing_wal_path_blocks_production() {
        let provider = T21MockProvider {
            result: Ok(vec![]),
        };
        let err = t21_bootstrap(None, &provider, DeploymentEnv::Production)
            .expect_err("production without WAL path must fail");
        match err {
            StartupError::WalUnavailable(detail) => {
                assert!(detail.contains("TRADING_FILL_WAL_PATH"), "{detail}")
            }
            other => panic!("expected WalUnavailable, got {other:?}"),
        }

        let paper = t21_bootstrap(None, &provider, DeploymentEnv::Paper)
            .expect("paper may run without WAL");
        assert!(matches!(paper.step, StepStatus::Unavailable(_)));
        assert!(paper.wal.is_none());
    }

    // ========================================================================
    // NEX-003 Stage 2C-2：lifecycle WAL sidecar 启动装配 / pending 超龄环境变量
    // ========================================================================

    #[test]
    fn pending_max_age_env_parsing_fail_closed() {
        assert_eq!(parse_pending_max_age_secs(None), Ok(300));
        assert_eq!(parse_pending_max_age_secs(Some(" 300 ")), Ok(300));
        assert_eq!(parse_pending_max_age_secs(Some("1")), Ok(1));
        for bad in ["", "   ", "0", "-1", "abc", "1.5", "999999999999999999999999"] {
            let err = parse_pending_max_age_secs(Some(bad))
                .unwrap_err();
            assert!(
                err.contains("NEX003_PENDING_MAX_AGE_SECS"),
                "bad={bad:?} err={err}"
            );
        }
    }

    #[test]
    fn t21c2_bootstrap_loads_lifecycle_sidecar_and_restores_pending() {
        let fact = t21_fact("tr-lc-pend", "tok-1", 0.5, 10.0);
        let (_dir, path) = t21_wal(&[fact]);
        // sidecar 路径与 service/set_fill_wal 约定一致：path.with_extension("lifecycle.wal")
        let lifecycle_path = path.with_extension("lifecycle.wal");
        {
            let lw = TradeLifecycleWal::open(&lifecycle_path).unwrap();
            lw.append_event(&TradeLifecycleFact::new(
                "acct-t21",
                "tr-lc-pend",
                polymarket_rust::fast::trade_lifecycle::TradeStatus::Matched,
            ))
            .unwrap();
        }
        let provider = T21MockProvider {
            result: Ok(vec![t21_remote("tr-lc-pend", "tok-1", 0.5, 10.0)]),
        };
        let ledger = FillLedger::new();
        let outcome = bootstrap_fill_wal(
            Some(path.to_str().unwrap()),
            &ledger,
            &provider,
            DeploymentEnv::Production,
        )
        .expect("lifecycle sidecar 合法 + completeness 通过应成功");
        assert_eq!(outcome.step, StepStatus::Ok);
        let lc = outcome
            .lifecycle_report
            .expect("outcome 必须携带 lifecycle_report");
        assert_eq!(lc.total_records, 1);
        assert_eq!(
            lc.records[0].status,
            polymarket_rust::fast::trade_lifecycle::TradeStatus::Matched
        );
        // 账本按 MATCHED 重建：pending 而非 confirmed
        assert_eq!(ledger.pending_len(), 1);
        assert!(ledger.has_pending("tr-lc-pend"));
        assert_eq!(ledger.len(), 0);
        assert!(!ledger.has_trade("tr-lc-pend"));
    }

    #[test]
    fn t21c2_corrupt_lifecycle_sidecar_blocks_production_and_fails_paper() {
        let fact = t21_fact("tr-lc-bad", "tok-1", 0.5, 10.0);
        let (_dir, path) = t21_wal(&[fact]);
        let lifecycle_path = path.with_extension("lifecycle.wal");
        // 非法 JSON 行（末尾有换行但 checksum/结构损坏）
        std::fs::write(
            &lifecycle_path,
            format!("{{\"v\":{LIFECYCLE_WAL_SCHEMA_VERSION},\"seq\":1,\"sha256\":\"deadbeef\",\"payload\":{{}}}}\n"),
        )
        .unwrap();
        let provider = T21MockProvider {
            result: Ok(vec![t21_remote("tr-lc-bad", "tok-1", 0.5, 10.0)]),
        };

        let err = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Production,
        )
        .expect_err("corrupt lifecycle sidecar 必须阻止 production 启动");
        match err {
            StartupError::WalUnavailable(detail) => {
                assert!(detail.contains("生命周期 WAL"), "{detail}");
            }
            other => panic!("expected WalUnavailable, got {other:?}"),
        }

        let paper = t21_bootstrap(
            Some(path.to_str().unwrap()),
            &provider,
            DeploymentEnv::Paper,
        )
        .expect("paper 可携带 Failed step 继续");
        match paper.step {
            StepStatus::Failed(detail) => assert!(detail.contains("生命周期 WAL"), "{detail}"),
            other => panic!("expected Failed step, got {other:?}"),
        }
    }
}
