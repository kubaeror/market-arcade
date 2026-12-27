//! Exact x1 offline catch-up with progress stepping, plus deferred session
//! creation and bounded restart recovery used by the server so catch-up can
//! run chunked while APIs stay responsive. Catch-up ticks use the same
//! `sim::advance_ticks` pipeline as live ticks (identical seed/commands =>
//! identical state).

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::world::{
    ActiveSession, CatchupRecord, CatchupSummary, SessionEnded, SessionStart, World,
};

use super::offline::{OfflineBaseline, OfflineReport};

/// Maximum ticks applied synchronously during restart recovery before the
/// remaining work is deferred to the background catch-up worker (160 game
/// minutes at the default 5-minute tick cadence; bounded startup latency).
pub const DEFAULT_STARTUP_CATCHUP_TICKS: u64 = 32;

/// Identifies which lifecycle phase owns a persisted [`CatchupProgress`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum CatchupOrigin {
    /// Deferred catch-up attached to an active player session.
    #[default]
    Session,
    /// Restart recovery finishing the persisted deferred session catch-up
    /// (builds the profile Offline Report) before any extra offline time.
    RestartDeferred,
    /// Restart recovery catching up additional offline elapsed time after
    /// the active session was cleared (no Offline Report; records only
    /// `last_catchup`).
    RestartOffline,
}

impl CatchupOrigin {
    /// Whether this progress belongs to an active player session.
    #[must_use]
    pub fn is_session(&self) -> bool {
        matches!(*self, Self::Session)
    }

    /// Whether this progress belongs to restart recovery.
    #[must_use]
    pub fn is_restart(&self) -> bool {
        !self.is_session()
    }
}

/// Chunked catch-up progress persisted while catching up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CatchupProgress {
    pub profile_id: String,
    /// Session token that owns session catch-up progress (empty for restart
    /// recovery).
    #[serde(default)]
    pub session_id: String,
    /// Lifecycle phase that owns this progress; defaults to a session
    /// catch-up for legacy snapshots.
    #[serde(default, skip_serializing_if = "CatchupOrigin::is_session")]
    pub origin: CatchupOrigin,
    /// For `RestartDeferred`, the real-time target for the follow-up offline
    /// catch-up after the persisted session catch-up finishes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continuation_target_real_ms: Option<i64>,
    pub start_world_ms: i64,
    pub target_world_time_ms: i64,
    pub start_real_ms: i64,
    pub target_real_ms: i64,
    pub elapsed_real_ms: i64,
    pub game_ms: i64,
    pub total_ticks: u64,
    pub processed_ticks: u64,
    pub baseline: OfflineBaseline,
}

impl CatchupProgress {
    #[must_use]
    pub fn progress_bps(&self) -> i64 {
        if self.total_ticks == 0 {
            return 10_000;
        }
        crate::valuation::mul_div_sat(
            i64::try_from(self.processed_ticks).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(self.total_ticks).unwrap_or(1).max(1),
        )
        .clamp(0, 10_000)
    }

    #[must_use]
    pub fn done(&self) -> bool {
        self.processed_ticks >= self.total_ticks
    }

    fn tick_progress(&self) -> CatchupStep {
        CatchupStep {
            processed_ticks: self.processed_ticks,
            total_ticks: self.total_ticks,
            done: true,
            world_time_ms: self.target_world_time_ms,
            target_world_time_ms: self.target_world_time_ms,
        }
    }
}

/// Result of one chunked catch-up step.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatchupStep {
    pub processed_ticks: u64,
    pub total_ticks: u64,
    pub done: bool,
    pub world_time_ms: i64,
    pub target_world_time_ms: i64,
}

impl World {
    /// Whether any catch-up work is active: either a session-owned deferred
    /// catch-up or deferred startup/restart recovery.
    #[must_use]
    pub fn catchup_in_progress(&self) -> bool {
        self.active_session
            .as_ref()
            .is_some_and(|session| session.catching_up)
            || self.restart_catchup_pending()
    }

    /// Whether a deferred restart recovery worker still has work to do.
    #[must_use]
    pub fn restart_catchup_pending(&self) -> bool {
        self.active_session.is_none()
            && self
                .catchup_progress
                .as_ref()
                .is_some_and(|progress| progress.origin.is_restart())
    }

