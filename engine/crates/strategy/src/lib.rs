//! Exact integer AMM quoting, optimal trade sizing, multi-hop arbitrage, and Active MM.

pub mod market_making;

use alloy_primitives::U256;
use vektor_common::{estimate_l1_data_fee_fjord, ArbCandidate, BaseGasParams, SwapStep};
use vektor_state::{AerodromeV2Pool, ConcentratedPool, PoolState};

const FEE_PIPS_DENOM: u128 = 1_000_000;
const FEE_BPS_DENOM: u128 = 10_000;

fn q96() -> U256 {
    U256::from(1u128) << 96
}

/// Exact integer swap output for a concentrated liquidity pool (Uniswap v3 / Aerodrome Slipstream).
pub fn quote_concentrated(pool: &ConcentratedPool, amount_in: U256, zero_for_one: bool) -> U256 {
    if amount_in.is_zero() || pool.liquidity == 0 || pool.sqrt_price_x96.is_zero() {
        return U256::ZERO;
    }

    let fee_factor = U256::from(FEE_PIPS_DENOM - pool.fee_pips as u128);
    let amount_after_fee = (amount_in * fee_factor) / U256::from(FEE_PIPS_DENOM);
    if amount_after_fee.is_zero() {
        return U256::ZERO;
    }

    let liq = U256::from(pool.liquidity);
    let sqrt_p = pool.sqrt_price_x96;
    let q = q96();

    if zero_for_one {
        // token0 -> token1: sqrtP_next = ceil((L * Q96 * sqrtP) / (L * Q96 + dx * sqrtP))
        let lq = liq.saturating_mul(q);
        let denom = lq.saturating_add(amount_after_fee.saturating_mul(sqrt_p));
        if denom.is_zero() {
            return U256::ZERO;
        }
        // Compute via (lq * sqrtP) / denom with 512-bit safety using mul_div approximation
        let num_div_q = liq.saturating_mul(sqrt_p);
        let denom_div_q = liq.saturating_add(amount_after_fee.saturating_mul(sqrt_p) / q);
        if denom_div_q.is_zero() {
            return U256::ZERO;
        }
        let sqrt_p_next = (num_div_q + denom_div_q - U256::from(1u64)) / denom_div_q;
        if sqrt_p_next >= sqrt_p {
            return U256::ZERO;
        }
        (liq.saturating_mul(sqrt_p - sqrt_p_next)) / q
    } else {
        // token1 -> token0: sqrtP_next = sqrtP + (dy * Q96) / L
        let delta_sqrt_p = (amount_after_fee.saturating_mul(q)) / liq;
        let sqrt_p_next = sqrt_p.saturating_add(delta_sqrt_p);
        if sqrt_p_next <= sqrt_p {
            return U256::ZERO;
        }
        let delta = sqrt_p_next - sqrt_p;
        // dx = (L * delta / sqrtP_next) * Q96 / sqrtP (avoids U256 overflow)
        let term = (liq.saturating_mul(delta)) / sqrt_p_next;
        (term.saturating_mul(q)) / sqrt_p
    }
}

/// Exact integer swap output for an Aerodrome v2 Volatile pool (`x * y = k`).
pub fn quote_aero_v2_volatile(pool: &AerodromeV2Pool, amount_in: U256, zero_for_one: bool) -> U256 {
    if amount_in.is_zero() || pool.reserve0.is_zero() || pool.reserve1.is_zero() {
        return U256::ZERO;
    }
    let in_after_fee =
        (amount_in * U256::from(FEE_BPS_DENOM - pool.fee_bps as u128)) / U256::from(FEE_BPS_DENOM);
    let (r_in, r_out) = if zero_for_one {
        (pool.reserve0, pool.reserve1)
    } else {
        (pool.reserve1, pool.reserve0)
    };
    let denom = r_in.saturating_add(in_after_fee);
    if denom.is_zero() {
        return U256::ZERO;
    }
    (r_out.saturating_mul(in_after_fee)) / denom
}

/// Unified pool quote dispatcher.
pub fn quote_pool(pool: &PoolState, amount_in: U256, zero_for_one: bool) -> U256 {
    match pool {
        PoolState::Concentrated(p) => quote_concentrated(p, amount_in, zero_for_one),
        PoolState::AerodromeV2(p) => quote_aero_v2_volatile(p, amount_in, zero_for_one),
    }
}

