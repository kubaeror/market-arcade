//! Container preview: drop odds, key availability and EV using current FVM.

use domain::content::config::CraftingConfig;
use serde::{Deserialize, Serialize};

use super::{
    ContainerOpenRequest, collateral_blocked, resolve_container, resolve_qty, reward_lock_until_ms,
    stack_qty,
};
use crate::catalog_index::CatalogIndex;
use crate::error::WorldError;
use crate::games::expected_pattern_premium_bps_exact;
use crate::valuation::mul_div_sat;
use crate::vault::floats::resolve_float_bounds;
use crate::vault::unique::{float_premium_bps, sku_is_floatless_unique};

/// One drop-table row shown in the odds preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerOddsEntry {
    /// Target SKU id.
    pub target_sku: String,
    /// Target base item id.
    pub base_id: String,
    /// Human-readable target display name resolved from the catalog.
    #[serde(default)]
    pub target_name: String,
    /// Catalog image filename for the target.
    #[serde(default)]
    pub target_image: String,
    /// Target rarity id.
    pub rarity: String,
    /// Outcome group (`rare_special` or rarity id).
    pub group: String,
    /// Probability in bps.
    pub probability_bps: i64,
    /// Whether this is a rare knife/glove outcome.
    pub is_rare_special: bool,
    /// `StatTrak` upgrade chance in bps.
    pub stat_trak_chance_bps: i64,
    /// `StatTrak` SKU when upgraded.
    pub stat_trak_sku: Option<String>,
    /// Expected value in cents of the normal outcome including resolved wear
    /// variant and the conservative float/pattern premium budget for uniques
    /// (plain prepared SKU FVM for stackables).
    pub estimated_value_cents: i64,
    /// Expected value in cents of the `StatTrak` outcome including resolved
    /// wear variant and conservative unique premium budget when applicable.
    pub estimated_stat_trak_value_cents: Option<i64>,
}

/// Container opening preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerPreview {
    /// Container id / base id.
    pub container_id: String,
    /// Container SKU.
    pub sku: String,
    /// Container display name.
    pub name: String,
    /// Container kind.
    pub kind: String,
    /// Whether a key is required.
    pub requires_key: bool,
    /// Matching key SKU when required.
    pub key_sku: Option<String>,
    /// Matching key name when required.
    pub key_name: Option<String>,
    /// Owned containers.
    pub container_qty: u64,
    /// Owned matching keys.
    pub key_qty: u64,
    /// Maximum openable right now (bounded by bulk cap).
    pub max_opens: u64,
    /// Maximum openable ignoring bulk cap.
    pub possible_opens: u64,
    /// Effective requested quantity (`0` when none supplied).
    pub requested_qty: u64,
    /// Whether the requested/all-possible opening is currently valid.
    pub can_open: bool,
    /// Reason code when `can_open` is false.
    pub reason: Option<String>,
    /// Maximum bulk opens per request.
    pub max_bulk_open: u64,
    /// Estimated value of one opening in cents.
    pub ev_per_open_cents: i64,
    /// Estimated total value for `requested_qty` openings in cents.
    pub ev_total_cents: i64,
    /// Drop odds with current FVM estimates.
    pub odds: Vec<ContainerOddsEntry>,
    /// Reward lock applied to outcomes in milliseconds.
    pub lock_ms: i64,
    /// Platform scope of the reward lock (`market` blocks Market only).
    #[serde(default)]
    pub lock_scope: domain::enums::LockScope,
    /// BIG PULL threshold in cents.
    pub big_pull_threshold_cents: i64,
}

/// Inclusive wear regions matching [`wear_from_float`].
const WEAR_REGIONS: [(&str, i64, i64); 5] = [
    ("fn", 0, 69_999),
    ("mw", 70_000, 149_999),
    ("ft", 150_000, 379_999),
    ("ww", 380_000, 449_999),
    ("bs", 450_000, 1_000_000),
];

/// Non-negative rational used for exact weighted container EV bounds.
#[derive(Clone, Copy)]
struct Frac {
    num: i128,
    den: i128,
}

impl Frac {
    const ZERO: Self = Self { num: 0, den: 1 };
    const ONE: Self = Self { num: 1, den: 1 };

    fn new(num: i128, den: i128) -> Self {
        if den == 0 || num == 0 {
            return Self::ZERO;
        }
        let divisor = gcd_i128(num.abs(), den.abs()).max(1);
        Self {
            num: num / divisor,
            den: den / divisor,
        }
    }

