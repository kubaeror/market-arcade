//! Core serializable inventory primitives: sticker slots, unique instances,
//! stacks, stack lots and the snapshot-owned inventory state.

use std::collections::BTreeMap;

use domain::enums::{LockKind, LockScope, TradePlatform};
use serde::{Deserialize, Serialize};

use crate::items::provenance::InstanceProvenance;

use super::owner_index::OwnerIndex;

/// One sticker applied to a unique instance slot (removed by scraping).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedSticker {
    /// Slot index (`0..=4` on eligible weapon skins; empty slots are absent entries).
    pub slot: u8,
    /// Sticker SKU applied.
    pub sticker_sku: String,
    /// Game-time application timestamp.
    pub applied_at_ms: i64,
    /// Cost basis contribution of this sticker in cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
}

/// One unique item instance (a specific skin variant copy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemInstance {
    /// Stable instance id (`inst_00000001`).
    pub id: String,
    /// SKU id (`unique_skin_variant`).
    pub sku: String,
    /// Profile or bot actor id currently owning the instance.
    pub owner_id: String,
    /// Float in micro-units (`0..=1_000_000`).
    #[serde(default)]
    pub float_micro: i64,
    /// Wear code (`fn`, `mw`, `ft`, `ww`, `bs`) when applicable.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition (`normal`, `stattrak`, `souvenir`) when applicable.
    #[serde(default)]
    pub edition: Option<String>,
    /// Deterministic pattern seed (pattern families).
    #[serde(default)]
    pub pattern_seed: Option<u32>,
    /// Game-time acquisition timestamp.
    #[serde(default)]
    pub acquired_at_ms: i64,
    /// Game-time lock expiry (`None` or `<= world_time_ms` means unlocked).
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Kind of lock currently applied.
    #[serde(default)]
    pub lock_kind: Option<LockKind>,
    /// Platform scope of the active lock. Legacy snapshots without this
    /// field decode as `Both` (blocks every platform) for safe compatibility;
    /// the default value is omitted on serialize so legacy/empty snapshot
    /// bytes remain unchanged.
    #[serde(default, skip_serializing_if = "LockScope::is_both")]
    pub lock_scope: LockScope,
    /// Cost basis in integer USD cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
    /// Source label (`market`, `reward`, `container`, …).
    #[serde(default)]
    pub source: String,
    /// Preserved provenance origin source across transfers (`armory`,
    /// `liquidation`, `market`, `vault`, …). Empty on older snapshots falls
    /// back to `source`.
    #[serde(default)]
    pub origin_source: String,
    /// Order/iceberg group holding this instance in escrow, if any.
    #[serde(default)]
    pub escrow_order_id: Option<String>,
    /// Credit collateral marker (`Some` while pledged to Lombard).
    #[serde(default)]
    pub collateral_id: Option<String>,
    /// Pattern label (Doppler phase, Fade %, Case Hardened tier, …).
    #[serde(default)]
    pub pattern_label: Option<String>,
    /// Pattern tier key (`ruby`, `sapphire`, `blue_gem`, `fade`, …).
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Applied stickers (one per slot; scraping clears a slot permanently).
    #[serde(default)]
    pub stickers: Vec<AppliedSticker>,
    /// Locker assignment (`None` is the Main Shelf).
    #[serde(default)]
    pub locker_id: Option<String>,
    /// Provenance/pedigree state (rare & expensive items only).
    #[serde(default)]
    pub provenance: InstanceProvenance,
    /// True when bought from VAULT730 at a promo price; Vault buyback is
    /// capped to the purchase basis so promos cannot form riskless loops.
    #[serde(default)]
    pub promo_purchase: bool,
}

impl ItemInstance {
    /// Effective provenance source for quest/trade filters.
    #[must_use]
    pub fn effective_origin_source(&self) -> &str {
        if self.origin_source.is_empty() {
            &self.source
        } else {
            &self.origin_source
        }
    }

    /// Preserves the current source as provenance origin before a transfer
    /// overwrites `source` with the new acquisition label.
    pub fn preserve_origin_before_transfer(&mut self) {
        if self.origin_source.is_empty() {
            self.origin_source.clone_from(&self.source);
        }
    }

    /// Whether the instance is locked at game time `world_time_ms` for any
    /// platform (legacy/generic compatibility check).
    #[must_use]
    pub fn is_locked(&self, world_time_ms: i64) -> bool {
        self.unlock_at_ms.is_some_and(|until| until > world_time_ms)
    }

