-- VAULT730 single-world snapshot store (design §0.3 ruling 2).
-- One row (id = 1) holds the whole serializable engine world as JSONB with
-- a monotonically increasing revision used for optimistic concurrency.
CREATE TABLE IF NOT EXISTS world_state (
    id SMALLINT PRIMARY KEY CHECK (id = 1),
    revision BIGINT NOT NULL CHECK (revision >= 1),
    saved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    state JSONB NOT NULL
);