    fn add(self, other: Self) -> Self {
        if other.num == 0 {
            return self;
        }
        if self.num == 0 {
            return other;
        }
        let common = gcd_i128(self.den, other.den).max(1);
        let left_scale = other.den / common;
        let right_scale = self.den / common;
        let Some(num) = self
            .num
            .checked_mul(left_scale)
            .and_then(|value| value.checked_add(other.num.checked_mul(right_scale)?))
        else {
            return Self::new(i128::MAX, 1);
        };
        let Some(den) = self.den.checked_mul(left_scale) else {
            return Self::new(i128::MAX, 1);
        };
        Self::new(num, den)
    }

    fn ceil_i64(self) -> i64 {
        if self.num <= 0 || self.den <= 0 {
            return 0;
        }
        let rounded = self
            .num
            .saturating_add(self.den.saturating_sub(1))
            .checked_div(self.den)
            .unwrap_or(i128::MAX)
            .max(0);
        i64::try_from(rounded).unwrap_or(i64::MAX)
    }
}

fn gcd_i128(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        let remainder = a % b;
        a = b;
        b = remainder;
    }
    a.abs()
}

/// Probability mass of inclusive float region `[region_lo, region_hi]` under
/// the deterministic container-open draw distribution.
fn draw_region_probability(
    lo: i64,
    hi: i64,
    authored_range: bool,
    region_lo: i64,
    region_hi: i64,
) -> Frac {
    let overlap_lo = region_lo.max(lo);
    let overlap_hi = region_hi.min(hi);
    if overlap_lo > overlap_hi {
        return Frac::ZERO;
    }
    if !authored_range || hi <= lo {
        return Frac::ONE;
    }
    let span = hi.saturating_sub(lo);
    let mut probability = Frac::ZERO;
    for (weight, denominator) in [
        (9_450_i64, None),
        (450_i64, Some(100_i64)),
        (80_i64, Some(1_000_i64)),
        (15_i64, Some(10_000_i64)),
        (5_i64, Some(100_000_i64)),
    ] {
        let band_lo = lo;
        let band_hi = denominator.map_or(hi, |divisor| {
            lo.saturating_add(span / divisor.max(1)).clamp(lo, hi)
        });
        let band_count = band_hi.saturating_sub(band_lo).saturating_add(1).max(1);
        let overlap_count = overlap_hi
            .min(band_hi)
            .saturating_sub(overlap_lo.max(band_lo))
            .saturating_add(1)
            .max(0);
        if overlap_count == 0 {
            continue;
        }
        probability = probability.add(Frac::new(
            i128::from(weight) * i128::from(overlap_count),
            i128::from(10_000) * i128::from(band_count),
        ));
    }
    probability
}

/// One precomputed container drop-row target EV model. Static probability,
/// variant resolution and premium coefficients depend only on catalog
/// metadata and crafting rules, so they are built once per target and reused
/// across ticks; only resolved target prices vary per evaluation.
#[derive(Clone)]
enum ContainerRowModel {
    Direct {
        sku: String,
    },
    Weighted {
        terms: Vec<ContainerEvTerm>,
        common: Option<CommonWeights>,
    },
}

#[derive(Clone)]
struct ContainerEvTerm {
    sku: String,
    value_num: i128,
    value_den: i128,
    prob_num: i128,
    prob_den: i128,
}

#[derive(Clone)]
struct CommonWeights {
    weights: Vec<i128>,
    den: i128,
}

/// Per-target row EV models for one `(catalog, CraftingConfig)` epoch.
///
/// Bounded by the catalog's container drop-target SKU count: entries are only
/// inserted for drop targets actually evaluated, and the map is cleared when
/// the catalog identity/crafting config changes or on `World` clone (transient,
/// snapshot-excluded cache).
type ContainerRowModelMap = crate::util::FastHashMap<String, [Option<ContainerRowModel>; 2]>;

/// Snapshot-excluded cache of static container row EV models keyed by catalog
/// identity and crafting config, populated lazily per container floor. The
/// per-epoch model map is bounded by the catalog drop-target SKU set and reset
/// on `World` clone.
#[derive(Default)]
pub(crate) struct ContainerEvModelCache {
    key: Option<(usize, CraftingConfig)>,
    models: ContainerRowModelMap,
}

fn checked_common_weights(terms: &[ContainerEvTerm]) -> Option<CommonWeights> {
    let mut den = 1_i128;
    for term in terms {
        if term.prob_den <= 0 || term.prob_num <= 0 {
            return None;
        }
        let common = gcd_i128(den, term.prob_den).max(1);
        den = (den / common).checked_mul(term.prob_den)?;
    }
    let weights = terms
        .iter()
        .map(|term| term.prob_num.checked_mul(den / term.prob_den))
        .collect::<Option<Vec<_>>>()?;
    Some(CommonWeights { weights, den })
}

