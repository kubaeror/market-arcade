//! Engine-to-DTO mapping helpers.

use std::collections::BTreeMap;

use engine::codes::Code;
use engine::profile::Profile;
use engine::world::World;
use serde_json::Value;

use crate::dto::{
    ActiveProfileSummary, AvatarDto, BalancesDto, CatchupDto, ContactTrustDto, JournalDto,
    LockRulesDto, LockerDto, MeResponse, NotificationDto, OfflineReportSummary, OperatorCodeView,
    OperatorProfileView, ProfileSummary, SessionInfo,
};

/// Maps an engine avatar into its DTO.
#[must_use]
pub fn avatar_dto(profile: &Profile) -> AvatarDto {
    AvatarDto {
        initials: profile.avatar.initials.clone(),
        color: profile.avatar.color.clone(),
    }
}

/// Builds a picker profile summary with live net worth.
#[must_use]
pub fn profile_summary(world: &World, profile: &Profile) -> ProfileSummary {
    ProfileSummary {
        id: profile.id.clone(),
        name: profile.name.clone(),
        avatar: avatar_dto(profile),
        difficulty: profile.difficulty,
        created_at_ms: profile.created_at_ms,
        last_played_at_ms: profile.last_played_at_ms,
        net_worth_cents: world
            .live_profile_net_worth_cents(&profile.id)
            .unwrap_or_else(|| profile.net_worth_cents()),
    }
}

/// Builds the compact active-profile summary embedded in 409 errors.
#[must_use]
pub fn active_profile_summary(profile: &Profile) -> ActiveProfileSummary {
    ActiveProfileSummary {
        id: profile.id.clone(),
        name: profile.name.clone(),
        avatar: avatar_dto(profile),
        difficulty: profile.difficulty,
    }
}

/// Builds the public session summary, if a session is active.
#[must_use]
pub fn session_info(world: &World) -> Option<SessionInfo> {
    let session = world.active_session.as_ref()?;
    let profile_name = world.profile(&session.profile_id).map_or_else(
        || session.profile_id.clone(),
        |profile| profile.name.clone(),
    );
    Some(SessionInfo {
        session_id: session.id.clone(),
        profile_id: session.profile_id.clone(),
        profile_name,
        speed: session.speed,
        started_at_ms: session.started_at_ms,
        last_heartbeat_ms: session.last_heartbeat_ms,
        catching_up: session.catching_up,
        action_count: session.action_count,
    })
}

/// Builds the last catch-up summary, if any.
#[must_use]
pub fn catchup_dto(world: &World) -> Option<CatchupDto> {
    world.last_catchup.as_ref().map(|record| CatchupDto {
        elapsed_real_ms: record.elapsed_real_ms,
        game_ms: record.game_ms,
        ticks: record.ticks,
        completed_at_ms: record.completed_at_ms,
        world_time_ms: record.world_time_ms,
    })
}

/// Builds the full `/api/me` profile summary.
#[must_use]
pub fn me_response(world: &World, profile: &Profile, lock_rules: LockRulesDto) -> MeResponse {
    let realized_profit_cents = world.profile_realized_pnl_cents(&profile.id);
    let inventory_cost_basis_cents = world.profile_inventory_cost_basis(&profile.id);
    let live_inventory_fvm_cents = world.live_inventory_fvm_cents(&profile.id);
    let live_net_worth_cents = world
        .live_profile_net_worth_cents(&profile.id)
        .unwrap_or_else(|| profile.net_worth_cents());
    let unrealized_pnl_cents = live_inventory_fvm_cents.saturating_sub(inventory_cost_basis_cents);
    let contacts: BTreeMap<String, ContactTrustDto> = profile
        .contacts
        .iter()
        .map(|(id, state)| {
            (
                id.as_str().to_string(),
                ContactTrustDto {
                    xp: state.xp,
                    level: state.level,
                    unlocked: state.unlocked,
                },
            )
        })
        .collect();
    let notifications_len = profile.notifications.len();
    let recent_notifications = profile
        .notifications
        .iter()
        .skip(notifications_len.saturating_sub(20))
        .map(notification_dto)
        .collect();
    let journal_len = profile.journal.len();
    let recent_journal = profile
        .journal
        .iter()
        .skip(journal_len.saturating_sub(20))
        .map(|entry| JournalDto {
            id: entry.id,
            at_ms: entry.at_ms,
            world_time_ms: entry.world_time_ms,
            kind: entry.kind.clone(),
            text: entry.text.clone(),
        })
        .collect();
    MeResponse {
        id: profile.id.clone(),
        name: profile.name.clone(),
        avatar: avatar_dto(profile),
        difficulty: profile.difficulty,
        created_at_ms: profile.created_at_ms,
        last_played_at_ms: profile.last_played_at_ms,
        retired: profile.retired,
        balances: BalancesDto {
            market_cents: profile.balances.market_cents,
            vault_cents: profile.balances.vault_cents,
        },
        escrow: BalancesDto {
            market_cents: profile.escrow.market_cents,
            vault_cents: profile.escrow.vault_cents,
        },
        net_worth_cents: live_net_worth_cents,
        external_inflow_cents: profile.external_inflow_cents,
        inventory_fvm_cents: live_inventory_fvm_cents,
        inventory_cost_basis_cents,
        unrealized_pnl_cents,
        realized_profit_cents,
        debt_cents: profile.debt_cents,
        settings: profile.settings.clone(),
        flags: profile.flags.iter().cloned().collect(),
        titles: profile.titles.clone(),
        achievements: profile.achievements.iter().cloned().collect(),
        lockers: profile
            .lockers
            .iter()
            .map(|locker| LockerDto {
                id: locker.id.clone(),
                name: locker.name.clone(),
                icon: locker.icon.clone(),
                color: locker.color.clone(),
            })
            .collect(),
        auto_file_rules: profile.auto_file_rules.clone(),
        lock_rules,
        contacts,
        login_streak_days: profile.login_streak_days,
        best_login_streak_days: profile.best_login_streak_days,
        last_login_day: profile.last_login_day,
        price_alerts: profile.price_alerts.values().cloned().collect(),
        recent_notifications,
        recent_journal,
    }
}