    fn catchup_owner_matches(&self, progress: &CatchupProgress) -> bool {
        match progress.origin {
            CatchupOrigin::Session => self.active_session.as_ref().is_some_and(|session| {
                session.catching_up
                    && session.id == progress.session_id
                    && session.profile_id == progress.profile_id
            }),
            CatchupOrigin::RestartDeferred | CatchupOrigin::RestartOffline => {
                self.active_session.is_none()
            }
        }
    }

    /// Selects a profile session, but defers offline tick processing into
    /// chunked catch-up when ticks must be crossed. Returns the session start
    /// (with `catching_up = true` and `world.catchup_progress` populated when
    /// deferred) plus an already-built report for zero-tick sync catch-up.
    ///
    /// # Errors
    ///
    /// Returns the same structured session errors as `select_session`.
    #[allow(clippy::too_many_lines)]
    pub fn select_session_deferred(
        &mut self,
        profile_id: &str,
        replace: bool,
        now_ms: i64,
    ) -> Result<(SessionStart, Option<OfflineReport>), WorldError> {
        if self
            .active_session
            .as_ref()
            .is_some_and(|session| session.catching_up)
            || self.restart_catchup_pending()
        {
            return Err(WorldError::CatchingUp);
        }
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .clone();
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if let Some(active) = &self.active_session
            && active.profile_id != profile_id
            && !replace
        {
            let active_name = self
                .profile(&active.profile_id)
                .map_or_else(|| active.profile_id.clone(), |p| p.name.clone());
            return Err(WorldError::SessionActive {
                profile_id: active.profile_id.clone(),
                profile_name: active_name,
            });
        }
        if self.active_session.is_some() {
            self.advance_online_to(now_ms);
            self.end_active_session(now_ms);
        }
        let paused = self.operator_paused;
        let elapsed_real_ms = if paused {
            0
        } else {
            now_ms.saturating_sub(self.last_clock_real_ms).max(0)
        };
        let speed = self.rules.offline_catchup_speed.max(1);
        let game_ms = if paused {
            0
        } else {
            elapsed_real_ms.saturating_mul(i64::try_from(speed).unwrap_or(1))
        };
        let start_world_ms = self.world_time_ms;
        let target_world_time_ms = start_world_ms.saturating_add(game_ms);
        let total_ticks = self.ticks_between(start_world_ms, target_world_time_ms);
        let baseline = if !paused && elapsed_real_ms > 0 && game_ms > 0 {
            Some(self.capture_offline_baseline(
                profile_id,
                start_world_ms,
                target_world_time_ms,
                now_ms.saturating_sub(elapsed_real_ms),
                elapsed_real_ms,
            ))
        } else {
            None
        };
        self.last_clock_real_ms = now_ms.max(self.last_clock_real_ms);
        // Tiny boundary-crossing gaps (1-2 ticks) are applied synchronously so
        // a fresh session is immediately writable; larger catch-ups are
        // deferred and processed in chunks with progress reporting. Paused
        // worlds never catch up offline time.
        let deferred = !paused && total_ticks > 2;
        let mut report = None;
        if !deferred {
            if let Some(base) = baseline {
                self.world_time_ms = target_world_time_ms;
                if total_ticks > 0 {
                    crate::sim::advance_ticks(self, total_ticks);
                    self.world_time_ms = target_world_time_ms;
                }
                let built = self.build_and_store_offline_report(&base, now_ms);
                report = Some(built);
                self.last_catchup = Some(CatchupRecord {
                    elapsed_real_ms: base.elapsed_real_ms,
                    game_ms,
                    ticks: total_ticks,
                    completed_at_ms: now_ms,
                    world_time_ms: target_world_time_ms,
                });
            }
        } else if let Some(base) = baseline {
            self.catchup_progress = Some(CatchupProgress {
                profile_id: profile_id.to_string(),
                session_id: String::new(),
                origin: CatchupOrigin::Session,
                continuation_target_real_ms: None,
                start_world_ms,
                target_world_time_ms,
                start_real_ms: base.start_real_ms,
                target_real_ms: now_ms,
                elapsed_real_ms: base.elapsed_real_ms,
                game_ms,
                total_ticks,
                processed_ticks: 0,
                baseline: base,
            });
        }
        let serial = self.next_session_serial;
        self.next_session_serial = self.next_session_serial.saturating_add(1);
        let mut stream = self.next_salted_stream("session", serial);
        let session_id = format!("s_{serial:06}_{:08x}", stream.next_u32());
        let session_speed = self.rules.default_speed.max(1);
        let session = ActiveSession {
            id: session_id.clone(),
            profile_id: profile_id.to_string(),
            started_at_ms: now_ms,
            last_heartbeat_ms: now_ms,
            speed: session_speed,
            catching_up: deferred,
            action_count: 0,
            last_action_kind: None,
        };
        if deferred && let Some(progress) = self.catchup_progress.as_mut() {
            progress.session_id.clone_from(&session_id);
        }
        if self.speed != session_speed {
            self.speed_epoch = self.speed_epoch.saturating_add(1);
        }
        self.speed = session_speed;
        self.session_ended_at_ms = None;
        if !deferred {
            self.catchup_progress = None;
        }
        self.active_session = Some(session.clone());
        if let Some(p) = self.profile_mut(profile_id) {
            p.last_played_at_ms = Some(now_ms);
        }
        self.revision = self.revision.saturating_add(1);
        let offline = CatchupSummary {
            elapsed_real_ms,
            game_ms,
            ticks: total_ticks,
            world_time_ms: if deferred {
                target_world_time_ms
            } else {
                self.world_time_ms
            },
        };
        Ok((SessionStart { session, offline }, report))
    }

