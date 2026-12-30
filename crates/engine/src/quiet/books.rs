//! Quiet Desk access gating, deterministic counterparty books and private
//! indications.

use domain::enums::TradePlatform;
use std::collections::{BTreeMap, BTreeSet};

use domain::enums::ContactId;
use domain::rng::StreamRng;

use super::books_state::{QuietCounterpartyInventoryView, QuietCounterpartyItemView};
use super::state::{QuietArchetype, QuietCounterparty, QuietIndication, QuietIndicationSide};
use crate::error::WorldError;
use crate::vault::floats::draw_unique_float_attributes_with_fallback;
use crate::vault::unique::sku_is_floatless_unique;

/// Cipher contact id gating the Quiet Desk.
pub const QUIET_CONTACT: ContactId = ContactId::CipherNowak;
/// Perk name gating the Quiet Desk.
pub const QUIET_PERK: &str = "Quiet Desk";

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

impl crate::world::World {
    /// Requires Cipher unlocked at the Quiet Desk perk level, returning the
    /// trust level.
    ///
    /// # Errors
    ///
    /// Returns `contact_locked` or `trust_too_low`.
    pub fn require_quiet_access(&self, profile_id: &str) -> Result<u8, WorldError> {
        if self.profile(profile_id).is_some() {
            return self.require_contact_service(profile_id, QUIET_CONTACT, QUIET_PERK);
        }
        if self.venue_accounts.accounts.contains_key(profile_id) {
            // Simulation bots trade through the same private books under a
            // deterministic synthetic Cipher clearance (L3).
            return Ok(3);
        }
        Err(WorldError::ProfileNotFound)
    }

    /// Quiet exposure state for a profile (defaults to zero).
    #[must_use]
    pub fn quiet_exposure_state(&self, profile_id: &str) -> super::state::QuietExposureState {
        self.quiet
            .exposures
            .get(profile_id)
            .cloned()
            .unwrap_or(super::state::QuietExposureState {
                exposure: 0,
                cooling_off: false,
                last_decay_day: u64::try_from(self.world_time_ms.div_euclid(86_400_000))
                    .unwrap_or(0),
                penalty_bps: 0,
                leak_count: 0,
            })
    }

