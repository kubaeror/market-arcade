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
        self.speed = speed;
        if let Some(session) = self.active_session.as_mut() {
            session.speed = speed;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(self.revision)
    }

    /// Advances the world clock to real UTC `now_ms` at the current speed
    /// (session speed while online, x1 offline). Returns ticks crossed.
    pub fn advance_online_to(&mut self, now_ms: i64) -> TickSummary {
        let elapsed = now_ms.saturating_sub(self.last_clock_real_ms);
        if elapsed <= 0 {
            return self.summary(0, 0);
        }
        let speed = self
            .active_session
            .as_ref()
            .map_or(self.speed, |session| session.speed)
            .max(1);
        let speed_i64 = i64::try_from(speed).unwrap_or(1);
        let game_ms = elapsed.saturating_mul(speed_i64);
        self.apply_advance(game_ms, now_ms)
    }

    /// Advances the world clock to real UTC `now_ms` at the offline x1 speed
    /// and records the catch-up.
    pub fn catch_up_offline(&mut self, now_ms: i64) -> CatchupSummary {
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

    /// Recovers after a process restart: any active session persisted in the
    /// snapshot is cleared, speed returns to x1, and real time elapsed since
    /// the last clock anchor is caught up offline at x1.
    ///
    /// Returns the ended session when the snapshot had an active one.
    pub fn recover_after_restart(&mut self, now_ms: i64) -> Option<SessionEnded> {
        let Some(active) = self.active_session.clone() else {
            self.catchup_progress = None;
            return None;
        };
        if active.catching_up {
            // Finish any persisted deferred catch-up exactly to its target
            // before clearing the session; never leave stale progress behind.
            if let Some(progress) = self.catchup_progress.clone() {
                let mut guard = 0u64;
                loop {
                    let step = self.advance_catchup_step(1_000);
                    guard = guard.saturating_add(1);
                    if step.done || guard >= 100_000 {
                        break;
                    }
                }
                let _ = self.finish_deferred_catchup(progress.target_real_ms);
            }
        }
        self.catchup_progress = None;
        let active = self.active_session.take()?;
        self.speed = 1;
        let _ = self.catch_up_offline(now_ms);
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
}
