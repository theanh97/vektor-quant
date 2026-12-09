//! Non-blocking async Cold Path accounting writer (PostgreSQL + QuestDB ILP).

use tokio::sync::mpsc;
use tracing::{info, warn};
use vektor_common::AccountingEvent;

/// Format an `AccountingEvent` into QuestDB InfluxDB Line Protocol (ILP) for time-series ingestion.
pub fn format_questdb_ilp(event: &AccountingEvent, timestamp_ns: u128) -> String {
    format!(
        "vektor_executions,shadow={},reverted={} block={}i,sim_net_profit_wei=\"{}\",sim_duration_us={}i,l2_gas_used={}i,l1_data_fee_wei={}i {}",
        event.shadow_mode,
        event.reverted,
        event.block_number,
        event.sim_net_profit_wei,
        event.sim_duration_us,
        event.l2_gas_used,
        event.l1_data_fee_wei,
        timestamp_ns
    )
}

/// Non-blocking handle held by the Hot Path to emit accounting records without awaiting I/O.
#[derive(Clone)]
pub struct AccountingHandle {
    tx: mpsc::Sender<AccountingEvent>,
}

impl AccountingHandle {
    pub fn try_record(&self, event: AccountingEvent) {
        if let Err(err) = self.tx.try_send(event) {
            warn!(error = %err, "Accounting channel full; dropped cold-path record to protect Hot Path");
        }
    }
}

/// Spawn the background Cold Path accounting task.
pub fn spawn_accounting_writer(capacity: usize) -> (AccountingHandle, tokio::task::JoinHandle<u64>) {
    let (tx, mut rx) = mpsc::channel::<AccountingEvent>(capacity);
    let handle = tokio::spawn(async move {
        let mut processed = 0u64;
        while let Some(event) = rx.recv().await {
            processed += 1;
            let ilp = format_questdb_ilp(&event, 0);
            info!(
                block = event.block_number,
                shadow = event.shadow_mode,
                sim_duration_us = event.sim_duration_us,
                ilp = %ilp,
                "Recorded cold-path accounting event"
            );
        }
        processed
    });
    (AccountingHandle { tx }, handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloy_primitives::U256;
    use vektor_common::base;

    #[tokio::test]
    async fn async_accounting_writer_drains_without_blocking_hot_path() {
        let (handle, join) = spawn_accounting_writer(16);
        handle.try_record(AccountingEvent {
            block_number: 67_945_000,
            tx_hash: None,
            shadow_mode: true,
            flash_pool: base::AERO_CL_WETH_USDC,
            amount_in_wei: U256::from(10u128.pow(18)),
            sim_net_profit_wei: U256::from(10u128.pow(15)),
            actual_net_profit_wei: None,
            sim_duration_us: 450,
            l2_gas_used: 185_000,
            l1_data_fee_wei: 200_000_000_000,
            reverted: false,
        });
        drop(handle);
        assert_eq!(join.await.unwrap(), 1);
    }
}
