//! Trade-Up contracts: preview/execute endpoints over the deterministic plan.

mod plan;
mod types;

pub(crate) use plan::{TradeUpOutputPlan, expected_trade_up_output_value_with_price};
pub use types::{CollectionShare, PossibleOutput, TradeUpPreview, TradeUpRequest, TradeUpResult};

use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, SkuSupply, UniqueInstanceRecord};
use crate::items::containers::reward_lock_until_ms;
use crate::mib::MibSignal;
use crate::valuation::mul_div_sat;
use crate::vault::pricing::pattern_for;
use domain::enums::{LockKind, TradePlatform};
use domain::rng::StreamRng;
use plan::{PlannedOutput, plan_trade_up};

fn restore_trade_up_ledger(
    world: &mut crate::world::World,
    old_skus: &BTreeMap<String, Option<SkuSupply>>,
    old_unique_records: &BTreeMap<String, Option<UniqueInstanceRecord>>,
) {
    for (sku, old) in old_skus {
        match old {
            Some(entry) => {
                world.supply_ledger.skus.insert(sku.clone(), entry.clone());
            }
            None => {
                world.supply_ledger.skus.remove(sku);
            }
        }
    }
    for (id, old) in old_unique_records {
        match old {
            Some(record) => {
                world
                    .supply_ledger
                    .unique_instances
                    .insert(id.clone(), record.clone());
            }
            None => {
                world.supply_ledger.unique_instances.remove(id);
            }
        }
    }
}

impl crate::world::World {
    /// Previews a trade-up contract: validates constraints, computes exact
    /// collection shares, float mapping and possible outcomes with EV.
    ///
    /// # Errors
    ///
    /// Returns structured trade-up validation, lock and instance errors.
    pub fn preview_trade_up(
        &self,
        profile_id: &str,
        request: &TradeUpRequest,
    ) -> Result<TradeUpPreview, WorldError> {
        let plan = plan_trade_up(self, profile_id, &request.instance_ids)?;
        let possible_outputs = plan
            .outputs
            .iter()
            .map(|output| PossibleOutput {
                base_id: output.base.id.clone(),
                name: output.base.name.clone(),
                sku: output.sku.clone(),
                rarity: output.base.rarity.clone(),
                wear: output.wear.clone(),
                edition: plan.edition.clone(),
                float_micro: output.float_micro,
                probability_bps: output.probability_bps,
                estimated_value_cents: output.estimated_value_cents,
            })
            .collect::<Vec<_>>();
        let ev_cents = possible_outputs
            .iter()
            .map(|output| mul_div_sat(output.estimated_value_cents, output.probability_bps, 10_000))
            .fold(0i64, i64::saturating_add);
        Ok(TradeUpPreview {
            instance_ids: request.instance_ids.clone(),
            input_skus: plan.inputs.iter().map(|input| input.sku.clone()).collect(),
            rarity: plan.rarity.clone(),
            contract_kind: if plan.is_covert { "covert" } else { "standard" }.to_string(),
            output_rarity: plan.output_rarity.clone(),
            edition: plan.edition.clone(),
            stat_trak: plan.stat_trak,
            required_inputs: plan.required_inputs,
            input_cost_basis_cents: plan.input_cost_basis_cents,
            normalized_float_avg_micro: plan.normalized_avg_micro,
            lock_ms: reward_lock_until_ms(self).saturating_sub(self.world_time_ms),
            collections: plan.collections.clone(),
            possible_outputs,
            ev_cents,
        })
    }