    /// Advances one catch-up chunk of at most `max_ticks` ticks. Returns
    /// progress; does not finalize the session (call
    /// `finish_deferred_catchup` when `done`).
    pub fn advance_catchup_step(&mut self, max_ticks: u64) -> CatchupStep {
        let Some(progress) = self.catchup_progress.clone() else {
            return CatchupStep {
                processed_ticks: 0,
                total_ticks: 0,
                done: true,
                world_time_ms: self.world_time_ms,
                target_world_time_ms: self.world_time_ms,
            };
        };
        if !self.catchup_owner_matches(&progress) {
            let mut step = progress.tick_progress();
            step.world_time_ms = self.world_time_ms;
            return step;
        }
        if self.operator_paused {
            return CatchupStep {
                processed_ticks: progress.processed_ticks,
                total_ticks: progress.total_ticks,
                done: false,
                world_time_ms: self.world_time_ms,
                target_world_time_ms: progress.target_world_time_ms,
            };
        }
        let remaining = progress
            .total_ticks
            .saturating_sub(progress.processed_ticks);
        if remaining == 0 {
            let mut step = progress.tick_progress();
            step.world_time_ms = self.world_time_ms;
            return step;
        }
        let chunk = remaining.min(max_ticks.max(1)).min(u64::from(
            self.rules.simulation.scheduler.max_catchup_ticks_per_batch,
        ));
        let tick_ms = self.rules.tick_ms.max(1);
        let start_tick = progress.start_world_ms.div_euclid(tick_ms);
        let first_tick_index = start_tick.saturating_add(1);
        let last_tick_index = first_tick_index
            .saturating_add(i64::try_from(progress.processed_ticks + chunk).unwrap_or(i64::MAX))
            .saturating_sub(1);
        let chunk_world_time = last_tick_index
            .saturating_mul(tick_ms)
            .min(progress.target_world_time_ms)
            .max(progress.start_world_ms);
        self.world_time_ms = chunk_world_time;
        crate::sim::advance_ticks(self, chunk);
        self.world_time_ms = chunk_world_time;
        let processed = progress.processed_ticks.saturating_add(chunk);
        let done = processed >= progress.total_ticks;
        if done {
            self.world_time_ms = progress.target_world_time_ms;
        }
        if let Some(stored) = self.catchup_progress.as_mut() {
            stored.processed_ticks = processed;
        }
        CatchupStep {
            processed_ticks: processed,
            total_ticks: progress.total_ticks,
            done,
            world_time_ms: self.world_time_ms,
            target_world_time_ms: progress.target_world_time_ms,
        }
    }

