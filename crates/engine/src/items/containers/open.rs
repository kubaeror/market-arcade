//! Atomic deterministic container opening: consume containers/keys, roll
//! outcomes, mint locked instances/stacks, inherit basis and emit MIB signals.

use serde::{Deserialize, Serialize};

use domain::enums::LockKind;
use domain::rng::StreamRng;

use super::{
    ContainerOpenRequest, collateral_blocked, consume_stack_units, resolve_container, resolve_qty,
    reward_lock_until_ms, stack_qty,
};
use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::mib::MibSignal;
use crate::vault::pricing::{pattern_for, wear_from_float};

/// One opened outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerOutcome {
    /// Minted output SKU.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Human-readable outcome display name resolved from the catalog.
    #[serde(default)]
    pub display_name: String,
    /// Catalog image filename resolved from the catalog.
    #[serde(default)]
    pub image: String,
    /// Rarity id.
    pub rarity: String,
    /// Outcome group.
    pub group: String,
    /// Whether the outcome is a rare special.
    pub is_rare_special: bool,
    /// New instance id when unique.
    pub instance_id: Option<String>,
    /// New stack id when stackable.
    pub stack_id: Option<String>,
    /// Float micro value for unique skins.
    pub float_micro: Option<i64>,
    /// Derived wear code for unique skins.
    pub wear: Option<String>,
    /// Edition code for unique skins.
    pub edition: Option<String>,
    /// Pattern seed for unique skins.
    pub pattern_seed: Option<u32>,
    /// Pattern label for unique skins.
    pub pattern_label: Option<String>,
    /// `StatTrak` upgrade flag.
    pub stat_trak: bool,
    /// Estimated value in cents.
    pub estimated_value_cents: i64,
    /// Inherited cost basis in cents.
    pub cost_basis_cents: i64,
    /// Whether the outcome is flagged BIG PULL.
    pub big_pull: bool,
}

/// Result of opening one or more containers atomically.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ContainerOpenResult {
    /// Container SKU opened.
    pub sku: String,
    /// Number of containers opened.
    pub opened_qty: u64,
    /// Containers consumed.
    pub consumed_containers: u64,
    /// Keys consumed (equal to `opened_qty` for key-required containers).
    pub consumed_keys: u64,
    /// Key SKU consumed, when applicable.
    pub key_sku: Option<String>,
    /// Outcomes in deterministic roll order.
    pub results: Vec<ContainerOutcome>,
    /// Sum of estimated outcome values in cents.
    pub total_estimated_value_cents: i64,
    /// Highest single outcome value in cents.
    pub best_value_cents: i64,
    /// Number of BIG PULL outcomes.
    pub big_pulls: u64,
    /// Unlock timestamp applied to all outputs.
    pub lock_until_ms: i64,
    /// Human-readable English message.
    pub message: String,
}

