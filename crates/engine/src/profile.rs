//! Player profiles inside the shared world.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use domain::enums::{ContactId, Difficulty, LockScope, Wallet};
use domain::money::Money;

use crate::contacts::ContactTrustState;
use crate::error::WorldError;

/// Maximum trimmed profile name length in characters.
pub const MAX_NAME_CHARS: usize = 24;
/// Maximum journal entries retained per profile.
pub const MAX_JOURNAL_ENTRIES: usize = 200;
/// Maximum notifications retained per profile.
pub const MAX_NOTIFICATIONS: usize = 100;
/// Maximum bounded net-worth history samples retained per profile.
pub const MAX_NET_WORTH_HISTORY: usize = 90;

/// Palette used to derive a default avatar color from the profile name.
const AVATAR_PALETTE: [&str; 8] = [
    "#2e5d8f", "#3aa17e", "#c9a227", "#8b5a2b", "#7c5cbf", "#c0563e", "#2b7a8c", "#a34d7a",
];

/// Profile avatar: 1–2 uppercase initials and a `#rrggbb` color.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Avatar {
    /// Initials displayed in the avatar circle.
    pub initials: String,
    /// `#rrggbb` background color.
    pub color: String,
}

impl Avatar {
    /// Validates and normalizes an avatar.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidAvatar`] when initials are empty, longer
    /// than two characters or not alphanumeric, or the color is not `#rrggbb`.
    pub fn validated(initials: &str, color: &str) -> Result<Self, WorldError> {
        let initials = initials.trim().to_uppercase();
        let char_count = initials.chars().count();
        if char_count == 0 || char_count > 2 || !initials.chars().all(char::is_alphanumeric) {
            return Err(WorldError::InvalidAvatar(
                "initials must be 1-2 alphanumeric characters".to_string(),
            ));
        }
        let color = color.trim().to_lowercase();
        let valid_color = color.len() == 7
            && color.starts_with('#')
            && color[1..].chars().all(|c| c.is_ascii_hexdigit());
        if !valid_color {
            return Err(WorldError::InvalidAvatar(
                "color must be in #rrggbb format".to_string(),
            ));
        }
        Ok(Self { initials, color })
    }

    /// Derives a deterministic avatar from the profile name.
    #[must_use]
    pub fn derived_from_name(name: &str) -> Self {
        let words: Vec<&str> = name.split_whitespace().collect();
        let mut initials: String = words
            .iter()
            .take(2)
            .filter_map(|word| word.chars().next())
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_uppercase();
        if initials.is_empty() {
            initials = name
                .chars()
                .filter(|c| c.is_alphanumeric())
                .take(2)
                .collect::<String>()
                .to_uppercase();
        }
        if initials.is_empty() {
            initials = "V7".to_string();
        }
        let hash = fnv1a(name.trim().to_lowercase().as_bytes());
        let index = usize::try_from(hash % AVATAR_PALETTE.len() as u64).unwrap_or(0);
        let color = AVATAR_PALETTE[index];
        Self {
            initials,
            color: color.to_string(),
        }
    }
}

/// Both wallet balances in integer USD cents. Balances never go negative.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Balances {
    /// Market Balance in cents.
    pub market_cents: i64,
    /// Vault Balance in cents.
    pub vault_cents: i64,
}

impl Balances {
    /// Balance of `wallet`.
    #[must_use]
    pub const fn get(self, wallet: Wallet) -> i64 {
        match wallet {
            Wallet::Market => self.market_cents,
            Wallet::Vault => self.vault_cents,
        }
    }

    /// Mutable reference to the balance of `wallet`.
    pub fn get_mut(&mut self, wallet: Wallet) -> &mut i64 {
        match wallet {
            Wallet::Market => &mut self.market_cents,
            Wallet::Vault => &mut self.vault_cents,
        }
    }

    /// Sum of both wallets (checked).
    #[must_use]
    pub const fn checked_total(self) -> Option<i64> {
        match self.market_cents.checked_add(self.vault_cents) {
            Some(total) => Some(total),
            None => None,
        }
    }
}

