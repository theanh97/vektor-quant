//! Vektor Execution Engine Orchestrator (`vektor-bin`).
//! Wires the sub-50ms Hot Path (`collector -> state -> strategy -> simulator -> risk -> executor`)
//! and the non-blocking Cold Path (`accounting`).

use alloy_primitives::{B256, U256};
use arc_swap::ArcSwap;
use std::sync::Arc;
use tracing::info;
use vektor_accounting::spawn_accounting_writer;
use vektor_collector::{BlockCollector, BlockHeaderEvent};
use vektor_common::{base, AccountingEvent, BaseGasParams, DexType, RuntimeConfig};
use vektor_control_plane::{build_router, ControlPlaneState};
use vektor_discovery::{TokenSafetyFilter, TokenSafetyVerdict};
use vektor_executor::{prepare_execution, NonceManager};
use vektor_risk::RiskManager;
use vektor_state::{ConcentratedPool, PoolState, StateManager};
use vektor_strategy::find_optimal_two_pool_arb;

fn sqrt_price_from_usd(eth_usd: f64) -> U256 {
    let raw_price = eth_usd / 1e12_f64;
    let q96 = (1u128 << 96) as f64;
    U256::from((raw_price.sqrt() * q96) as u128)
}

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let config = Arc::new(ArcSwap::from_pointee(RuntimeConfig::default()));
    let state = StateManager::new();
    let safety_filter = TokenSafetyFilter::new(0);
    let risk = Arc::new(RiskManager::new(Arc::clone(&config)));
    let nonce_manager = NonceManager::new(0);
    let (accounting, accounting_task) = spawn_accounting_writer(1_024);
    let (mut collector, mut rx) = BlockCollector::new(256, config.load().max_node_lag_ms);

    let operator_token =
        std::env::var("CONTROL_PLANE_JWT_SECRET").unwrap_or_else(|_| "dev-operator-token".into());
    let tg_chat_id = std::env::var("TELEGRAM_ALLOWED_CHAT_ID")
        .ok()
        .and_then(|v| v.parse::<i64>().ok())
        .unwrap_or(0);
    let cp_state = ControlPlaneState::new(
        Arc::clone(&config),
        Arc::clone(&risk),
        operator_token,
        tg_chat_id,
    );

    info!(
        chain_id = base::CHAIN_ID,
        shadow_mode = config.load().shadow_mode,
        "Vektor Execution Engine initialized"
    );

    // Seed Base WETH/USDC Uniswap v3 & Aerodrome Slipstream CL states (Shadow Mode self-check)
    assert_eq!(safety_filter.evaluate(base::WETH, None), TokenSafetyVerdict::Safe);
    assert_eq!(safety_filter.evaluate(base::USDC, None), TokenSafetyVerdict::Safe);

    state.upsert_pool(PoolState::Concentrated(ConcentratedPool {
        address: base::UNIV3_WETH_USDC_500,
        dex_type: DexType::UniswapV3,
        token0: base::WETH,
        token1: base::USDC,
        sqrt_price_x96: sqrt_price_from_usd(3_000.0),
        liquidity: 85_000_000_000_000_000,
        fee_pips: 500,
    }));
    state.upsert_pool(PoolState::Concentrated(ConcentratedPool {
        address: base::AERO_CL_WETH_USDC,
        dex_type: DexType::AerodromeCL,
        token0: base::WETH,
        token1: base::USDC,
        sqrt_price_x96: sqrt_price_from_usd(3_018.0),
        liquidity: 85_000_000_000_000_000,
        fee_pips: 123,
    }));

    collector.on_header(BlockHeaderEvent {
        number: 67_945_200,
        hash: B256::repeat_byte(0xAA),
        parent_hash: B256::repeat_byte(0x99),
        timestamp: 1_765_200_000,
        base_fee_per_gas: 5_000_000,
        ingest_latency_ms: 8,
    });

    if let Ok(vektor_collector::CollectorEvent::NewBlock(header)) = rx.try_recv() {
        state.set_last_block(header.number);
        let pools = state.pools_for_pair(base::WETH, base::USDC);
        let gas_params = BaseGasParams::default();

        if pools.len() >= 2 {
            if let Some(candidate) = find_optimal_two_pool_arb(
                header.number,
                &pools[0],
                &pools[1],
                &gas_params,
                185_000,
                240,
                U256::from(10u128.pow(15)),
                U256::from(25u128) * U256::from(10u128.pow(18)),
                config.load().min_profit_wei,
            ) {
                if risk
                    .check_pre_trade(&candidate, header.ingest_latency_ms, gas_params.l2_priority_fee_wei)
                    .is_ok()
                {
                    let cfg = config.load();
                    let tx = prepare_execution(
                        &nonce_manager,
                        &candidate,
                        &gas_params,
                        cfg.min_profit_wei,
                        cfg.shadow_mode,
                    );
                    let event = AccountingEvent {
                        block_number: header.number,
                        tx_hash: None,
                        shadow_mode: tx.shadow_mode,
                        flash_pool: candidate.flash_pool,
                        amount_in_wei: candidate.amount_in,
                        sim_net_profit_wei: candidate.expected_net_profit_wei,
                        actual_net_profit_wei: None,
                        sim_duration_us: 320,
                        l2_gas_used: 185_000,
                        l1_data_fee_wei: candidate.estimated_l1_fee_wei,
                        reverted: false,
                    };
                    cp_state.publish_execution(event.clone());
                    accounting.try_record(event);
                }
            }
        }
    }

    if std::env::args().any(|arg| arg == "--serve") {
        let bind_addr = std::env::var("CONTROL_PLANE_BIND_ADDR")
            .unwrap_or_else(|_| "127.0.0.1:8080".into());
        let app = build_router(cp_state);
        let listener = tokio::net::TcpListener::bind(&bind_addr)
            .await
            .expect("failed to bind control plane address");
        info!(bind_addr = %bind_addr, "Control Plane REST/WS API listening");
        axum::serve(listener, app)
            .await
            .expect("control plane server failed");
    }

    drop(accounting);
    let recorded = accounting_task.await.unwrap_or(0);
    info!(recorded, "Vektor Shadow Mode self-check complete");
}