    /// Whether the instance is locked at game time `world_time_ms` for
    /// actions on `platform`.
    #[must_use]
    pub fn is_locked_for(&self, world_time_ms: i64, platform: TradePlatform) -> bool {
        self.is_locked(world_time_ms) && self.lock_scope.blocks(platform)
    }

    /// Whether the instance is locked at game time `world_time_ms` for a
    /// `Some(platform)` check, or for any platform on the legacy `None` path.
    #[must_use]
    pub fn is_locked_for_optional(
        &self,
        world_time_ms: i64,
        platform: Option<TradePlatform>,
    ) -> bool {
        platform.map_or_else(
            || self.is_locked(world_time_ms),
            |platform| self.is_locked_for(world_time_ms, platform),
        )
    }

    /// Assigns a trade lock with its platform scope. A lock without an expiry
    /// or kind is normalized to the legacy `Both` scope.
    pub fn apply_trade_lock(
        &mut self,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
        lock_scope: LockScope,
    ) {
        let concrete = unlock_at_ms.is_some() && lock_kind.is_some();
        self.unlock_at_ms = unlock_at_ms;
        self.lock_kind = lock_kind;
        self.lock_scope = if concrete {
            lock_scope
        } else {
            LockScope::Both
        };
    }

    /// Clears the trade lock and restores the neutral legacy scope.
    pub fn clear_trade_lock(&mut self) {
        self.unlock_at_ms = None;
        self.lock_kind = None;
        self.lock_scope = LockScope::Both;
    }

    /// Whether the instance is currently escrowed by an order or pledged as
    /// credit collateral.
    #[must_use]
    pub fn is_escrowed(&self) -> bool {
        self.escrow_order_id.is_some() || self.collateral_id.is_some()
    }

    /// Whether the instance is pledged as credit collateral.
    #[must_use]
    pub fn is_collateral(&self) -> bool {
        self.collateral_id.is_some()
    }
}

/// One stack of identical stackable items (stickers, cases, keys, …).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemStack {
    /// Stable stack id (`stk_00000001`).
    pub id: String,
    /// Profile or bot actor id currently owning the stack.
    pub owner_id: String,
    /// Stackable SKU id.
    pub sku: String,
    /// Number of units in the stack.
    pub qty: u64,
    /// Total cost basis of the stack in integer USD cents.
    #[serde(default)]
    pub cost_basis_total_cents: i64,
    /// Game-time acquisition timestamp.
    #[serde(default)]
    pub acquired_at_ms: i64,
    /// Game-time lock expiry.
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Kind of lock currently applied.
    #[serde(default)]
    pub lock_kind: Option<LockKind>,
    /// Platform scope of the active lock (`Both` legacy default omitted on
    /// serialize to preserve snapshot compatibility).
    #[serde(default, skip_serializing_if = "LockScope::is_both")]
    pub lock_scope: LockScope,
    /// Source label.
    #[serde(default)]
    pub source: String,
    /// Preserved provenance origin source across transfers.
    #[serde(default)]
    pub origin_source: String,
    /// Locker assignment.
    #[serde(default)]
    pub locker_id: Option<String>,
    /// Credit collateral marker (`Some` while pledged to Lombard).
    #[serde(default)]
    pub collateral_id: Option<String>,
    /// True when bought from VAULT730 at a promo price; Vault buyback is
    /// capped to the purchase basis so promos cannot form riskless loops.
    #[serde(default)]
    pub promo_purchase: bool,
}

impl ItemStack {
    /// Effective provenance source for quest/trade filters.
    #[must_use]
    pub fn effective_origin_source(&self) -> &str {
        if self.origin_source.is_empty() {
            &self.source
        } else {
            &self.origin_source
        }
    }

    /// Whether the stack is locked at game time `world_time_ms` for any
    /// platform (legacy/generic compatibility check).
    #[must_use]
    pub fn is_locked(&self, world_time_ms: i64) -> bool {
        self.unlock_at_ms.is_some_and(|until| until > world_time_ms)
    }

    /// Whether the stack is locked at game time `world_time_ms` for actions
    /// on `platform`.
    #[must_use]
    pub fn is_locked_for(&self, world_time_ms: i64, platform: TradePlatform) -> bool {
        self.is_locked(world_time_ms) && self.lock_scope.blocks(platform)
    }

