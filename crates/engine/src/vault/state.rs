//! Serializable VAULT730 state: retail/trade-desk/house accounts, per-SKU
//! intake state, promos, meta popularity and per-profile rolling quotas.

use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

/// Inventory owner / tape actor id of the Retail Book (storefront).
pub const HOUSE_RETAIL_ACTOR: &str = "vault_retail";
/// Inventory owner / tape actor id of the Exchange Trade Desk Book.
pub const HOUSE_TRADE_DESK_ACTOR: &str = "vault_trade_desk";
/// Accounting actor id of the House Treasury.
pub const HOUSE_TREASURY_ACTOR: &str = "vault_treasury";

/// Dynamic intake state for one SKU or an aggregated category.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntakeState {
    /// Buying normally at the full quote.
    Open,
    /// Buying with a stepped-down quote / reduced quota.
    Limited,
    /// Not buying at any price (`vault_intake_full`).
    Full,
    /// Buying again with a reduced quota after leaving `FULL`.
    Reopening,
}

impl IntakeState {
    /// Canonical lowercase key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Limited => "limited",
            Self::Full => "full",
            Self::Reopening => "reopening",
        }
    }

    /// Whether buybacks are accepted in this state.
    #[must_use]
    pub const fn accepts_buyback(self) -> bool {
        !matches!(self, Self::Full)
    }
}

/// One recent retail sale sample used for sales velocity / days of supply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SaleSample {
    /// Game-time timestamp.
    pub at_ms: i64,
    /// Units sold.
    pub qty: u64,
}

/// One point in a SKU's bounded Vault price history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultPricePoint {
    /// Game-time timestamp.
    pub at_ms: i64,
    /// Retail sale price in cents (may include active promo).
    pub sale_cents: i64,
    /// Buyback quote in cents (`None` when suspended).
    pub buyback_cents: Option<i64>,
    /// Market Fair Value Mark in cents at the snapshot.
    pub fvm_cents: i64,
    /// Active promo id, when applicable.
    #[serde(default)]
    pub promo_id: Option<String>,
}

/// Per-SKU VAULT730 intake, demand and history state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkuVaultState {
    /// Smoothed target stock `S*` in micro-units (1 unit = 1 000 000).
    #[serde(default = "default_target_micro")]
    pub target_units_micro: i64,
    /// Deterministic demand score in bps (10 000 = neutral 1.0x).
    #[serde(default = "default_bps")]
    pub demand_bps: i64,
    /// Current intake state.
    #[serde(default = "default_open")]
    pub intake_state: IntakeState,
    /// Game time of the last intake state transition.
    #[serde(default)]
    pub state_since_ms: i64,
    /// Recent retail sales used for velocity/days of supply.
    #[serde(default)]
    pub recent_sales: Vec<SaleSample>,
    /// Last buyback quote snapshot in cents.
    #[serde(default)]
    pub last_buyback_cents: Option<i64>,
    /// Last retail sale price snapshot in cents.
    #[serde(default)]
    pub last_sale_cents: Option<i64>,
    /// Game time of the last promo created for this SKU.
    #[serde(default)]
    pub last_promo_at_ms: Option<i64>,
    /// Decaying sell-pressure in bps added by Vault buybacks.
    #[serde(default)]
    pub buyback_pressure_bps: i64,
    /// Bounded price history (oldest first).
    #[serde(default)]
    pub price_history: Vec<VaultPricePoint>,
    /// Sold virtual unique offer slots (sparse; only touched SKUs in
    /// large-catalog virtual mode).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub virtual_sold_slots: Vec<u32>,
    /// Cumulative virtual stackable units sold in virtual mode (sparse;
    /// preserved across `PriceBook` tier rotations so shrunken/regrown tiers
    /// never reissue sold stock). `None` on old snapshots is derived once
    /// during hydration from the persisted stock override/baseline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub virtual_sold_units: Option<u64>,
}

const fn default_target_micro() -> i64 {
    6_000_000
}
const fn default_bps() -> i64 {
    10_000
}
const fn default_open() -> IntakeState {
    IntakeState::Open
}

impl Default for SkuVaultState {
    fn default() -> Self {
        Self {
            target_units_micro: default_target_micro(),
            demand_bps: default_bps(),
            intake_state: default_open(),
            state_since_ms: 0,
            recent_sales: Vec::new(),
            last_buyback_cents: None,
            last_sale_cents: None,
            last_promo_at_ms: None,
            buyback_pressure_bps: 0,
            price_history: Vec::new(),
            virtual_sold_slots: Vec::new(),
            virtual_sold_units: None,
        }
    }
}