    /// Tick-safe helper to ensure exposure state exists for a profile.
    pub(super) fn ensure_exposure_entry(
        &mut self,
        profile_id: &str,
    ) -> &mut super::state::QuietExposureState {
        let day = u64::try_from(self.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        self.quiet
            .exposures
            .entry(profile_id.to_string())
            .or_insert(super::state::QuietExposureState {
                exposure: 0,
                cooling_off: false,
                last_decay_day: day,
                penalty_bps: 0,
                leak_count: 0,
            })
    }

    /// Seeds deterministic private counterparty books and inventories once.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn ensure_quiet_books(&mut self) {
        if self.quiet.books_seeded {
            return;
        }
        let mut stackables: Vec<(String, i64)> = self
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                meta.stackable && self.is_sku_tradable(id) && meta.seed_price_cents <= 3_000
            })
            .map(|(id, meta)| (id.clone(), meta.seed_price_cents.max(1)))
            .collect();
        stackables.sort();
        if stackables.len() < 4 {
            stackables = self
                .catalog
                .skus
                .iter()
                .filter(|(id, meta)| meta.stackable && self.is_sku_tradable(id))
                .map(|(id, meta)| (id.clone(), meta.seed_price_cents.max(1)))
                .collect();
            stackables.sort();
        }
        let mut uniques: Vec<(String, crate::catalog_index::SkuMeta)> = self
            .catalog
            .skus
            .iter()
            .filter(|(id, meta)| {
                !meta.stackable && self.is_sku_tradable(id) && meta.seed_price_cents <= 8_000
            })
            .map(|(id, meta)| (id.clone(), meta.clone()))
            .collect();
        if uniques.len() < 5 {
            uniques = self
                .catalog
                .skus
                .iter()
                .filter(|(id, meta)| !meta.stackable && self.is_sku_tradable(id))
                .map(|(id, meta)| (id.clone(), meta.clone()))
                .collect();
        }
        uniques.sort_by(|a, b| a.0.cmp(&b.0));
        let labels = ["Q-A1", "Q-B2", "Q-C3", "Q-D4", "Q-E5"];
        for (index, archetype) in QuietArchetype::ALL.into_iter().enumerate() {
            let serial = index + 1;
            let id = format!("qc_{serial}");
            let label = labels[index].to_string();
            let actor_id = format!("quiet_{id}");
            let now_ms = self.world_time_ms;
            if crate::economy::ensure_funded_venue_seed_account(self, &actor_id, now_ms).is_err() {
                continue;
            }
            let capital_cents = self.venue_balance(&actor_id, domain::enums::Wallet::Vault);
            let mut rng = StreamRng::derive(self.seed, "quiet_books", fnv1a(id.as_bytes()));
            if !stackables.is_empty() {
                for pick_index in 0..2 {
                    let base = if index * 2 + pick_index < stackables.len() {
                        index * 2 + pick_index
                    } else {
                        usize::try_from(rng.below(stackables.len() as u64)).unwrap_or(0)
                    };
                    let (sku, price) = stackables[base % stackables.len()].clone();
                    let qty = 60 + rng.below(60);
                    let basis = i64::try_from(qty).unwrap_or(1).saturating_mul(price);
                    let _ =
                        self.mint_stack(&actor_id, &sku, qty, basis, "quiet_private", None, None);
                }
            }
            for pick_index in 0..2 {
                if uniques.is_empty() {
                    break;
                }
                let base = (index * 2 + pick_index) % uniques.len();
                let (sku, meta) = uniques[base].clone();
                let count = 4u64;
                let mut seen_attrs: BTreeSet<(i64, u32)> = BTreeSet::new();
                for _ in 0..count {
                    let (float_micro, seed) = draw_unique_float_attributes_with_fallback(
                        &mut rng,
                        meta.min_float_micro,
                        meta.max_float_micro,
                        meta.wear.as_deref(),
                        50_000,
                        250_000,
                        |float, seed| seen_attrs.contains(&(float, seed)),
                    );
                    let (float_micro, seed) =
                        crate::vault::unique::normalize_unique_attributes(&meta, float_micro, seed);
                    seen_attrs.insert((float_micro, seed));
                    let id = self.mint_instance(
                        &actor_id,
                        &sku,
                        float_micro,
                        meta.wear.clone(),
                        meta.edition.clone(),
                        meta.seed_price_cents.max(1),
                        "quiet_private",
                        None,
                        None,
                    );
                    if let Ok(instance_id) = id {
                        let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                            &self.catalog,
                            &meta,
                            &sku,
                            seed,
                        );
                        self.apply_instance_attributes(&instance_id, seed, tier, label);
                    }
                }
            }
            self.quiet.counterparties.insert(
                id.clone(),
                QuietCounterparty {
                    id,
                    label,
                    actor_id,
                    archetype,
                    capital_cents,
                },
            );
        }
        self.quiet.books_seeded = true;
    }

    /// Ensures active indications exist, generating a new deterministic round
    /// when none remain.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn ensure_quiet_indications(&mut self) {
        self.ensure_quiet_books();
        let now = self.world_time_ms;
        self.quiet
            .indications
            .retain(|_, indication| indication.qty_remaining > 0 && indication.expires_at_ms > now);
        if !self.quiet.indications.is_empty() {
            return;
        }
        self.quiet.indication_round = self.quiet.indication_round.saturating_add(1);
        let round = self.quiet.indication_round;
        let config = self.rules.quiet_desk.clone();
        let buy_min = config
            .buy_premium_range_bps
            .first()
            .copied()
            .unwrap_or(10_200);
        let buy_max = config
            .buy_premium_range_bps
            .last()
            .copied()
            .unwrap_or(12_500);
        let sell_min = config
            .sell_discount_range_bps
            .first()
            .copied()
            .unwrap_or(8_000);
        let sell_max = config
            .sell_discount_range_bps
            .last()
            .copied()
            .unwrap_or(9_800);
        let expiry_ms = i64::try_from(self.rules.offer_expiry_ms).unwrap_or(43_200_000);
        let stackables = self.quiet_indication_stackables();
        let counterparties: Vec<QuietCounterparty> =
            self.quiet.counterparties.values().cloned().collect();
        let now_ms = self.world_time_ms;
        let mut counterparty_by_actor: crate::util::FastHashMap<&str, Vec<usize>> =
            crate::util::FastHashMap::default();
        for (index, counterparty) in counterparties.iter().enumerate() {
            counterparty_by_actor
                .entry(counterparty.actor_id.as_str())
                .or_default()
                .push(index);
        }
        let mut held_stackables_by_cp: Vec<BTreeMap<String, u64>> =
            vec![BTreeMap::new(); counterparties.len()];
        let mut held_uniques_by_cp: Vec<BTreeMap<String, u64>> =
            vec![BTreeMap::new(); counterparties.len()];
        for stack in self.inventory.stacks.values() {
            if stack.qty == 0 {
                continue;
            }
            let Some(indices) = counterparty_by_actor.get(stack.owner_id.as_str()) else {
                continue;
            };
            if !self.is_sku_tradable(&stack.sku)
                || stack.is_locked_for(now_ms, TradePlatform::NonMarket)
                || stack.is_collateral()
            {
                continue;
            }
            for &index in indices {
                *held_stackables_by_cp[index]
                    .entry(stack.sku.clone())
                    .or_insert(0) += stack.qty;
            }
        }
        for instance in self.inventory.instances.values() {
            let Some(indices) = counterparty_by_actor.get(instance.owner_id.as_str()) else {
                continue;
            };
            if !self.is_sku_tradable(&instance.sku)
                || instance.is_escrowed()
                || instance.is_locked_for(now_ms, TradePlatform::NonMarket)
            {
                continue;
            }
            for &index in indices {
                *held_uniques_by_cp[index]
                    .entry(instance.sku.clone())
                    .or_insert(0) += 1;
            }
        }
        for (index, counterparty) in counterparties.iter().enumerate() {
            let mut rng = StreamRng::derive(
                self.seed,
                "quiet_indications",
                fnv1a(counterparty.id.as_bytes())
                    .wrapping_add(round.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
            );
            // Ask: counterparty sells one of its held SKUs.
            let held_stackables = &held_stackables_by_cp[index];
            let held_uniques = &held_uniques_by_cp[index];
            let mut ask_choices: Vec<(String, bool, u64)> = Vec::new();
            for (sku, qty) in held_stackables {
                ask_choices.push((sku.clone(), true, *qty));
            }
            for (sku, qty) in held_uniques {
                ask_choices.push((sku.clone(), false, *qty));
            }
            ask_choices.sort_by(|a, b| a.0.cmp(&b.0));
            if !ask_choices.is_empty() {
                let index = usize::try_from(rng.below(ask_choices.len() as u64)).unwrap_or(0);
                let (sku, stackable, available) = ask_choices[index].clone();
                let max_qty = if stackable {
                    available.min(25)
                } else {
                    available.min(3)
                };
                let qty = 1 + rng.below(max_qty.max(1)).min(max_qty.saturating_sub(1));
                let pct = rng
                    .range_i64(buy_min.min(buy_max), buy_max.max(buy_min).saturating_add(1))
                    .clamp(1_000, 30_000);
                let serial = self.quiet.next_indication_serial;
                self.quiet.next_indication_serial = serial.saturating_add(1);
                let id = format!("qind_{serial:06}");
                self.quiet.indications.insert(
                    id.clone(),
                    QuietIndication {
                        id,
                        counterparty_id: counterparty.id.clone(),
                        label: counterparty.label.clone(),
                        side: QuietIndicationSide::Ask,
                        display_name: self.catalog.display_name_for_sku(&sku),
                        sku,
                        stackable,
                        qty_total: qty,
                        qty_remaining: qty,
                        pct_bps: pct,
                        created_at_ms: now,
                        expires_at_ms: now.saturating_add(expiry_ms),
                    },
                );
            }
            // Bid: counterparty bids for a cheap stackable SKU.
            if !stackables.is_empty() {
                let index = usize::try_from(rng.below(stackables.len() as u64)).unwrap_or(0);
                let sku = stackables[index % stackables.len()].clone();
                let qty = 1 + rng.below(20);
                let pct = rng
                    .range_i64(
                        sell_min.min(sell_max),
                        sell_max.max(sell_min).saturating_add(1),
                    )
                    .clamp(1_000, 30_000);
                let serial = self.quiet.next_indication_serial;
                self.quiet.next_indication_serial = serial.saturating_add(1);
                let id = format!("qind_{serial:06}");
                self.quiet.indications.insert(
                    id.clone(),
                    QuietIndication {
                        id,
                        counterparty_id: counterparty.id.clone(),
                        label: counterparty.label.clone(),
                        side: QuietIndicationSide::Bid,
                        display_name: self.catalog.display_name_for_sku(&sku),
                        sku,
                        stackable: true,
                        qty_total: qty,
                        qty_remaining: qty,
                        pct_bps: pct,
                        created_at_ms: now,
                        expires_at_ms: now.saturating_add(expiry_ms),
                    },
                );
            }
        }
    }

    /// Lists active private indications visible to a Cipher-unlocked profile.
    ///
    /// # Errors
    ///
    /// Returns structured contact gate errors.
    pub fn quiet_indications(&self, profile_id: &str) -> Result<Vec<QuietIndication>, WorldError> {
        self.require_quiet_access(profile_id)?;
        let now = self.world_time_ms;
        let mut items: Vec<QuietIndication> = self
            .quiet
            .indications
            .values()
            .filter(|indication| {
                indication.qty_remaining > 0
                    && indication.expires_at_ms > now
                    && self.is_sku_tradable(&indication.sku)
            })
            .cloned()
            .collect();
        items.sort_by(|a, b| {
            a.side
                .as_str()
                .cmp(b.side.as_str())
                .then_with(|| b.pct_bps.cmp(&a.pct_bps))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(items)
    }

    /// Lists the private counterparties and their available inventory for a
    /// Cipher-unlocked profile so the Quiet deal builder can pick received
    /// items. Requires the Quiet Desk gate.
    ///
    /// # Errors
    ///
    /// Returns structured contact gate errors.
    pub fn quiet_counterparty_inventories(
        &self,
        profile_id: &str,
    ) -> Result<Vec<QuietCounterpartyInventoryView>, WorldError> {
        self.require_quiet_access(profile_id)?;
        let now = self.world_time_ms;
        let mut views = Vec::new();
        for counterparty in self.quiet.counterparties.values() {
            let mut items = Vec::new();
            for instance in self.inventory.instances.values() {
                if instance.owner_id != counterparty.actor_id
                    || instance.is_escrowed()
                    || instance.is_locked_for(now, TradePlatform::NonMarket)
                    || instance.is_collateral()
                    || !self.is_sku_tradable(&instance.sku)
                {
                    continue;
                }
                let fvm = self.venue_unit_fvm_cents(&instance.sku, Some(&instance.id));
                let floatless = self
                    .catalog
                    .sku(&instance.sku)
                    .is_some_and(sku_is_floatless_unique);
                items.push(QuietCounterpartyItemView {
                    kind: "instance".to_string(),
                    instance_id: Some(instance.id.clone()),
                    display_name: self.catalog.display_name_for_sku(&instance.sku),
                    sku: instance.sku.clone(),
                    qty: 1,
                    float_micro: if floatless {
                        None
                    } else {
                        Some(instance.float_micro)
                    },
                    floatless,
                    wear: instance.wear.clone(),
                    edition: instance.edition.clone(),
                    pattern_tier: if floatless {
                        None
                    } else {
                        instance.pattern_tier.clone()
                    },
                    sticker_count: crate::items::stickers::sticker_slots_used(self, instance)
                        .into(),
                    fvm_cents: fvm,
                });
            }
            let mut stacks = BTreeMap::<String, u64>::new();
            for stack in self.inventory.stacks.values() {
                if stack.owner_id == counterparty.actor_id
                    && stack.qty > 0
                    && self.is_sku_tradable(&stack.sku)
                    && !stack.is_locked_for(now, TradePlatform::NonMarket)
                    && !stack.is_collateral()
                {
                    *stacks.entry(stack.sku.clone()).or_insert(0) += stack.qty;
                }
            }
            for (sku, qty) in stacks {
                let fvm = self.venue_unit_fvm_cents(&sku, None);
                items.push(QuietCounterpartyItemView {
                    kind: "stack".to_string(),
                    instance_id: None,
                    display_name: self.catalog.display_name_for_sku(&sku),
                    sku: sku.clone(),
                    qty,
                    float_micro: None,
                    floatless: false,
                    wear: None,
                    edition: None,
                    pattern_tier: None,
                    sticker_count: 0,
                    fvm_cents: fvm,
                });
            }
            items.sort_by(|a, b| a.kind.cmp(&b.kind).then_with(|| a.sku.cmp(&b.sku)));
            views.push(QuietCounterpartyInventoryView {
                id: counterparty.id.clone(),
                label: counterparty.label.clone(),
                archetype: counterparty.archetype,
                capital_cents: counterparty.capital_cents,
                items,
            });
        }
        views.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(views)
    }

    /// Counterparty order-book helper used by test/tooling to find desk
    /// inventory; returns holdings SKU/qty for a counterparty label or id.
    #[must_use]
    pub fn quiet_counterparty_holdings(&self, counterparty_id: &str) -> BTreeMap<String, u64> {
        let Some(counterparty) = self.quiet.counterparties.get(counterparty_id) else {
            return BTreeMap::new();
        };
        let mut holdings = BTreeMap::new();
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == counterparty.actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && self.is_sku_tradable(&stack.sku)
            {
                *holdings.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
        for instance in self.inventory.instances.values() {
            if instance.owner_id == counterparty.actor_id
                && !instance.is_escrowed()
                && self.is_sku_tradable(&instance.sku)
            {
                *holdings.entry(instance.sku.clone()).or_insert(0) += 1;
            }
        }
        holdings
    }
}