/// One journal entry shown in the profile history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JournalEntry {
    /// Per-profile monotonic id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World time in milliseconds.
    pub world_time_ms: i64,
    /// Entry kind (`profile_created`, `code_redeemed`, …).
    pub kind: String,
    /// Plain-text message.
    pub text: String,
}

/// One in-game notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notification {
    /// Per-profile monotonic id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World time in milliseconds.
    pub world_time_ms: i64,
    /// Notification kind (`code_redeemed`, `session_ended`, …).
    pub kind: String,
    /// Short title.
    pub title: String,
    /// Body text.
    pub message: String,
    /// Whether the profile has read it.
    #[serde(default)]
    pub read: bool,
    /// Real UTC timestamp when the notification was marked read.
    #[serde(default)]
    pub read_at_ms: Option<i64>,
    /// Optional lock platform scope for trade-lock expiry notifications
    /// (`market`, `non_market`, `both`). Omitted for unrelated notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_scope: Option<LockScope>,
}

/// User-set price alert target for one watched SKU. Thresholds fire once per
/// crossing (above/below) and re-arm when the price moves back inside the band.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PriceAlert {
    /// Audited SKU id.
    #[serde(default)]
    pub sku: String,
    /// Alert when the mid/FVM rises to at least this price in cents.
    #[serde(default)]
    pub above_cents: Option<i64>,
    /// Alert when the mid/FVM falls to at most this price in cents.
    #[serde(default)]
    pub below_cents: Option<i64>,
    /// Whether the above threshold has already fired and is awaiting a reset.
    #[serde(default)]
    pub above_triggered: bool,
    /// Whether the below threshold has already fired and is awaiting a reset.
    #[serde(default)]
    pub below_triggered: bool,
}

/// One bounded portfolio net-worth history sample.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetWorthPoint {
    /// World game time in milliseconds.
    pub world_time_ms: i64,
    /// Total net worth in cents (wallets + escrow + inventory + predictions − debt).
    pub net_worth_cents: i64,
    /// Available Market Balance in cents.
    pub market_balance_cents: i64,
    /// Available Vault Balance in cents.
    pub vault_balance_cents: i64,
    /// Inventory FVM value in cents.
    pub inventory_value_cents: i64,
    /// Open prediction position value in cents.
    #[serde(default)]
    pub prediction_value_cents: i64,
    /// Outstanding debt (principal + accrued interest) in cents.
    pub liabilities_cents: i64,
    /// Lifetime realized P&L in cents.
    #[serde(default)]
    pub realized_pnl_cents: i64,
}

/// A locker instance owned by a profile (defaults are created up front).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Locker {
    /// Stable locker id (`locker_1`, …).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// `#rrggbb` accent color.
    pub color: String,
}

