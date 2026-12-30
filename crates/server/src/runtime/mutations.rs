//! Runtime mutations: trial-world commit pipeline and idempotent mutation
//! caching, preserving the existing lock order and persistence contract.

use std::future::Future;
use std::sync::atomic::Ordering;
use std::time::Instant;

use engine::event_log::CommandLogMeta;
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::world::{WORLD_SCHEMA_VERSION, World};
use serde_json::Value;

use crate::runtime::error::RuntimeError;
use crate::runtime::state::RuntimeState;
use crate::runtime::types::{IdempotentCommit, PreparedWorld, now_ms, persistence_error};
use crate::snapshot::{
    DeltaPrepOutcome, PreparedDelta, PreparedSnapshot, SnapshotPrepOutcome,
    patch_idempotency_snapshot, prepare_delta_off_executor, prepare_snapshot_off_executor,
};

impl RuntimeState {
    /// Atomically applies a mutating command and persists the resulting
    /// snapshot.
    ///
    /// The command runs on a cloned trial world while the commit/save lock is
    /// held, so no other mutation or background tick can interleave. The trial
    /// is serialized off the world lock and async executor, saved to the store
    /// before it replaces the live in-memory world, and only then swapped in.
    /// A persistence failure discards the trial: balances, orders, profiles,
    /// revision and tick state stay identical to the pre-request snapshot and
    /// the caller receives a structured `500 internal_error`. The returned
    /// revision is the revision that was actually persisted. Use
    /// [`RuntimeState::commit_mutation_if`] for commands that can legitimately be
    /// a no-op; this helper always treats the command as a mutation and
    /// persists volatile clock changes too.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation<T, E, F>(&self, apply: F) -> Result<(T, u64, i64), E>
    where
        F: FnOnce(&mut World) -> Result<T, E>,
        E: From<RuntimeError> + Send,
    {
        self.commit_mutation_logged(None, |world| Ok((apply(world)?, true)))
            .await
    }

    /// Like [`RuntimeState::commit_mutation`] but records an explicit command name
    /// in the bounded event/trace log (T51).
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub async fn commit_mutation_command<T, E, F>(
        &self,
        command: &str,
        apply: F,
    ) -> Result<(T, u64, i64), E>
    where
        F: FnOnce(&mut World) -> Result<T, E>,
        E: From<RuntimeError> + Send,
    {
        self.commit_mutation_logged(Some(command), |world| Ok((apply(world)?, true)))
            .await
    }