fn build_container_row_model(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    target_sku: &str,
    is_stat_trak: bool,
) -> ContainerRowModel {
    let Some(meta) = catalog.sku(target_sku) else {
        return ContainerRowModel::Direct {
            sku: target_sku.to_string(),
        };
    };
    if meta.stackable || sku_is_floatless_unique(meta) {
        return ContainerRowModel::Direct {
            sku: target_sku.to_string(),
        };
    }
    let edition = meta.edition.clone().unwrap_or_else(|| {
        if is_stat_trak {
            "stattrak".to_string()
        } else {
            "normal".to_string()
        }
    });
    let (lo, hi) = resolve_float_bounds(meta.min_float_micro, meta.max_float_micro, None);
    let authored_range = meta.min_float_micro.is_some() || meta.max_float_micro.is_some();
    let total_cap_bps = i64::try_from(crafting.unique_pricing.total_premium_cap_bps)
        .unwrap_or(8_000)
        .max(0);
    let pattern_expectation = expected_pattern_premium_bps_exact(catalog, crafting, target_sku)
        .map_or_else(
            |_| {
                Frac::new(
                    i128::from(
                        i64::try_from(crafting.unique_pricing.pattern_premium_max_bps)
                            .unwrap_or(2_000),
                    ),
                    1,
                )
            },
            |(num, den)| Frac::new(num, den),
        );
    let mut terms = Vec::with_capacity(WEAR_REGIONS.len());
    for (wear, region_lo, region_hi) in WEAR_REGIONS {
        let probability = draw_region_probability(lo, hi, authored_range, region_lo, region_hi);
        if probability.num == 0 {
            continue;
        }
        let sku = if meta.wear.as_deref() == Some(wear) {
            target_sku.to_string()
        } else {
            catalog
                .variant_sku(&meta.base_id, wear, &edition)
                .map_or_else(|| target_sku.to_string(), str::to_string)
        };
        // Conservative low-float budget: use the highest float premium in
        // this resolved wear region (lower bound) plus the exact expected
        // pattern premium. Both are capped by the shared attribute cap.
        let max_float_bps = float_premium_bps(region_lo.max(lo), crafting).max(0);
        let mut premium = Frac::new(i128::from(max_float_bps), 1).add(pattern_expectation);
        let cap = i128::from(total_cap_bps);
        if premium.num > cap.saturating_mul(premium.den) {
            premium = Frac::new(cap, 1);
        }
        let value_num = i128::from(10_000)
            .saturating_mul(premium.den)
            .saturating_add(premium.num);
        let value_den = i128::from(10_000).saturating_mul(premium.den);
        terms.push(ContainerEvTerm {
            sku,
            value_num,
            value_den,
            prob_num: probability.num,
            prob_den: probability.den,
        });
    }
    let common = checked_common_weights(&terms);
    ContainerRowModel::Weighted { terms, common }
}

fn eval_container_row_model(
    model: &ContainerRowModel,
    price_of: &mut impl FnMut(&str) -> i64,
) -> i64 {
    match model {
        ContainerRowModel::Direct { sku } => price_of(sku).max(1),
        ContainerRowModel::Weighted { terms, common } => {
            let term_value = |term: &ContainerEvTerm, price_of: &mut dyn FnMut(&str) -> i64| {
                let base_price = i128::from(price_of(&term.sku).max(1));
                let value_num = base_price.saturating_mul(term.value_num);
                let rounded = value_num
                    .saturating_add(term.value_den.saturating_sub(1))
                    .checked_div(term.value_den)
                    .unwrap_or(i128::MAX)
                    .max(0);
                i64::try_from(rounded).unwrap_or(i64::MAX).max(1)
            };
            if let Some(common) = common {
                let mut total_num = 0_i128;
                let mut overflow = false;
                for (term, weight) in terms.iter().zip(&common.weights) {
                    let value = i128::from(term_value(term, price_of));
                    let Some(next) = weight
                        .checked_mul(value)
                        .and_then(|contribution| total_num.checked_add(contribution))
                    else {
                        overflow = true;
                        break;
                    };
                    total_num = next;
                }
                if !overflow {
                    let rounded = total_num
                        .saturating_add(common.den.saturating_sub(1))
                        .checked_div(common.den)
                        .unwrap_or(i128::MAX)
                        .max(0);
                    return i64::try_from(rounded).unwrap_or(i64::MAX).max(1);
                }
            }
            let mut total = Frac::ZERO;
            for term in terms {
                let value = term_value(term, price_of);
                let contribution_num = term
                    .prob_num
                    .checked_mul(i128::from(value))
                    .unwrap_or(i128::MAX);
                total = total.add(Frac::new(contribution_num, term.prob_den));
            }
            total.ceil_i64().max(1)
        }
    }
}