/// Maps one engine notification into its DTO.
#[must_use]
pub fn notification_dto(notification: &engine::profile::Notification) -> NotificationDto {
    NotificationDto {
        id: notification.id,
        at_ms: notification.at_ms,
        world_time_ms: notification.world_time_ms,
        kind: notification.kind.clone(),
        title: notification.title.clone(),
        message: notification.message.clone(),
        read: notification.read,
        read_at_ms: notification.read_at_ms,
        lock_scope: notification
            .lock_scope
            .map(|scope| scope.as_str().to_string()),
    }
}

/// Active lock rules from world rules.
#[must_use]
pub fn lock_rules(world: &World) -> LockRulesDto {
    LockRulesDto {
        purchase_lock_ms: u64::try_from(world.purchase_lock_ms().max(0)).unwrap_or(0),
        reward_lock_ms: world.rules.reward_lock_ms,
        offer_expiry_ms: world.rules.offer_expiry_ms,
        trade_lock_multiplier_default_bps: world.rules.trade_lock_multiplier_default_bps,
    }
}

/// Builds an operator profile view (active or retired).
#[must_use]
pub fn operator_profile_view(world: &World, profile: &Profile) -> OperatorProfileView {
    let is_playing = world
        .active_session
        .as_ref()
        .is_some_and(|session| session.profile_id == profile.id);
    OperatorProfileView {
        id: profile.id.clone(),
        name: profile.name.clone(),
        avatar: avatar_dto(profile),
        difficulty: profile.difficulty,
        created_at_ms: profile.created_at_ms,
        last_played_at_ms: profile.last_played_at_ms,
        retired: profile.retired,
        retired_at_ms: profile.retired_at_ms,
        balances: BalancesDto {
            market_cents: profile.balances.market_cents,
            vault_cents: profile.balances.vault_cents,
        },
        escrow: BalancesDto {
            market_cents: profile.escrow.market_cents,
            vault_cents: profile.escrow.vault_cents,
        },
        net_worth_cents: world
            .live_profile_net_worth_cents(&profile.id)
            .unwrap_or_else(|| profile.net_worth_cents()),
        is_playing,
    }
}

/// Builds an operator code view evaluated at real UTC `now_ms`.
#[must_use]
pub fn operator_code_view(code: &Code, now_ms: i64) -> OperatorCodeView {
    OperatorCodeView {
        code: code.code.clone(),
        wallet: code.wallet,
        amount_cents: code.amount_cents,
        max_redemptions: code.max_redemptions,
        redemptions: code.redemptions,
        remaining_redemptions: code.remaining_redemptions(),
        per_profile_once: code.per_profile_once,
        redeemed_by: code.redeemed_by.clone(),
        expires_at_ms: code.expires_at_ms,
        note: code.note.clone(),
        created_at_ms: code.created_at_ms,
        revoked: code.revoked,
        revoked_at_ms: code.revoked_at_ms,
        status: code.status(now_ms).to_string(),
    }
}

/// Serializes a small DTO to a JSON value, falling back to `Null` (never
/// panics).
#[must_use]
pub fn value_or_null<T: serde::Serialize>(value: &T) -> Value {
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// Builds a compact Offline Report summary for session select.
#[must_use]
pub fn offline_report_summary(
    report: &engine::sim::offline::OfflineReport,
) -> OfflineReportSummary {
    OfflineReportSummary {
        profile_id: report.profile_id.clone(),
        generated_at_ms: report.generated_at_ms,
        elapsed_real_ms: report.elapsed_real_ms,
        elapsed_game_ms: report.elapsed_game_ms,
        ticks: report.ticks,
        net_worth_before_cents: report.net_worth_before_cents,
        net_worth_after_cents: report.net_worth_after_cents,
        balances_after: BalancesDto {
            market_cents: report.balances_after.market_cents,
            vault_cents: report.balances_after.vault_cents,
        },
        realized_pnl_delta_cents: report.realized_pnl_delta_cents,
        unrealized_pnl_delta_cents: report.unrealized_pnl_delta_cents,
        fills_count: report.fills.len(),
        headlines_count: report.headlines.len(),
        watchlist_alert_count: report.watchlist_alerts.len(),
        liquidation_count: report.liquidation_events.len(),
        quiet_leak_count: report.quiet_leaks.len(),
        acknowledged: report.acknowledged,
    }
}
