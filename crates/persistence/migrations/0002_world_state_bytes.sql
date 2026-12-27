-- T46: store compact versioned compressed snapshot envelopes as BYTEA.
--
-- Full database wipe is approved for this deploy, so legacy JSONB snapshots
-- are intentionally discarded rather than converted:
--   1. clear any existing row (a NOT NULL BYTEA column cannot be added to a
--      populated table without a default),
--   2. drop the old JSONB column,
--   3. add the new BYTEA column.
-- Fresh installations run 0001 then this migration with an empty table; an
-- existing deployment with a JSONB row loses that row and bootstraps a fresh
-- world snapshot in the new envelope format.
DELETE FROM world_state;
ALTER TABLE world_state DROP COLUMN state;
ALTER TABLE world_state ADD COLUMN state BYTEA NOT NULL CHECK (octet_length(state) > 0);