/// Expected outcome value in cents for one container row target using a
/// caller-supplied price basis, including expected unique open resolution
/// (wear variant switch + conservative float/pattern premium budget).
#[must_use]
pub fn container_row_expected_value_cents(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    target_sku: &str,
    is_stat_trak: bool,
    price_of: &mut impl FnMut(&str) -> i64,
) -> i64 {
    let model = build_container_row_model(catalog, crafting, target_sku, is_stat_trak);
    eval_container_row_model(&model, price_of)
}

/// Shared container opening EV per open in cents over a catalog index using a
/// caller-supplied price basis.
///
/// Filters the drop table to tradable rows exactly like preview/open and sums
/// [`container_drop_ev_cents`]. Unique rows include expected open resolution
/// and a conservative float/pattern premium budget so EV is not understated.
#[must_use]
pub fn container_ev_per_open_for_catalog(
    catalog: &CatalogIndex,
    crafting: &CraftingConfig,
    container: &crate::catalog_index::ContainerMeta,
    mut price_of: impl FnMut(&str) -> i64,
) -> i64 {
    let mut total = 0i64;
    for row in &container.drop_table {
        if !catalog.sku_is_tradable(&row.target_sku) {
            continue;
        }
        let normal = container_row_expected_value_cents(
            catalog,
            crafting,
            &row.target_sku,
            false,
            &mut price_of,
        )
        .max(1);
        let stattrak = row.stat_trak_sku.as_deref().map(|sku| {
            container_row_expected_value_cents(catalog, crafting, sku, true, &mut price_of).max(1)
        });
        total = total.saturating_add(container_drop_ev_cents(normal, stattrak, row));
    }
    total
}

/// Deterministic EV ceiling predicate:
/// `ev_cents <= acquisition_cents * (1 - house_edge)`.
#[must_use]
pub fn container_ev_within_ceiling(
    ev_cents: i64,
    acquisition_cents: i64,
    house_edge_bps: u64,
) -> bool {
    let edge = i64::try_from(house_edge_bps)
        .unwrap_or(10_000)
        .clamp(0, 10_000);
    let cap_bps = 10_000i64.saturating_sub(edge).max(0);
    i128::from(ev_cents.max(0)).saturating_mul(i128::from(10_000))
        <= i128::from(acquisition_cents.max(0)).saturating_mul(i128::from(cap_bps))
}

/// Minimum acquisition reference price in cents needed to satisfy the
/// container EV ceiling for `ev_cents` and `house_edge_bps`.
#[must_use]
pub fn container_open_required_acquisition_cents(ev_cents: i64, house_edge_bps: u64) -> i64 {
    let edge = i64::try_from(house_edge_bps)
        .unwrap_or(10_000)
        .clamp(0, 10_000);
    let cap_bps = 10_000i64.saturating_sub(edge).max(0);
    if cap_bps <= 0 {
        return i64::MAX;
    }
    let numerator = i128::from(ev_cents.max(0)).saturating_mul(i128::from(10_000));
    let denominator = i128::from(cap_bps).max(1);
    let required = numerator
        .saturating_add(denominator.saturating_sub(1))
        .checked_div(denominator)
        .unwrap_or(i128::MAX)
        .max(0);
    i64::try_from(required).unwrap_or(i64::MAX)
}

fn entry_estimated_value(
    world: &crate::world::World,
    row: &crate::catalog_index::DropRow,
) -> (i64, Option<i64>) {
    let mut price_of = |sku: &str| world.sku_fvm_cents(sku).max(1);
    let normal = world
        .container_row_model_value(&row.target_sku, false, &mut price_of)
        .max(1);
    let stattrak = row.stat_trak_sku.as_deref().map(|sku| {
        world
            .container_row_model_value(sku, true, &mut price_of)
            .max(1)
    });
    (normal, stattrak)
}

/// Shared single-row expected drop value in cents for a container drop row.
///
/// Applies the `StatTrak` upgrade chance (when a target SKU exists) and the
/// row probability using integer half-up scaling. Container preview and the
/// T42 fundamental anchor both call this helper so odds/EV stay one formula.
#[must_use]
fn container_drop_ev_cents(
    normal_value_cents: i64,
    stattrak_value_cents: Option<i64>,
    row: &crate::catalog_index::DropRow,
) -> i64 {
    let expected = match stattrak_value_cents {
        Some(st) if row.stat_trak_chance_bps > 0 => {
            let chance = row.stat_trak_chance_bps.clamp(0, 10_000);
            mul_div_sat(normal_value_cents, 10_000 - chance, 10_000)
                .saturating_add(mul_div_sat(st, chance, 10_000))
        }
        _ => normal_value_cents,
    };
    mul_div_sat(expected, row.probability_bps.clamp(0, 10_000), 10_000)
}