    /// Named variant of [`RuntimeState::commit_mutation_if`] for the event/trace
    /// log command name.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub fn commit_mutation_command_if<'a, T, E, F>(
        &'a self,
        command: &'a str,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), E>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        self.commit_mutation_logged(Some(command), apply)
    }

    /// Like [`RuntimeState::commit_mutation`] but the closure reports whether it
    /// actually changed the world. When it returns `changed == false`, the
    /// trial is discarded without snapshot serialization, store write, or
    /// swapping, and volatile clock/heartbeat changes are not persisted. The
    /// live world `revision`/`world_time_ms` are returned.
    ///
    /// # Errors
    ///
    /// Propagates `apply` errors (no save attempted) and returns generic `500`
    /// errors on serialization or store failure.
    pub fn commit_mutation_if<'a, T, E, F>(
        &'a self,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), E>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        self.commit_mutation_logged(None, apply)
    }

    #[allow(clippy::too_many_lines)]
    fn commit_mutation_logged<'a, T, E, F>(
        &'a self,
        command: Option<&'a str>,
        apply: F,
    ) -> impl Future<Output = Result<(T, u64, i64), E>> + 'a
    where
        F: FnOnce(&mut World) -> Result<(T, bool), E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let saved_marker = self.saved_marker();
            let world_wait = Instant::now();
            let world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            let hold_start = Instant::now();
            let current_marker = world_guard.persistence_marker();
            let journal_marker = if self.store.supports_journal()
                && self.journal_schema_ready.load(Ordering::SeqCst)
                && world_guard.revision == last_revision
                && saved_marker.as_ref() == Some(&current_marker)
            {
                Some(current_marker.clone())
            } else {
                None
            };
            let cow_bytes_before = engine::cow::partition_copy_bytes();
            let mut trial = world_guard.clone();
            let base_revision = world_guard.revision;
            let base_world_time = world_guard.world_time_ms;
            let base_next_ledger_id = world_guard.next_ledger_id;
            let base_next_tape_id = world_guard.tape.next_id;
            let base_log_world =
                self.event_log_base_world(base_revision, &world_guard, &current_marker);
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world_guard);
            let (value, changed) = apply(&mut trial)?;
            if !changed {
                return Ok((value, base_revision, base_world_time));
            }
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            if let Some(marker) = journal_marker {
                let prep =
                    prepare_delta_off_executor(trial, marker, last_revision, WORLD_SCHEMA_VERSION)
                        .await;
                let DeltaPrepOutcome {
                    world: mut trial,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_journal_failure(attempt_start.elapsed());
                        return Err(persistence_error(message).into());
                    }
                };
                let Some(prepared) = prepared else {
                    self.persistence_stats.record_journal_skipped_unchanged();
                    return Ok((value, trial.revision, trial.world_time_ms));
                };
                let PreparedDelta {
                    stored,
                    delta,
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                } = prepared;
                let world_time_ms = trial.world_time_ms;
                let persisted_revision = stored.revision;
                let cow_copy_bytes =
                    engine::cow::partition_copy_bytes().saturating_sub(cow_bytes_before);
                self.persistence_stats.record_journal_prepared(
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                    cow_copy_bytes,
                );
                self.ensure_writer_lock_healthy()?;
                self.probe_writer_lock_writable().await?;
                let append_result = self.store.append_delta(stored).await;
                if let Err(err) = append_result {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_journal_failure(attempt_start.elapsed());
                    return Err(persistence_error(err.to_string()).into());
                }
                let saved_marker = Some(trial.persistence_marker());
                self.last_saved_revision
                    .store(persisted_revision, Ordering::SeqCst);
                self.set_saved_fingerprint(None);
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.mark_persistence_ok();
                self.persistence_stats
                    .record_journal_success(attempt_start.elapsed(), uncompressed_bytes);
                let wait = Instant::now();
                let mut world_guard = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                let command_name = Self::log_command_name(command, Some(&delta)).to_string();
                self.record_event_log_command(
                    &command_name,
                    None,
                    base_revision,
                    base_log_world.as_ref(),
                    base_next_ledger_id,
                    base_next_tape_id,
                    Some(&delta),
                    &trial,
                );
                *world_guard = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                drop(world_guard);
                return Ok((value, persisted_revision, world_time_ms));
            }
            self.persistence_stats.record_full_snapshot_serialize();
            let prep = prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
            let SnapshotPrepOutcome {
                world: trial,
                prepared,
            } = match prep {
                Ok(outcome) => outcome,
                Err(message) => {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message).into());
                }
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                return Ok((value, trial.revision, trial.world_time_ms));
            };
            let mut trial = trial;
            let log_delta = trial
                .delta_since(&current_marker, last_revision)
                .ok()
                .flatten();
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let world_time_ms = trial.world_time_ms;
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()).into());
            }
            // Bookkeeping and readiness reflect the committed store write
            // before awaiting the world lock for the trial swap. If this task
            // is cancelled during that lock wait, the next save sees the new
            // last_saved revision and bumps past it (bounded single-process
            // healing; see docs/ARCHITECTURE cancellation note).
            let saved_marker = Some(trial.persistence_marker());
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(saved_marker);
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            let command_name = Self::log_command_name(command, log_delta.as_ref()).to_string();
            self.record_event_log_command(
                &command_name,
                None,
                base_revision,
                base_log_world.as_ref(),
                base_next_ledger_id,
                base_next_tape_id,
                log_delta.as_ref(),
                &trial,
            );
            *world_guard = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world_guard);
            Ok((value, prepared.revision, world_time_ms))
        })
    }

    /// Applies a mutating command with optional client idempotency-key
    /// caching, committing the mutation and its cached response atomically.
    ///
    /// * `profile_id`/`scope`/`key` scope the cache so one profile cannot
    ///   observe another profile's response and endpoints do not collide.
    /// * A retry with the same key/profile/scope and `request_hash` returns the
    ///   original response with `replayed: true` without saving or mutating.
    /// * Reusing the key with a different request body returns
    ///   `409 idempotency_key_reused`.
    /// * `validate` runs before cache lookup (session/ownership checks) so a
    ///   replay still requires a valid active session.
    /// * Without a key this behaves like [`RuntimeState::commit_mutation`], built
    ///   through `build` to produce the JSON body.
    /// * Cache hits are checked on the live world before cloning, so replays
    ///   do not pay the trial-clone cost.
    /// * Only mutating successes are cached: a successful command that leaves
    ///   the world byte-identical is returned but not stored in the cache
    ///   (all five wired endpoints always mutate/bump revision on success).
    ///
    /// # Errors
    ///
    /// Propagates validation/command errors and returns generic `500` errors
    /// on serialization or store failure (with no in-memory mutation).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_idempotent_mutation<'a, T, E, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: u16,
        validate: V,
        apply: F,
        build: B,
    ) -> impl Future<Output = Result<IdempotentCommit, E>> + 'a
    where
        V: FnOnce(&World) -> Result<(), E> + 'a,
        F: FnOnce(&mut World) -> Result<T, E> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        self.commit_idempotent_mutation_inner(
            profile_id,
            scope,
            key,
            request_hash,
            status,
            validate,
            apply,
            build,
            None,
        )
    }

    /// Like [`RuntimeState::commit_idempotent_mutation`] with explicit sanitized
    /// structured command metadata (venue/refs/amount) for the event trace log.
    ///
    /// # Errors
    ///
    /// Propagates validation/command errors and returns generic `500` errors
    /// on serialization or store failure (with no in-memory mutation).
    #[allow(clippy::too_many_arguments)]
    pub fn commit_idempotent_mutation_with_metadata<'a, T, E, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: u16,
        validate: V,
        apply: F,
        build: B,
        metadata: CommandLogMeta,
    ) -> impl Future<Output = Result<IdempotentCommit, E>> + 'a
    where
        V: FnOnce(&World) -> Result<(), E> + 'a,
        F: FnOnce(&mut World) -> Result<T, E> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        self.commit_idempotent_mutation_inner(
            profile_id,
            scope,
            key,
            request_hash,
            status,
            validate,
            apply,
            build,
            Some(metadata),
        )
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    fn commit_idempotent_mutation_inner<'a, T, E, V, F, B>(
        &'a self,
        profile_id: &'a str,
        scope: &'a str,
        key: Option<&'a str>,
        request_hash: u64,
        status: u16,
        validate: V,
        apply: F,
        build: B,
        metadata: Option<CommandLogMeta>,
    ) -> impl Future<Output = Result<IdempotentCommit, E>> + 'a
    where
        V: FnOnce(&World) -> Result<(), E> + 'a,
        F: FnOnce(&mut World) -> Result<T, E> + 'a,
        B: FnOnce(T, u64, i64) -> Result<Value, E> + 'a,
        E: From<RuntimeError> + Send + 'a,
    {
        Box::pin(async move {
            self.ensure_writer_lock_healthy()?;
            let attempt_start = Instant::now();
            let _tick_commit_guard = self.tick_commit_lock.lock().await;
            let save_wait = Instant::now();
            let _guard = self.save_lock.lock().await;
            self.ensure_writer_lock_healthy()?;
            self.persistence_stats
                .record_save_lock_wait(save_wait.elapsed());
            let last_revision = self.last_saved_revision.load(Ordering::SeqCst);
            let last_fingerprint = self.saved_fingerprint();
            let saved_marker = self.saved_marker();
            let world_wait = Instant::now();
            let world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(world_wait.elapsed());
            validate(&world_guard)?;
            if let Some(key) = key
                && let Some(entry) = world_guard.idempotency.lookup(profile_id, scope, key)
            {
                if entry.request_hash != request_hash {
                    return Err(RuntimeError::idempotency_key_reused().into());
                }
                let replay_status = if (100..=999).contains(&entry.status) {
                    entry.status
                } else {
                    status
                };
                return Ok(IdempotentCommit {
                    status: replay_status,
                    body: entry.response.clone(),
                    replayed: true,
                    revision: entry.revision,
                    world_time_ms: entry.world_time_ms,
                });
            }
            let hold_start = Instant::now();
            let current_marker = world_guard.persistence_marker();
            let journal_marker = if self.store.supports_journal()
                && self.journal_schema_ready.load(Ordering::SeqCst)
                && world_guard.revision == last_revision
                && saved_marker.as_ref() == Some(&current_marker)
            {
                Some(current_marker.clone())
            } else {
                None
            };
            let cow_bytes_before = engine::cow::partition_copy_bytes();
            let mut trial = world_guard.clone();
            let base_revision = world_guard.revision;
            let base_next_ledger_id = world_guard.next_ledger_id;
            let base_next_tape_id = world_guard.tape.next_id;
            let base_log_world =
                self.event_log_base_world(base_revision, &world_guard, &current_marker);
            self.persistence_stats
                .record_world_lock_hold(hold_start.elapsed());
            drop(world_guard);
            let value = apply(&mut trial)?;
            self.merge_runtime_heartbeat_into_trial(&mut trial);
            if let Some(marker) = journal_marker {
                let mut trial = trial;
                if trial.revision <= last_revision {
                    let precheck = prepare_delta_off_executor(
                        trial,
                        marker.clone(),
                        last_revision,
                        WORLD_SCHEMA_VERSION,
                    )
                    .await;
                    let DeltaPrepOutcome {
                        world: returned_world,
                        prepared,
                    } = match precheck {
                        Ok(outcome) => outcome,
                        Err(message) => {
                            self.mark_persistence_failed();
                            self.persistence_stats
                                .record_journal_failure(attempt_start.elapsed());
                            return Err(persistence_error(message).into());
                        }
                    };
                    trial = returned_world;
                    if prepared.is_none() {
                        let body = build(value, trial.revision, trial.world_time_ms)?;
                        self.persistence_stats.record_journal_skipped_unchanged();
                        return Ok(IdempotentCommit {
                            status,
                            body,
                            replayed: false,
                            revision: trial.revision,
                            world_time_ms: trial.world_time_ms,
                        });
                    }
                }
                let revision = trial.revision;
                let world_time_ms = trial.world_time_ms;
                let body = build(value, revision, world_time_ms)?;
                if let Some(key) = key {
                    let map_key = IdempotencyState::map_key(profile_id, scope, key);
                    trial.idempotency.insert(
                        map_key,
                        IdempotencyEntry {
                            profile_id: profile_id.to_string(),
                            scope: scope.to_string(),
                            request_hash,
                            status,
                            response: body.clone(),
                            revision,
                            world_time_ms,
                            created_at_ms: now_ms(),
                        },
                    );
                }
                let prep =
                    prepare_delta_off_executor(trial, marker, last_revision, WORLD_SCHEMA_VERSION)
                        .await;
                let DeltaPrepOutcome {
                    world: mut trial,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_journal_failure(attempt_start.elapsed());
                        return Err(persistence_error(message).into());
                    }
                };
                let Some(prepared) = prepared else {
                    self.persistence_stats.record_journal_skipped_unchanged();
                    return Ok(IdempotentCommit {
                        status,
                        body,
                        replayed: false,
                        revision: trial.revision,
                        world_time_ms: trial.world_time_ms,
                    });
                };
                let PreparedDelta {
                    stored,
                    delta,
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                } = prepared;
                let persisted_revision = stored.revision;
                let cow_copy_bytes =
                    engine::cow::partition_copy_bytes().saturating_sub(cow_bytes_before);
                self.persistence_stats.record_journal_prepared(
                    serialize_ms,
                    uncompressed_bytes,
                    stored_bytes,
                    changed_cow_partitions,
                    raw_fields_written,
                    cow_copy_bytes,
                );
                self.ensure_writer_lock_healthy()?;
                self.probe_writer_lock_writable().await?;
                if let Err(err) = self.store.append_delta(stored).await {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_journal_failure(attempt_start.elapsed());
                    return Err(persistence_error(err.to_string()).into());
                }
                let saved_marker = Some(trial.persistence_marker());
                self.last_saved_revision
                    .store(persisted_revision, Ordering::SeqCst);
                self.set_saved_fingerprint(None);
                self.set_saved_marker(saved_marker);
                self.bump_persist_epoch();
                self.mark_persistence_ok();
                self.persistence_stats
                    .record_journal_success(attempt_start.elapsed(), uncompressed_bytes);
                let wait = Instant::now();
                let mut world_guard = self.world.lock().await;
                self.persistence_stats
                    .record_world_lock_wait(wait.elapsed());
                let hold = Instant::now();
                self.merge_runtime_heartbeat(&mut trial);
                self.record_event_log_command(
                    scope,
                    metadata.as_ref(),
                    base_revision,
                    base_log_world.as_ref(),
                    base_next_ledger_id,
                    base_next_tape_id,
                    Some(&delta),
                    &trial,
                );
                *world_guard = trial;
                self.persistence_stats
                    .record_world_lock_hold(hold.elapsed());
                drop(world_guard);
                return Ok(IdempotentCommit {
                    status,
                    body,
                    replayed: false,
                    revision: persisted_revision,
                    world_time_ms,
                });
            }
            let mut precomputed: Option<PreparedSnapshot> = None;
            if trial.revision <= last_revision {
                self.persistence_stats.record_full_snapshot_serialize();
                let prep =
                    prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
                match prep {
                    Ok(outcome) => {
                        trial = outcome.world;
                        if let Some(prepared) = outcome.prepared {
                            // Volatile-only change bumped the revision. Keep the
                            // already-prepared snapshot and reuse it after body
                            // build/cache insertion (patching only the bounded
                            // idempotency object) instead of re-serializing the
                            // whole world a second time.
                            precomputed = Some(prepared);
                        } else {
                            let body = build(value, trial.revision, trial.world_time_ms)?;
                            self.persistence_stats.record_skipped_unchanged();
                            return Ok(IdempotentCommit {
                                status,
                                body,
                                replayed: false,
                                revision: trial.revision,
                                world_time_ms: trial.world_time_ms,
                            });
                        }
                    }
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_failed_attempt(attempt_start.elapsed(), now_ms());
                        return Err(persistence_error(message).into());
                    }
                }
            }
            let revision = trial.revision;
            let world_time_ms = trial.world_time_ms;
            let body = build(value, revision, world_time_ms)?;
            let cache_inserted = if let Some(key) = key {
                let map_key = IdempotencyState::map_key(profile_id, scope, key);
                trial.idempotency.insert(
                    map_key,
                    IdempotencyEntry {
                        profile_id: profile_id.to_string(),
                        scope: scope.to_string(),
                        request_hash,
                        status,
                        response: body.clone(),
                        revision,
                        world_time_ms,
                        created_at_ms: now_ms(),
                    },
                );
                true
            } else {
                false
            };
            let prepared = if let Some(mut prepared) = precomputed {
                if cache_inserted
                    && let Err(message) =
                        patch_idempotency_snapshot(&mut prepared, &trial.idempotency)
                {
                    self.mark_persistence_failed();
                    self.persistence_stats
                        .record_failed_attempt(attempt_start.elapsed(), now_ms());
                    return Err(persistence_error(message).into());
                }
                Some(prepared)
            } else {
                self.persistence_stats.record_full_snapshot_serialize();
                let prep =
                    prepare_snapshot_off_executor(trial, last_revision, last_fingerprint).await;
                let SnapshotPrepOutcome {
                    world: returned_world,
                    prepared,
                } = match prep {
                    Ok(outcome) => outcome,
                    Err(message) => {
                        self.mark_persistence_failed();
                        self.persistence_stats
                            .record_failed_attempt(attempt_start.elapsed(), now_ms());
                        return Err(persistence_error(message).into());
                    }
                };
                trial = returned_world;
                prepared
            };
            let Some(prepared) = prepared else {
                self.persistence_stats.record_skipped_unchanged();
                return Ok(IdempotentCommit {
                    status,
                    body,
                    replayed: false,
                    revision: trial.revision,
                    world_time_ms: trial.world_time_ms,
                });
            };
            let mut trial = trial;
            let log_delta = trial
                .delta_since(&current_marker, last_revision)
                .ok()
                .flatten();
            self.ensure_writer_lock_healthy()?;
            self.probe_writer_lock_writable().await?;
            let prepared = PreparedWorld::from(prepared);
            self.persistence_stats.record_attempt();
            self.persistence_stats.record_prepared(
                prepared.serialize_ms,
                prepared.serialized_bytes,
                prepared.stored_bytes,
            );
            let store_start = Instant::now();
            let save_result = self.store.save(prepared.snapshot).await;
            self.persistence_stats
                .record_store_save(store_start.elapsed());
            if let Err(err) = save_result {
                self.mark_persistence_failed();
                self.persistence_stats
                    .record_failure(attempt_start.elapsed(), now_ms());
                return Err(persistence_error(err.to_string()).into());
            }
            self.last_saved_revision
                .store(prepared.revision, Ordering::SeqCst);
            self.set_saved_fingerprint(Some(prepared.fingerprint));
            self.set_saved_marker(Some(trial.persistence_marker()));
            self.journal_schema_ready.store(true, Ordering::SeqCst);
            self.bump_persist_epoch();
            self.mark_persistence_ok();
            self.persistence_stats
                .record_success(attempt_start.elapsed(), now_ms());
            let wait = Instant::now();
            let mut world_guard = self.world.lock().await;
            self.persistence_stats
                .record_world_lock_wait(wait.elapsed());
            let hold = Instant::now();
            self.merge_runtime_heartbeat(&mut trial);
            self.record_event_log_command(
                scope,
                metadata.as_ref(),
                base_revision,
                base_log_world.as_ref(),
                base_next_ledger_id,
                base_next_tape_id,
                log_delta.as_ref(),
                &trial,
            );
            *world_guard = trial;
            self.persistence_stats
                .record_world_lock_hold(hold.elapsed());
            drop(world_guard);
            Ok(IdempotentCommit {
                status,
                body,
                replayed: false,
                revision: prepared.revision,
                world_time_ms,
            })
        })
    }
}