    /// Executes a trade-up contract atomically: consumes inputs, rolls a
    /// deterministic output, mints a locked instance with summed cost basis,
    /// records provenance and reindexes auto-file/targeting state.
    ///
    /// # Errors
    ///
    /// Returns structured validation, lock and instance errors; state is
    /// unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn execute_trade_up(
        &mut self,
        profile_id: &str,
        request: &TradeUpRequest,
        now_ms: i64,
    ) -> Result<TradeUpResult, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        if let Some(profile) = self.profile(profile_id)
            && profile.retired
        {
            return Err(WorldError::ProfileRetired);
        }
        let plan = plan_trade_up(self, profile_id, &request.instance_ids)?;
        let serial = self.vault.next_tradeup_serial;
        let mut rng = StreamRng::derive(self.seed, "trade_up", serial);
        let roll = i64::try_from(rng.below(10_000)).unwrap_or(0);
        let mut accumulator = 0i64;
        let mut chosen_row_index = plan.collections.len().saturating_sub(1);
        let mut chosen_collection = plan
            .collections
            .last()
            .and_then(|row| row.collection.clone());
        for (row_index, row) in plan.collections.iter().enumerate() {
            accumulator += row.probability_bps;
            if roll < accumulator {
                chosen_row_index = row_index;
                chosen_collection.clone_from(&row.collection);
                break;
            }
        }
        let candidates: Vec<&PlannedOutput> = plan
            .outputs
            .iter()
            .filter(|output| output.row_index == chosen_row_index)
            .collect();
        let pool: Vec<&PlannedOutput> = if candidates.is_empty() {
            plan.outputs.iter().collect()
        } else {
            candidates
        };
        let pick = rng.pick_index(pool.len()).unwrap_or(0);
        let output = pool
            .get(pick)
            .copied()
            .or_else(|| plan.outputs.first())
            .ok_or_else(|| WorldError::InvalidTradeUp("no eligible output".to_string()))?;
        let output_base = output.base.clone();
        let output_sku = output.sku.clone();
        let output_meta = self.catalog.sku(&output_sku).cloned();
        let float_micro = output.float_micro;
        let edition = plan.edition.clone();
        let pattern_seed = rng.next_u32();
        let floatless = output_meta
            .as_ref()
            .is_some_and(crate::vault::unique::sku_is_floatless_unique);
        let wear = if floatless {
            String::new()
        } else {
            output.wear.clone()
        };
        let (float_micro, pattern_seed) = match output_meta.as_ref() {
            Some(meta) => {
                crate::vault::unique::normalize_unique_attributes(meta, float_micro, pattern_seed)
            }
            None => (float_micro, pattern_seed),
        };
        let lock_until_ms = reward_lock_until_ms(self);
        let cost_basis_cents = plan.input_cost_basis_cents;
        // Consume inputs (burned/converted supply) and mint output atomically
        // against the supply ledger before mutating inventory.
        let mut burned_inputs = Vec::with_capacity(plan.inputs.len());
        for input in &plan.inputs {
            let Some(instance) = self.inventory.instances.get(&input.instance_id).cloned() else {
                continue;
            };
            let bucket = self.supply_owner_bucket(&instance.owner_id);
            burned_inputs.push((
                instance.sku.clone(),
                instance.owner_id.clone(),
                instance.id,
                bucket,
            ));
        }
        // Targeted undo records: affected ledger entries/unique records,
        // consumed input instances, serials and provenance-pending tail length.
        let mut old_ledger_skus: BTreeMap<String, Option<SkuSupply>> = BTreeMap::new();
        let mut old_unique_records: BTreeMap<String, Option<UniqueInstanceRecord>> =
            BTreeMap::new();
        for (sku, _owner, instance_id, _bucket) in &burned_inputs {
            old_ledger_skus
                .entry(sku.clone())
                .or_insert_with(|| self.supply_ledger.skus.get(sku).cloned());
            old_unique_records
                .entry(instance_id.clone())
                .or_insert_with(|| {
                    self.supply_ledger
                        .unique_instances
                        .get(instance_id)
                        .cloned()
                });
        }
        old_ledger_skus
            .entry(output_sku.clone())
            .or_insert_with(|| self.supply_ledger.skus.get(&output_sku).cloned());
        for (sku, _owner, instance_id, bucket) in &burned_inputs {
            if let Err(err) =
                self.supply_ledger
                    .record_burn(sku, 1, *bucket, Some(instance_id), "trade_up")
            {
                restore_trade_up_ledger(self, &old_ledger_skus, &old_unique_records);
                return Err(WorldError::from(err));
            }
        }
        let mut removed_instances: Vec<ItemInstance> = Vec::with_capacity(burned_inputs.len());
        for (_, _, instance_id, _) in &burned_inputs {
            if let Some(removed) = self.inventory.instances.remove(instance_id) {
                self.inventory
                    .on_instance_removed(&removed.id, &removed.owner_id, &removed.sku);
                removed_instances.push(removed);
            }
        }
        let next_instance_serial = self.inventory.next_instance_serial;
        let next_stack_serial = self.inventory.next_stack_serial;
        let provenance_pending_len = self.vault.provenance_pending.len();
        let instance_id = match self.mint_instance_scoped(
            profile_id,
            &output_sku,
            float_micro,
            Some(wear.clone()),
            Some(edition.clone()),
            cost_basis_cents,
            "trade_up",
            Some(lock_until_ms),
            Some(LockKind::TradeUp),
            TradePlatform::NonMarket.acquisition_lock_scope(),
        ) {
            Ok(instance_id) => instance_id,
            Err(err) => {
                for instance in removed_instances {
                    let id = instance.id.clone();
                    self.inventory.instances.insert(id, instance.clone());
                    self.inventory.on_instance_inserted(
                        &instance.id,
                        &instance.owner_id,
                        &instance.sku,
                    );
                }
                restore_trade_up_ledger(self, &old_ledger_skus, &old_unique_records);
                self.inventory.next_instance_serial = next_instance_serial;
                self.inventory.next_stack_serial = next_stack_serial;
                while self.vault.provenance_pending.len() > provenance_pending_len {
                    self.vault.provenance_pending.pop_back();
                }
                return Err(err);
            }
        };
        let (tier, label) = match output_meta.as_ref() {
            Some(meta) => crate::vault::unique::unique_pattern_attributes(
                &self.catalog,
                meta,
                &output_sku,
                pattern_seed,
            ),
            None => pattern_for(self, &output_sku, pattern_seed),
        };
        self.apply_instance_attributes(&instance_id, pattern_seed, tier, label.clone());
        let owner_handle = crate::items::provenance::actor_handle(self, profile_id);
        let _ = self.record_creation_provenance(
            &instance_id,
            "forged",
            None,
            false,
            &format!(
                "Forged by {} in a trade-up ({} inputs)",
                owner_handle,
                plan.inputs.len()
            ),
            profile_id,
        );
        self.auto_file_instance(profile_id, &instance_id);
        let input_skus: Vec<String> = plan.inputs.iter().map(|input| input.sku.clone()).collect();
        let _ = input_skus;
        for input in &plan.inputs {
            self.emit_mib(MibSignal::SupplyChange {
                sku: input.sku.clone(),
                delta_qty: -1,
                source: "trade_up_consume".to_string(),
                related_id: Some(instance_id.clone()),
            });
        }
        self.emit_mib(MibSignal::SupplyChange {
            sku: output_sku.clone(),
            delta_qty: 1,
            source: "trade_up".to_string(),
            related_id: Some(instance_id.clone()),
        });
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(output_sku.clone()),
            qty: 1,
            gross_cents: cost_basis_cents,
            side: None,
            source: "trade_up".to_string(),
            strength_bps: 2_500,
        });
        // Sparse fundamental flows for consumed inputs and minted output.
        for input in &plan.inputs {
            self.record_fundamental_flow(&input.sku, 0, 1, input.cost_basis_cents);
        }
        self.record_fundamental_flow(&output_sku, 1, 0, cost_basis_cents);
        self.vault.next_tradeup_serial = serial.saturating_add(1);
        let value_cents = self
            .inventory
            .instances
            .get(&instance_id)
            .map_or(1, |instance| {
                crate::vault::pricing::instance_value_cents(self, instance)
            });
        let item_name = self.player_item_name(&output_sku);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "trade_up",
                    "Trade-Up complete",
                    &format!("Received {item_name} from the contract."),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "trade_up",
                    &format!("Forged {item_name} via trade-up"),
                );
            }
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let knife_or_glove = self
                .catalog
                .sku(&output_sku)
                .is_some_and(|meta| matches!(meta.category.as_str(), "knives" | "gloves"));
            let mut event = ProgressEvent::new(ObjectiveKind::TradeUp, 1);
            event.sku = Some(output_sku.clone());
            event.source = Some("trade_up".to_string());
            event.knife_or_glove = knife_or_glove;
            event.value_cents = value_cents;
            event.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, event);
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                profile_id,
                "trade_up",
                crate::progression::armory::XP_TRADE_UP,
                now_ms,
            );
        }
        let _ = self.refresh_profile_inventory_fvm(profile_id);
        self.revision = self.revision.saturating_add(1);
        Ok(TradeUpResult {
            consumed_instance_ids: plan
                .inputs
                .iter()
                .map(|input| input.instance_id.clone())
                .collect(),
            collection: chosen_collection,
            output_instance_id: instance_id,
            output_sku: output_sku.clone(),
            output_base_id: output_base.id,
            output_rarity: output_base.rarity,
            float_micro,
            wear,
            edition,
            pattern_seed,
            pattern_label: label,
            cost_basis_cents,
            estimated_value_cents: value_cents,
            lock_until_ms,
            normalized_float_avg_micro: plan.normalized_avg_micro,
            message: format!("Received {item_name}"),
        })
    }
}