    /// Whether the stack is locked at game time `world_time_ms` for a
    /// `Some(platform)` check, or for any platform on the legacy `None` path.
    #[must_use]
    pub fn is_locked_for_optional(
        &self,
        world_time_ms: i64,
        platform: Option<TradePlatform>,
    ) -> bool {
        platform.map_or_else(
            || self.is_locked(world_time_ms),
            |platform| self.is_locked_for(world_time_ms, platform),
        )
    }

    /// Assigns a trade lock with its platform scope. A lock without an expiry
    /// or kind is normalized to the legacy `Both` scope.
    pub fn apply_trade_lock(
        &mut self,
        unlock_at_ms: Option<i64>,
        lock_kind: Option<LockKind>,
        lock_scope: LockScope,
    ) {
        let concrete = unlock_at_ms.is_some() && lock_kind.is_some();
        self.unlock_at_ms = unlock_at_ms;
        self.lock_kind = lock_kind;
        self.lock_scope = if concrete {
            lock_scope
        } else {
            LockScope::Both
        };
    }

    /// Clears the trade lock and restores the neutral legacy scope.
    pub fn clear_trade_lock(&mut self) {
        self.unlock_at_ms = None;
        self.lock_kind = None;
        self.lock_scope = LockScope::Both;
    }

    /// Whether the stack is pledged as credit collateral.
    #[must_use]
    pub fn is_collateral(&self) -> bool {
        self.collateral_id.is_some()
    }
}

/// Normalizes a lock scope to the legacy `Both` default when the lock record
/// is incomplete (missing expiry or kind).
#[must_use]
pub(crate) fn normalized_lock_scope(
    unlock_at_ms: Option<i64>,
    lock_kind: Option<LockKind>,
    lock_scope: LockScope,
) -> LockScope {
    if unlock_at_ms.is_some() && lock_kind.is_some() {
        lock_scope
    } else {
        LockScope::Both
    }
}

/// A quantity lot detached from a stack (held in order escrow or returned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StackLot {
    /// SKU the lot belongs to.
    pub sku: String,
    /// Units in the lot.
    pub qty: u64,
    /// Proportional cost basis in cents.
    #[serde(default)]
    pub cost_basis_cents: i64,
    /// Current acquisition source label preserved across escrow/returns.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
    /// Preserved provenance origin source of the detached stack units.
    #[serde(default)]
    pub origin_source: String,
    /// Promo-purchase marker preserved across escrow and returns.
    #[serde(default)]
    pub promo_purchase: bool,
    /// Lock expiry preserved across escrow detach/return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unlock_at_ms: Option<i64>,
    /// Lock kind preserved across escrow detach/return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock_kind: Option<LockKind>,
    /// Lock platform scope preserved across escrow detach/return (`Both`
    /// legacy default is omitted on serialize to preserve snapshot bytes).
    #[serde(default, skip_serializing_if = "LockScope::is_both")]
    pub lock_scope: LockScope,
    /// Locker assignment preserved across escrow detach/return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locker_id: Option<String>,
    /// Credit collateral marker preserved across detach/return.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collateral_id: Option<String>,
    /// Original acquisition timestamp preserved across escrow/returns.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acquired_at_ms: Option<i64>,
}

/// All inventory primitives stored in the world snapshot.
#[derive(Serialize, Deserialize)]
pub struct InventoryState {
    /// Next instance serial.
    #[serde(default = "one")]
    pub next_instance_serial: u64,
    /// Next stack serial.
    #[serde(default = "one")]
    pub next_stack_serial: u64,
    /// Unique instances keyed by id.
    #[serde(default)]
    pub instances: BTreeMap<String, ItemInstance>,
    /// Stackable stacks keyed by id.
    #[serde(default)]
    pub stacks: BTreeMap<String, ItemStack>,
    /// Transient derived index (rebuilt lazily after load/clone).
    #[serde(skip, default)]
    pub(crate) owner_index: Option<OwnerIndex>,
    /// Transient flag hiding `owner_index` from bot decision helpers and
    /// order-sensitive legacy fallback paths until the next explicit
    /// `ensure_owner_index()` call (normally the next tick boundary). A
    /// transactional trial commit rebuilds the index for read/accounting
    /// helpers while these consumers observe the clone-default absence; never
    /// persisted.
    #[serde(skip, default)]
    pub(crate) owner_index_hidden: bool,
}

const fn one() -> u64 {
    1
}

impl Default for InventoryState {
    fn default() -> Self {
        Self {
            next_instance_serial: 1,
            next_stack_serial: 1,
            instances: BTreeMap::new(),
            stacks: BTreeMap::new(),
            owner_index: None,
            owner_index_hidden: false,
        }
    }
}

