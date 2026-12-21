//! Exact x1 offline catch-up with progress stepping, plus deferred session
//! creation used by the server so catch-up can run chunked while APIs stay
//! responsive. Catch-up ticks use the same `sim::advance_ticks` pipeline as
//! live ticks (identical seed/commands => identical state).

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::world::{ActiveSession, CatchupRecord, CatchupSummary, SessionStart, World};

use super::offline::{OfflineBaseline, OfflineReport};

/// Chunked catch-up progress persisted while catching up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CatchupProgress {
    pub profile_id: String,
    /// Session token that owns this catch-up progress.
    #[serde(default)]
    pub session_id: String,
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
        let elapsed_real_ms = now_ms.saturating_sub(self.last_clock_real_ms).max(0);
        let speed = self.rules.offline_catchup_speed.max(1);
        let game_ms = elapsed_real_ms.saturating_mul(i64::try_from(speed).unwrap_or(1));
        let start_world_ms = self.world_time_ms;
        let target_world_time_ms = start_world_ms.saturating_add(game_ms);
        let total_ticks = self.ticks_between(start_world_ms, target_world_time_ms);
        let baseline = if elapsed_real_ms > 0 && game_ms > 0 {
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
        // deferred and processed in chunks with progress reporting.
        let deferred = total_ticks > 2;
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
        let owns_session = self.active_session.as_ref().is_some_and(|session| {
            session.catching_up
                && session.id == progress.session_id
                && session.profile_id == progress.profile_id
        });
        if !owns_session {
            return CatchupStep {
                processed_ticks: progress.processed_ticks,
                total_ticks: progress.total_ticks,
                done: true,
                world_time_ms: self.world_time_ms,
                target_world_time_ms: progress.target_world_time_ms,
            };
        }
        let remaining = progress
            .total_ticks
            .saturating_sub(progress.processed_ticks);
        if remaining == 0 {
            return CatchupStep {
                processed_ticks: progress.processed_ticks,
                total_ticks: progress.total_ticks,
                done: true,
                world_time_ms: self.world_time_ms,
                target_world_time_ms: progress.target_world_time_ms,
            };
        }
        let chunk = remaining.min(max_ticks.max(1));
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

    /// Finishes deferred catch-up: clears `catching_up`, stores last catch-up
    /// record and builds/stores the profile Offline Report.
    pub fn finish_deferred_catchup(&mut self, now_real_ms: i64) -> Option<OfflineReport> {
        let progress = self.catchup_progress.as_ref()?.clone();
        let owns_session = self.active_session.as_ref().is_some_and(|session| {
            session.catching_up
                && session.id == progress.session_id
                && session.profile_id == progress.profile_id
        });
        if !owns_session {
            return None;
        }
        self.catchup_progress = None;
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
