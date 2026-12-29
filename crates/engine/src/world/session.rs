//! Session lifecycle, virtual clock, speed changes and offline catch-up.

use crate::error::WorldError;

use super::{
    ActiveSession, CatchupRecord, CatchupSummary, SessionEnded, SessionStart, TickSummary, World,
};

impl World {
    /// Selects a profile session, enforcing the single-active-session rule.
    ///
    /// When another profile is active, returns
    /// [`WorldError::SessionActive`] unless `replace` is `true`, in which case
    /// the previous session ends first (speed returns to x1). Offline time is
    /// caught up exactly at x1 before the new session starts.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`], [`WorldError::ProfileRetired`]
    /// or [`WorldError::SessionActive`].
    pub fn select_session(
        &mut self,
        profile_id: &str,
        replace: bool,
        now_ms: i64,
    ) -> Result<SessionStart, WorldError> {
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
        let offline = self.catch_up_offline(now_ms);
        let serial = self.next_session_serial;
        self.next_session_serial = self.next_session_serial.saturating_add(1);
        let mut stream = self.next_salted_stream("session", serial);
        let session_id = format!("s_{serial:06}_{:08x}", stream.next_u32());
        let speed = self.rules.default_speed.max(1);
        let session = ActiveSession {
            id: session_id,
            profile_id: profile_id.to_string(),
            started_at_ms: now_ms,
            last_heartbeat_ms: now_ms,
            speed,
            catching_up: false,
            action_count: 0,
            last_action_kind: None,
        };
        if self.speed != speed {
            self.speed_epoch = self.speed_epoch.saturating_add(1);
        }
        self.speed = speed;
        self.session_ended_at_ms = None;
        self.catchup_progress = None;
        self.active_session = Some(session.clone());
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.last_played_at_ms = Some(now_ms);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(SessionStart { session, offline })
    }

    pub(crate) fn end_active_session(&mut self, now_ms: i64) -> Option<SessionEnded> {
        let active = self.active_session.take()?;
        if self.speed != 1 {
            self.speed_epoch = self.speed_epoch.saturating_add(1);
        }
        self.speed = 1;
        self.session_ended_at_ms = Some(now_ms);
        if let Some(profile) = self.profile_mut(&active.profile_id) {
            profile.last_played_at_ms = Some(now_ms);
        }
        self.revision = self.revision.saturating_add(1);
        Some(SessionEnded {
            session_id: active.id,
            profile_id: active.profile_id,
        })
    }

    /// Ends the active session (speed returns to x1, `session_ended_at_ms` is
    /// recorded).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::NoActiveSession`] or [`WorldError::SessionMismatch`].
    pub fn leave_session(
        &mut self,
        session_id: Option<&str>,
        now_ms: i64,
    ) -> Result<SessionEnded, WorldError> {
        let active = self
            .active_session
            .clone()
            .ok_or(WorldError::NoActiveSession)?;
        if let Some(presented) = session_id
            && presented != active.id
        {
            return Err(WorldError::SessionMismatch);
        }
        if active.catching_up {
            return Err(WorldError::CatchingUp);
        }
        self.advance_online_to(now_ms);
        self.end_active_session(now_ms)
            .ok_or(WorldError::NoActiveSession)
    }

    /// Records a session heartbeat.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::NoActiveSession`] or [`WorldError::SessionMismatch`].
    pub fn heartbeat(&mut self, session_id: &str, now_ms: i64) -> Result<(), WorldError> {
        let active = self
            .active_session
            .as_mut()
            .ok_or(WorldError::NoActiveSession)?;
        if active.id != session_id {
            return Err(WorldError::SessionMismatch);
        }
        active.last_heartbeat_ms = now_ms;
        Ok(())
    }