/// Player profile inside the shared world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    /// Stable profile id (`p_0001`).
    pub id: String,
    /// Display name (trimmed, 1–24 characters).
    pub name: String,
    /// Avatar initials and color.
    pub avatar: Avatar,
    /// Difficulty chosen at creation; immutable.
    pub difficulty: Difficulty,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Real UTC timestamp of the last session start/end.
    #[serde(default)]
    pub last_played_at_ms: Option<i64>,
    /// Soft-delete marker set by operator retire.
    #[serde(default)]
    pub retired: bool,
    /// Real UTC retirement timestamp.
    #[serde(default)]
    pub retired_at_ms: Option<i64>,
    /// Available wallet balances.
    pub balances: Balances,
    /// Funds held in escrow (counted in net worth; Task 5+ fills it).
    #[serde(default)]
    pub escrow: Balances,
    /// Cached FVM of owned inventory (Task 6 keeps this updated).
    #[serde(default)]
    pub inventory_fvm_cents: i64,
    /// Outstanding credit principal plus accrued interest (Task 10).
    #[serde(default)]
    pub debt_cents: i64,
    /// Mark-to-market value of open prediction positions (Task 10).
    #[serde(default)]
    pub prediction_value_cents: i64,
    /// Last observed price per watched SKU for price alerts (Task 11).
    #[serde(default)]
    pub watchlist_last_price_cents: BTreeMap<String, i64>,
    /// Promo ids already alerted for watched SKUs (Task 11).
    #[serde(default)]
    pub watchlist_seen_promos: BTreeSet<String>,
    /// Cumulative external inflows (starting balances, codes, cash rewards).
    #[serde(default)]
    pub external_inflow_cents: i64,
    /// Cumulative fees paid by the profile (tracked for live accounting).
    #[serde(default)]
    pub fees_cents: i64,
    /// Free-form UI/notification settings.
    #[serde(default)]
    pub settings: BTreeMap<String, Value>,
    /// Story/world flags set by quests and choices.
    #[serde(default)]
    pub flags: BTreeSet<String>,
    /// Bounded journal of notable events.
    #[serde(default)]
    pub journal: Vec<JournalEntry>,
    /// Earned title ids.
    #[serde(default)]
    pub titles: Vec<String>,
    /// Earned achievement ids.
    #[serde(default)]
    pub achievements: BTreeSet<String>,
    /// Bounded recent notifications.
    #[serde(default)]
    pub notifications: Vec<Notification>,
    /// Per-contact trust state initialized from content.
    #[serde(default)]
    pub contacts: BTreeMap<ContactId, ContactTrustState>,
    /// Owned lockers (defaults created at profile creation).
    #[serde(default)]
    pub lockers: Vec<Locker>,
    /// Ordered auto-file rules (Task 6).
    #[serde(default)]
    pub auto_file_rules: Vec<crate::inventory::AutoFileRule>,
    /// User-set price alert thresholds keyed by SKU.
    #[serde(default)]
    pub price_alerts: BTreeMap<String, PriceAlert>,
    /// Consecutive game days with at least one session check-in.
    #[serde(default)]
    pub login_streak_days: u32,
    /// Best consecutive check-in streak achieved.
    #[serde(default)]
    pub best_login_streak_days: u32,
    /// Last game day index with a recorded check-in.
    #[serde(default)]
    pub last_login_day: Option<u64>,
    /// Watched SKUs (Task 6 R8; alerts arrive in Task 11).
    #[serde(default)]
    pub watchlist: BTreeSet<String>,
    /// Trade page favorite SKUs (server-persisted per profile).
    #[serde(default)]
    pub trade_favorites: BTreeSet<String>,
    /// Game day of the certification counter.
    #[serde(default)]
    pub certification_day: u64,
    /// Certifications requested during `certification_day`.
    #[serde(default)]
    pub certifications_today: u32,
    /// Game week index for `action_week_count`.
    #[serde(default)]
    pub action_week: u64,
    /// Real profile actions recorded during `action_week`.
    #[serde(default)]
    pub action_week_count: u64,
    /// Lifetime real profile action count (session/league diagnostics).
    #[serde(default)]
    pub action_total: u64,
    /// Per-profile journal/notification id counter.
    #[serde(default = "one")]
    pub next_entry_id: u64,
    /// Bounded day-boundary net-worth history samples (oldest first).
    #[serde(default)]
    pub net_worth_history: Vec<NetWorthPoint>,
    /// Bounded profile-scoped bulk presets and basket templates (omitted while default).
    #[serde(
        default,
        skip_serializing_if = "crate::profile_preferences::ProfilePreferences::is_default"
    )]
    pub preferences: crate::profile_preferences::ProfilePreferences,
}

const fn one() -> u64 {
    1
}