    /// Finishes the current phase of deferred catch-up. Session catch-up
    /// clears `catching_up` and builds/stores the profile Offline Report;
    /// restart recovery finishes the report or offline phase and clears the
    /// persisted progress (or starts the follow-up offline phase).
    pub fn finish_deferred_catchup(&mut self, now_real_ms: i64) -> Option<OfflineReport> {
        if self.operator_paused {
            return None;
        }
        let progress = self.catchup_progress.as_ref()?.clone();
        if !self.catchup_owner_matches(&progress) {
            return None;
        }
        self.catchup_progress = None;
        match progress.origin {
            CatchupOrigin::Session => {
                if let Some(session) = self.active_session.as_mut() {
                    session.catching_up = false;
                }
                self.world_time_ms = progress.target_world_time_ms;
                let mut baseline = progress.baseline.clone();
                baseline.end_world_ms = progress.target_world_time_ms;
                let report = self.build_and_store_offline_report(&baseline, now_real_ms);
                self.last_catchup = Some(CatchupRecord {
                    elapsed_real_ms: progress.elapsed_real_ms,
                    game_ms: progress.game_ms,
                    ticks: progress.total_ticks,
                    completed_at_ms: now_real_ms,
                    world_time_ms: progress.target_world_time_ms,
                });
                self.revision = self.revision.saturating_add(1);
                Some(report)
            }
            CatchupOrigin::RestartDeferred => {
                self.world_time_ms = progress.target_world_time_ms;
                let mut baseline = progress.baseline.clone();
                baseline.end_world_ms = progress.target_world_time_ms;
                let report =
                    self.build_and_store_offline_report(&baseline, progress.target_real_ms);
                self.last_catchup = Some(CatchupRecord {
                    elapsed_real_ms: progress.elapsed_real_ms,
                    game_ms: progress.game_ms,
                    ticks: progress.total_ticks,
                    completed_at_ms: progress.target_real_ms,
                    world_time_ms: progress.target_world_time_ms,
                });
                self.revision = self.revision.saturating_add(1);
                if let Some(continuation_real_ms) = progress.continuation_target_real_ms {
                    self.begin_restart_offline(&progress.profile_id, continuation_real_ms);
                }
                Some(report)
            }
            CatchupOrigin::RestartOffline => {
                self.world_time_ms = progress.target_world_time_ms;
                self.last_clock_real_ms = self.last_clock_real_ms.max(progress.target_real_ms);
                self.last_catchup = Some(CatchupRecord {
                    elapsed_real_ms: progress.elapsed_real_ms,
                    game_ms: progress.game_ms,
                    ticks: progress.total_ticks,
                    completed_at_ms: progress.target_real_ms,
                    world_time_ms: progress.target_world_time_ms,
                });
                if progress.total_ticks > 0 {
                    self.revision = self.revision.saturating_add(1);
                }
                None
            }
        }
    }

    /// Creates deferred offline catch-up progress for restart recovery, or
    /// applies the sub-tick remainder synchronously (matching
    /// [`World::catch_up_offline`]).
    fn begin_restart_offline(&mut self, profile_id: &str, target_real_ms: i64) {
        if self.catchup_progress.is_some() {
            return;
        }
        let elapsed = target_real_ms.saturating_sub(self.last_clock_real_ms);
        if elapsed <= 0 {
            return;
        }
        let speed = self.rules.offline_catchup_speed.max(1);
        let game_ms = elapsed.saturating_mul(i64::try_from(speed).unwrap_or(1));
        let start_world_ms = self.world_time_ms;
        let target_world_time_ms = start_world_ms.saturating_add(game_ms);
        let total_ticks = self.ticks_between(start_world_ms, target_world_time_ms);
        if total_ticks == 0 {
            self.world_time_ms = target_world_time_ms;
            self.last_clock_real_ms = self.last_clock_real_ms.max(target_real_ms);
            self.last_catchup = Some(CatchupRecord {
                elapsed_real_ms: elapsed,
                game_ms,
                ticks: 0,
                completed_at_ms: target_real_ms,
                world_time_ms: target_world_time_ms,
            });
            return;
        }
        self.catchup_progress = Some(CatchupProgress {
            profile_id: profile_id.to_string(),
            session_id: String::new(),
            origin: CatchupOrigin::RestartOffline,
            continuation_target_real_ms: None,
            start_world_ms,
            target_world_time_ms,
            start_real_ms: self.last_clock_real_ms,
            target_real_ms,
            elapsed_real_ms: elapsed,
            game_ms,
            total_ticks,
            processed_ticks: 0,
            baseline: OfflineBaseline::default(),
        });
    }

