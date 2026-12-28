# Backup and restore runbook

Operator runbook for VAULT730 PostgreSQL backups and restores. The deployment
topology and general Coolify operations live in [`docs/DEPLOY.md`](DEPLOY.md);
this document covers the `scripts/backup-db.sh` and `scripts/restore-db.sh`
tooling, retention, offsite copies, and restore drills.

## What is backed up

Only PostgreSQL holds mutable world state: a single `BYTEA` `world_state`
snapshot row containing the deterministic compressed `V730SNAP` envelope
(T46 codec), plus the SQLx migrations table. The catalog, content pack, and
images under `data/` are committed in git and rebuilt into the API image, and
runtime secrets live in Coolify environment variables (they are not in the
dump).

The snapshot size depends on the catalog/history and codec state: T58
full-catalog harness worlds measured ~37.9–38.8 MB logical JSON / ~2.3–2.4 MB
zstd compressed, while the production seed-730 checkpoint measured ~6.7 MB
serialized / ~0.66 MB stored `BYTEA` (see [`docs/BALANCE.md`](BALANCE.md)).
The compressed custom-format dump remains small and fast enough for a daily
schedule.

## Current production setup (2026-12-22)

- Coolify standalone resource **`vault730-db`** has a daily scheduled backup at
  **03:00 UTC** with **local retention 7 days**.
- Keep that schedule enabled and verify that the scheduled output is a valid
  archive (not just a non-empty file). The scripts below are the canonical
  implementation for manual runs, host cron, or replacing the scheduled
  command with checksum/offsite verification.