/// Shared container EV per open in cents using a caller-supplied price basis.
///
/// Filters the container drop table to tradable rows exactly like preview/open
/// and sums [`container_drop_ev_cents`]. Preview uses current FVM; the T42
/// fundamental anchor passes a non-recursive catalog seed/price basis.
#[must_use]
pub fn container_ev_per_open_with_price(
    world: &crate::world::World,
    container: &crate::catalog_index::ContainerMeta,
    mut price_of: impl FnMut(&str) -> i64,
) -> i64 {
    world.with_container_ev_models(|models| {
        let mut total = 0_i64;
        for row in &container.drop_table {
            if !world.catalog.sku_is_tradable(&row.target_sku) {
                continue;
            }
            let normal = world
                .container_row_model_value_in(models, &row.target_sku, false, &mut price_of)
                .max(1);
            let stattrak = row.stat_trak_sku.as_deref().map(|sku| {
                world
                    .container_row_model_value_in(models, sku, true, &mut price_of)
                    .max(1)
            });
            total = total.saturating_add(container_drop_ev_cents(normal, stattrak, row));
        }
        total
    })
}

impl crate::world::World {
    fn with_container_ev_models<R>(
        &self,
        compute: impl FnOnce(&mut ContainerRowModelMap) -> R,
    ) -> R {
        let catalog_ptr = std::sync::Arc::as_ptr(&self.catalog) as usize;
        let mut cache = self
            .transient_caches
            .container_ev_models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let same_key = cache
            .key
            .as_ref()
            .is_some_and(|(ptr, crafting)| *ptr == catalog_ptr && crafting == &self.rules.crafting);
        if !same_key {
            cache.models.clear();
            cache.key = Some((catalog_ptr, self.rules.crafting.clone()));
        }
        compute(&mut cache.models)
    }

    fn container_row_model_value_in(
        &self,
        models: &mut ContainerRowModelMap,
        target_sku: &str,
        is_stat_trak: bool,
        price_of: &mut impl FnMut(&str) -> i64,
    ) -> i64 {
        let slots = if let Some(slots) = models.get_mut(target_sku) {
            slots
        } else {
            models.insert(target_sku.to_string(), [None, None]);
            models.get_mut(target_sku).expect("model slot inserted")
        };
        let slot = &mut slots[usize::from(is_stat_trak)];
        if slot.is_none() {
            *slot = Some(build_container_row_model(
                &self.catalog,
                &self.rules.crafting,
                target_sku,
                is_stat_trak,
            ));
        }
        eval_container_row_model(slot.as_ref().expect("model initialized"), price_of)
    }

    fn container_row_model_value(
        &self,
        target_sku: &str,
        is_stat_trak: bool,
        price_of: &mut impl FnMut(&str) -> i64,
    ) -> i64 {
        self.with_container_ev_models(|models| {
            self.container_row_model_value_in(models, target_sku, is_stat_trak, price_of)
        })
    }

    /// Minimum Vault container sale price in cents required to keep the
    /// current opening EV within the configured house-edge ceiling. `None`
    /// for non-container SKUs. Results are memoized in the snapshot-excluded
    /// transient cache keyed by the complete FVM/reference epoch so repeated
    /// campaign/deals/quotes reads within one market state share the EV pass.
    #[allow(clippy::too_many_lines)]
    #[must_use]
    pub fn container_sale_floor_cents(&self, sku: &str) -> Option<i64> {
        if self.catalog.container_by_sku(sku).is_none()
            && self.catalog.container_by_id(sku).is_none()
        {
            return None;
        }
        self.cached_container_sale_floor_cents(sku, || {
            let container = self
                .catalog
                .container_by_sku(sku)
                .or_else(|| self.catalog.container_by_id(sku))?;
            // Container EV spans hundreds of drop-target variants (each wear
            // region resolves to another SKU). Evaluate untouched targets with
            // one shared pure baseline context instead of per-SKU locked
            // transient caches, whose epoch/entry churn dominates catch-up.
            self.with_container_floor_basis(|basis_by_sku| {
                let context = crate::valuation::dynamics::DerivedBaselineContext::for_world(self);
                let event_shocks = self.event_shock_bps_map();
                let mut price_of = |other: &str| {
                    if let Some(value) = basis_by_sku.get(other) {
                        return *value;
                    }
                    let value = if self.market.skus.contains_key(other) {
                        // Touched targets keep authoritative FVM/reference precedence.
                        let fvm = self.sku_fvm_cents(other).max(1);
                        match self.market_reference_price(other) {
                            Ok(reference) => fvm.max(reference.max(1)),
                            Err(_) => fvm,
                        }
                    } else if let Some(seed) = self.market.seeds.get(other) {
                        let pressure = self
                            .supply_ledger_pressure_bps(other)
                            .saturating_add(self.fundamental_pressure_bps(other));
                        let shock = event_shocks.get(other).copied().unwrap_or(0);
                        context
                            .untouched_fvm_cents(
                                other,
                                seed.seed_price_cents,
                                seed.liquidity_tier.as_str(),
                                self.market.supply_tiers.get(other).copied(),
                                pressure,
                                shock,
                            )
                            .max(1)
                    } else {
                        1
                    };
                    basis_by_sku.insert(other.to_string(), value);
                    value
                };
                let ev = container_ev_per_open_with_price(self, container, &mut price_of);
                let required_acquisition = container_open_required_acquisition_cents(
                    ev,
                    self.rules.crafting.containers.ev_house_edge_bps,
                );
                let key_reference = if container.requires_key {
                    container.key_sku.as_deref().map_or(0, |key| {
                        self.market_reference_price(key).unwrap_or(1).max(1)
                    })
                } else {
                    0
                };
                Some(required_acquisition.saturating_sub(key_reference).max(1))
            })
        })
    }

