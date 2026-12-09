//! Operator Control Plane: Axum REST/WebSocket API, Prometheus `/metrics`, Audit Trail,
//! and 2-way Telegram Command Router. Designed to bind exclusively to localhost / VPN.

use alloy_primitives::U256;
use arc_swap::ArcSwap;
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{get, patch, post},
    Json, Router,
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;
use tower_http::cors::{Any, CorsLayer};
use tracing::info;
use vektor_common::{base, AccountingEvent, RuntimeConfig};
use vektor_risk::RiskManager;

/// Operator audit trail entry persisted for every hot-config or emergency control action.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub actor: String,
    pub source: String,
    pub action: String,
    pub detail: String,
}

/// Shared state for the Control Plane HTTP/WS server and Telegram 2-way command router.
#[derive(Clone)]
pub struct ControlPlaneState {
    pub config: Arc<ArcSwap<RuntimeConfig>>,
    pub risk: Arc<RiskManager>,
    pub feed_tx: broadcast::Sender<AccountingEvent>,
    pub recent_executions: Arc<Mutex<Vec<AccountingEvent>>>,
    pub audit_logs: Arc<Mutex<Vec<AuditEntry>>>,
    pub operator_token: String,
    pub telegram_allowed_chat_id: i64,
}

impl ControlPlaneState {
    pub fn new(
        config: Arc<ArcSwap<RuntimeConfig>>,
        risk: Arc<RiskManager>,
        operator_token: String,
        telegram_allowed_chat_id: i64,
    ) -> Self {
        let (feed_tx, _) = broadcast::channel(256);
        Self {
            config,
            risk,
            feed_tx,
            recent_executions: Arc::new(Mutex::new(Vec::new())),
            audit_logs: Arc::new(Mutex::new(Vec::new())),
            operator_token,
            telegram_allowed_chat_id,
        }
    }

    pub fn publish_execution(&self, event: AccountingEvent) {
        if let Ok(mut list) = self.recent_executions.lock() {
            list.push(event.clone());
            if list.len() > 200 {
                list.remove(0);
            }
        }
        let _ = self.feed_tx.send(event);
    }

    pub fn record_audit(&self, actor: &str, source: &str, action: &str, detail: impl Into<String>) {
        let entry = AuditEntry {
            actor: actor.to_string(),
            source: source.to_string(),
            action: action.to_string(),
            detail: detail.into(),
        };
        info!(
            actor = %entry.actor,
            source = %entry.source,
            action = %entry.action,
            detail = %entry.detail,
            "Control plane audit action recorded"
        );
        if let Ok(mut logs) = self.audit_logs.lock() {
            logs.push(entry);
            if logs.len() > 500 {
                logs.remove(0);
            }
        }
    }

    fn verify_operator(&self, headers: &HeaderMap) -> bool {
        let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) else {
            return false;
        };
        auth.strip_prefix("Bearer ")
            .is_some_and(|token| token == self.operator_token)
    }
}

#[derive(Debug, Serialize)]
struct HealthResponse {
    status: &'static str,
    chain_id: u64,
    shadow_mode: bool,
    kill_switch: bool,
    circuit_breaker_tripped: bool,
}

#[derive(Debug, Deserialize)]
pub struct HotConfigPatch {
    pub shadow_mode: Option<bool>,
    pub min_profit_wei: Option<U256>,
    pub max_priority_fee_wei: Option<u128>,
    pub max_consecutive_reverts: Option<u32>,
    pub max_node_lag_ms: Option<u64>,
}

#[derive(Debug, Deserialize)]
pub struct KillSwitchPayload {
    pub enabled: bool,
}

/// Build the Axum Control Plane router.
pub fn build_router(state: ControlPlaneState) -> Router {
    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    Router::new()
        .route("/api/v1/health", get(get_health))
        .route("/api/v1/config", get(get_config))
        .route("/api/v1/config", patch(patch_config))
        .route("/api/v1/kill-switch", post(post_kill_switch))
        .route("/api/v1/circuit-breaker/reset", post(post_reset_cb))
        .route("/api/v1/executions", get(get_executions))
        .route("/api/v1/audit-logs", get(get_audit_logs))
        .route("/ws/feed", get(ws_feed))
        .route("/metrics", get(get_metrics))
        .layer(cors)
        .with_state(state)
}

async fn get_health(State(state): State<ControlPlaneState>) -> Json<HealthResponse> {
    let cfg = state.config.load();
    Json(HealthResponse {
        status: "ok",
        chain_id: base::CHAIN_ID,
        shadow_mode: cfg.shadow_mode,
        kill_switch: cfg.kill_switch,
        circuit_breaker_tripped: state.risk.is_tripped(),
    })
}

async fn get_config(State(state): State<ControlPlaneState>) -> Json<RuntimeConfig> {
    Json((**state.config.load()).clone())
}

async fn patch_config(
    State(state): State<ControlPlaneState>,
    headers: HeaderMap,
    Json(patch): Json<HotConfigPatch>,
) -> impl IntoResponse {
    if !state.verify_operator(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": "unauthorized"})));
    }
    let mut next = (**state.config.load()).clone();
    if let Some(v) = patch.shadow_mode {
        next.shadow_mode = v;
    }
    if let Some(v) = patch.min_profit_wei {
        next.min_profit_wei = v;
    }
    if let Some(v) = patch.max_priority_fee_wei {
        next.max_priority_fee_wei = v;
    }
    if let Some(v) = patch.max_consecutive_reverts {
        next.max_consecutive_reverts = v;
    }
    if let Some(v) = patch.max_node_lag_ms {
        next.max_node_lag_ms = v;
    }
    state.config.store(Arc::new(next.clone()));
    state.record_audit("operator", "admin_ui", "hot_config_update", "updated runtime config");
    (StatusCode::OK, Json(serde_json::json!(next)))
}