/// Evaluate 2-pool atomic arbitrage using integer ternary search for optimal trade sizing.
#[allow(clippy::too_many_arguments)]
pub fn find_optimal_two_pool_arb(
    block_number: u64,
    pool_a: &PoolState,
    pool_b: &PoolState,
    gas_params: &BaseGasParams,
    l2_gas_used: u64,
    fastlz_size_bytes: u64,
    min_amount_in_wei: U256,
    max_amount_in_wei: U256,
    min_profit_wei: U256,
) -> Option<ArbCandidate> {
    let l2_fee_wei = (l2_gas_used as u128)
        .saturating_mul(gas_params.l2_base_fee_wei + gas_params.l2_priority_fee_wei);
    let l1_fee_wei = estimate_l1_data_fee_fjord(fastlz_size_bytes, gas_params);
    let total_gas_wei = U256::from(l2_fee_wei.saturating_add(l1_fee_wei));

    let mut best: Option<ArbCandidate> = None;

    for (leg1, leg2) in [(pool_a, pool_b), (pool_b, pool_a)] {
        let mut lo = min_amount_in_wei;
        let mut hi = max_amount_in_wei;

        for _ in 0..64 {
            if hi <= lo + U256::from(2u64) {
                break;
            }
            let third = (hi - lo) / U256::from(3u64);
            let m1 = lo + third;
            let m2 = hi - third;

            let p1 = round_trip_gross_profit(leg1, leg2, m1);
            let p2 = round_trip_gross_profit(leg1, leg2, m2);

            if p1 < p2 {
                lo = m1;
            } else {
                hi = m2;
            }
        }

        let opt_in = (lo + hi) / U256::from(2u64);
        let gross = round_trip_gross_profit(leg1, leg2, opt_in);
        if gross <= total_gas_wei {
            continue;
        }
        let net = gross - total_gas_wei;
        if net <= min_profit_wei {
            continue;
        }

        let is_better = best
            .as_ref()
            .is_none_or(|b| net > b.expected_net_profit_wei);

        if is_better {
            let (token0, token1) = leg1.tokens();
            best = Some(ArbCandidate {
                block_number,
                flash_pool: leg1.address(),
                flash_dex: leg1.dex_type(),
                flash_token_in: token0,
                flash_zero_for_one: true,
                amount_in: opt_in,
                opposing_steps: vec![SwapStep {
                    dex_type: leg2.dex_type(),
                    pool: leg2.address(),
                    token_in: token1,
                    token_out: token0,
                    zero_for_one: false,
                }],
                expected_gross_profit_wei: gross,
                estimated_l2_fee_wei: l2_fee_wei,
                estimated_l1_fee_wei: l1_fee_wei,
                expected_net_profit_wei: net,
            });
        }
    }

    best
}

fn round_trip_gross_profit(leg1: &PoolState, leg2: &PoolState, amount_in: U256) -> U256 {
    let mid = quote_pool(leg1, amount_in, true);
    if mid.is_zero() {
        return U256::ZERO;
    }
    let out = quote_pool(leg2, mid, false);
    out.saturating_sub(amount_in)
}