    /// Previews container odds, key availability and EV using current FVM.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ContainerNotOpenable`] for unknown containers.
    #[allow(clippy::too_many_lines)]
    pub fn preview_container_open(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
    ) -> Result<ContainerPreview, WorldError> {
        self.preview_container_open_inner(profile_id, request, true)
    }

    /// Same preview availability/EV fields as [`Self::preview_container_open`]
    /// without materializing the per-row odds list. Used by bot decision paths
    /// that only inspect EV/capacity, avoiding hundreds of string clones and
    /// duplicate FVM lookups for large containers.
    pub(crate) fn preview_container_open_ev(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
    ) -> Result<ContainerPreview, WorldError> {
        self.preview_container_open_inner(profile_id, request, false)
    }

    #[allow(clippy::too_many_lines)]
    fn preview_container_open_inner(
        &self,
        profile_id: &str,
        request: &ContainerOpenRequest,
        include_odds: bool,
    ) -> Result<ContainerPreview, WorldError> {
        let container = resolve_container(self, &request.sku)?;
        if !container
            .drop_table
            .iter()
            .any(|row| self.is_sku_tradable(&row.target_sku))
        {
            return Err(WorldError::ContainerNotOpenable(container.id.clone()));
        }
        let container_qty = stack_qty(self, profile_id, &container.sku);
        let key_qty = container
            .key_sku
            .as_deref()
            .map_or(0, |key| stack_qty(self, profile_id, key));
        let max_bulk = self.rules.crafting.containers.max_bulk_open.max(1);
        let possible_opens = if container.requires_key {
            container_qty.min(key_qty)
        } else {
            container_qty
        };
        let max_opens = possible_opens.min(max_bulk);
        let requested_probe = if request.all_possible.unwrap_or(false) {
            1
        } else {
            request.qty.unwrap_or(1)
        };
        let collateral_err = collateral_blocked(
            self,
            profile_id,
            &container.sku,
            container_qty,
            requested_probe,
        )
        .or_else(|| {
            container.key_sku.as_deref().and_then(|key_sku| {
                collateral_blocked(self, profile_id, key_sku, key_qty, requested_probe)
            })
        });
        let (requested_qty, _possible, can_open, reason) = if collateral_err.is_some() {
            (
                0,
                possible_opens,
                false,
                Some("collateral_locked".to_string()),
            )
        } else {
            match resolve_qty(
                request,
                container_qty,
                key_qty,
                container.requires_key,
                max_bulk,
                container.key_sku.as_deref(),
            ) {
                Ok((qty, possible, _, _)) => (qty, possible, true, None),
                Err(err) => (0, possible_opens, false, Some(err.code().to_string())),
            }
        };
        let mut odds = if include_odds {
            Vec::with_capacity(container.drop_table.len())
        } else {
            Vec::new()
        };
        let mut ev_per_open = 0i64;
        for row in &container.drop_table {
            if !self.is_sku_tradable(&row.target_sku) {
                continue;
            }
            let (normal, stattrak) = entry_estimated_value(self, row);
            ev_per_open =
                ev_per_open.saturating_add(container_drop_ev_cents(normal, stattrak, row));
            if !include_odds {
                continue;
            }
            let target_meta = self.catalog.sku(&row.target_sku);
            let target_base = self.catalog.base(&row.target_base_id);
            let target_name = target_meta
                .map(|meta| meta.display_name.clone())
                .filter(|name| !name.is_empty())
                .or_else(|| target_base.map(|base| base.name.clone()))
                .unwrap_or_else(|| row.target_sku.clone());
            let target_image = target_meta
                .map(|meta| meta.image.clone())
                .filter(|image| !image.is_empty())
                .unwrap_or_else(|| "placeholder-item.svg".to_string());
            odds.push(ContainerOddsEntry {
                target_sku: row.target_sku.clone(),
                base_id: row.target_base_id.clone(),
                target_name,
                target_image,
                rarity: row.rarity.clone(),
                group: row.group.clone(),
                probability_bps: row.probability_bps,
                is_rare_special: row.is_rare_special,
                stat_trak_chance_bps: row.stat_trak_chance_bps,
                stat_trak_sku: row.stat_trak_sku.clone(),
                estimated_value_cents: normal,
                estimated_stat_trak_value_cents: stattrak,
            });
        }
        Ok(ContainerPreview {
            container_id: container.id.clone(),
            sku: container.sku.clone(),
            name: container.name.clone(),
            kind: container.kind.clone(),
            requires_key: container.requires_key,
            key_sku: container.key_sku.clone(),
            key_name: container.key_name.clone(),
            container_qty,
            key_qty,
            max_opens,
            possible_opens,
            requested_qty,
            can_open,
            reason,
            max_bulk_open: max_bulk,
            ev_per_open_cents: ev_per_open,
            ev_total_cents: ev_per_open.saturating_mul(i64::try_from(requested_qty).unwrap_or(0)),
            odds,
            lock_ms: reward_lock_until_ms(self).saturating_sub(self.world_time_ms),
            lock_scope: domain::enums::LockScope::Market,
            big_pull_threshold_cents: self.rules.crafting.containers.big_pull_threshold_cents,
        })
    }
}