impl crate::world::World {
    #[allow(clippy::too_many_lines)]
    /// Opens containers atomically, consuming containers and matching keys,
    /// rolling deterministic RNG outcomes and minting locked outputs.
    ///
    /// # Errors
    ///
    /// Returns structured quantity, item, missing-key and container errors;
    /// state is unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn open_containers(
        &mut self,
        profile_id: &str,
        request: &ContainerOpenRequest,
        now_ms: i64,
    ) -> Result<ContainerOpenResult, WorldError> {
        if let Some(profile) = self.profile(profile_id)
            && profile.retired
        {
            return Err(WorldError::ProfileRetired);
        }
        let container = resolve_container(self, &request.sku)?.clone();
        let container_qty = stack_qty(self, profile_id, &container.sku);
        let key_qty = container
            .key_sku
            .as_deref()
            .map_or(0, |key| stack_qty(self, profile_id, key));
        let max_bulk = self.rules.crafting.containers.max_bulk_open.max(1);
        let requested_probe = if request.all_possible.unwrap_or(false) {
            1
        } else {
            request.qty.unwrap_or(1)
        };
        if let Some(err) = collateral_blocked(
            self,
            profile_id,
            &container.sku,
            container_qty,
            requested_probe,
        ) {
            return Err(err);
        }
        if let Some(key_sku) = container.key_sku.as_deref()
            && let Some(err) =
                collateral_blocked(self, profile_id, key_sku, key_qty, requested_probe)
        {
            return Err(err);
        }
        let (opened_qty, _possible, _can, _reason) = resolve_qty(
            &ContainerOpenRequest {
                sku: container.sku.clone(),
                ..request.clone()
            },
            container_qty,
            key_qty,
            container.requires_key,
            max_bulk,
            container.key_sku.as_deref(),
        )?;
        let serial = self.vault.next_open_serial;
        let mut rng = StreamRng::derive(self.seed, "container_open", serial);
        let lock_until_ms = reward_lock_until_ms(self);
        let big_pull_threshold = self.rules.crafting.containers.big_pull_threshold_cents;
        let base_name_owned = self.catalog.base(&container.id).map(|b| b.name.clone());
        let _ = base_name_owned;
        // Consume the containers/keys first, then roll and mint outcomes in
        // deterministic order (rolls happen after stock consumption).
        let container_basis = consume_stack_units(self, profile_id, &container.sku, opened_qty)?;
        let key_basis = if container.requires_key {
            match container.key_sku.as_deref() {
                Some(key_sku) => consume_stack_units(self, profile_id, key_sku, opened_qty)?,
                None => 0,
            }
        } else {
            0
        };
        let total_basis = container_basis.saturating_add(key_basis);
        let base_share = total_basis / i64::try_from(opened_qty).unwrap_or(1).max(1);
        let mut remainder = total_basis - base_share * i64::try_from(opened_qty).unwrap_or(1);
        let mut results = Vec::with_capacity(usize::try_from(opened_qty).unwrap_or(1));
        let mut total_value = 0i64;
        let mut best_value = 0i64;
        let mut big_pulls = 0u64;
        for index in 0..opened_qty {
            let raw_roll = rng.below(10_000);
            let mut roll = i64::try_from(raw_roll).unwrap_or(0);
            let row = container
                .drop_table
                .iter()
                .find(|row| {
                    let prob = row.probability_bps.max(0);
                    if roll < prob {
                        true
                    } else {
                        roll -= prob;
                        false
                    }
                })
                .or_else(|| container.drop_table.last())
                .ok_or_else(|| WorldError::ContainerNotOpenable(container.id.clone()))?
                .clone();
            let mut output_sku = row.target_sku.clone();
            let mut stat_trak = false;
            if row.stat_trak_chance_bps > 0
                && let Some(st_sku) = &row.stat_trak_sku
                && rng.chance_bps(row.stat_trak_chance_bps)
            {
                output_sku.clone_from(st_sku);
                stat_trak = true;
            }
            let mut basis = base_share;
            if remainder > 0 {
                basis += 1;
                remainder -= 1;
            }
            let meta = self
                .catalog
                .sku(&output_sku)
                .cloned()
                .ok_or_else(|| WorldError::InvalidSku(output_sku.clone()))?;
            let base_id = meta.base_id.clone();
            let rarity = self
                .catalog
                .base(&base_id)
                .map_or(meta.rarity.clone(), |base| base.rarity.clone());
            let base_name = self
                .catalog
                .base(&base_id)
                .map_or_else(|| meta.display_name.clone(), |base| base.name.clone());
            let display_name = if meta.display_name.is_empty() {
                base_name.clone()
            } else {
                meta.display_name.clone()
            };
            let mut outcome = ContainerOutcome {
                sku: output_sku.clone(),
                base_id: base_id.clone(),
                display_name,
                image: if meta.image.is_empty() {
                    "placeholder-item.svg".to_string()
                } else {
                    meta.image.clone()
                },
                rarity,
                group: row.group.clone(),
                is_rare_special: row.is_rare_special,
                instance_id: None,
                stack_id: None,
                float_micro: None,
                wear: None,
                edition: None,
                pattern_seed: None,
                pattern_label: None,
                stat_trak,
                estimated_value_cents: 0,
                cost_basis_cents: basis,
                big_pull: false,
            };
            if meta.stackable || row.target_kind == "stackable" {
                let stack_id = self.mint_stack(
                    profile_id,
                    &output_sku,
                    1,
                    basis,
                    "container",
                    Some(lock_until_ms),
                    Some(LockKind::Container),
                )?;
                self.auto_file_stack(profile_id, &stack_id);
                outcome.stack_id = Some(stack_id.clone());
                outcome.estimated_value_cents = self.sku_fvm_cents(&output_sku).max(1);
                let big_pull = outcome.estimated_value_cents >= big_pull_threshold;
                if big_pull {
                    big_pulls = big_pulls.saturating_add(1);
                    self.emit_mib(MibSignal::AttentionSignal {
                        sku: Some(output_sku.clone()),
                        score_bps: 9_000,
                        reason: "big_pull".to_string(),
                        related_id: Some(stack_id),
                    });
                }
                outcome.big_pull = big_pull;
                self.emit_mib(MibSignal::SupplyChange {
                    sku: output_sku.clone(),
                    delta_qty: 1,
                    source: "container_open".to_string(),
                    related_id: Some(container.id.clone()),
                });
            } else {
                let min_float = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
                let max_float = meta
                    .max_float_micro
                    .unwrap_or(1_000_000)
                    .clamp(min_float, 1_000_000);
                let float_micro = rng
                    .range_i64(min_float, max_float.saturating_add(1))
                    .clamp(0, 1_000_000);
                let derived_wear = wear_from_float(float_micro);
                let edition = meta.edition.clone().unwrap_or_else(|| {
                    if stat_trak {
                        "stattrak".into()
                    } else {
                        "normal".into()
                    }
                });
                let resolved_sku = if meta.wear.as_deref() == Some(derived_wear) {
                    output_sku.clone()
                } else {
                    self.catalog
                        .variant_sku(&base_id, derived_wear, &edition)
                        .map_or(output_sku.clone(), str::to_string)
                };
                let resolved_meta = self.catalog.sku(&resolved_sku).cloned().unwrap_or(meta);
                let pattern_seed = rng.next_u32();
                let (tier, label) = pattern_for(self, &resolved_sku, pattern_seed);
                let instance_id = self.mint_instance(
                    profile_id,
                    &resolved_sku,
                    float_micro,
                    Some(derived_wear.to_string()),
                    resolved_meta.edition.clone().or(Some(edition.clone())),
                    basis,
                    "container",
                    Some(lock_until_ms),
                    Some(LockKind::Container),
                )?;
                {
                    if let Some(instance) = self.inventory.instances.get_mut(&instance_id) {
                        instance.pattern_seed = Some(pattern_seed);
                        instance.pattern_tier = tier;
                        instance.pattern_label.clone_from(&label);
                    }
                }
                let value = self.inventory.instances.get(&instance_id).map_or(
                    1,
                    |instance: &ItemInstance| {
                        crate::vault::pricing::instance_value_cents(self, instance)
                    },
                );
                let big_pull = value >= big_pull_threshold;
                if big_pull {
                    big_pulls = big_pulls.saturating_add(1);
                    self.emit_mib(MibSignal::AttentionSignal {
                        sku: Some(resolved_sku.clone()),
                        score_bps: 9_000,
                        reason: "big_pull".to_string(),
                        related_id: Some(instance_id.clone()),
                    });
                }
                let _ = self.record_creation_provenance(
                    &instance_id,
                    "unboxed",
                    Some(&container.sku),
                    big_pull,
                    &format!(
                        "Unboxed by {} from {}",
                        crate::items::provenance::actor_handle(self, profile_id),
                        container.name
                    ),
                    profile_id,
                );
                self.auto_file_instance(profile_id, &instance_id);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: resolved_sku.clone(),
                    delta_qty: 1,
                    source: "container_open".to_string(),
                    related_id: Some(container.id.clone()),
                });
                outcome.sku = resolved_sku;
                outcome.display_name = if resolved_meta.display_name.is_empty() {
                    base_name
                } else {
                    resolved_meta.display_name.clone()
                };
                outcome.image = if resolved_meta.image.is_empty() {
                    "placeholder-item.svg".to_string()
                } else {
                    resolved_meta.image.clone()
                };
                outcome.instance_id = Some(instance_id);
                outcome.float_micro = Some(float_micro);
                outcome.wear = Some(derived_wear.to_string());
                outcome.edition = resolved_meta.edition.clone().or(Some(edition.clone()));
                outcome.pattern_seed = Some(pattern_seed);
                outcome.pattern_label = label;
                outcome.estimated_value_cents = value;
                outcome.big_pull = big_pull;
            }
            total_value = total_value.saturating_add(outcome.estimated_value_cents);
            best_value = best_value.max(outcome.estimated_value_cents);
            results.push(outcome);
            let _ = index;
        }
        self.emit_mib(MibSignal::SupplyChange {
            sku: container.sku.clone(),
            delta_qty: -i64::try_from(opened_qty).unwrap_or(i64::MAX),
            source: "container_open_consume".to_string(),
            related_id: Some(container.id.clone()),
        });
        if container.requires_key
            && let Some(key_sku) = &container.key_sku
        {
            self.emit_mib(MibSignal::SupplyChange {
                sku: key_sku.clone(),
                delta_qty: -i64::try_from(opened_qty).unwrap_or(i64::MAX),
                source: "container_key_consume".to_string(),
                related_id: Some(container.id.clone()),
            });
        }
        self.vault.next_open_serial = serial.saturating_add(1);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "container_open",
                    "Container opened",
                    &format!(
                        "Opened {} x {} (estimated value {} cents).",
                        opened_qty, container.name, total_value
                    ),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "container_open",
                    &format!("Opened {} x {}", opened_qty, container.sku),
                );
            }
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let capsule = container.kind.contains("capsule");
            let mut event = ProgressEvent::new(ObjectiveKind::OpenContainers, opened_qty);
            event.sku = Some(container.sku.clone());
            event.source = Some("container".to_string());
            event.container_kind = Some(container.kind.clone());
            event.capsule = capsule;
            event.value_cents = total_value;
            event.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, event);
            let xp =
                crate::progression::armory::XP_CONTAINER_OPEN.saturating_mul(opened_qty.min(50));
            let _ = crate::progression::armory::earn_profile_xp(
                self, profile_id, "opening", xp, now_ms,
            );
        }
        let _ = self.refresh_profile_inventory_fvm(profile_id);
        let best_item_sku = results
            .iter()
            .max_by_key(|outcome| outcome.estimated_value_cents)
            .map(|outcome| outcome.sku.clone());
        self.record_unboxing_wire_event(
            profile_id,
            &container.sku,
            opened_qty,
            best_item_sku.as_deref(),
            best_value,
            big_pulls > 0,
        );
        self.revision = self.revision.saturating_add(1);
        Ok(ContainerOpenResult {
            sku: container.sku,
            opened_qty,
            consumed_containers: opened_qty,
            consumed_keys: if container.requires_key {
                opened_qty
            } else {
                0
            },
            key_sku: container.key_sku,
            results,
            total_estimated_value_cents: total_value,
            best_value_cents: best_value,
            big_pulls,
            lock_until_ms,
            message: format!("Opened {opened_qty} container(s)"),
        })
    }
}
