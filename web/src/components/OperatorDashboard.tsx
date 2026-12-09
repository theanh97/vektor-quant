"use client";

import { useCallback, useEffect, useState } from "react";
import {
  AuditEntry,
  CONTROL_PLANE_URL,
  ExecutionRecord,
  HealthStatus,
  RuntimeConfig,
  fetchAuditLogs,
  fetchConfig,
  fetchExecutions,
  fetchHealth,
  patchRuntimeConfig,
  resetCircuitBreaker,
  toggleKillSwitch,
  weiToEth,
} from "@/lib/api";

const DEMO_EXECUTIONS: ExecutionRecord[] = [
  {
    block_number: 67945200,
    tx_hash: null,
    shadow_mode: true,
    flash_pool: "0xb2cc224c1c9feE385f8ad6a55b4d94E92359DC59",
    amount_in_wei: "1200000000000000000",
    sim_net_profit_wei: "5559968217659335",
    actual_net_profit_wei: null,
    sim_duration_us: 320,
    l2_gas_used: 185000,
    l1_data_fee_wei: 180203190513,
    reverted: false,
  },
];

export default function OperatorDashboard() {
  const [connected, setConnected] = useState(false);
  const [health, setHealth] = useState<HealthStatus>({
    status: "offline",
    chain_id: 8453,
    shadow_mode: true,
    kill_switch: false,
    circuit_breaker_tripped: false,
  });
  const [config, setConfig] = useState<RuntimeConfig | null>(null);
  const [executions, setExecutions] = useState<ExecutionRecord[]>(DEMO_EXECUTIONS);
  const [auditLogs, setAuditLogs] = useState<AuditEntry[]>([]);
  const [operatorToken, setOperatorToken] = useState("dev-operator-token");
  const [minProfitEthInput, setMinProfitEthInput] = useState("0.0005");
  const [maxNodeLagInput, setMaxNodeLagInput] = useState("500");
  const [statusMessage, setStatusMessage] = useState<string | null>(null);

  const refreshAll = useCallback(async () => {
    try {
      const [h, c, ex, logs] = await Promise.all([
        fetchHealth(),
        fetchConfig(),
        fetchExecutions(),
        fetchAuditLogs(),
      ]);
      setHealth(h);
      setConfig(c);
      setExecutions(ex.length > 0 ? ex.slice().reverse() : DEMO_EXECUTIONS);
      setAuditLogs(logs.slice().reverse());
      setMinProfitEthInput((Number(c.min_profit_wei) / 1e18).toString());
      setMaxNodeLagInput(c.max_node_lag_ms.toString());
      setConnected(true);
    } catch {
      setConnected(false);
    }
  }, []);

  useEffect(() => {
    void refreshAll();
    const timer = setInterval(() => void refreshAll(), 5000);
    return () => clearInterval(timer);
  }, [refreshAll]);

  useEffect(() => {
    if (!connected) return;
    const wsUrl = CONTROL_PLANE_URL.replace(/^http/, "ws") + "/ws/feed";
    const ws = new WebSocket(wsUrl);
    ws.onmessage = (evt) => {
      try {
        const record = JSON.parse(evt.data as string) as ExecutionRecord;
        setExecutions((prev) => [record, ...prev].slice(0, 100));
      } catch {
        // ignore malformed frames
      }
    };
    return () => ws.close();
  }, [connected]);

  const handleKillSwitch = async () => {
    try {
      await toggleKillSwitch(!health.kill_switch, operatorToken);
      setStatusMessage(
        !health.kill_switch ? "Global Kill Switch ENABLED." : "Global Kill Switch DISABLED.",
      );
      await refreshAll();
    } catch (err) {
      setStatusMessage(String(err));
    }
  };

  const handleResetBreaker = async () => {
    try {
      await resetCircuitBreaker(operatorToken);
      setStatusMessage("Circuit Breaker reset.");
      await refreshAll();
    } catch (err) {
      setStatusMessage(String(err));
    }
  };

  const handleHotConfigSave = async () => {
    try {
      const minProfitWei = BigInt(Math.round(Number(minProfitEthInput) * 1e18)).toString();
      await patchRuntimeConfig(
        {
          min_profit_wei: minProfitWei,
          max_node_lag_ms: Number(maxNodeLagInput),
        },
        operatorToken,
      );
      setStatusMessage("Hot configuration applied via ArcSwap (zero restart).");
      await refreshAll();
    } catch (err) {
      setStatusMessage(String(err));
    }
  };

  return (
    <main className="mx-auto max-w-7xl space-y-6 p-6">
      {/* Header & Health Bar */}
      <header className="flex flex-wrap items-center justify-between gap-4 border-b border-slate-800 pb-4">
        <div>
          <h1 className="text-xl font-semibold tracking-tight text-slate-100">
            VEKTOR QUANT — BASE OPERATOR CONTROL PLANE
          </h1>
          <p className="text-xs text-slate-400">
            Chain ID: {health.chain_id} (Base OP Stack) &bull; Endpoint: {CONTROL_PLANE_URL}
          </p>
        </div>
        <div className="flex items-center gap-3 text-xs font-mono">
          <span
            className={`rounded px-2.5 py-1 ${
              connected
                ? "bg-emerald-950 text-emerald-300 border border-emerald-700"
                : "bg-amber-950 text-amber-300 border border-amber-700"
            }`}
          >
            {connected ? "LIVE ENGINE CONNECTED" : "PREVIEW MODE (START vektor-bin --serve)"}
          </span>
          <span className="rounded border border-slate-700 bg-slate-900 px-2.5 py-1 text-slate-300">
            MODE: {health.shadow_mode ? "SHADOW" : "LIVE"}
          </span>
        </div>
      </header>

      {statusMessage && (
        <div className="rounded border border-sky-800 bg-sky-950/60 px-4 py-2 text-xs font-mono text-sky-200">
          {statusMessage}
        </div>
      )}

      {/* KPI Strip */}
      <section className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-4">
          <div className="text-xs uppercase text-slate-400">Global Kill Switch</div>
          <div
            className={`mt-1 text-lg font-mono font-bold ${
              health.kill_switch ? "text-rose-400" : "text-emerald-400"
            }`}
          >
            {health.kill_switch ? "HALTED" : "ARMED"}
          </div>
        </div>
        <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-4">
          <div className="text-xs uppercase text-slate-400">Circuit Breaker</div>
          <div
            className={`mt-1 text-lg font-mono font-bold ${
              health.circuit_breaker_tripped ? "text-rose-400" : "text-emerald-400"
            }`}
          >
            {health.circuit_breaker_tripped ? "TRIPPED" : "HEALTHY"}
          </div>
        </div>
        <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-4">
          <div className="text-xs uppercase text-slate-400">Min Profit Guard</div>
          <div className="mt-1 text-lg font-mono font-bold text-slate-100">
            {config ? `${weiToEth(config.min_profit_wei)} ETH` : "0.000500 ETH"}
          </div>
        </div>
        <div className="rounded-lg border border-slate-800 bg-slate-900/70 p-4">
          <div className="text-xs uppercase text-slate-400">Recorded Executions</div>
          <div className="mt-1 text-lg font-mono font-bold text-slate-100">
            {executions.length}
          </div>
        </div>
      </section>

      {/* Emergency Controls & Hot Config */}
      <section className="grid grid-cols-1 gap-6 lg:grid-cols-2">
        <div className="space-y-4 rounded-lg border border-slate-800 bg-slate-900/70 p-5">
          <h2 className="text-sm font-semibold uppercase tracking-wider text-slate-300">
            Emergency Risk Controls
          </h2>
          <div>
            <label className="block text-xs text-slate-400">Operator Bearer Token</label>
            <input
              type="password"
              value={operatorToken}
              onChange={(e) => setOperatorToken(e.target.value)}
              className="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-slate-200"
            />
          </div>
          <div className="flex flex-wrap gap-3">
            <button
              onClick={handleKillSwitch}
              className={`rounded px-4 py-2 text-xs font-semibold ${
                health.kill_switch
                  ? "bg-emerald-600 hover:bg-emerald-500 text-white"
                  : "bg-rose-600 hover:bg-rose-500 text-white"
              }`}
            >
              {health.kill_switch ? "RESUME EXECUTION" : "ACTIVATE KILL SWITCH"}
            </button>
            <button
              onClick={handleResetBreaker}
              className="rounded border border-amber-600 bg-amber-950/60 px-4 py-2 text-xs font-semibold text-amber-200 hover:bg-amber-900/60"
            >
              RESET CIRCUIT BREAKER
            </button>
          </div>
        </div>

        <div className="space-y-4 rounded-lg border border-slate-800 bg-slate-900/70 p-5">
          <h2 className="text-sm font-semibold uppercase tracking-wider text-slate-300">
            Hot Configuration (ArcSwap Zero-Restart)
          </h2>
          <div className="grid grid-cols-2 gap-4">
            <div>
              <label className="block text-xs text-slate-400">Min Profit (ETH)</label>
              <input
                type="text"
                value={minProfitEthInput}
                onChange={(e) => setMinProfitEthInput(e.target.value)}
                className="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-slate-200"
              />
            </div>
            <div>
              <label className="block text-xs text-slate-400">Max Node Lag (ms)</label>
              <input
                type="number"
                value={maxNodeLagInput}
                onChange={(e) => setMaxNodeLagInput(e.target.value)}
                className="mt-1 w-full rounded border border-slate-700 bg-slate-950 px-3 py-1.5 font-mono text-xs text-slate-200"
              />
            </div>
          </div>
          <button
            onClick={handleHotConfigSave}
            className="rounded bg-sky-600 px-4 py-2 text-xs font-semibold text-white hover:bg-sky-500"
          >
            APPLY HOT CONFIG
          </button>
        </div>
      </section>

      {/* Live Opportunity & Simulation-vs-Actual Feed */}
      <section className="rounded-lg border border-slate-800 bg-slate-900/70 p-5">
        <h2 className="mb-3 text-sm font-semibold uppercase tracking-wider text-slate-300">
          Live Execution &amp; Simulation-vs-Actual Attribution
        </h2>
        <div className="overflow-x-auto">
          <table className="w-full text-left font-mono text-xs">
            <thead className="border-b border-slate-800 text-slate-400">
              <tr>
                <th className="py-2 pr-4">Block</th>
                <th className="py-2 pr-4">Mode</th>
                <th className="py-2 pr-4">Flash Pool</th>
                <th className="py-2 pr-4">Size (ETH)</th>
                <th className="py-2 pr-4">Sim Net (ETH)</th>
                <th className="py-2 pr-4">Sim Time</th>
                <th className="py-2 pr-4">L2 Gas</th>
                <th className="py-2">Status</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-slate-800/70">
              {executions.map((ex, idx) => (
                <tr key={`${ex.block_number}-${idx}`} className="text-slate-200">
                  <td className="py-2 pr-4">{ex.block_number}</td>
                  <td className="py-2 pr-4">{ex.shadow_mode ? "SHADOW" : "LIVE"}</td>
                  <td className="py-2 pr-4 text-slate-400">
                    {ex.flash_pool.slice(0, 10)}...{ex.flash_pool.slice(-6)}
                  </td>
                  <td className="py-2 pr-4">{weiToEth(ex.amount_in_wei)}</td>
                  <td className="py-2 pr-4 text-emerald-400">
                    +{weiToEth(ex.sim_net_profit_wei)}
                  </td>
                  <td className="py-2 pr-4">{ex.sim_duration_us} us</td>
                  <td className="py-2 pr-4">{ex.l2_gas_used.toLocaleString()}</td>
                  <td className="py-2">
                    <span
                      className={`rounded px-1.5 py-0.5 ${
                        ex.reverted
                          ? "bg-rose-950 text-rose-300"
                          : "bg-emerald-950 text-emerald-300"
                      }`}
                    >
                      {ex.reverted ? "REVERTED" : "OK"}
                    </span>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </section>

      {/* Audit Trail */}
      <section className="rounded-lg border border-slate-800 bg-slate-900/70 p-5">
        <h2 className="mb-3 text-sm font-semibold uppercase tracking-wider text-slate-300">
          Operator Audit Trail
        </h2>
        {auditLogs.length === 0 ? (
          <p className="font-mono text-xs text-slate-500">
            No operator mutations recorded yet in current session.
          </p>
        ) : (
          <ul className="space-y-1.5 font-mono text-xs text-slate-300">
            {auditLogs.map((entry, idx) => (
              <li key={idx} className="rounded bg-slate-950/70 px-3 py-1.5">
                [{entry.source}] {entry.actor}: <span className="text-sky-400">{entry.action}</span>{" "}
                ({entry.detail})
              </li>
            ))}
          </ul>
        )}
      </section>
    </main>
  );
}