impl Clone for InventoryState {
    fn clone(&self) -> Self {
        Self {
            next_instance_serial: self.next_instance_serial,
            next_stack_serial: self.next_stack_serial,
            instances: self.instances.clone(),
            stacks: self.stacks.clone(),
            owner_index: None,
            owner_index_hidden: false,
        }
    }
}

impl PartialEq for InventoryState {
    fn eq(&self, other: &Self) -> bool {
        self.next_instance_serial == other.next_instance_serial
            && self.next_stack_serial == other.next_stack_serial
            && self.instances == other.instances
            && self.stacks == other.stacks
    }
}

impl Eq for InventoryState {}

#[allow(clippy::missing_fields_in_debug)]
impl std::fmt::Debug for InventoryState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InventoryState")
            .field("next_instance_serial", &self.next_instance_serial)
            .field("next_stack_serial", &self.next_stack_serial)
            .field("instances", &self.instances)
            .field("stacks", &self.stacks)
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_instance() -> ItemInstance {
        ItemInstance {
            id: "inst_00000001".to_string(),
            sku: "skin-test_fn_normal".to_string(),
            owner_id: "p_0001".to_string(),
            float_micro: 123_456,
            wear: Some("fn".to_string()),
            edition: Some("normal".to_string()),
            pattern_seed: Some(7),
            acquired_at_ms: 1_000,
            unlock_at_ms: Some(2_000),
            lock_kind: Some(LockKind::Purchase),
            lock_scope: LockScope::NonMarket,
            cost_basis_cents: 500,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            escrow_order_id: None,
            collateral_id: None,
            pattern_label: Some("blue".to_string()),
            pattern_tier: Some("blue".to_string()),
            stickers: vec![AppliedSticker {
                slot: 0,
                sticker_sku: "sticker-test".to_string(),
                applied_at_ms: 1_100,
                cost_basis_cents: 50,
            }],
            locker_id: Some("locker_main".to_string()),
            provenance: InstanceProvenance::default(),
            promo_purchase: true,
        }
    }

    fn sample_stack() -> ItemStack {
        ItemStack {
            id: "stk_00000001".to_string(),
            owner_id: "p_0001".to_string(),
            sku: "sticker-test".to_string(),
            qty: 3,
            cost_basis_total_cents: 150,
            acquired_at_ms: 1_000,
            unlock_at_ms: None,
            lock_kind: None,
            lock_scope: LockScope::Both,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            locker_id: None,
            collateral_id: None,
            promo_purchase: false,
        }
    }

    #[test]
    fn inventory_state_serde_roundtrip_preserves_fields_and_skips_index() {
        let mut state = InventoryState::default();
        state
            .instances
            .insert("inst_00000001".to_string(), sample_instance());
        state
            .stacks
            .insert("stk_00000001".to_string(), sample_stack());
        state.owner_index = Some(OwnerIndex::default());
        state.owner_index_hidden = true;
        let debug = format!("{state:?}");
        assert!(!debug.contains("owner_index"));
        assert!(!debug.contains("owner_index_hidden"));

        let value = serde_json::to_value(&state).expect("serialize inventory");
        assert_eq!(value["next_instance_serial"], 1);
        assert_eq!(value["next_stack_serial"], 1);
        assert_eq!(
            value["instances"]["inst_00000001"]["sku"],
            "skin-test_fn_normal"
        );
        assert_eq!(
            value["instances"]["inst_00000001"]["stickers"][0]["slot"],
            0
        );
        assert_eq!(value["stacks"]["stk_00000001"]["qty"], 3);
        assert_eq!(
            value["instances"]["inst_00000001"]["lock_scope"],
            "non_market"
        );
        assert!(value["stacks"]["stk_00000001"].get("lock_scope").is_none());
        assert!(value.get("owner_index").is_none());
        assert!(value.get("owner_index_hidden").is_none());

        let cloned = state.clone();
        assert!(cloned.owner_index.is_none());
        assert!(!cloned.owner_index_hidden);
        assert_eq!(
            state, cloned,
            "PartialEq must ignore transient owner-index visibility"
        );
        let decoded: InventoryState = serde_json::from_value(value).expect("deserialize inventory");
        assert_eq!(decoded, state);
        assert!(decoded.owner_index.is_none());
        assert!(!decoded.owner_index_hidden);
    }
}