    fn extend_restart_offline_progress(&mut self, now_ms: i64) {
        let Some(progress) = self.catchup_progress.clone() else {
            return;
        };
        if progress.origin != CatchupOrigin::RestartOffline || now_ms <= progress.target_real_ms {
            return;
        }
        let delta_real = now_ms.saturating_sub(progress.target_real_ms);
        let speed = self.rules.offline_catchup_speed.max(1);
        let delta_game = delta_real.saturating_mul(i64::try_from(speed).unwrap_or(1));
        let target_world_time_ms = progress.target_world_time_ms.saturating_add(delta_game);
        let total_ticks = self.ticks_between(progress.start_world_ms, target_world_time_ms);
        if let Some(stored) = self.catchup_progress.as_mut() {
            stored.target_world_time_ms = target_world_time_ms;
            stored.target_real_ms = now_ms;
            stored.elapsed_real_ms = progress.elapsed_real_ms.saturating_add(delta_real);
            stored.game_ms = progress.game_ms.saturating_add(delta_game);
            stored.total_ticks = total_ticks.max(stored.processed_ticks);
        }
    }

    fn advance_restart_recovery(&mut self, budget: &mut u64) {
        while let Some(progress) = self.catchup_progress.clone() {
            if !progress.origin.is_restart() || !self.catchup_owner_matches(&progress) {
                break;
            }
            if progress.done() {
                let _ = self.finish_deferred_catchup(progress.target_real_ms);
                continue;
            }
            if *budget == 0 {
                break;
            }
            let before = progress.processed_ticks;
            let remaining = progress.total_ticks.saturating_sub(before);
            let chunk = remaining.min(*budget).max(1);
            let step = self.advance_catchup_step(chunk);
            let spent = step.processed_ticks.saturating_sub(before);
            *budget = budget.saturating_sub(spent);
            if spent == 0 {
                break;
            }
        }
    }

    /// Recovers after a process restart with the default bounded startup
    /// budget. See [`World::recover_after_restart_with_budget`].
    pub fn recover_after_restart(&mut self, now_ms: i64) -> Option<SessionEnded> {
        self.recover_after_restart_with_budget(now_ms, DEFAULT_STARTUP_CATCHUP_TICKS)
    }