impl Profile {
    /// Validates and trims a profile name.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidName`] when the trimmed name is empty,
    /// longer than [`MAX_NAME_CHARS`] characters or contains control
    /// characters.
    pub fn validate_name(raw: &str) -> Result<String, WorldError> {
        let trimmed = raw.trim();
        let count = trimmed.chars().count();
        if count == 0 {
            return Err(WorldError::InvalidName(
                "name must not be empty".to_string(),
            ));
        }
        if count > MAX_NAME_CHARS {
            return Err(WorldError::InvalidName(format!(
                "name must be at most {MAX_NAME_CHARS} characters"
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(WorldError::InvalidName(
                "name must not contain control characters".to_string(),
            ));
        }
        Ok(trimmed.to_string())
    }

    /// Balance of `wallet` in cents.
    #[must_use]
    pub const fn balance(&self, wallet: Wallet) -> i64 {
        self.balances.get(wallet)
    }

    /// Basic net worth: available wallets + escrow + placeholder inventory
    /// value − debt. Task 6 replaces the inventory placeholder with real FVM.
    #[must_use]
    pub fn net_worth_cents(&self) -> i64 {
        let parts = [
            self.balances.market_cents,
            self.balances.vault_cents,
            self.escrow.market_cents,
            self.escrow.vault_cents,
            self.inventory_fvm_cents,
            self.prediction_value_cents,
            self.debt_cents.saturating_neg(),
        ];
        parts.into_iter().fold(0i64, i64::saturating_add)
    }

    /// Basic net worth as [`Money`].
    #[must_use]
    pub fn net_worth(&self) -> Money {
        Money::from_cents(self.net_worth_cents())
    }

    /// Whether the profile can be selected and act in the world.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        !self.retired
    }

    /// Appends a bounded journal entry.
    pub fn push_journal(&mut self, at_ms: i64, world_time_ms: i64, kind: &str, text: &str) -> u64 {
        let id = self.next_entry_id;
        self.next_entry_id = self.next_entry_id.saturating_add(1);
        self.journal.push(JournalEntry {
            id,
            at_ms,
            world_time_ms,
            kind: kind.to_string(),
            text: text.to_string(),
        });
        if self.journal.len() > MAX_JOURNAL_ENTRIES {
            let overflow = self.journal.len() - MAX_JOURNAL_ENTRIES;
            self.journal.drain(0..overflow);
        }
        id
    }

    /// Appends a bounded notification.
    pub fn push_notification(
        &mut self,
        at_ms: i64,
        world_time_ms: i64,
        kind: &str,
        title: &str,
        message: &str,
    ) -> u64 {
        self.push_notification_scoped(at_ms, world_time_ms, kind, title, message, None)
    }

    /// Appends a bounded notification with an optional lock platform scope
    /// extra (used by platform-aware trade-lock expiry notifications).
    pub fn push_notification_scoped(
        &mut self,
        at_ms: i64,
        world_time_ms: i64,
        kind: &str,
        title: &str,
        message: &str,
        lock_scope: Option<LockScope>,
    ) -> u64 {
        let id = self.next_entry_id;
        self.next_entry_id = self.next_entry_id.saturating_add(1);
        self.notifications.push(Notification {
            id,
            at_ms,
            world_time_ms,
            kind: kind.to_string(),
            title: title.to_string(),
            message: message.to_string(),
            read: false,
            read_at_ms: None,
            lock_scope,
        });
        if self.notifications.len() > MAX_NOTIFICATIONS {
            let overflow = self.notifications.len() - MAX_NOTIFICATIONS;
            self.notifications.drain(0..overflow);
        }
        id
    }

    /// Marks notifications read (all when `all`, else the matching `ids`).
    /// Returns the number of notifications newly marked read.
    pub fn mark_notifications_read(&mut self, all: bool, ids: &[u64], now_ms: i64) -> u64 {
        let mut marked = 0u64;
        for notification in &mut self.notifications {
            if notification.read {
                continue;
            }
            if all || ids.contains(&notification.id) {
                notification.read = true;
                notification.read_at_ms = Some(now_ms);
                marked = marked.saturating_add(1);
            }
        }
        marked
    }

    /// Number of unread notifications.
    #[must_use]
    pub fn unread_notification_count(&self) -> usize {
        self.notifications
            .iter()
            .filter(|notification| !notification.read)
            .count()
    }

    /// Appends a bounded portfolio net-worth sample, skipping duplicate world
    /// timestamps and dropping the oldest sample past the cap. The inventory
    /// and prediction marks are supplied live by the caller so the sample
    /// never relies on stale cached profile marks.
    pub fn record_net_worth_point(
        &mut self,
        world_time_ms: i64,
        realized_pnl_cents: i64,
        inventory_value_cents: i64,
        prediction_value_cents: i64,
    ) {
        if self
            .net_worth_history
            .last()
            .is_some_and(|point| point.world_time_ms == world_time_ms)
        {
            return;
        }
        let net_worth_cents = [
            self.balances.market_cents,
            self.balances.vault_cents,
            self.escrow.market_cents,
            self.escrow.vault_cents,
            inventory_value_cents,
            prediction_value_cents,
            self.debt_cents.saturating_neg(),
        ]
        .into_iter()
        .fold(0i64, i64::saturating_add);
        self.net_worth_history.push(NetWorthPoint {
            world_time_ms,
            net_worth_cents,
            market_balance_cents: self.balances.market_cents,
            vault_balance_cents: self.balances.vault_cents,
            inventory_value_cents,
            prediction_value_cents,
            liabilities_cents: self.debt_cents,
            realized_pnl_cents,
        });
        if self.net_worth_history.len() > MAX_NET_WORTH_HISTORY {
            let overflow = self.net_worth_history.len() - MAX_NET_WORTH_HISTORY;
            self.net_worth_history.drain(0..overflow);
        }
    }
}

/// Basic net worth helper matching design §5.5 for the Task 4 skeleton
/// (wallets + escrow + placeholder inventory value − debt).
#[must_use]
pub fn compute_net_worth_basic(profile: &Profile) -> Money {
    profile.net_worth()
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::{Avatar, Balances, MAX_NAME_CHARS, Profile};
    use domain::Wallet;

    #[test]
    fn name_validation_trims_and_bounds() {
        assert_eq!(Profile::validate_name("  Kuba  ").unwrap(), "Kuba");
        assert!(Profile::validate_name("").is_err());
        assert!(Profile::validate_name("   ").is_err());
        assert!(Profile::validate_name("line\nbreak").is_err());
        let max = "a".repeat(MAX_NAME_CHARS);
        assert!(Profile::validate_name(&max).is_ok());
        let too_long = "a".repeat(MAX_NAME_CHARS + 1);
        assert!(Profile::validate_name(&too_long).is_err());
    }

    #[test]
    fn avatar_validation_and_derivation() {
        let avatar = Avatar::validated("kv", "#AABBCC").unwrap();
        assert_eq!(avatar.initials, "KV");
        assert_eq!(avatar.color, "#aabbcc");
        assert!(Avatar::validated("", "#aabbcc").is_err());
        assert!(Avatar::validated("ABC", "#aabbcc").is_err());
        assert!(Avatar::validated("A!", "#aabbcc").is_err());
        assert!(Avatar::validated("KV", "aabbcc").is_err());
        assert!(Avatar::validated("KV", "#aabbc").is_err());
        assert!(Avatar::validated("KV", "#aabbcg").is_err());

        let derived = Avatar::derived_from_name("Mara Voss");
        assert_eq!(derived.initials, "MV");
        assert_eq!(derived, Avatar::derived_from_name("mara voss"));
        let single = Avatar::derived_from_name("Kuba");
        assert_eq!(single.initials, "K");
    }

    #[test]
    fn balances_and_net_worth() {
        let mut balances = Balances::default();
        *balances.get_mut(Wallet::Market) = 1000;
        *balances.get_mut(Wallet::Vault) = 500;
        assert_eq!(balances.get(Wallet::Market), 1000);
        assert_eq!(balances.checked_total(), Some(1500));
    }
}
