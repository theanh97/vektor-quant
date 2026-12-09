//! Non-blocking block/log collector with chain reorg detection and IPC -> Backup RPC failover.

use alloy_primitives::B256;
use std::collections::VecDeque;
use tokio::sync::broadcast;
use tracing::{info, warn};

/// Active transport endpoint feeding the Hot Path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransportSource {
    LocalOpRethIpc,
    BackupRpc,
}

/// Header summary ingested from `op-reth` IPC or Backup RPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockHeaderEvent {
    pub number: u64,
    pub hash: B256,
    pub parent_hash: B256,
    pub timestamp: u64,
    pub base_fee_per_gas: u128,
    pub ingest_latency_ms: u64,
}

/// Events broadcast to downstream Hot Path subscribers (`StateManager`, `RiskManager`).
#[derive(Debug, Clone)]
pub enum CollectorEvent {
    NewBlock(BlockHeaderEvent),
    Reorg {
        reorged_from_block: u64,
        new_head: BlockHeaderEvent,
    },
    TransportSwitched(TransportSource),
}

/// Tracks a sliding window of canonical headers to detect OP Stack chain reorgs.
pub struct ReorgTracker {
    window: VecDeque<(u64, B256)>,
    max_depth: usize,
}

impl ReorgTracker {
    pub fn new(max_depth: usize) -> Self {
        Self {
            window: VecDeque::with_capacity(max_depth),
            max_depth,
        }
    }

    /// Observe an incoming header. Returns `Some(reorged_block)` if a reorg is detected.
    pub fn observe(&mut self, header: &BlockHeaderEvent) -> Option<u64> {
        let reorged = if let Some(&(last_num, last_hash)) = self.window.back() {
            if header.number <= last_num || header.parent_hash != last_hash {
                // Roll back window to the common ancestor
                while let Some(&(num, _)) = self.window.back() {
                    if num >= header.number {
                        self.window.pop_back();
                    } else {
                        break;
                    }
                }
                Some(header.number)
            } else {
                None
            }
        } else {
            None
        };

        if self.window.len() == self.max_depth {
            self.window.pop_front();
        }
        self.window.push_back((header.number, header.hash));
        reorged
    }
}

/// Manages IPC health and automatic failover to Backup RPC when local `op-reth` lags.
pub struct BlockCollector {
    tx: broadcast::Sender<CollectorEvent>,
    reorg_tracker: ReorgTracker,
    active_source: TransportSource,
    max_lag_ms: u64,
}

impl BlockCollector {
    pub fn new(channel_capacity: usize, max_lag_ms: u64) -> (Self, broadcast::Receiver<CollectorEvent>) {
        let (tx, rx) = broadcast::channel(channel_capacity);
        (
            Self {
                tx,
                reorg_tracker: ReorgTracker::new(64),
                active_source: TransportSource::LocalOpRethIpc,
                max_lag_ms,
            },
            rx,
        )
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CollectorEvent> {
        self.tx.subscribe()
    }

    pub fn active_source(&self) -> TransportSource {
        self.active_source
    }

    /// Process a newly received block header and broadcast non-blockingly.
    pub fn on_header(&mut self, header: BlockHeaderEvent) {
        if self.active_source == TransportSource::LocalOpRethIpc
            && header.ingest_latency_ms > self.max_lag_ms
        {
            warn!(
                lag_ms = header.ingest_latency_ms,
                threshold_ms = self.max_lag_ms,
                "op-reth IPC lag exceeded threshold; failing over to Backup RPC"
            );
            self.active_source = TransportSource::BackupRpc;
            let _ = self.tx.send(CollectorEvent::TransportSwitched(self.active_source));
        }

        if let Some(reorged_from) = self.reorg_tracker.observe(&header) {
            warn!(
                reorged_from,
                new_block = header.number,
                "Chain reorg detected; emitting state resync signal"
            );
            let _ = self.tx.send(CollectorEvent::Reorg {
                reorged_from_block: reorged_from,
                new_head: header,
            });
        } else {
            info!(
                block = header.number,
                latency_ms = header.ingest_latency_ms,
                "Ingested canonical Base block"
            );
            let _ = self.tx.send(CollectorEvent::NewBlock(header));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_parent_hash_mismatch_reorg_and_ipc_failover() {
        let (mut collector, mut rx) = BlockCollector::new(16, 500);
        let h1 = BlockHeaderEvent {
            number: 100,
            hash: B256::repeat_byte(0x01),
            parent_hash: B256::repeat_byte(0x00),
            timestamp: 1_700_000_000,
            base_fee_per_gas: 5_000_000,
            ingest_latency_ms: 12,
        };
        collector.on_header(h1);
        assert!(matches!(rx.try_recv().unwrap(), CollectorEvent::NewBlock(_)));

        // Reorg at block 101 (wrong parent hash) + high IPC lag triggers failover
        let h2_reorg = BlockHeaderEvent {
            number: 101,
            hash: B256::repeat_byte(0x02),
            parent_hash: B256::repeat_byte(0xFF),
            timestamp: 1_700_000_002,
            base_fee_per_gas: 5_000_000,
            ingest_latency_ms: 750,
        };
        collector.on_header(h2_reorg);
        assert_eq!(collector.active_source(), TransportSource::BackupRpc);
        assert!(matches!(
            rx.try_recv().unwrap(),
            CollectorEvent::TransportSwitched(TransportSource::BackupRpc)
        ));
        assert!(matches!(rx.try_recv().unwrap(), CollectorEvent::Reorg { .. }));
    }
}
