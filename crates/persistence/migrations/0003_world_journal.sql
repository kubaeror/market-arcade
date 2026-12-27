-- T47: durable incremental mutation journal.
-- Each row holds one deterministic compressed delta envelope that applies on
-- top of the previous journal row or the world_state checkpoint revision.
-- Checkpoint/replace/full-save commits prune journal rows atomically inside
-- the same transaction. Crash recovery replays rows with revision greater
-- than the persisted checkpoint revision in ascending revision order.
CREATE TABLE IF NOT EXISTS world_journal (
    revision BIGINT PRIMARY KEY CHECK (revision >= 1),
    base_revision BIGINT NOT NULL CHECK (base_revision >= 1 AND base_revision < revision),
    saved_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    state BYTEA NOT NULL CHECK (octet_length(state) > 0)
);
CREATE INDEX IF NOT EXISTS world_journal_base_revision_idx
    ON world_journal (base_revision);