async fn post_kill_switch(
    State(state): State<ControlPlaneState>,
    headers: HeaderMap,
    Json(payload): Json<KillSwitchPayload>,
) -> impl IntoResponse {
    if !state.verify_operator(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": "unauthorized"})));
    }
    let mut next = (**state.config.load()).clone();
    next.kill_switch = payload.enabled;
    state.config.store(Arc::new(next));
    state.record_audit(
        "operator",
        "admin_ui",
        "kill_switch",
        format!("enabled={}", payload.enabled),
    );
    (StatusCode::OK, Json(serde_json::json!({"kill_switch": payload.enabled})))
}

async fn post_reset_cb(
    State(state): State<ControlPlaneState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    if !state.verify_operator(&headers) {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error": "unauthorized"})));
    }
    state.risk.reset_circuit_breaker();
    state.record_audit("operator", "admin_ui", "reset_circuit_breaker", "breaker cleared");
    (StatusCode::OK, Json(serde_json::json!({"circuit_breaker_tripped": false})))
}

async fn get_executions(State(state): State<ControlPlaneState>) -> Json<Vec<AccountingEvent>> {
    let list = state
        .recent_executions
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    Json(list)
}

async fn get_audit_logs(State(state): State<ControlPlaneState>) -> Json<Vec<AuditEntry>> {
    let list = state
        .audit_logs
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    Json(list)
}

async fn ws_feed(
    ws: WebSocketUpgrade,
    State(state): State<ControlPlaneState>,
) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_ws_socket(socket, state))
}

async fn handle_ws_socket(mut socket: WebSocket, state: ControlPlaneState) {
    let mut rx = state.feed_tx.subscribe();
    while let Ok(event) = rx.recv().await {
        if let Ok(payload) = serde_json::to_string(&event) {
            if socket.send(Message::Text(payload.into())).await.is_err() {
                break;
            }
        }
    }
}

async fn get_metrics(State(state): State<ControlPlaneState>) -> String {
    let cfg = state.config.load();
    let exec_count = state.recent_executions.lock().map(|g| g.len()).unwrap_or(0);
    format!(
        "# HELP vektor_shadow_mode Whether engine is in Shadow Mode (1=shadow, 0=live)\n\
         # TYPE vektor_shadow_mode gauge\n\
         vektor_shadow_mode {}\n\
         # HELP vektor_kill_switch Global kill switch status (1=halted, 0=active)\n\
         # TYPE vektor_kill_switch gauge\n\
         vektor_kill_switch {}\n\
         # HELP vektor_circuit_breaker_tripped Circuit breaker status (1=tripped, 0=ok)\n\
         # TYPE vektor_circuit_breaker_tripped gauge\n\
         vektor_circuit_breaker_tripped {}\n\
         # HELP vektor_executions_total Total recorded arbitrage executions\n\
         # TYPE vektor_executions_total counter\n\
         vektor_executions_total {}\n",
        u8::from(cfg.shadow_mode),
        u8::from(cfg.kill_switch),
        u8::from(state.risk.is_tripped()),
        exec_count
    )
}

/// Two-way Telegram Bot command router restricted strictly to `telegram_allowed_chat_id`.
pub fn handle_telegram_command(state: &ControlPlaneState, chat_id: i64, command: &str) -> String {
    if chat_id != state.telegram_allowed_chat_id {
        return "Unauthorized chat ID.".to_string();
    }

    match command.trim() {
        "/status" => {
            let cfg = state.config.load();
            format!(
                "Vektor Base Status | mode={} | kill_switch={} | circuit_breaker={}",
                if cfg.shadow_mode { "SHADOW" } else { "LIVE" },
                cfg.kill_switch,
                state.risk.is_tripped()
            )
        }
        "/pause" | "/kill" => {
            let mut next = (**state.config.load()).clone();
            next.kill_switch = true;
            state.config.store(Arc::new(next));
            state.record_audit("telegram_operator", "telegram", "kill_switch", "enabled=true");
            "Global Kill Switch ENABLED. All execution halted.".to_string()
        }
        "/resume" => {
            let mut next = (**state.config.load()).clone();
            next.kill_switch = false;
            state.config.store(Arc::new(next));
            state.record_audit("telegram_operator", "telegram", "kill_switch", "enabled=false");
            "Global Kill Switch DISABLED. Execution resumed.".to_string()
        }
        "/reset_cb" => {
            state.risk.reset_circuit_breaker();
            state.record_audit("telegram_operator", "telegram", "reset_circuit_breaker", "cleared");
            "Circuit Breaker reset.".to_string()
        }
        _ => "Supported commands: /status, /pause, /resume, /kill, /reset_cb".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn telegram_two_way_commands_enforce_chat_id_and_mutate_state() {
        let cfg = Arc::new(ArcSwap::from_pointee(RuntimeConfig::default()));
        let risk = Arc::new(RiskManager::new(Arc::clone(&cfg)));
        let state = ControlPlaneState::new(cfg, risk, "secret".into(), 123456);

        assert_eq!(handle_telegram_command(&state, 999999, "/kill"), "Unauthorized chat ID.");
        assert!(!state.config.load().kill_switch);

        let reply = handle_telegram_command(&state, 123456, "/kill");
        assert!(reply.contains("ENABLED"));
        assert!(state.config.load().kill_switch);

        handle_telegram_command(&state, 123456, "/resume");
        assert!(!state.config.load().kill_switch);
        assert_eq!(state.audit_logs.lock().unwrap().len(), 2);
    }
}