/// One active or historical promotion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Promo {
    /// Stable promo id (`promo_00000001`).
    pub id: String,
    /// Kind: `clearance`, `scheduled`, or a hero campaign template kind.
    pub kind: String,
    /// Target SKU.
    pub sku: String,
    /// Discount relative to the Steam reference price in bps.
    pub discount_bps: u64,
    /// Maximum units sold under this promo.
    pub qty_limit: u64,
    /// Units already sold under this promo.
    #[serde(default)]
    pub qty_sold: u64,
    /// Start game time (ms).
    pub start_at_ms: i64,
    /// End game time (ms).
    pub end_at_ms: i64,
    /// Creation game time (ms).
    #[serde(default)]
    pub created_at_ms: i64,
    /// Owning hero campaign id when this promo belongs to a campaign.
    #[serde(default)]
    pub campaign_id: Option<String>,
    /// Owning hero campaign kind (e.g. `sticker_boom`).
    #[serde(default)]
    pub campaign_kind: Option<String>,
}

impl Promo {
    /// Units still available under the promo.
    #[must_use]
    pub fn remaining(&self) -> u64 {
        self.qty_limit.saturating_sub(self.qty_sold)
    }

    /// Whether the promo is active at game time `now_ms`.
    #[must_use]
    pub fn is_active(&self, now_ms: i64) -> bool {
        now_ms >= self.start_at_ms && now_ms < self.end_at_ms && self.remaining() > 0
    }
}

/// Persisted post-promo buy-price cooling state for one SKU. After a promo
/// ends or is exhausted, bot buy caps ramp linearly from the promo sale price
/// back to normal over `promos.promo_overhang_ms`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoOverhang {
    /// Promo id that established this cooling window.
    #[serde(default)]
    pub promo_id: String,
    /// Game time when cooling starts (promo end, or early exhaustion time).
    #[serde(default)]
    pub end_at_ms: i64,
    /// Discount in bps of the establishing promo (vs Steam reference).
    #[serde(default)]
    pub discount_bps: u64,
}

/// One hero promotion campaign backed by real per-SKU promo records.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoCampaign {
    /// Stable campaign id (`camp_00000001`).
    #[serde(default)]
    pub id: String,
    /// Content template id.
    #[serde(default)]
    pub template_id: String,
    /// Campaign kind (`sticker_boom`, `flash_sale`, …).
    #[serde(default)]
    pub kind: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// Display subtitle.
    #[serde(default)]
    pub subtitle: String,
    /// Eyebrow label.
    #[serde(default)]
    pub eyebrow: String,
    /// Badge text.
    #[serde(default)]
    pub badge: String,
    /// CTA label.
    #[serde(default)]
    pub cta_label: String,
    /// Theme token.
    #[serde(default)]
    pub theme: String,
    /// Accent hex color.
    #[serde(default)]
    pub accent: String,
    /// CSS gradient token.
    #[serde(default)]
    pub gradient: String,
    /// Banner artwork meta token.
    #[serde(default)]
    pub banner_art: String,
    /// Category filter.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Collection filter.
    #[serde(default)]
    pub collections: Vec<String>,
    /// Resolved collection for collection spotlight campaigns.
    #[serde(default)]
    pub collection: Option<String>,
    /// Minimum price filter in cents.
    #[serde(default)]
    pub min_price_cents: Option<i64>,
    /// Maximum price filter in cents (e.g. under $5).
    #[serde(default)]
    pub max_price_cents: Option<i64>,
    /// Default CTA sort key.
    #[serde(default)]
    pub sort: String,
    /// Minimum campaign discount in bps.
    #[serde(default)]
    pub discount_min_bps: u64,
    /// Maximum campaign discount in bps.
    #[serde(default)]
    pub discount_max_bps: u64,
    /// Start game time (ms).
    #[serde(default)]
    pub starts_at_ms: i64,
    /// End game time (ms).
    #[serde(default)]
    pub ends_at_ms: i64,
    /// Creation game time (ms).
    #[serde(default)]
    pub created_at_ms: i64,
    /// Featured SKU ids backed by real promo records.
    #[serde(default)]
    pub featured_skus: Vec<String>,
    /// Boom kinds tied to this campaign.
    #[serde(default)]
    pub boom_kinds: Vec<String>,
    /// Optional early exhaustion/termination time.
    #[serde(default)]
    pub ended_early_ms: Option<i64>,
}

