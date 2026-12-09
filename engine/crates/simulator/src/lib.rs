//! Parallel local EVM simulation powered by `revm` + `rayon` with Base L1+L2 fee accounting.

use alloy_primitives::{Address, Bytes, U256};
use rayon::prelude::*;
use revm::{
    db::InMemoryDB,
    primitives::{AccountInfo, Bytecode, ExecutionResult, TransactTo, TxEnv},
    Evm,
};
use std::time::Instant;
use vektor_common::{estimate_l1_data_fee_fjord, ArbCandidate, BaseGasParams};

/// Outcome of simulating a candidate route inside local `revm`.
#[derive(Debug, Clone)]
pub struct SimulationOutcome {
    pub candidate: ArbCandidate,
    pub succeeded: bool,
    pub l2_gas_used: u64,
    pub l2_fee_wei: u128,
    pub l1_fee_wei: u128,
    pub sim_duration_us: u64,
    pub revert_reason: Option<String>,
}

/// Parallel `revm` simulator targeting sub-50ms batch verification.
pub struct LocalSimulator {
    base_db: InMemoryDB,
    gas_params: BaseGasParams,
}

impl LocalSimulator {
    pub fn new(base_db: InMemoryDB, gas_params: BaseGasParams) -> Self {
        Self {
            base_db,
            gas_params,
        }
    }

    /// Insert contract bytecode into the local `revm` CacheDB for deterministic simulation.
    pub fn insert_contract(&mut self, address: Address, code: Bytes, balance: U256) {
        let revm_addr = revm::primitives::Address::from_slice(address.as_slice());
        let revm_code = revm::primitives::Bytes::from(code.to_vec());
        let revm_balance = revm::primitives::U256::from_be_bytes(balance.to_be_bytes::<32>());
        let info = AccountInfo {
            balance: revm_balance,
            nonce: 1,
            code: Some(Bytecode::new_raw(revm_code)),
            ..Default::default()
        };
        self.base_db.insert_account_info(revm_addr, info);
    }

    /// Simulate a raw EVM call against a cloned snapshot of `base_db` and return `(ok, gas, duration_us)`.
    pub fn simulate_raw_call(
        &self,
        caller: Address,
        target: Address,
        calldata: Bytes,
        gas_limit: u64,
    ) -> (bool, u64, u64, Option<String>) {
        let start = Instant::now();
        let db = self.base_db.clone();
        let revm_caller = revm::primitives::Address::from_slice(caller.as_slice());
        let revm_target = revm::primitives::Address::from_slice(target.as_slice());
        let revm_data = revm::primitives::Bytes::from(calldata.to_vec());

        let mut evm = Evm::builder()
            .with_db(db)
            .modify_tx_env(|tx: &mut TxEnv| {
                tx.caller = revm_caller;
                tx.transact_to = TransactTo::Call(revm_target);
                tx.data = revm_data;
                tx.gas_limit = gas_limit;
                tx.gas_price = revm::primitives::U256::from(
                    self.gas_params.l2_base_fee_wei + self.gas_params.l2_priority_fee_wei,
                );
            })
            .build();

        let result = evm.transact();
        let elapsed_us = start.elapsed().as_micros() as u64;

        match result {
            Ok(res_and_state) => match res_and_state.result {
                ExecutionResult::Success { gas_used, .. } => (true, gas_used, elapsed_us, None),
                ExecutionResult::Revert { gas_used, output } => (
                    false,
                    gas_used,
                    elapsed_us,
                    Some(format!("reverted: 0x{}", alloy_primitives::hex::encode(output))),
                ),
                ExecutionResult::Halt { reason, gas_used } => {
                    (false, gas_used, elapsed_us, Some(format!("halted: {reason:?}")))
                }
            },
            Err(err) => (false, 0, elapsed_us, Some(format!("evm_error: {err:?}"))),
        }
    }

    /// Simulate a batch of candidates in parallel across CPU cores via `rayon`.
    pub fn simulate_batch(
        &self,
        caller: Address,
        executor_contract: Address,
        candidates: Vec<(ArbCandidate, Bytes)>,
    ) -> Vec<SimulationOutcome> {
        candidates
            .into_par_iter()
            .map(|(candidate, calldata)| {
                let fastlz_est = (calldata.len() as u64).max(128);
                let (ok, gas_used, duration_us, reason) =
                    self.simulate_raw_call(caller, executor_contract, calldata, 1_000_000);
                let l2_fee_wei = (gas_used as u128)
                    .saturating_mul(self.gas_params.l2_base_fee_wei + self.gas_params.l2_priority_fee_wei);
                let l1_fee_wei = estimate_l1_data_fee_fjord(fastlz_est, &self.gas_params);

                SimulationOutcome {
                    candidate,
                    succeeded: ok,
                    l2_gas_used: gas_used,
                    l2_fee_wei,
                    l1_fee_wei,
                    sim_duration_us: duration_us,
                    revert_reason: reason,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::{address, bytes};

    #[test]
    fn revm_parallel_simulation_completes_under_50ms() {
        let mut sim = LocalSimulator::new(InMemoryDB::default(), BaseGasParams::default());
        let caller = address!("1000000000000000000000000000000000000001");
        let target = address!("2000000000000000000000000000000000000002");

        // Minimal valid EVM contract: PUSH1 0x01 PUSH1 0x00 MSTORE PUSH1 0x20 PUSH1 0x00 RETURN
        sim.insert_contract(target, bytes!("600160005260206000f3"), U256::ZERO);
        sim.insert_contract(caller, Bytes::new(), U256::from(10u128.pow(18)));

        let (ok, gas_used, duration_us, reason) =
            sim.simulate_raw_call(caller, target, Bytes::new(), 100_000);
        assert!(ok, "expected revm call to succeed, got: {reason:?}");
        assert!(gas_used > 21_000);
        assert!(duration_us < 50_000, "simulation exceeded 50ms: {duration_us}us");
    }
}
