use std::collections::BTreeSet;

use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::config::GameConfig;
use domain::content::{CONTENT_SCHEMA_VERSION, ContentBundle};
use domain::enums::{ContactId, Difficulty, LockKind, LockScope};

use crate::error::WorldError;

use super::super::World;
use super::migrate::WORLD_SCHEMA_VERSION;

/// Lightweight runtime validation of loaded catalog/content/config data.
///
/// Runs before world initialization and snapshot loading so corrupted or
/// badly merged data fails fast with a clear error instead of surfacing later
/// at quote/market time. Full semantic validation remains in the importer
/// (`validate` / `validate-content`, enforced in CI and the Docker build).
///
/// # Errors
///
/// Returns [`WorldError::Domain`] with a specific validation/config error.
pub fn validate_runtime_data(
    catalog: &Catalog,
    content: &ContentBundle,
    config: &GameConfig,
) -> Result<(), WorldError> {
    catalog.validate_runtime()?;
    config.validate()?;
    if content.schema_version != CONTENT_SCHEMA_VERSION {
        return Err(DomainError::Validation(format!(
            "unsupported content schema_version {} (expected {CONTENT_SCHEMA_VERSION})",
            content.schema_version
        ))
        .into());
    }
    if content.content_version.trim().is_empty() {
        return Err(
            DomainError::Validation("content_version must not be empty".to_string()).into(),
        );
    }
    if content.config != *config {
        return Err(DomainError::InvalidConfig(
            "loaded config does not match the content bundle config".to_string(),
        )
        .into());
    }
    for difficulty in Difficulty::ALL {
        if !config.difficulty.contains_key(difficulty.as_str()) {
            return Err(DomainError::InvalidConfig(format!(
                "difficulty `{difficulty}` missing from loaded config"
            ))
            .into());
        }
    }
    for contact in ContactId::ALL {
        if content.contact(contact.as_str()).is_none() {
            return Err(DomainError::Validation(format!(
                "contacts.json is missing required contact `{contact}`"
            ))
            .into());
        }
    }
    if content.quests.quests.is_empty() {
        return Err(DomainError::Validation(
            "quests.json must contain at least one quest".to_string(),
        )
        .into());
    }
    let mut quest_ids = BTreeSet::new();
    for quest in &content.quests.quests {
        if quest.id.trim().is_empty() {
            return Err(DomainError::Validation(
                "quests.json contains a quest with an empty id".to_string(),
            )
            .into());
        }
        if !quest_ids.insert(quest.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "quests.json contains duplicate quest id `{}`",
                quest.id
            ))
            .into());
        }
    }
    Ok(())
}

fn validate_lock_record(
    location: impl FnOnce() -> String,
    lock_scope: LockScope,
    unlock_at_ms: Option<i64>,
    lock_kind: Option<LockKind>,
) -> Result<(), WorldError> {
    if !lock_scope.is_both() && (unlock_at_ms.is_none() || lock_kind.is_none()) {
        let location = location();
        return Err(WorldError::Snapshot(format!(
            "snapshot {location} has lock_scope `{lock_scope}` without a complete lock record"
        )));
    }
    Ok(())
}