impl PromoCampaign {
    /// Whether the campaign window is active at `now_ms`.
    #[must_use]
    pub fn window_active(&self, now_ms: i64) -> bool {
        self.ended_early_ms.is_none() && now_ms >= self.starts_at_ms && now_ms < self.ends_at_ms
    }
    /// Whether the campaign is scheduled in the future.
    #[must_use]
    pub fn upcoming(&self, now_ms: i64) -> bool {
        self.ended_early_ms.is_none() && now_ms < self.starts_at_ms
    }
}

/// House Treasury accounting state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TreasuryAccount {
    /// Liquidity reserve available for buybacks (cents).
    #[serde(default = "default_reserve")]
    pub reserve_cents: i64,
    /// Target reserve configured at world initialization (cents).
    #[serde(default = "default_reserve")]
    pub target_cents: i64,
    /// Minimum operating reserve (cents).
    #[serde(default = "default_min_reserve")]
    pub min_operating_cents: i64,
    /// Cumulative retail sales gross (cents).
    #[serde(default)]
    pub sales_cents: i64,
    /// Cumulative buyback spend (cents).
    #[serde(default)]
    pub buybacks_cents: i64,
    /// Cumulative platform fees/sinks routed to the house (cents).
    #[serde(default)]
    pub fees_cents: i64,
    /// Cumulative external recapitalization inflows (cents).
    #[serde(default)]
    pub external_inflows_cents: i64,
    /// Realized house P&L spread (sales − buybacks + fees, cents).
    #[serde(default)]
    pub realized_pnl_cents: i64,
    /// Game time of the last recapitalization check.
    #[serde(default)]
    pub last_recap_at_ms: i64,
}

const fn default_reserve() -> i64 {
    20_000_000
}
const fn default_min_reserve() -> i64 {
    4_000_000
}

impl Default for TreasuryAccount {
    fn default() -> Self {
        Self {
            reserve_cents: default_reserve(),
            target_cents: default_reserve(),
            min_operating_cents: default_min_reserve(),
            sales_cents: 0,
            buybacks_cents: 0,
            fees_cents: 0,
            external_inflows_cents: 0,
            realized_pnl_cents: 0,
            last_recap_at_ms: 0,
        }
    }
}

/// A house book (Retail Book or Trade Desk Book) account summary.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct BookAccount {
    /// Sub-wallet cash for this book (cents).
    #[serde(default)]
    pub cash_cents: i64,
    /// Gross revenue booked by this book (cents).
    #[serde(default)]
    pub revenue_cents: i64,
    /// Acquisition cost basis of units bought by this book (cents).
    #[serde(default)]
    pub cost_cents: i64,
    /// Realized P&L of this book (cents).
    #[serde(default)]
    pub pnl_cents: i64,
    /// Units sold by this book.
    #[serde(default)]
    pub units_sold: u64,
    /// Units bought/traded in by this book.
    #[serde(default)]
    pub units_bought: u64,
}

/// All three house books (design §7.6).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HouseState {
    /// Shared Treasury reserve/P&L.
    #[serde(default)]
    pub treasury: TreasuryAccount,
    /// Retail Book (storefront) working account.
    #[serde(default)]
    pub retail: BookAccount,
    /// Trade Desk Book (Exchange partner) working account.
    #[serde(default)]
    pub trade_desk: BookAccount,
}

/// Live meta popularity state (mean-reverting around neutral 10 000 bps).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetaState {
    /// Category popularity in bps (neutral 10 000).
    #[serde(default)]
    pub category_bps: BTreeMap<String, i64>,
    /// Collection popularity in bps.
    #[serde(default)]
    pub collection_bps: BTreeMap<String, i64>,
    /// Base skin family popularity in bps keyed by base item id.
    #[serde(default)]
    pub family_bps: BTreeMap<String, i64>,
    /// Weapon family popularity in bps keyed by lowercase weapon name.
    #[serde(default)]
    pub weapon_bps: BTreeMap<String, i64>,
    /// Last tick index processed for meta updates.
    #[serde(default)]
    pub last_tick_index: i64,
    /// Catalog SKU count covered by `ensure_vault_meta_initialized`.
    #[serde(default)]
    pub seeded_catalog_skus: usize,
    /// Catalog base count covered by `ensure_vault_meta_initialized`.
    #[serde(default)]
    pub seeded_catalog_bases: usize,
}

impl Default for MetaState {
    fn default() -> Self {
        Self {
            category_bps: BTreeMap::new(),
            collection_bps: BTreeMap::new(),
            family_bps: BTreeMap::new(),
            weapon_bps: BTreeMap::new(),
            last_tick_index: -1,
            seeded_catalog_skus: 0,
            seeded_catalog_bases: 0,
        }
    }
}