- Only one API process may write the world at a time. Stop `api` before any
  restore (see [Single-writer constraint](#single-writer-constraint)).

## Requirements

- `bash`, `pg_dump`, `pg_restore` (matching the PostgreSQL server major
  version, currently PostgreSQL 18), `sha256sum`, `mktemp`, `date`, `sed`, and
  `env`.
- Connection credentials via `DATABASE_URL` or libpq `PG*` environment
  variables. Never bake credentials into scripts, cron command lines, or logs;
  prefer Coolify env or a root-readable env file (`chmod 600`).

## Environment variables

| Variable | Default | Purpose |
| --- | --- | --- |
| `DATABASE_URL` | unset | `postgres://` or `postgresql://` URL with host and database. Parsed into `PGHOST`/`PGPORT`/`PGUSER`/`PGPASSWORD`/`PGDATABASE` (and common query params such as `sslmode`) in the child environment so the URL/password never appear in argv or logs. |
| `PGHOST`, `PGPORT`, `PGUSER`, `PGDATABASE`, `PGPASSWORD`, `PGPASSFILE` | libpq defaults | Used when `DATABASE_URL` is unset. The scripts require an explicit `DATABASE_URL` or `PG*` target and do not fall back to local defaults on their own. |
| `BACKUP_DIR` | `./backups` | Backup output directory. Production recommendation: `/var/backups/vault730` outside the repo. Created with `0700` (umask `077`) if missing; files are `0600`. |
| `BACKUP_RETENTION_DAYS` | `7` | Delete own dumps older than N days (UTC filename timestamp). Positive integer. |
| `BACKUP_RETENTION_COUNT` | unset | If set, keep only the newest N own dumps (overrides days). Positive integer. |
| `BACKUP_OFFSITE_CMD` | unset | Optional shell hook run after local verification and before retention (see [Offsite copies](#offsite-copies-s3-rclone)); receives `$1`=dump path, `$2`=checksum path and `BACKUP_FILE` / `BACKUP_SHA256_FILE`. The command itself is never echoed. |
| `PGCONNECT_TIMEOUT` | `10` | libpq connect timeout (overridden by URL `connect_timeout` query parameter). |

### File naming and checksums

Backups are written as:

```text
vault730-db-YYYYMMDDTHHMMSSZ.dump
vault730-db-YYYYMMDDTHHMMSSZ.dump.sha256
```

The UTC timestamp is captured once per run. `backup-db.sh` dumps to a hidden
temporary file in `BACKUP_DIR`, verifies it with `pg_restore --list`, computes
its SHA-256, then atomically publishes the dump and checksum with `mv`. Any
failure before publication removes the temp files; no partial `.dump` is left
behind. The checksum file contains the basename only, so the pair can be moved
together and verified with `sha256sum -c`.

## Backup

### Manual / host run

```sh
umask 077
export BACKUP_DIR=/var/backups/vault730
export DATABASE_URL='postgres://vault:<password>@db:5432/vault'   # or export PG* vars
export BACKUP_RETENTION_DAYS=7
# optional: export BACKUP_OFFSITE_CMD='...'

scripts/backup-db.sh --dry-run      # validate target/config, write nothing
scripts/backup-db.sh                # dump, verify, checksum, offsite hook, prune
```

For local development compose, `DATABASE_URL=postgres://vault:vault@localhost:5432/vault`
and the default `BACKUP_DIR=./backups` work. `.gitignore` excludes the usual
local runtime artifacts; still keep backups outside the repo in production.

Do not pass the password on the command line. When using cron or a Coolify
scheduled task, load the connection target from a `0600` env file or the
platform's injected environment, and point `BACKUP_DIR` at persistent storage.
If the host does not have PostgreSQL client tools installed, run the script
inside a matching `postgres:<major>-alpine` container on the database network
with `BACKUP_DIR` bind-mounted to `/var/backups/vault730`; do not copy the
database image's credentials into command arguments.

A successful run prints the final dump path, size, and SHA-256 (no secrets or
URLs) and exits `0`.

### Scheduling

The production `vault730-db` daily 03:00 UTC schedule with 7-day local
retention is already configured in Coolify. If the backup job is moved to host
cron, for example:

```cron
15 3 * * * /home/ubuntu/market-arcade/scripts/backup-db.sh >>/var/log/vault730-backup.log 2>&1
```

(cron strips most environment variables; load the target and `BACKUP_DIR` from
a root-owned `0600` env file rather than putting `DATABASE_URL` in the crontab
line). Keep logs free of secrets; the script only prints redacted errors and
metadata.

### Retention safety

Pruning only considers **regular, non-symlink files directly inside
`BACKUP_DIR`** whose names match exactly:

```text
^vault730-db-[0-9]{8}T[0-9]{6}Z\.dump$
```

A matching regular dump is deleted together with its regular `.dump.sha256`
checksum when present; if the dump or its checksum entry is a symlink or other
non-regular file, pruning skips the pair and leaves both untouched. Other
files, non-UTC or manual names, nested directories, symlinks, and anything
outside `BACKUP_DIR` are never touched. There are no wildcard deletes on
arbitrary paths.

## Offsite copies (S3/rclone)

A backup on the same host/volume does not survive host or volume loss. Copy
each verified dump and its checksum off-host after every run, for example with
`rclone` (configure the remote in a root-only config file, not in the hook
string) or the AWS CLI:

```sh
export BACKUP_OFFSITE_CMD='
  set -eu
  rclone copy "$1" vault730-offsite:vault730-backups/
  rclone copy "$2" vault730-offsite:vault730-backups/
'
```

or:

```sh
export BACKUP_OFFSITE_CMD='
  set -eu
  aws s3 cp "$1" "s3://<bucket>/vault730/$(basename "$1")" --sse AES256
  aws s3 cp "$2" "s3://<bucket>/vault730/$(basename "$2")" --sse AES256
'
```

The hook runs with `$1`=dump, `$2`=checksum, and `BACKUP_FILE` /
`BACKUP_SHA256_FILE` exported. It is invoked via `sh -c` after local
verification and before local retention. A non-zero hook exit code makes the
backup command exit `7` while keeping the verified local dump in place; hook
output and the command string are not printed.

### Encrypted offsite pipeline

Provider-side encryption (SSE) is worth enabling, but encrypting before upload
also protects against bucket/provider/credential compromise. `age` is a good
fit because the public recipient can live in the hook environment while the
private identity stays off the backup host and is only fetched for drills:

```sh
# Public recipient only; this is not a secret.
export VAULT730_AGE_RECIPIENT='age1...'

export BACKUP_OFFSITE_CMD='
  set -eu
  tmp="$(mktemp -d "${TMPDIR:-/tmp}/vault730-offsite.XXXXXX")"
  cleanup() {
    rm -f -- "$tmp"/*.age 2>/dev/null || true
    rmdir -- "$tmp" 2>/dev/null || true
  }
  trap cleanup EXIT
  age -r "$VAULT730_AGE_RECIPIENT" -o "$tmp/$(basename "$1").age" "$1"
  age -r "$VAULT730_AGE_RECIPIENT" -o "$tmp/$(basename "$2").age" "$2"
  rclone copy "$tmp" vault730-offsite:vault730-backups/
'
```

The same pattern works with `gpg --batch --yes --trust-model always --encrypt
--recipient "$VAULT730_GPG_RECIPIENT" --output "$tmp/$(basename "$1").gpg"
"$1"` (or `openssl enc`), adding `.gpg` objects instead of `.age`. The scripts
do not require `age`/`gpg`; if encryption fails or is missing, the hook exits
non-zero, backup exits `7`, and the verified local dump is kept for retry.

Encrypt **both** the dump and its `.sha256` file. The checksum file records the
plaintext dump basename, so after downloading `.dump.age` and `.sha256.age`,
decrypt them back to the original `vault730-db-YYYYMMDDTHHMMSSZ.dump` and
`.dump.sha256` names before `sha256sum -c` / `restore-db.sh --verify-only`.
Never upload only the dump or rename the decrypted checksum target.

Key management and rotation:

- Keep the private identity/decryption key out of the offsite bucket and off
  the backup host where possible (password manager or separate secret store).
  For unattended drills it may live in a root-only `0600` file on the operator
  workstation; never commit it, pass key material in argv/env values that get
  logged, or copy it into `BACKUP_DIR`.
- Use bucket credentials scoped to write-only uploads plus lifecycle/object
  lock/versioning; keep provider SSE enabled as an extra layer.
- To rotate: generate a new keypair, update `VAULT730_AGE_RECIPIENT` (and the
  hook environment) and take a fresh backup, verify download + decrypt +
  `--verify-only` with the new identity, then keep the old identity only until
  all objects encrypted with it expire from offsite retention. If a key is
  compromised, generate a new keypair immediately, rotate bucket credentials,
  and re-encrypt retained artifacts; losing every copy of the private key makes
  the offsite backups unrecoverable.

### Offsite restore drill

Run this at least monthly and after backup/restore script, key, or PostgreSQL
image changes, using a disposable scratch target (never production). The
example fetches the pair from offsite; for encrypted backups also download the
`.age`/`.gpg` objects and decrypt them into `$DRILL_DIR` with the original
filenames first (private identity `0600`, `umask 077`).

```sh
umask 077
DRILL_DIR="$(mktemp -d /tmp/vault730-drill.XXXXXX)"
STAMP=YYYYMMDDTHHMMSSZ

# 1. Download the pair from offsite (plaintext remote):
rclone copy "vault730-offsite:vault730-backups/vault730-db-${STAMP}.dump" "$DRILL_DIR"/
rclone copy "vault730-offsite:vault730-backups/vault730-db-${STAMP}.dump.sha256" "$DRILL_DIR"/
# Encrypted remote (age): download both ciphertext objects, then decrypt both
# back to the original dump/checksum names (for gpg substitute .gpg + gpg -d).
#   rclone copy "vault730-offsite:vault730-backups/vault730-db-${STAMP}.dump.age" "$DRILL_DIR"/
#   rclone copy "vault730-offsite:vault730-backups/vault730-db-${STAMP}.dump.sha256.age" "$DRILL_DIR"/
#   age -d -i /root/.config/vault730/age-identity.txt \
#     -o "$DRILL_DIR/vault730-db-${STAMP}.dump" \
#     "$DRILL_DIR/vault730-db-${STAMP}.dump.age"
#   age -d -i /root/.config/vault730/age-identity.txt \
#     -o "$DRILL_DIR/vault730-db-${STAMP}.dump.sha256" \
#     "$DRILL_DIR/vault730-db-${STAMP}.dump.sha256.age"
DUMP="$DRILL_DIR/vault730-db-${STAMP}.dump"

# 2. Verify checksum (must succeed; mismatch exits 6) and archive contents.
scripts/restore-db.sh --verify-only "$DUMP"

# 3. Start a disposable scratch Postgres (matching major version) and wait for readiness.
docker run --rm -d --name vault730-restore-drill \
  -e POSTGRES_USER=vault -e POSTGRES_PASSWORD=drill-only-password -e POSTGRES_DB=vault \
  -p 127.0.0.1:55432:5432 postgres:18-alpine
until docker exec vault730-restore-drill pg_isready -U vault -d vault >/dev/null 2>&1; do
  sleep 1
done

# 4. Dry-run, then restore into scratch only.
SCRATCH_URL='postgres://vault:drill-only-password@127.0.0.1:55432/vault'
DATABASE_URL="$SCRATCH_URL" scripts/restore-db.sh --dry-run "$DUMP"
DATABASE_URL="$SCRATCH_URL" scripts/restore-db.sh --yes "$DUMP"

# 5. Sanity-check restored schema/snapshot (do not print secrets).
PGPASSWORD=drill-only-password psql -h 127.0.0.1 -p 55432 -U vault -d vault \
  -c 'select count(*) from world_state; select version from _sqlx_migrations order by version;'

# 6. Clean up the disposable scratch container and files.
docker rm -f vault730-restore-drill
rm -f -- "$DUMP" "${DUMP}.sha256" \
  "$DRILL_DIR/vault730-db-${STAMP}.dump.age" "$DRILL_DIR/vault730-db-${STAMP}.dump.sha256.age" \
  "$DRILL_DIR/vault730-db-${STAMP}.dump.gpg" "$DRILL_DIR/vault730-db-${STAMP}.dump.sha256.gpg"
rmdir -- "$DRILL_DIR"
```

Record the drill date, backup filename/stamp, checksum+verify-only result,
restore duration, and any anomalies in the ops log. A corrupted offsite copy
(mismatched dump or checksum) must be refused with exit `6` before `pg_restore`
runs; investigate bucket integrity/versioning before retrying.

### Schedule, retention and monitoring

- Daily 03:00 UTC production schedule is configured on `vault730-db` with
  7-day local retention. Keep offsite retention longer than local (for example
  30–90 days by bucket lifecycle/versioning, optionally weekly/monthly
  archives) and enable object versioning/object lock if the provider supports
  it.
- Alert on non-zero backup exits (especially `4`/`5`/`6` verification and `7`
  offsite hook failures), on missing or stale offsite objects (no object newer
  than ~26 hours, or a dump missing its paired checksum), on unexpected size
  drops, and on overdue/failed monthly restore drills. Send alerts to a
  channel independent of the backup host/bucket.
- Keep `BACKUP_OFFSITE_CMD` command strings and credentials out of logs; the
  scripts redact hook output and connection URLs.

## Restore

### Preconditions

1. **Stop the API first.** Stop the Coolify `api` resource or container (and
   leave `web` up or stop it too; it may return 502 briefly). Writes racing a
   restore can be lost or leave mixed state.
2. Confirm the dump matches the release you are running. Snapshot/schema
   changes are forward-only: restore a pre-upgrade dump before rolling back to
   an older image.
3. Confirm the target database exists and you are pointed at the intended one.
   The script refuses to run without an explicit target and requires `--yes`
   (or an interactive typed confirmation) before modifying anything. Reserved
   maintenance database names (`postgres`, `template0`, `template1`) trigger a
   loud warning and require confirmation/`--yes`.
4. Keep the dump and its `.sha256` file together (the checksum is verified
   when present; a missing checksum is a warning, not a failure).

### Verify before restoring

```sh
# Verify checksum (if present) and list the archive contents; no DB target needed
scripts/restore-db.sh --verify-only /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump

# Validate target/plan without changing the database
DATABASE_URL='postgres://vault:<password>@db:5432/vault' \
  scripts/restore-db.sh --dry-run /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump
```

### Restore command

```sh
export DATABASE_URL='postgres://vault:<password>@db:5432/vault'
# or use --database-url ... (prefer env so the URL is not in shell history)

scripts/restore-db.sh --yes /var/backups/vault730/vault730-db-YYYYMMDDTHHMMSSZ.dump
```

The restore runs:

```text
pg_restore --clean --if-exists --no-owner --exit-on-error --no-password <dump>
```

with the URL-derived `PG*` variables applied only to the child process
environment. The target database must already exist; if you are recovering
into a fresh empty database, create it first (for example with `createdb` or
the container's `POSTGRES_DB` initialization). `--clean --if-exists` drops and
recreates objects present in the dump; extra objects not in the dump are not
removed automatically. If you need a clean database, recreate it while the API
is stopped before running the restore.

After a successful restore:

1. Start exactly **one** `api` replica. Startup applies pending migrations,
   loads the restored snapshot, clears stale active sessions, catches up
   offline time, and persists recovery.
2. Check `/api/health` (`database: "ok"`, expected counts) and API logs for
   migration/load errors.
3. Run the read-only/full smoke (`docs/DEPLOY.md`, `scripts/post-deploy-smoke.sh`).
4. If `pg_restore` fails partway, do not start the API; the database may be
   partially restored. Recreate the target database and retry from a verified
   dump, or restore a different backup.

## Single-writer constraint

VAULT730's engine keeps the authoritative world in API process memory and
persists a single compressed `BYTEA` snapshot envelope. Only one API process may run against a
database at a time; horizontal API replicas are unsafe. During backup the
database remains readable/writable and `pg_dump` takes a consistent snapshot;
during restore the API **must be stopped** before `pg_restore` runs and kept at
one replica when restarted. See `docs/ARCHITECTURE.md` and `docs/DEPLOY.md`.

## Restore drill

Automated drill wrapper and RTO/alerts runbook: [`docs/RUNBOOKS.md`](RUNBOOKS.md)
(`scripts/restore-drill.sh --dump ... --target-url ... --dry-run|--yes`).

Run a restore drill at least monthly and after backup/restore script or
PostgreSQL image changes. Never point a drill at production. Drill from the
offsite copy (decrypting first if encryption is enabled) using
[Offsite restore drill](#offsite-restore-drill) at least as often as local
drills. Use a disposable local/scratch PostgreSQL container:

```sh
# 1. Copy the dump + checksum to a scratch location (example)
mkdir -p /tmp/vault730-drill && cp /var/backups/vault730/vault730-db-*.dump* /tmp/vault730-drill/

# 2. Start a disposable scratch Postgres (matching major version)
docker run --rm -d --name vault730-restore-drill \
  -e POSTGRES_USER=vault -e POSTGRES_PASSWORD=drill-only-password -e POSTGRES_DB=vault \
  -p 127.0.0.1:55432:5432 postgres:18-alpine

# 3. Wait for readiness, verify, and restore into scratch only
DUMP=/tmp/vault730-drill/vault730-db-YYYYMMDDTHHMMSSZ.dump
scripts/restore-db.sh --verify-only "$DUMP"
scripts/restore-db.sh --yes --database-url \
  'postgres://vault:drill-only-password@127.0.0.1:55432/vault' "$DUMP"

# 4. Sanity-check restored schema/snapshot (do not print secrets)
PGPASSWORD=drill-only-password psql -h 127.0.0.1 -p 55432 -U vault -d vault \
  -c 'select count(*) from world_state; select version from _sqlx_migrations order by version;'

# 5. Clean up the disposable scratch container and files
docker rm -f vault730-restore-drill
rm -f "$DUMP" "$DUMP.sha256"
rmdir /tmp/vault730-drill
```

For a fuller drill, start the API with `TEST_HELPERS=0` against the scratch
database, confirm `/api/health` and a read-only smoke, then tear down. Record
the date, backup filename, checksum result, and restore duration in the ops
log.

## Point-in-time recovery and managed PostgreSQL (optional)

The current deployment is a self-managed PostgreSQL 18 container with one
`pgdata` volume and the daily logical `pg_dump -Fc` backup described above.
No WAL archiving, streaming replica, or managed PITR service is configured in
this repository. The supported baseline is verified daily dumps (RPO up to
the last successful scheduled run, typically up to 24 h) with offsite copies
and tested restore drills.

### Logical snapshot vs PITR

- `pg_dump -Fc` is a consistent logical snapshot at one instant. It cannot
  replay transactions or game ticks between dumps; a restore recovers the
  `world_state` `BYTEA` snapshot row and SQLx migrations exactly as of that dump.
- PITR requires continuous WAL archiving plus a base backup: either a managed
  PostgreSQL service with automated backups/PITR, or self-managed
  `pg_basebackup`/pgBackRest/WAL-G with `wal_level = replica` (or `logical`),
  `archive_mode = on`, and a working `archive_command`/`archive_library`.
  `pg_dump` alone does not provide PITR; make sure archiving failures
  (`pg_stat_archiver`) are monitored and WAL/base backups are encrypted and
  copied offsite with retention at least as long as the PITR window.
- Database backups (logical or physical/WAL) contain profiles, ledger and
  history, but not Coolify/managed env secrets or the git-committed catalog
  and content pack. Protect PITR archives and keys with the same controls as
  offsite dumps.
- Consider managed PostgreSQL with PITR (or add WAL archiving) when the
  required RPO is shorter than a day or when recovering from a bad
  mutation/deploy within minutes matters. Confirm major-version compatibility
  (currently PostgreSQL 18) and point `DATABASE_URL` at the new instance;
  keep logical dumps/drills as an independent recovery path.

### VAULT730 world semantics after PITR

PITR recovers **database transaction state only**. The engine's authoritative
world lives in the single API process's memory and persists one compressed
`BYTEA` world snapshot envelope; after any PITR recovery:

1. Stop `api` before pointing it at the recovered database (single writer).
2. Start exactly one `api` replica. Startup loads the snapshot, clears any
   persisted active session, finishes any deferred catch-up, catches up
   elapsed real time offline at x1, and persists recovery.
3. The recovered `world_state` row is the latest persisted snapshot at or
   before the PITR target time (state that was only in memory or never
   committed is not in the database). If that snapshot's clock is earlier than
   wall clock, offline catch-up advances the world at x1 to real time, but it
   cannot recreate commands, edits, or ticks after the snapshot/target. PITR
   does not change the world snapshot's single-writer, offline catch-up, or
   forward-migration semantics; to recover to before a schema migration, run
   the matching older API image.
4. Verify `/api/health`, run the smoke, and check logs as in
   [Restore](#restore).

Accepted residual: fully encrypted offsite copies together with PITR (and a
managed PostgreSQL migration) are deployment-dependent. Until an operator
provisions, monitors, and drills them, this repository guarantees only the
tested scripts and runbook baseline above, not provider-side PITR, automatic
key management, or offsite scheduling.

## Automated tests

Script tests use stub `pg_dump`/`pg_restore` binaries and real
`sha256sum`/`date`/`mktemp`; they require no database or Docker:

```sh
bash scripts/tests/test-backup-restore.sh
make test-scripts
```

Coverage includes backup success + checksum + `pg_restore --list` verify,
percent-encoded URL parsing and secret redaction, failure cleanup (no partial
final file), retention days/count pruning only inside `BACKUP_DIR` (including
skipping symlink/non-regular entries and preserving their targets), offsite
hook invocation/failure, offsite restore drill (backup -> fake offsite copy ->
local loss -> fetch -> `--verify-only` -> dry-run -> restore), refusal of a
corrupted offsite dump/checksum before `pg_restore`, encrypted offsite hook
pipeline using a stub `age` (encrypt + temp cleanup on success and hook
failure + decrypt + checksum + restore, no real keys/network), restore
checksum mismatch refusal, verify-only, dry-run, target/confirmation guards,
and restore flag/env checks.

## Exit codes

`scripts/backup-db.sh`:

| Code | Meaning |
| --- | --- |
| `0` | Backup verified, checksummed, offsite hook (if any) succeeded, retention done. |
| `2` | Usage/config error (missing target, invalid URL, bad retention value, existing timestamp). |
| `3` | Required command missing. |
| `4` | `pg_dump` failed or produced an empty dump; no backup written. |
| `5` | `pg_restore --list` verification failed; no backup written. |
| `6` | Checksum computation/publication verification failed; backup removed. |
| `7` | Offsite hook failed; verified local backup kept. |
| `8` | Retention pruning failed; new backup kept. |

`scripts/restore-db.sh`:

| Code | Meaning |
| --- | --- |
| `0` | Success (restore, dry-run, or verify-only). |
| `2` | Usage/config error, missing/invalid dump or missing target. |
| `3` | Required command missing. |
| `5` | Dump verification (`pg_restore --list`) failed. |
| `6` | Checksum mismatch; restore refused before touching the database. |
| `8` | Confirmation refused or reserved target without `--yes`. |
| `9` | `pg_restore` failed; database may be partially restored. |

## Related documentation

- [`docs/DEPLOY.md`](DEPLOY.md) — Coolify topology, env vars, deploy/rollback,
  reset command, smoke script.
- [`docs/ARCHITECTURE.md`](ARCHITECTURE.md) — single API writer and durable
  snapshot model.
