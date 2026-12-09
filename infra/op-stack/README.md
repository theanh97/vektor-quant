# Base OP Stack Node (`op-reth` + `op-node`)

Vektor connects to a local Base OP Stack execution client over IPC (`<1ms` latency) with automatic failover to a backup RPC endpoint.

## Recommended Hardware (Base Mainnet)
- **CPU:** 8+ physical cores (high single-thread clock for `revm` + `rayon`)
- **RAM:** 32–64 GB
- **Storage:** 2 TB+ NVMe SSD (Gen4)

## Example `op-reth` Startup Flags
```bash
op-reth node \
  --chain base \
  --rollup.sequencer-http https://mainnet-sequencer.base.org \
  --authrpc.jwtsecret /var/lib/op-reth/jwt.hex \
  --ipcpath /var/lib/op-reth/reth.ipc \
  --metrics 127.0.0.1:9001
```