#[cfg(test)]
mod tests {
    use domain::content::CraftingConfig;

    use super::{
        Frac, WEAR_REGIONS, container_drop_ev_cents, container_row_expected_value_cents,
        draw_region_probability,
    };
    use crate::catalog_index::{BaseMeta, CatalogIndex, DropRow, SkuMeta};
    use crate::vault::unique::{apply_premium, float_premium_bps};

    fn unique_catalog(base_name: &str, max_float_micro: i64) -> CatalogIndex {
        let mut catalog = CatalogIndex::default();
        catalog.bases.insert(
            "base".to_string(),
            BaseMeta {
                id: "base".to_string(),
                name: base_name.to_string(),
                item_type: "skin".to_string(),
                category: "pistols".to_string(),
                rarity: "rarity_mythical".to_string(),
                ..BaseMeta::default()
            },
        );
        catalog.skus.insert(
            "target".to_string(),
            SkuMeta {
                base_id: "base".to_string(),
                category: "pistols".to_string(),
                rarity: "rarity_mythical".to_string(),
                stackable: false,
                kind: "unique_skin_variant".to_string(),
                wear: Some("fn".to_string()),
                edition: Some("normal".to_string()),
                min_float_micro: Some(0),
                max_float_micro: Some(max_float_micro),
                seed_price_cents: 10_000,
                ..SkuMeta::default()
            },
        );
        catalog
    }

    #[test]
    fn wear_region_probabilities_are_exact_and_sum_to_one() {
        let mut total = Frac::ZERO;
        for (_, lo, hi) in WEAR_REGIONS {
            total = total.add(draw_region_probability(0, 1_000_000, true, lo, hi));
        }
        assert_eq!(total.num, total.den, "regions must sum to 100%");

        let fn_probability = draw_region_probability(0, 1_000_000, true, 0, 69_999);
        let expected = Frac::new(0, 1)
            .add(Frac::new(9_450 * 70_000, 10_000 * 1_000_001))
            .add(Frac::new(450, 10_000))
            .add(Frac::new(80, 10_000))
            .add(Frac::new(15, 10_000))
            .add(Frac::new(5, 10_000));
        assert_eq!(
            (fn_probability.num, fn_probability.den),
            (expected.num, expected.den)
        );

        let unauthored = draw_region_probability(0, 100, false, 0, 69_999);
        assert_eq!((unauthored.num, unauthored.den), (1, 1));
    }

    #[test]
    fn stattrak_weighting_matches_integer_half_up_formula() {
        let row = DropRow {
            probability_bps: 10_000,
            stat_trak_chance_bps: 1_000,
            ..DropRow::default()
        };
        assert_eq!(container_drop_ev_cents(1_000, Some(3_000), &row), 1_200);
        let row = DropRow {
            probability_bps: 2_500,
            stat_trak_chance_bps: 1_000,
            ..DropRow::default()
        };
        assert_eq!(container_drop_ev_cents(1_000, Some(3_000), &row), 300);
        let no_st = DropRow {
            probability_bps: 10_000,
            stat_trak_chance_bps: 0,
            ..DropRow::default()
        };
        assert_eq!(container_drop_ev_cents(1_000, Some(3_000), &no_st), 1_000);
    }