/// One usage entry in a profile's rolling intake quota.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotaUsage {
    /// Game time of the buyback.
    pub at_ms: i64,
    /// SKU bought back.
    pub sku: String,
    /// Units bought back.
    pub units: u64,
    /// Buyback value paid in cents (used as FVM quota approximation).
    pub value_cents: i64,
}

/// Complete VAULT730 subsystem state stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultState {
    /// House books (Retail, Trade Desk, Treasury).
    #[serde(default)]
    pub house: HouseState,
    /// Per-SKU intake/demand/history state.
    #[serde(default)]
    pub skus: BTreeMap<String, SkuVaultState>,
    /// Current retail stock units per SKU (mirrors owned house inventory).
    #[serde(default)]
    pub stock_units: BTreeMap<String, u64>,
    /// Aggregated category intake states.
    #[serde(default)]
    pub category_states: BTreeMap<String, IntakeState>,
    /// Promos (active plus bounded recent history).
    #[serde(default)]
    pub promos: Vec<Promo>,
    /// Hero promotion campaigns (active + upcoming + bounded recent history).
    #[serde(default)]
    pub promo_campaigns: Vec<PromoCampaign>,
    /// Per-SKU post-promo cooling windows (bounded by SKU count, pruned once
    /// the cooling window elapses).
    #[serde(default)]
    pub promo_overhangs: BTreeMap<String, PromoOverhang>,
    /// Next promo serial.
    #[serde(default = "one")]
    pub next_promo_serial: u64,
    /// Next hero campaign serial.
    #[serde(default = "one")]
    pub next_campaign_serial: u64,
    /// Live meta popularity map.
    #[serde(default)]
    pub meta: MetaState,
    /// Rolling per-profile intake quota entries.
    #[serde(default)]
    pub quotas: BTreeMap<String, Vec<QuotaUsage>>,
    /// Last processed vault tick index (idempotency guard).
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    /// Next container open serial (deterministic RNG salt).
    #[serde(default = "one")]
    pub next_open_serial: u64,
    /// Next trade-up serial (deterministic RNG salt).
    #[serde(default = "one")]
    pub next_tradeup_serial: u64,
    /// Next sticker craft serial.
    #[serde(default = "one")]
    pub next_craft_serial: u64,
    /// Whether deterministic initial stock has been seeded.
    #[serde(default)]
    pub seeded: bool,
    /// Round-robin cursor (last examined instance id) for the bounded
    /// provenance activation tick scan.
    #[serde(default)]
    pub provenance_scan_after: Option<String>,
    /// Bounded FIFO of newly minted provenance-candidate instance ids pending
    /// an activation check on the next vault tick.
    #[serde(default)]
    pub provenance_pending: VecDeque<String>,
    /// Next event/promo counter for deterministic scheduling.
    #[serde(default = "one")]
    pub next_event_serial: u64,
}

const fn one() -> u64 {
    1
}

impl Default for VaultState {
    fn default() -> Self {
        Self {
            house: HouseState::default(),
            skus: BTreeMap::new(),
            stock_units: BTreeMap::new(),
            category_states: BTreeMap::new(),
            promos: Vec::new(),
            promo_campaigns: Vec::new(),
            promo_overhangs: BTreeMap::new(),
            next_promo_serial: 1,
            next_campaign_serial: 1,
            meta: MetaState::default(),
            quotas: BTreeMap::new(),
            last_tick_index: None,
            next_open_serial: 1,
            next_tradeup_serial: 1,
            next_craft_serial: 1,
            seeded: false,
            provenance_scan_after: None,
            provenance_pending: VecDeque::new(),
            next_event_serial: 1,
        }
    }
}

/// One changed checkout line reported in a structured checkout conflict.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckoutChange {
    /// Zero-based request line index.
    pub index: usize,
    /// SKU id of the line.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Unique instance id when the line references an instance.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Unit price the client saw/expected, when supplied.
    #[serde(default)]
    pub expected_unit_price_cents: Option<i64>,
    /// Current unit price in cents.
    pub current_unit_price_cents: i64,
    /// Current available stock for the line.
    pub available: u64,
    /// Reason code (`price_changed`, `stock_changed`, `promo_changed`,
    /// `out_of_stock`, `instance_unavailable`, `invalid_line`, `total_changed`).
    pub reason: String,
    /// Human-readable English message.
    pub message: String,
}