    /// Recovers after a process restart: clears any persisted active session,
    /// applies at most `max_ticks` catch-up ticks synchronously, and persists
    /// any remaining work as resumable `catchup_progress` for the background
    /// worker. Deferred work resumes exactly once on the next bootstrap or
    /// `advance_catchup_step` / `finish_deferred_catchup` call.
    ///
    /// Returns the ended session when the snapshot had an active one.
    #[allow(clippy::too_many_lines)]
    pub fn recover_after_restart_with_budget(
        &mut self,
        now_ms: i64,
        max_ticks: u64,
    ) -> Option<SessionEnded> {
        if self.operator_paused {
            self.last_clock_real_ms = self.last_clock_real_ms.max(now_ms);
            return None;
        }
        let mut budget = max_ticks;
        let Some(active) = self.active_session.clone() else {
            if !self.restart_catchup_pending() {
                self.catchup_progress = None;
                return None;
            }
            // Keep the recovery timestamps anchored to the latest boot so a
            // resumed recovery matches an unbounded recovery at this boot.
            self.session_ended_at_ms = Some(now_ms);
            if let Some(profile_id) = self
                .catchup_progress
                .as_ref()
                .map(|progress| progress.profile_id.clone())
                && let Some(profile) = self.profile_mut(&profile_id)
            {
                profile.last_played_at_ms = Some(now_ms);
            }
            if let Some(progress) = self.catchup_progress.as_ref()
                && progress.origin == CatchupOrigin::RestartDeferred
            {
                let continuation = progress
                    .continuation_target_real_ms
                    .unwrap_or(progress.target_real_ms)
                    .max(now_ms);
                if let Some(stored) = self.catchup_progress.as_mut() {
                    stored.continuation_target_real_ms = Some(continuation);
                }
            } else {
                self.extend_restart_offline_progress(now_ms);
            }
            self.advance_restart_recovery(&mut budget);
            return None;
        };
        let has_session_catchup = active.catching_up
            && self.catchup_progress.as_ref().is_some_and(|progress| {
                progress.origin == CatchupOrigin::Session
                    && progress.session_id == active.id
                    && progress.profile_id == active.profile_id
            });
        if has_session_catchup {
            if let Some(progress) = self.catchup_progress.as_mut() {
                progress.origin = CatchupOrigin::RestartDeferred;
                progress.session_id.clear();
                progress.continuation_target_real_ms = Some(now_ms);
            }
        } else {
            self.catchup_progress = None;
        }
        self.active_session = None;
        if self.speed != 1 {
            self.speed_epoch = self.speed_epoch.saturating_add(1);
        }
        self.speed = 1;
        self.session_ended_at_ms = Some(now_ms);
        if let Some(profile) = self.profile_mut(&active.profile_id) {
            profile.last_played_at_ms = Some(now_ms);
        }
        // Bump the revision for clearing the active session before any
        // recovery ticks so full and deferred/budgeted recovery observe the
        // same revision in every tick and produce identical tape metadata.
        self.revision = self.revision.saturating_add(1);
        if has_session_catchup {
            self.advance_restart_recovery(&mut budget);
        } else {
            self.begin_restart_offline(&active.profile_id, now_ms);
            self.advance_restart_recovery(&mut budget);
        }
        Some(SessionEnded {
            session_id: active.id,
            profile_id: active.profile_id,
        })
    }

    /// Convenience: run the full deferred catch-up synchronously (tests,
    /// worker catch-up) and return the Offline Report.
    pub fn run_full_deferred_catchup(
        &mut self,
        chunk_ticks: u64,
        now_real_ms: i64,
    ) -> Option<OfflineReport> {
        loop {
            let step = self.advance_catchup_step(chunk_ticks.max(1));
            if step.done {
                break;
            }
        }
        self.finish_deferred_catchup(now_real_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::{CatchupOrigin, CatchupProgress};

    #[test]
    fn legacy_progress_json_defaults_origin_and_continuation() {
        let progress = CatchupProgress {
            profile_id: "p_0001".to_string(),
            origin: CatchupOrigin::RestartOffline,
            continuation_target_real_ms: Some(1234),
            ..Default::default()
        };
        let mut value = serde_json::to_value(&progress).expect("serialize progress");
        let object = value.as_object_mut().expect("progress object");
        assert!(object.remove("origin").is_some());
        assert!(object.remove("continuation_target_real_ms").is_some());
        let decoded: CatchupProgress =
            serde_json::from_value(value).expect("legacy progress decodes");
        assert_eq!(decoded.origin, CatchupOrigin::Session);
        assert_eq!(decoded.continuation_target_real_ms, None);
        assert_eq!(decoded.profile_id, "p_0001");
    }

    #[test]
    fn session_progress_omits_restart_only_fields() {
        let session = CatchupProgress::default();
        let value = serde_json::to_value(&session).expect("serialize session progress");
        assert!(value.get("origin").is_none());
        assert!(value.get("continuation_target_real_ms").is_none());
        let restart = CatchupProgress {
            origin: CatchupOrigin::RestartDeferred,
            continuation_target_real_ms: Some(99),
            ..Default::default()
        };
        let value = serde_json::to_value(&restart).expect("serialize restart progress");
        assert_eq!(value["origin"], "restart_deferred");
        assert_eq!(value["continuation_target_real_ms"], 99);
        let decoded: CatchupProgress =
            serde_json::from_value(value).expect("restart progress decodes");
        assert_eq!(decoded.origin, CatchupOrigin::RestartDeferred);
        assert_eq!(decoded.continuation_target_real_ms, Some(99));
    }
}
