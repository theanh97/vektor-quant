//! Multi-layer Circuit Breaker, Global Kill Switch, and `ArcSwap` hot configuration guard.

use alloy_primitives::U256;
use arc_swap::ArcSwap;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
    Arc, Mutex,
};
use tracing::{error, info};
use vektor_common::{ArbCandidate, RuntimeConfig, VektorError};

/// Real-time risk manager guarding the Hot Path before transaction signing/submission.
pub struct RiskManager {
    config: Arc<ArcSwap<RuntimeConfig>>,
    circuit_breaker_tripped: AtomicBool,
    consecutive_reverts: AtomicU32,
    consecutive_drift_breaches: AtomicU32,
    hourly_loss_usd: Mutex<f64>,
}

impl RiskManager {
    pub fn new(config: Arc<ArcSwap<RuntimeConfig>>) -> Self {
        Self {
            config,
            circuit_breaker_tripped: AtomicBool::new(false),
            consecutive_reverts: AtomicU32::new(0),
            consecutive_drift_breaches: AtomicU32::new(0),
            hourly_loss_usd: Mutex::new(0.0),
        }
    }

    pub fn is_tripped(&self) -> bool {
        self.circuit_breaker_tripped.load(Ordering::Acquire)
    }

    /// Operator action (from Admin UI or 2-way Telegram `/reset_cb`) to clear breaker state.
    pub fn reset_circuit_breaker(&self) {
        self.circuit_breaker_tripped.store(false, Ordering::Release);
        self.consecutive_reverts.store(0, Ordering::Release);
        self.consecutive_drift_breaches.store(0, Ordering::Release);
        if let Ok(mut loss) = self.hourly_loss_usd.lock() {
            *loss = 0.0;
        }
        info!("Circuit breaker manually reset by operator");
    }

    /// Pre-trade Hot Path check. Must complete in nanoseconds with zero blocking I/O.
    pub fn check_pre_trade(
        &self,
        candidate: &ArbCandidate,
        current_node_lag_ms: u64,
        priority_fee_wei: u128,
    ) -> Result<(), VektorError> {
        let cfg = self.config.load();

        if cfg.kill_switch {
            return Err(VektorError::RiskRejected("global_kill_switch_active".into()));
        }
        if self.is_tripped() {
            return Err(VektorError::RiskRejected("circuit_breaker_tripped".into()));
        }
        if current_node_lag_ms > cfg.max_node_lag_ms {
            return Err(VektorError::RiskRejected(format!(
                "node_lag_exceeded: {current_node_lag_ms}ms > {}ms",
                cfg.max_node_lag_ms
            )));
        }
        if priority_fee_wei > cfg.max_priority_fee_wei {
            return Err(VektorError::RiskRejected("priority_fee_exceeds_cap".into()));
        }
        if candidate.expected_net_profit_wei < cfg.min_profit_wei {
            return Err(VektorError::RiskRejected(
                "net_profit_below_min_threshold".into(),
            ));
        }
        if candidate.amount_in == U256::ZERO {
            return Err(VektorError::RiskRejected("zero_amount_in".into()));
        }
        Ok(())
    }

    /// Post-trade feedback loop updating Circuit Breaker counters.
    pub fn record_outcome(&self, reverted: bool, realized_loss_usd: f64, sim_drift_bps: u32) {
        let cfg = self.config.load();

        if reverted {
            let count = self.consecutive_reverts.fetch_add(1, Ordering::AcqRel) + 1;
            if count >= cfg.max_consecutive_reverts {
                error!(count, "Circuit breaker tripped: consecutive on-chain reverts");
                self.circuit_breaker_tripped.store(true, Ordering::Release);
            }
        } else {
            self.consecutive_reverts.store(0, Ordering::Release);
        }

        if realized_loss_usd > 0.0 {
            if let Ok(mut loss) = self.hourly_loss_usd.lock() {
                *loss += realized_loss_usd;
                if *loss >= cfg.max_hourly_loss_usd {
                    error!(hourly_loss_usd = *loss, "Circuit breaker tripped: hourly loss limit");
                    self.circuit_breaker_tripped.store(true, Ordering::Release);
                }
            }
        }

        if sim_drift_bps > cfg.max_sim_drift_bps {
            let breaches = self.consecutive_drift_breaches.fetch_add(1, Ordering::AcqRel) + 1;
            if breaches >= 3 {
                error!(sim_drift_bps, "Circuit breaker tripped: sim-vs-actual drift");
                self.circuit_breaker_tripped.store(true, Ordering::Release);
            }
        } else {
            self.consecutive_drift_breaches.store(0, Ordering::Release);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vektor_common::{base, DexType};

    fn sample_candidate() -> ArbCandidate {
        ArbCandidate {
            block_number: 1,
            flash_pool: base::AERO_CL_WETH_USDC,
            flash_dex: DexType::AerodromeCL,
            flash_token_in: base::WETH,
            flash_zero_for_one: true,
            amount_in: U256::from(10u128.pow(18)),
            opposing_steps: vec![],
            expected_gross_profit_wei: U256::from(2 * 10u128.pow(15)),
            estimated_l2_fee_wei: 10u128.pow(12),
            estimated_l1_fee_wei: 10u128.pow(12),
            expected_net_profit_wei: U256::from(10u128.pow(15)),
        }
    }

    #[test]
    fn trips_after_three_consecutive_reverts_and_resets() {
        let cfg = Arc::new(ArcSwap::from_pointee(RuntimeConfig::default()));
        let risk = RiskManager::new(cfg);

        assert!(risk.check_pre_trade(&sample_candidate(), 20, 10_000_000).is_ok());

        risk.record_outcome(true, 0.5, 0);
        risk.record_outcome(true, 0.5, 0);
        assert!(!risk.is_tripped());
        risk.record_outcome(true, 0.5, 0);
        assert!(risk.is_tripped());

        assert!(risk.check_pre_trade(&sample_candidate(), 20, 10_000_000).is_err());

        risk.reset_circuit_breaker();
        assert!(!risk.is_tripped());
        assert!(risk.check_pre_trade(&sample_candidate(), 20, 10_000_000).is_ok());
    }
}
