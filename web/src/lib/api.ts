export interface HealthStatus {
  status: string;
  chain_id: number;
  shadow_mode: boolean;
  kill_switch: boolean;
  circuit_breaker_tripped: boolean;
}

export interface RuntimeConfig {
  shadow_mode: boolean;
  kill_switch: boolean;
  min_profit_wei: string;
  max_priority_fee_wei: number;
  max_consecutive_reverts: number;
  max_hourly_loss_usd: number;
  max_node_lag_ms: number;
  max_sim_drift_bps: number;
}

export interface ExecutionRecord {
  block_number: number;
  tx_hash: string | null;
  shadow_mode: boolean;
  flash_pool: string;
  amount_in_wei: string;
  sim_net_profit_wei: string;
  actual_net_profit_wei: number | null;
  sim_duration_us: number;
  l2_gas_used: number;
  l1_data_fee_wei: number;
  reverted: boolean;
}

export interface AuditEntry {
  actor: string;
  source: string;
  action: string;
  detail: string;
}

export const CONTROL_PLANE_URL =
  process.env.NEXT_PUBLIC_CONTROL_PLANE_URL ?? "http://127.0.0.1:8080";

export async function fetchHealth(): Promise<HealthStatus> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/health`, { cache: "no-store" });
  if (!res.ok) throw new Error(`Health check failed: ${res.status}`);
  return res.json();
}

export async function fetchConfig(): Promise<RuntimeConfig> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/config`, { cache: "no-store" });
  if (!res.ok) throw new Error(`Config fetch failed: ${res.status}`);
  return res.json();
}

export async function fetchExecutions(): Promise<ExecutionRecord[]> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/executions`, { cache: "no-store" });
  if (!res.ok) throw new Error(`Executions fetch failed: ${res.status}`);
  return res.json();
}

export async function fetchAuditLogs(): Promise<AuditEntry[]> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/audit-logs`, { cache: "no-store" });
  if (!res.ok) throw new Error(`Audit logs fetch failed: ${res.status}`);
  return res.json();
}

export async function toggleKillSwitch(enabled: boolean, token: string): Promise<void> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/kill-switch`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token}`,
    },
    body: JSON.stringify({ enabled }),
  });
  if (!res.ok) throw new Error(`Kill switch update failed: ${res.status}`);
}

export async function resetCircuitBreaker(token: string): Promise<void> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/circuit-breaker/reset`, {
    method: "POST",
    headers: { Authorization: `Bearer ${token}` },
  });
  if (!res.ok) throw new Error(`Circuit breaker reset failed: ${res.status}`);
}

export async function patchRuntimeConfig(
  patch: Partial<RuntimeConfig>,
  token: string,
): Promise<RuntimeConfig> {
  const res = await fetch(`${CONTROL_PLANE_URL}/api/v1/config`, {
    method: "PATCH",
    headers: {
      "Content-Type": "application/json",
      Authorization: `Bearer ${token}`,
    },
    body: JSON.stringify(patch),
  });
  if (!res.ok) throw new Error(`Hot config update failed: ${res.status}`);
  return res.json();
}

export function weiToEth(wei: string | number): string {
  const n = typeof wei === "number" ? wei : Number(wei);
  if (!Number.isFinite(n)) return "0.000000";
  return (n / 1e18).toFixed(6);
}
