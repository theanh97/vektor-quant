-- Vektor Quant — PostgreSQL Accounting & Audit Schema (Phase 3/4)

CREATE TABLE IF NOT EXISTS opportunities (
    id                  BIGSERIAL PRIMARY KEY,
    block_number        BIGINT NOT NULL,
    detected_at         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    flash_pool          VARCHAR(42) NOT NULL,
    flash_dex_type      SMALLINT NOT NULL,
    amount_in_wei       NUMERIC(78, 0) NOT NULL,
    sim_gross_wei       NUMERIC(78, 0) NOT NULL,
    sim_l2_fee_wei      NUMERIC(78, 0) NOT NULL,
    sim_l1_fee_wei      NUMERIC(78, 0) NOT NULL,
    sim_net_profit_wei  NUMERIC(78, 0) NOT NULL,
    sim_duration_us     INTEGER NOT NULL,
    shadow_mode         BOOLEAN NOT NULL DEFAULT TRUE
);

CREATE INDEX IF NOT EXISTS idx_opportunities_block ON opportunities (block_number DESC);

CREATE TABLE IF NOT EXISTS executions (
    id                     BIGSERIAL PRIMARY KEY,
    opportunity_id         BIGINT REFERENCES opportunities(id),
    block_number           BIGINT NOT NULL,
    tx_hash                VARCHAR(66) UNIQUE,
    nonce                  BIGINT NOT NULL,
    status                 VARCHAR(16) NOT NULL, -- shadow | submitted | confirmed | reverted
    actual_l2_gas_used     BIGINT,
    actual_l1_fee_wei      NUMERIC(78, 0),
    actual_net_profit_wei  NUMERIC(78, 0),
    revert_reason          TEXT,
    submitted_at           TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    confirmed_at           TIMESTAMPTZ
);

CREATE INDEX IF NOT EXISTS idx_executions_block ON executions (block_number DESC);

CREATE TABLE IF NOT EXISTS audit_logs (
    id          BIGSERIAL PRIMARY KEY,
    actor       VARCHAR(64) NOT NULL,
    source      VARCHAR(32) NOT NULL, -- admin_ui | telegram | cli
    action      VARCHAR(64) NOT NULL,
    payload     JSONB NOT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