/// Evaluate a 3-hop cyclic arbitrage route (e.g., WETH -> AERO -> USDC -> WETH) with optimal sizing.
#[allow(clippy::too_many_arguments)]
pub fn find_three_hop_arb(
    block_number: u64,
    leg1: (&PoolState, bool),
    leg2: (&PoolState, bool),
    leg3: (&PoolState, bool),
    gas_params: &BaseGasParams,
    l2_gas_used: u64,
    fastlz_size_bytes: u64,
    min_amount_in_wei: U256,
    max_amount_in_wei: U256,
    min_profit_wei: U256,
) -> Option<ArbCandidate> {
    let l2_fee_wei = (l2_gas_used as u128)
        .saturating_mul(gas_params.l2_base_fee_wei + gas_params.l2_priority_fee_wei);
    let l1_fee_wei = estimate_l1_data_fee_fjord(fastlz_size_bytes, gas_params);
    let total_gas_wei = U256::from(l2_fee_wei.saturating_add(l1_fee_wei));

    let eval_3hop = |amt_in: U256| -> U256 {
        let out1 = quote_pool(leg1.0, amt_in, leg1.1);
        if out1.is_zero() {
            return U256::ZERO;
        }
        let out2 = quote_pool(leg2.0, out1, leg2.1);
        if out2.is_zero() {
            return U256::ZERO;
        }
        let out3 = quote_pool(leg3.0, out2, leg3.1);
        out3.saturating_sub(amt_in)
    };

    let mut lo = min_amount_in_wei;
    let mut hi = max_amount_in_wei;
    for _ in 0..64 {
        if hi <= lo + U256::from(2u64) {
            break;
        }
        let third = (hi - lo) / U256::from(3u64);
        let m1 = lo + third;
        let m2 = hi - third;
        if eval_3hop(m1) < eval_3hop(m2) {
            lo = m1;
        } else {
            hi = m2;
        }
    }

    let opt_in = (lo + hi) / U256::from(2u64);
    let gross = eval_3hop(opt_in);
    if gross <= total_gas_wei {
        return None;
    }
    let net = gross - total_gas_wei;
    if net <= min_profit_wei {
        return None;
    }

    let (t1_0, t1_1) = leg1.0.tokens();
    let (t2_0, t2_1) = leg2.0.tokens();
    let (t3_0, t3_1) = leg3.0.tokens();
    let flash_token_in = if leg1.1 { t1_0 } else { t1_1 };

    Some(ArbCandidate {
        block_number,
        flash_pool: leg1.0.address(),
        flash_dex: leg1.0.dex_type(),
        flash_token_in,
        flash_zero_for_one: leg1.1,
        amount_in: opt_in,
        opposing_steps: vec![
            SwapStep {
                dex_type: leg2.0.dex_type(),
                pool: leg2.0.address(),
                token_in: if leg2.1 { t2_0 } else { t2_1 },
                token_out: if leg2.1 { t2_1 } else { t2_0 },
                zero_for_one: leg2.1,
            },
            SwapStep {
                dex_type: leg3.0.dex_type(),
                pool: leg3.0.address(),
                token_in: if leg3.1 { t3_0 } else { t3_1 },
                token_out: if leg3.1 { t3_1 } else { t3_0 },
                zero_for_one: leg3.1,
            },
        ],
        expected_gross_profit_wei: gross,
        estimated_l2_fee_wei: l2_fee_wei,
        estimated_l1_fee_wei: l1_fee_wei,
        expected_net_profit_wei: net,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vektor_common::{base, DexType};

    fn sqrt_price_from_usd(eth_usd: f64) -> U256 {
        let raw_price = eth_usd / 1e12_f64; // 18 - 6 decimals
        let q96_f64 = (1u128 << 96) as f64;
        U256::from((raw_price.sqrt() * q96_f64) as u128)
    }

    #[test]
    fn finds_optimal_arb_between_univ3_and_aero_cl() {
        let pool_u = PoolState::Concentrated(ConcentratedPool {
            address: base::UNIV3_WETH_USDC_500,
            dex_type: DexType::UniswapV3,
            token0: base::WETH,
            token1: base::USDC,
            sqrt_price_x96: sqrt_price_from_usd(3_000.0),
            liquidity: 85_000_000_000_000_000,
            fee_pips: 500,
        });
        let pool_a = PoolState::Concentrated(ConcentratedPool {
            address: base::AERO_CL_WETH_USDC,
            dex_type: DexType::AerodromeCL,
            token0: base::WETH,
            token1: base::USDC,
            sqrt_price_x96: sqrt_price_from_usd(3_015.0), // +50 bps higher on Aero CL
            liquidity: 85_000_000_000_000_000,
            fee_pips: 123,
        });

        let candidate = find_optimal_two_pool_arb(
            22_000_000,
            &pool_u,
            &pool_a,
            &BaseGasParams::default(),
            220_000,
            240,
            U256::from(10u128.pow(15)),
            U256::from(25u128) * U256::from(10u128.pow(18)),
            U256::from(10u128.pow(14)),
        );

        let opp = candidate.expect("expected profitable arbitrage opportunity");
        assert_eq!(opp.flash_pool, base::AERO_CL_WETH_USDC);
        assert!(opp.expected_net_profit_wei > U256::ZERO);
    }
}
