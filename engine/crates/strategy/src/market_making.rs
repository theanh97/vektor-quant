//! Phase 5 Active Liquidity Market-Making: CL Inventory, Impermanent Loss, Volatility-Adaptive
//! Tick Rebalance Planning, and Delta-Neutral Perp/CEX Hedging.

use serde::{Deserialize, Serialize};

/// Snapshot of an active concentrated liquidity LP position's inventory and risk metrics.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct LpPositionSnapshot {
    pub token0_amount: f64,
    pub token1_amount: f64,
    pub position_value_quote: f64,
    pub hodl_value_quote: f64,
    pub impermanent_loss_bps: f64,
    pub net_delta_token0: f64,
}

/// Compute exact concentrated liquidity token0/token1 inventory for price `p` in `[p_lower, p_upper]`.
pub fn compute_cl_inventory(
    liquidity: f64,
    price: f64,
    price_lower: f64,
    price_upper: f64,
) -> (f64, f64) {
    let sp = price.sqrt();
    let sa = price_lower.sqrt();
    let sb = price_upper.sqrt();

    if sp <= sa {
        let amount0 = liquidity * (sb - sa) / (sa * sb);
        (amount0, 0.0)
    } else if sp >= sb {
        let amount1 = liquidity * (sb - sa);
        (0.0, amount1)
    } else {
        let amount0 = liquidity * (sb - sp) / (sp * sb);
        let amount1 = liquidity * (sp - sa);
        (amount0, amount1)
    }
}

/// Evaluate current LP value, Impermanent Loss (bps) against entry HODL, and token0 delta exposure.
pub fn evaluate_lp_position(
    liquidity: f64,
    entry_token0: f64,
    entry_token1: f64,
    current_price: f64,
    price_lower: f64,
    price_upper: f64,
) -> LpPositionSnapshot {
    let (token0_amount, token1_amount) =
        compute_cl_inventory(liquidity, current_price, price_lower, price_upper);
    let position_value_quote = token0_amount * current_price + token1_amount;
    let hodl_value_quote = entry_token0 * current_price + entry_token1;
    let il_bps = if hodl_value_quote > 0.0 {
        ((hodl_value_quote - position_value_quote) / hodl_value_quote).max(0.0) * 10_000.0
    } else {
        0.0
    };

    LpPositionSnapshot {
        token0_amount,
        token1_amount,
        position_value_quote,
        hodl_value_quote,
        impermanent_loss_bps: il_bps,
        net_delta_token0: token0_amount,
    }
}

/// Compute volatility-adaptive, tick-spacing-aligned `[tick_lower, tick_upper]` around `current_tick`.
pub fn compute_volatility_tick_range(
    current_tick: i32,
    tick_spacing: i32,
    annualized_vol: f64,
    horizon_hours: f64,
    sigma_multiplier: f64,
) -> (i32, i32) {
    let horizon_years = horizon_hours / 8_760.0;
    let move_pct = (annualized_vol * horizon_years.sqrt() * sigma_multiplier).clamp(0.005, 0.50);
    // 1 tick = 1.0001x price => delta_ticks ~= ln(1 + move_pct) / ln(1.0001)
    let raw_half_width = ((1.0 + move_pct).ln() / 1.0001_f64.ln()).round() as i32;
    let aligned_half = ((raw_half_width / tick_spacing).max(1)) * tick_spacing;
    let center = (current_tick / tick_spacing) * tick_spacing;
    (center - aligned_half, center + aligned_half)
}

/// Determine whether an active LP range should be rebalanced (when spot nears or breaches edges).
pub fn should_rebalance(
    current_tick: i32,
    tick_lower: i32,
    tick_upper: i32,
    edge_buffer_ratio: f64,
) -> bool {
    if current_tick <= tick_lower || current_tick >= tick_upper {
        return true;
    }
    let width = (tick_upper - tick_lower) as f64;
    let margin = (width * edge_buffer_ratio.clamp(0.0, 0.45)) as i32;
    current_tick <= tick_lower + margin || current_tick >= tick_upper - margin
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum HedgeSide {
    Short,
    Long,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HedgeOrder {
    pub side: HedgeSide,
    pub size_token0: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum HedgeDecision {
    Hold,
    Execute(HedgeOrder),
    EmergencyUnwind,
}

/// Delta-neutral hedger computing Perp/CEX short/long adjustments against LP token0 inventory.
/// `current_perp_position_token0` is negative for an existing short hedge.
pub fn compute_delta_neutral_hedge(
    lp_token0_delta: f64,
    current_perp_position_token0: f64,
    delta_tolerance_token0: f64,
    current_drawdown_bps: f64,
    max_drawdown_bps: f64,
) -> HedgeDecision {
    if current_drawdown_bps >= max_drawdown_bps {
        return HedgeDecision::EmergencyUnwind;
    }
    let net_delta = lp_token0_delta + current_perp_position_token0;
    if net_delta.abs() <= delta_tolerance_token0 {
        return HedgeDecision::Hold;
    }
    if net_delta > 0.0 {
        // Long exposure too high -> sell / increase short hedge
        HedgeDecision::Execute(HedgeOrder {
            side: HedgeSide::Short,
            size_token0: net_delta,
        })
    } else {
        // Over-hedged -> buy back / reduce short hedge
        HedgeDecision::Execute(HedgeOrder {
            side: HedgeSide::Long,
            size_token0: net_delta.abs(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn volatility_tick_range_aligns_to_tick_spacing() {
        let (lo, hi) = compute_volatility_tick_range(-196_050, 100, 0.65, 24.0, 1.5);
        assert_eq!(lo % 100, 0);
        assert_eq!(hi % 100, 0);
        assert!(lo < -196_050 && hi > -196_050);
    }

    #[test]
    fn lp_inventory_and_delta_neutral_hedge_work_together() {
        let (entry0, entry1) = compute_cl_inventory(1_000.0, 3_000.0, 2_700.0, 3_300.0);
        let snap = evaluate_lp_position(1_000.0, entry0, entry1, 2_850.0, 2_700.0, 3_300.0);
        assert!(snap.token0_amount > entry0); // Price fell -> LP accumulated more ETH
        assert!(snap.impermanent_loss_bps > 0.0);

        // Existing short hedge equals -entry0, so net delta is positive -> need to short more
        let decision = compute_delta_neutral_hedge(snap.net_delta_token0, -entry0, 0.01, 50.0, 500.0);
        assert!(matches!(
            decision,
            HedgeDecision::Execute(HedgeOrder {
                side: HedgeSide::Short,
                ..
            })
        ));

        // Drawdown breach triggers emergency unwind
        let unwind = compute_delta_neutral_hedge(snap.net_delta_token0, -entry0, 0.01, 600.0, 500.0);
        assert_eq!(unwind, HedgeDecision::EmergencyUnwind);
    }
}
