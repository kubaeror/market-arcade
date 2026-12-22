//! Daily check-in streak tracking (cosmetic titles + notification only, no
//! free money printer).

use crate::progression::time::{day_index, day_start_ms};
use crate::world::World;

impl World {
    /// Records the daily check-in for the active profile from the deterministic
    /// tick pipeline (covers sessions spanning a day boundary). The day guard
    /// makes it idempotent and live/catch-up produce identical snapshots.
    pub(crate) fn record_daily_login_for_active(&mut self, tick_end_ms: i64) {
        let Some(profile_id) = self
            .active_session
            .as_ref()
            .map(|session| session.profile_id.clone())
        else {
            return;
        };
        self.record_daily_login_at(&profile_id, self.world_time_ms, tick_end_ms);
    }

    /// Records a daily check-in for the game day containing `day_time_ms`.
    /// Advances/resets the consecutive-day streak, awards streak titles at 7
    /// and 30 days and emits one `daily_streak` notification per day.
    /// Timestamps are anchored to the deterministic day start so live ticks
    /// and deferred catch-up snapshots match for the same game day.
    pub(crate) fn record_daily_login_at(
        &mut self,
        profile_id: &str,
        day_time_ms: i64,
        _at_ms: i64,
    ) {
        let day = day_index(day_time_ms);
        let now_ms = day_start_ms(day_time_ms);
        let (new_streak, first_ever, changed) = {
            let Some(profile) = self.profile_mut(profile_id) else {
                return;
            };
            if profile.last_login_day == Some(day) {
                return;
            }
            let first_ever = profile.last_login_day.is_none();
            let streak = if profile.last_login_day == Some(day.saturating_sub(1)) {
                profile.login_streak_days.saturating_add(1).max(1)
            } else {
                1
            };
            profile.last_login_day = Some(day);
            profile.login_streak_days = streak;
            profile.best_login_streak_days = profile.best_login_streak_days.max(streak);
            (streak, first_ever, true)
        };
        if !changed {
            return;
        }
        let world_time_ms = now_ms;
        if let Some(profile) = self.profile_mut(profile_id) {
            let label = if new_streak == 1 {
                "Day 1 check-in".to_string()
            } else {
                format!("{new_streak}-day check-in streak")
            };
            // The very first session sets up the streak silently; returning
            // players get one notification per new game day.
            if !first_ever {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "daily_streak",
                    "Daily check-in",
                    &format!(
                        "{label}. Daily contracts refreshed; keep the streak alive for cosmetic titles."
                    ),
                );
            }
            profile.push_journal(now_ms, world_time_ms, "daily_checkin", &label);
        }
        if new_streak >= 7 {
            let _ = self.award_title(profile_id, "title_streak_week", now_ms);
        }
        if new_streak >= 30 {
            let _ = self.award_title(profile_id, "title_streak_month", now_ms);
        }
        self.revision = self.revision.saturating_add(1);
    }
}