impl World {
    /// Validates intrinsic snapshot invariants that must hold for any world
    /// state without consulting external data files.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] with a clear description when the
    /// snapshot is internally inconsistent.
    pub fn validate_invariants(&self) -> Result<(), WorldError> {
        if self.schema_version != WORLD_SCHEMA_VERSION {
            return Err(WorldError::Snapshot(format!(
                "snapshot schema_version {} does not match supported version {WORLD_SCHEMA_VERSION}",
                self.schema_version
            )));
        }
        if self.revision == 0 {
            return Err(WorldError::Snapshot(
                "snapshot revision must be >= 1".to_string(),
            ));
        }
        if self.rules.tick_ms <= 0 {
            return Err(WorldError::Snapshot(
                "snapshot rules.tick_ms must be positive".to_string(),
            ));
        }
        if self.rules.speed_presets.is_empty()
            || !self.rules.speed_presets.contains(&1)
            || self
                .rules
                .speed_presets
                .windows(2)
                .any(|pair| pair[0] >= pair[1])
        {
            return Err(WorldError::Snapshot(
                "snapshot rules.speed_presets must be strictly ascending and include 1".to_string(),
            ));
        }
        if !self.rules.speed_presets.contains(&self.rules.default_speed) {
            return Err(WorldError::Snapshot(format!(
                "snapshot rules.default_speed {} is not in speed_presets",
                self.rules.default_speed
            )));
        }
        if self.rules.offline_catchup_speed != 1 {
            return Err(WorldError::Snapshot(
                "snapshot rules.offline_catchup_speed must be 1".to_string(),
            ));
        }
        if self.rules.heartbeat_seconds == 0
            || self.rules.inactive_end_seconds < self.rules.heartbeat_seconds
        {
            return Err(WorldError::Snapshot(
                "snapshot session heartbeat/inactive anchors are invalid".to_string(),
            ));
        }
        if self.rules.max_profiles == 0 {
            return Err(WorldError::Snapshot(
                "snapshot rules.max_profiles must be positive".to_string(),
            ));
        }
        if self.rules.purchase_lock_ms == 0
            || self.rules.reward_lock_ms == 0
            || self.rules.offer_expiry_ms == 0
        {
            return Err(WorldError::Snapshot(
                "snapshot lock/offer durations must be positive".to_string(),
            ));
        }
        let order_profile = &self.rules.simulation.order_profile;
        if order_profile.active_trade_hold_ms() == 0 {
            return Err(WorldError::Snapshot(
                "snapshot active trade-hold duration must be positive".to_string(),
            ));
        }
        if order_profile.trade_hold_profile == "game_30m"
            && order_profile.trade_hold_ms != self.rules.purchase_lock_ms
        {
            return Err(WorldError::Snapshot(
                "snapshot game_30m trade_hold_ms must equal rules.purchase_lock_ms".to_string(),
            ));
        }
        if order_profile.trade_hold_profile == "realism_7d"
            && order_profile.realism_trade_hold_ms <= self.rules.purchase_lock_ms
        {
            return Err(WorldError::Snapshot(
                "snapshot realism_7d duration must exceed rules.purchase_lock_ms".to_string(),
            ));
        }
        for difficulty in Difficulty::ALL {
            if !self.rules.difficulties.contains_key(difficulty.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot rules.difficulties is missing `{difficulty}`"
                )));
            }
        }
        self.validate_profiles_and_session()?;
        self.validate_lock_scopes()?;
        self.validate_auto_buy_invariants()?;
        self.supply_ledger
            .validate()
            .map_err(|err| WorldError::Snapshot(format!("supply ledger invalid: {err}")))?;
        self.games.validate_invariants()?;
        self.validate_market_maker_invariants()?;
        self.validate_liquidity_invariants()
    }

    /// Validates tracked money conservation for hydrated snapshots.
    ///
    /// Current-schema snapshots with any activity must conserve exact cash
    /// (`money_supply` total == tracked external net inflow). The only allowed
    /// exception is a pristine legacy/synthetic empty snapshot (no profiles,
    /// agents, inventory, orders, tape, wanted/quiet/lots/predictions activity
    /// and no tracked external counters) whose sole balance is the default
    /// untracked house reserve from pre-external-ledger fixtures; that explicit
    /// exemption keeps legacy golden fixtures hydrating while rejecting
    /// corrupted/mutated state on populated worlds.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when a non-legacy snapshot has a
    /// nonzero money conservation residual.
    pub(crate) fn validate_hydrated_money_conservation(&self) -> Result<(), WorldError> {
        let money = crate::economy::money_supply(self);
        if money.conservation_residual_cents == 0 {
            return Ok(());
        }
        if self.legacy_untracked_house_reserve_exemption(&money) {
            return Ok(());
        }
        Err(WorldError::Snapshot(format!(
            "snapshot money conservation residual {} cents (total {} vs tracked external net inflow {})",
            money.conservation_residual_cents, money.total_cents, money.external_net_inflow_cents
        )))
    }

    fn legacy_untracked_house_reserve_exemption(
        &self,
        money: &crate::economy::MoneySupplySnapshot,
    ) -> bool {
        money.external_net_inflow_cents == 0
            && money.external_issuance_cents == 0
            && money.external_remittance_cents == 0
            && money.agents_cents == 0
            && money.escrow_cents == 0
            && money.prediction_pools_cents == 0
            && money.house_cents == money.total_cents
            && self.profiles.is_empty()
            && self.bots.bots.is_empty()
            && self.inventory.instances.is_empty()
            && self.inventory.stacks.is_empty()
            && self.market.orders.is_empty()
            && self.tape.entries.is_empty()
            && self.wanted.ads.is_empty()
            && self.quiet.deals.is_empty()
            && self.lots.lots.is_empty()
            && self.predictions.markets.is_empty()
    }

    /// Validates lock platform scope consistency across inventory and escrow
    /// records. A concrete `Market`/`NonMarket` scope must belong to a
    /// complete lock record (expiry timestamp and lock kind present).
    /// Legacy/generic records without the field decode as `Both` and remain
    /// valid.
    fn validate_lock_scopes(&self) -> Result<(), WorldError> {
        for (id, instance) in &self.inventory.instances {
            validate_lock_record(
                || format!("instance `{id}`"),
                instance.lock_scope,
                instance.unlock_at_ms,
                instance.lock_kind,
            )?;
        }
        for (id, stack) in &self.inventory.stacks {
            validate_lock_record(
                || format!("stack `{id}`"),
                stack.lock_scope,
                stack.unlock_at_ms,
                stack.lock_kind,
            )?;
        }
        for order in self.market.orders.values() {
            for (index, lot) in order.escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || format!("order `{}` stack_lot[{index}] `{}`", order.id, lot.sku),
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for iceberg in self.market.icebergs.values() {
            for (index, lot) in iceberg.hidden_escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || {
                        format!(
                            "iceberg `{}` hidden_escrow stack_lot[{index}] `{}`",
                            iceberg.id, lot.sku
                        )
                    },
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for deal in self.quiet.deals.values() {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for (index, lot) in escrow.stack_lots.iter().enumerate() {
                validate_lock_record(
                    || format!("quiet deal `{}` stack_lot[{index}] `{}`", deal.id, lot.sku),
                    lot.lock_scope,
                    lot.unlock_at_ms,
                    lot.lock_kind,
                )?;
            }
        }
        for lot in self.lots.lots.values() {
            for (index, item) in lot.items.iter().enumerate() {
                validate_lock_record(
                    || format!("lot `{}` item[{index}] `{}`", lot.id, item.sku),
                    item.lock_scope,
                    item.unlock_at_ms,
                    item.lock_kind,
                )?;
            }
        }
        Ok(())
    }

    fn validate_profiles_and_session(&self) -> Result<(), WorldError> {
        let mut profile_ids = BTreeSet::new();
        for profile in &self.profiles {
            if profile.id.trim().is_empty() {
                return Err(WorldError::Snapshot(
                    "snapshot contains a profile with an empty id".to_string(),
                ));
            }
            if !profile_ids.insert(profile.id.as_str()) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot contains duplicate profile id `{}`",
                    profile.id
                )));
            }
            crate::profile_preferences::validate_profile_preferences(&profile.preferences)
                .map_err(|err| {
                    WorldError::Snapshot(format!(
                        "snapshot profile `{}` preferences invalid: {err}",
                        profile.id
                    ))
                })?;
        }
        if let Some(session) = &self.active_session {
            let Some(profile) = self.profile(&session.profile_id) else {
                return Err(WorldError::Snapshot(format!(
                    "active session references unknown profile `{}`",
                    session.profile_id
                )));
            };
            if profile.retired {
                return Err(WorldError::Snapshot(format!(
                    "active session references retired profile `{}`",
                    session.profile_id
                )));
            }
            if !self.is_allowed_speed(session.speed) {
                return Err(WorldError::Snapshot(format!(
                    "active session speed x{} is not an allowed preset",
                    session.speed
                )));
            }
        }
        Ok(())
    }

    /// Validates persisted `PriceBook` supply-tier metadata against the
    /// loaded catalog index and applied summary.
    fn validate_supply_tier_metadata(&self) -> Result<(), WorldError> {
        if !self.market.supply_tiers.is_empty() && self.applied_pricebook.is_none() {
            return Err(WorldError::Snapshot(
                "snapshot market supply tiers exist without applied pricebook metadata".to_string(),
            ));
        }
        for (sku, state) in &self.vault.skus {
            if state.virtual_sold_units.is_some()
                && self
                    .catalog
                    .skus
                    .get(sku)
                    .is_some_and(|meta| !meta.stackable)
            {
                return Err(WorldError::Snapshot(format!(
                    "snapshot virtual sold units exist for non-stackable SKU `{sku}`"
                )));
            }
        }
        let mut actual_tier_counts = [0_u64; crate::vault::SUPPLY_TIER_COUNT];
        for (sku, tier) in &self.market.supply_tiers {
            if !self.catalog.skus.contains_key(sku) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot supply tier references unknown SKU `{sku}`"
                )));
            }
            if let Some(count) = actual_tier_counts.get_mut(usize::from(tier.number())) {
                *count = count.saturating_add(1);
            }
        }
        if let Some(applied) = &*self.applied_pricebook {
            if applied.supply_tier_format == 0 {
                if !self.market.supply_tiers.is_empty() {
                    return Err(WorldError::Snapshot(
                        "snapshot market supply tiers exist with legacy supply tier metadata"
                            .to_string(),
                    ));
                }
            } else if applied.supply_tier_format == crate::vault::SUPPLY_TIER_FORMAT_VERSION {
                if applied.supply_tier_mapped
                    != u64::try_from(self.market.supply_tiers.len()).unwrap_or(u64::MAX)
                    || applied.supply_tier_counts != actual_tier_counts
                {
                    return Err(WorldError::Snapshot(
                        "snapshot supply tier metadata counts do not match persisted tiers"
                            .to_string(),
                    ));
                }
            } else {
                return Err(WorldError::Snapshot(format!(
                    "snapshot has unsupported supply tier format {}",
                    applied.supply_tier_format
                )));
            }
        }
        Ok(())
    }

    /// Validates the hydrated world against the full catalog loaded at
    /// startup (catalog index completeness and version consistency).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when the snapshot's derived catalog
    /// index is out of sync with the loaded catalog.
    pub fn validate_against_catalog(&self, catalog: &Catalog) -> Result<(), WorldError> {
        self.validate_invariants()?;
        if self.catalog_version != catalog.catalog_version {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog_version `{}` does not match loaded catalog `{}`",
                self.catalog_version, catalog.catalog_version
            )));
        }
        if self.catalog_schema_version != catalog.schema_version {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog_schema_version {} does not match loaded catalog schema {}",
                self.catalog_schema_version, catalog.schema_version
            )));
        }
        if self.catalog.skus.len() != catalog.skus.len()
            || self.catalog.bases.len() != catalog.base_items.len()
        {
            return Err(WorldError::Snapshot(format!(
                "snapshot catalog index out of sync: snapshot has {}/{} SKUs/bases, loaded catalog has {}/{}",
                self.catalog.skus.len(),
                self.catalog.bases.len(),
                catalog.skus.len(),
                catalog.base_items.len()
            )));
        }
        for sku in &catalog.skus {
            if !self.catalog.skus.contains_key(&sku.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot catalog index is missing loaded SKU `{}`",
                    sku.id
                )));
            }
            if !self.market.seeds.contains_key(&sku.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot market seeds are missing loaded SKU `{}`",
                    sku.id
                )));
            }
        }
        for base in &catalog.base_items {
            if !self.catalog.bases.contains_key(&base.id) {
                return Err(WorldError::Snapshot(format!(
                    "snapshot catalog index is missing loaded base item `{}`",
                    base.id
                )));
            }
        }
        let mut expected_seeds = crate::market::MarketState::from_catalog(catalog).seeds;
        if !self.market.pricebook_references.is_empty() {
            if self.applied_pricebook.is_none() {
                return Err(WorldError::Snapshot(
                    "snapshot market pricebook references exist without applied pricebook metadata"
                        .to_string(),
                ));
            }
            for (sku, price) in &self.market.pricebook_references {
                if *price <= 0 || *price > domain::pricebook::MAX_PRICE_CENTS {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot pricebook reference for `{sku}` is invalid ({price})"
                    )));
                }
                let Some(seed) = expected_seeds.get_mut(sku) else {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot pricebook reference references unknown SKU `{sku}`"
                    )));
                };
                seed.seed_price_cents = *price;
            }
        }
        self.validate_supply_tier_metadata()?;
        self.validate_auto_buy_against_catalog()?;
        if self.market.seeds.len() != expected_seeds.len() {
            return Err(WorldError::Snapshot(format!(
                "snapshot market seeds out of sync: snapshot has {} seeds, loaded catalog has {} SKUs",
                self.market.seeds.len(),
                expected_seeds.len()
            )));
        }
        if self.market.seeds != expected_seeds {
            return Err(WorldError::Snapshot(
                "snapshot market seeds do not match loaded catalog".to_string(),
            ));
        }
        let expected_catalog = crate::catalog_index::CatalogIndex::from_catalog(catalog);
        if self.catalog.as_ref() != &expected_catalog {
            return Err(WorldError::Snapshot(
                "snapshot catalog index does not match loaded catalog".to_string(),
            ));
        }
        self.validate_stored_game_refs(catalog)?;
        Ok(())
    }

    /// Validates stored game preferences/titles/achievements against the
    /// loaded catalog and attached games artifact where present.
    ///
    /// Denormalized history/feed SKU and case references are intentionally
    /// exempt so artifact drift never makes past readable history invalid;
    /// missing games artifacts skip catalog-reference checks entirely.
    fn validate_stored_game_refs(&self, catalog: &Catalog) -> Result<(), WorldError> {
        let Some(artifact) = self.games_catalog.artifact() else {
            return Ok(());
        };
        let title_ids: BTreeSet<&str> = artifact
            .game_titles
            .iter()
            .map(|title| title.id.as_str())
            .collect();
        let achievement_ids: BTreeSet<&str> = artifact
            .achievements
            .iter()
            .map(|achievement| achievement.id.as_str())
            .collect();
        for (profile_id, profile) in &self.games.profiles {
            for case_id in &profile.preferences.favorite_case_ids {
                if self.games_catalog.case(case_id).is_none() {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game case `{case_id}` does not exist in attached games artifact"
                    )));
                }
            }
            for sku_id in &profile.preferences.favorite_target_skus {
                let Some(sku) = catalog.skus.iter().find(|sku| sku.id == *sku_id) else {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game target SKU `{sku_id}` does not exist in loaded catalog"
                    )));
                };
                let base = catalog
                    .base_items
                    .iter()
                    .find(|base| base.id == sku.base_id);
                let vanilla_unique = !sku.stackable
                    && (sku.min_float_micro.is_none() || sku.max_float_micro.is_none());
                let souvenir_only = base.is_some_and(|base| base.souvenir_only)
                    || sku.tags.iter().any(|tag| tag == "souvenir_only");
                let tradable = match base {
                    Some(base) => domain::catalog::is_tradable_classification(
                        &base.item_type,
                        base.kind.as_deref(),
                        &base.category,
                        souvenir_only || base.souvenir_only,
                    ),
                    None => domain::catalog::is_tradable_classification(
                        "",
                        None,
                        &sku.category,
                        souvenir_only,
                    ),
                };
                if !domain::games::ELIGIBLE_GAME_CATEGORIES.contains(&sku.category.as_str())
                    || vanilla_unique
                    || souvenir_only
                    || !tradable
                {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` favorite game target SKU `{sku_id}` is not an eligible game target"
                    )));
                }
            }
            for title_id in profile.titles.keys() {
                if !title_ids.contains(title_id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` game title `{title_id}` does not exist in attached games artifact"
                    )));
                }
            }
            for achievement_id in profile.achievements.keys() {
                if !achievement_ids.contains(achievement_id.as_str()) {
                    return Err(WorldError::Snapshot(format!(
                        "profile `{profile_id}` game achievement `{achievement_id}` does not exist in attached games artifact"
                    )));
                }
            }
        }
        Ok(())
    }
}