    #[test]
    fn unique_premium_expectation_matches_pattern_and_cap() {
        let catalog = unique_catalog("Glock-18 | Doppler", 50_000);
        let crafting = CraftingConfig::default();
        let mut price_of = |_sku: &str| 10_000;
        // Doppler expected pattern = 4% * 2000 bps = 80 bps; fn-region max
        // float premium = 1000 bps -> 1080 bps on a 10 000c base.
        assert_eq!(
            container_row_expected_value_cents(&catalog, &crafting, "target", false, &mut price_of),
            11_080
        );
        let mut capped = CraftingConfig::default();
        capped.unique_pricing.total_premium_cap_bps = 500;
        assert_eq!(
            container_row_expected_value_cents(&catalog, &capped, "target", false, &mut price_of),
            10_500
        );
    }

    #[test]
    fn conservative_region_float_budget_never_understates_open_outcomes() {
        let catalog = unique_catalog("AK-47 | Plain", 2_000);
        let crafting = CraftingConfig::default();
        let mut price_of = |_sku: &str| 10_000;
        let expected =
            container_row_expected_value_cents(&catalog, &crafting, "target", false, &mut price_of);
        assert_eq!(expected, 11_000);
        for float_micro in 0..=2_000 {
            let premium = float_premium_bps(float_micro, &crafting);
            assert!(
                apply_premium(10_000, premium) <= expected,
                "max-float region budget understated float {float_micro}"
            );
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn container_ev_model_cache_invalidates_and_resets_on_clone() {
        use std::sync::Arc;

        use crate::world::initialize_new_world;

        const T0: i64 = 1_700_006_400_000;
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let target = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable)
            .map(|(sku, _)| sku.clone())
            .find(|sku| {
                container_row_expected_value_cents(
                    &world.catalog,
                    &world.rules.crafting,
                    sku,
                    false,
                    &mut |_| 10_000,
                ) > 10_000
            })
            .expect("unique drop target with attribute premium");

        let initial = world.container_row_model_value(&target, false, &mut |_| 10_000);
        assert!(
            initial > 10_000,
            "fixture target must carry premium: {initial}"
        );
        {
            let cache = world
                .transient_caches
                .container_ev_models
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(cache.key.is_some(), "cache key must be populated");
            assert!(
                cache.models.contains_key(&target),
                "row model must be cached for the evaluated target"
            );
        }

        // Cache is snapshot-excluded, equality-neutral and reset on clone.
        let snapshot = world.to_snapshot_value().expect("snapshot");
        assert!(snapshot.get("transient_caches").is_none());
        assert!(
            !snapshot.to_string().contains("container_ev_models"),
            "snapshot must not include transient container EV models"
        );
        let clone = world.clone();
        assert_eq!(world, clone, "cache must not affect World equality");
        {
            let cache = clone
                .transient_caches
                .container_ev_models
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert!(
                cache.key.is_none() && cache.models.is_empty(),
                "World clone must reset the container EV row model cache"
            );
        }
        assert_eq!(
            clone.container_row_model_value(&target, false, &mut |_| 10_000),
            initial,
            "cold clone recomputes the same exact row model value"
        );

        // A CraftingConfig change invalidates the key and recomputes models
        // instead of serving stale premium coefficients.
        world
            .rules
            .make_mut()
            .crafting
            .unique_pricing
            .total_premium_cap_bps = 0;
        let capped = world.container_row_model_value(&target, false, &mut |_| 10_000);
        assert_eq!(
            capped, 10_000,
            "crafting config change must recompute without stale premium"
        );
        {
            let cache = world
                .transient_caches
                .container_ev_models
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            assert_eq!(
                cache
                    .key
                    .as_ref()
                    .map(|(_, crafting)| crafting.unique_pricing.total_premium_cap_bps),
                Some(0)
            );
        }

        // Catalog replacement (even with identical content) invalidates the
        // pointer key; mutating the replacement re-evaluates the row model.
        let mut catalog_world = clone;
        assert_eq!(
            catalog_world.container_row_model_value(&target, false, &mut |_| 10_000),
            initial
        );
        let mut replaced_catalog = (*catalog_world.catalog).clone();
        replaced_catalog
            .skus
            .get_mut(&target)
            .expect("target meta")
            .stackable = true;
        catalog_world.catalog = Arc::new(replaced_catalog);
        let replaced = catalog_world.container_row_model_value(&target, false, &mut |_| 10_000);
        assert_eq!(
            replaced, 10_000,
            "catalog replacement must invalidate cached row models and recompute"
        );
        let expected_ptr = Arc::as_ptr(&catalog_world.catalog) as usize;
        let cache = catalog_world
            .transient_caches
            .container_ev_models
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        assert_eq!(cache.key.as_ref().map(|(ptr, _)| *ptr), Some(expected_ptr));
        assert!(cache.models.contains_key(&target));
    }
}