    /// Ends the active session when no heartbeat arrived within the
    /// configured inactivity window. Returns the ended session if it fired.
    pub fn end_idle_session(&mut self, now_ms: i64) -> Option<SessionEnded> {
        if self.operator_paused {
            return None;
        }
        let active = self.active_session.as_ref()?;
        if active.catching_up {
            return None;
        }
        let timeout_ms = i64::try_from(self.rules.inactive_end_seconds)
            .unwrap_or(30)
            .saturating_mul(1_000);
        if now_ms.saturating_sub(active.last_heartbeat_ms) < timeout_ms {
            return None;
        }
        self.advance_online_to(now_ms);
        self.end_active_session(now_ms)
    }

    /// Changes the online speed for the active session.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::NoActiveSession`], [`WorldError::SessionMismatch`]
    /// or [`WorldError::InvalidSpeed`].
    pub fn set_speed(
        &mut self,
        session_id: &str,
        speed: u64,
        now_ms: i64,
    ) -> Result<u64, WorldError> {
        let active = self
            .active_session
            .clone()
            .ok_or(WorldError::NoActiveSession)?;
        if active.id != session_id {
            return Err(WorldError::SessionMismatch);
        }
        if active.catching_up {
            return Err(WorldError::CatchingUp);
        }
        if !self.is_allowed_speed(speed) {
            return Err(WorldError::InvalidSpeed { speed });
        }
        self.advance_online_to(now_ms);
        if self.speed != speed {
            self.speed_epoch = self.speed_epoch.saturating_add(1);
        }
        self.speed = speed;
        if let Some(session) = self.active_session.as_mut() {
            session.speed = speed;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(self.revision)
    }

    /// Effective online speed: active session speed while online, otherwise
    /// the world speed (x1 when no session is active).
    fn online_speed(&self) -> i64 {
        let speed = self
            .active_session
            .as_ref()
            .map_or(self.speed, |session| session.speed)
            .max(1);
        i64::try_from(speed).unwrap_or(1)
    }

    /// Number of tick boundaries currently due between the stored world time
    /// and `now_ms` at the effective online speed. Returns 0 while paused.
    #[must_use]
    pub fn pending_online_ticks(&self, now_ms: i64) -> u64 {
        if self.operator_paused {
            return 0;
        }
        let elapsed = now_ms.saturating_sub(self.last_clock_real_ms);
        if elapsed <= 0 {
            return 0;
        }
        let game_ms = elapsed.saturating_mul(self.online_speed());
        let target_time = self.world_time_ms.saturating_add(game_ms);
        self.ticks_between(self.world_time_ms, target_time)
    }

    /// Advances the world clock to real UTC `now_ms` at the current speed
    /// (session speed while online, x1 offline). Returns ticks crossed.
    pub fn advance_online_to(&mut self, now_ms: i64) -> TickSummary {
        self.advance_online_with_limit(now_ms, u64::MAX)
    }

    /// Advances the world clock toward real UTC `now_ms` by at most
    /// `max_ticks` tick boundaries.
    ///
    /// When more ticks are due than `max_ticks`, processes exactly `max_ticks`
    /// ticks and rewinds the real-clock anchor to the intermediate timestamp
    /// matching the end of that slice (with the residual game time preserved).
    /// Repeated calls with the same `now_ms` continue without losing or
    /// duplicating time/ticks and finalize with the same world time,
    /// `ticks_processed`, revision and snapshot as one unlimited
    /// [`Self::advance_online_to`] call. Revision is bumped once when the
    /// pending batch finishes with at least one tick.
    ///
    /// `max_ticks == 0` is a no-op. Mid-slice states keep the persisted clock
    /// pair coherent, so a snapshot taken between slices resumes cleanly. The
    /// transient [`Self::online_batch_pending`] marker tracks that the single
    /// batch revision bump is still owed; call [`Self::finalize_online_batch`]
    /// when a sliced batch is interrupted before it completes.
    ///
    /// Config validation rejects speed presets greater than `tick_ms` because a
    /// single real millisecond would advance more than one tick and cannot be
    /// sliced at millisecond granularity. Legacy snapshots with such a
    /// degenerate rule set fall back to the unlimited advance semantics rather
    /// than losing or duplicating time.
    pub fn advance_online_with_limit(&mut self, now_ms: i64, max_ticks: u64) -> TickSummary {
        if self.operator_paused {
            self.finalize_online_batch();
            self.last_clock_real_ms = self.last_clock_real_ms.max(now_ms);
            return self.summary(0, 0);
        }
        let elapsed = now_ms.saturating_sub(self.last_clock_real_ms);
        if elapsed <= 0 || max_ticks == 0 {
            return self.summary(0, 0);
        }
        let speed_i64 = self.online_speed();
        let game_ms = elapsed.saturating_mul(speed_i64);
        let tick_ms = self.rules.tick_ms.max(1);
        let old_time = self.world_time_ms;
        let target_time = old_time.saturating_add(game_ms);
        let old_tick = old_time.div_euclid(tick_ms);
        let target_tick = target_time.div_euclid(tick_ms);
        let total_ticks = u64::try_from(target_tick.saturating_sub(old_tick)).unwrap_or(0);
        if total_ticks <= max_ticks {
            let had_pending = self.online_batch_pending;
            self.online_batch_pending = false;
            let summary = self.apply_advance(game_ms, now_ms);
            if had_pending && summary.ticks == 0 {
                // Earlier slices already processed ticks but this final call
                // crossed none; apply the sliced batch's single bump here.
                self.revision = self.revision.saturating_add(1);
                return TickSummary {
                    revision: self.revision,
                    ..summary
                };
            }
            return summary;
        }
        let slice_ticks = max_ticks;
        let slice_tick = old_tick.saturating_add(i64::try_from(slice_ticks).unwrap_or(i64::MAX));
        let needed_game_ms = slice_tick
            .saturating_mul(tick_ms)
            .saturating_sub(old_time)
            .max(0);
        let slice_real_ms = needed_game_ms
            .saturating_add(speed_i64 - 1)
            .div_euclid(speed_i64)
            .clamp(1, elapsed);
        let slice_game_ms = slice_real_ms.saturating_mul(speed_i64);
        let slice_time = old_time.saturating_add(slice_game_ms);
        let achieved_ticks =
            u64::try_from(slice_time.div_euclid(tick_ms).saturating_sub(old_tick)).unwrap_or(0);
        if achieved_ticks != slice_ticks {
            // Degenerate configs where one real millisecond advances more than
            // one tick cannot be sliced at millisecond granularity; keep the
            // unlimited semantics rather than losing or duplicating time.
            return self.apply_advance(game_ms, now_ms);
        }
        self.world_time_ms = slice_time;
        self.last_clock_real_ms = self.last_clock_real_ms.saturating_add(slice_real_ms);
        crate::sim::advance_ticks(self, slice_ticks);
        self.online_batch_pending = true;
        TickSummary {
            ticks: slice_ticks,
            game_ms: slice_game_ms,
            revision: self.revision,
            world_time_ms: self.world_time_ms,
        }
    }

    /// Whether intermediate bounded online slices were applied and the batch's
    /// single deferred revision bump has not yet been finalized.
    #[must_use]
    pub fn online_batch_pending(&self) -> bool {
        self.online_batch_pending
    }

    /// Finalizes an interrupted sliced online batch: applies its single
    /// deferred revision bump once and clears the transient marker.
    pub fn finalize_online_batch(&mut self) -> TickSummary {
        if self.online_batch_pending {
            self.online_batch_pending = false;
            self.revision = self.revision.saturating_add(1);
        }
        self.summary(0, 0)
    }

    /// Advances the world clock to real UTC `now_ms` at the offline x1 speed
    /// and records the catch-up.
    pub fn catch_up_offline(&mut self, now_ms: i64) -> CatchupSummary {
        if self.operator_paused {
            self.last_clock_real_ms = self.last_clock_real_ms.max(now_ms);
            return CatchupSummary {
                elapsed_real_ms: 0,
                game_ms: 0,
                ticks: 0,
                world_time_ms: self.world_time_ms,
            };
        }
        let elapsed = now_ms.saturating_sub(self.last_clock_real_ms);
        if elapsed <= 0 {
            return CatchupSummary {
                elapsed_real_ms: 0,
                game_ms: 0,
                ticks: 0,
                world_time_ms: self.world_time_ms,
            };
        }
        let speed = self.rules.offline_catchup_speed.max(1);
        let game_ms = elapsed.saturating_mul(i64::try_from(speed).unwrap_or(1));
        let summary = self.apply_advance(game_ms, now_ms);
        self.last_catchup = Some(CatchupRecord {
            elapsed_real_ms: elapsed,
            game_ms: summary.game_ms,
            ticks: summary.ticks,
            completed_at_ms: now_ms,
            world_time_ms: summary.world_time_ms,
        });
        CatchupSummary {
            elapsed_real_ms: elapsed,
            game_ms: summary.game_ms,
            ticks: summary.ticks,
            world_time_ms: summary.world_time_ms,
        }
    }

    /// Advances virtual time by `ticks` ticks through the simulation hook.
    ///
    /// This is the entry point Task 11 replaces with the real tick pipeline.
    pub fn advance_ticks(&mut self, ticks: u64) -> TickSummary {
        if ticks == 0 {
            return self.summary(0, 0);
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let game_ms = i64::try_from(ticks)
            .unwrap_or(i64::MAX)
            .saturating_mul(tick_ms);
        let old_time = self.world_time_ms;
        self.world_time_ms = old_time.saturating_add(game_ms);
        crate::sim::advance_ticks(self, ticks);
        self.revision = self.revision.saturating_add(1);
        TickSummary {
            ticks,
            game_ms,
            revision: self.revision,
            world_time_ms: self.world_time_ms,
        }
    }

    pub(super) fn apply_advance(&mut self, game_ms: i64, now_ms: i64) -> TickSummary {
        if game_ms <= 0 {
            self.last_clock_real_ms = self.last_clock_real_ms.max(now_ms);
            return self.summary(0, 0);
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let old_time = self.world_time_ms;
        let new_time = old_time.saturating_add(game_ms);
        let old_tick = old_time.div_euclid(tick_ms);
        let new_tick = new_time.div_euclid(tick_ms);
        let ticks = u64::try_from(new_tick.saturating_sub(old_tick)).unwrap_or(0);
        self.world_time_ms = new_time;
        self.last_clock_real_ms = now_ms.max(self.last_clock_real_ms);
        if ticks > 0 {
            crate::sim::advance_ticks(self, ticks);
            self.revision = self.revision.saturating_add(1);
        }
        TickSummary {
            ticks,
            game_ms,
            revision: self.revision,
            world_time_ms: self.world_time_ms,
        }
    }

    pub(super) fn summary(&self, ticks: u64, game_ms: i64) -> TickSummary {
        TickSummary {
            ticks,
            game_ms,
            revision: self.revision,
            world_time_ms: self.world_time_ms,
        }
    }

    /// Ensures the world revision is strictly greater than `previous` when
    /// volatile state changed without a revision bump (sub-tick game time,
    /// session heartbeat). Persistence calls this before saving so the
    /// store's optimistic revision check sees a strictly newer snapshot.
    pub fn bump_revision_for_persistence(&mut self, previous: u64) -> u64 {
        self.revision = self.revision.max(previous.saturating_add(1));
        self.revision
    }

    /// Index of the current world tick (`world_time_ms / tick_ms`).
    #[must_use]
    pub fn current_tick(&self) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        u64::try_from(self.world_time_ms.div_euclid(tick_ms)).unwrap_or(0)
    }

    /// Number of tick boundaries crossed when game time advances from
    /// `from_ms` to `to_ms`.
    #[must_use]
    pub fn ticks_between(&self, from_ms: i64, to_ms: i64) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        if to_ms <= from_ms {
            return 0;
        }
        let from_tick = from_ms.div_euclid(tick_ms);
        let to_tick = to_ms.div_euclid(tick_ms);
        u64::try_from(to_tick.saturating_sub(from_tick)).unwrap_or(0)
    }
}
