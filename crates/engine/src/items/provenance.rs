//! Provenance, public Pedigree timelines and future featured hooks. Only rare
//! and expensive instances are eligible; Quiet Desk transfers never appear in
//! public pedigree.

mod activation;
mod cert;
mod types;

pub use activation::{
    MAX_PROVENANCE_ACTIVATIONS_PER_TICK, MAX_PROVENANCE_PENDING_QUEUE, PROVENANCE_SCAN_BATCH,
};
pub use types::*;

use crate::error::WorldError;
use crate::mib::MibSignal;
use domain::enums::Venue;
use domain::format_usd_cents;

fn push_entry(entries: &mut Vec<PedigreeEntry>, entry: PedigreeEntry) {
    entries.push(entry);
    if entries.len() > MAX_PEDIGREE_ENTRIES {
        let overflow = entries.len() - MAX_PEDIGREE_ENTRIES;
        entries.drain(0..overflow);
    }
}

fn venue_label(venue: Venue) -> &'static str {
    match venue {
        Venue::Market => "Market",
        Venue::VaultRetail => "VAULT730",
        Venue::VaultBuyback => "VAULT730 Buyback",
        Venue::Exchange => "Exchange",
        Venue::Wanted => "Wanted Board",
        Venue::Otc => "OTC",
        Venue::Quiet => "Quiet Desk",
        Venue::Bundle => "Bundle Lot",
        Venue::Auction => "Auction",
        Venue::Liquidation => "Liquidation",
    }
}

/// Public handle for an actor (profile name when known, actor id otherwise).
#[must_use]
pub fn actor_handle(world: &crate::world::World, actor_id: &str) -> String {
    world
        .profile(actor_id)
        .map_or_else(|| actor_id.to_string(), |profile| profile.name.clone())
}

impl crate::world::World {
    /// Current FVM for a SKU (0 when unknown).
    #[must_use]
    pub fn sku_fvm_cents(&self, sku: &str) -> i64 {
        self.market
            .skus
            .get(sku)
            .map(|state| state.fvm_cents.max(1))
            .or_else(|| {
                self.market
                    .seeds
                    .get(sku)
                    .map(|seed| seed.seed_price_cents.max(1))
            })
            .unwrap_or(1)
    }

    /// Whether `sku` satisfies the rarity-class AND FVM-threshold provenance
    /// eligibility rules.
    #[must_use]
    pub fn sku_is_provenance_eligible(&self, sku: &str) -> bool {
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        let rules = &self.rules.provenance;
        rules.eligible_rarities.iter().any(|r| r == &meta.rarity)
            && rules
                .eligible_classes
                .iter()
                .any(|class| class == &meta.provenance_class)
            && self.sku_fvm_cents(sku) >= rules.min_fvm_cents
    }

    /// Activates provenance on an instance when it first becomes eligible.
    fn activate_instance_provenance(&mut self, instance_id: &str) -> Result<bool, WorldError> {
        let Some(instance) = self.inventory.instances.get(instance_id) else {
            return Err(WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            });
        };
        let sku = instance.sku.clone();
        if !self.sku_is_provenance_eligible(&sku) {
            return Ok(false);
        }
        let now = self.world_time_ms;
        let owner_handle = actor_handle(self, &instance.owner_id);
        let needs_activation = self
            .inventory
            .instances
            .get(instance_id)
            .is_some_and(|instance| !instance.provenance.eligible);
        if needs_activation {
            let instance = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            instance.provenance.eligible = true;
            instance.provenance.activated_at_ms = Some(now);
            if !instance.provenance.backfilled {
                instance.provenance.backfilled = true;
                let seq = instance
                    .provenance
                    .entries
                    .last()
                    .map_or(1, |entry| entry.seq.saturating_add(1));
                push_entry(
                    &mut instance.provenance.entries,
                    PedigreeEntry {
                        seq,
                        at_ms: now,
                        kind: "activated".to_string(),
                        venue: None,
                        price_cents: None,
                        owner_id: owner_handle,
                        buyer_id: None,
                        seller_id: None,
                        container_sku: None,
                        big_pull: false,
                        note: "Provenance activated; earlier public history remains on the Global Tape"
                            .to_string(),
                    },
                );
            }
        }
        Ok(true)
    }

    /// Ensures an existing instance's provenance state is up to date and
    /// returns whether it is eligible.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn ensure_instance_provenance(&mut self, instance_id: &str) -> Result<bool, WorldError> {
        self.activate_instance_provenance(instance_id)
    }

    /// Records a public provenance creation event (`minted`, `unboxed`,
    /// `forged`, `crafted`) on an instance. Common items are untouched.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    #[allow(clippy::too_many_arguments)]
    pub fn record_creation_provenance(
        &mut self,
        instance_id: &str,
        kind: &str,
        container_sku: Option<&str>,
        big_pull: bool,
        note: &str,
        actor_id: &str,
    ) -> Result<bool, WorldError> {
        if !self.activate_instance_provenance(instance_id)? {
            return Ok(false);
        }
        let now = self.world_time_ms;
        let owner_handle = actor_handle(self, actor_id);
        let instance = self
            .inventory
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
        let seq = instance
            .provenance
            .entries
            .last()
            .map_or(1, |entry| entry.seq.saturating_add(1));
        push_entry(
            &mut instance.provenance.entries,
            PedigreeEntry {
                seq,
                at_ms: now,
                kind: kind.to_string(),
                venue: None,
                price_cents: None,
                owner_id: owner_handle,
                buyer_id: None,
                seller_id: None,
                container_sku: container_sku.map(str::to_string),
                big_pull,
                note: note.to_string(),
            },
        );
        Ok(true)
    }

    /// Records a **public** venue trade on an instance. Quiet Desk transfers
    /// are ignored so they can never leak into public pedigree.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn record_public_trade_pedigree(
        &mut self,
        instance_id: &str,
        venue: Venue,
        price_cents: i64,
        buyer_id: &str,
        seller_id: &str,
    ) -> Result<bool, WorldError> {
        if venue == Venue::Quiet {
            return Ok(false);
        }
        if !self.activate_instance_provenance(instance_id)? {
            return Ok(false);
        }
        let now = self.world_time_ms;
        let buyer_handle = actor_handle(self, buyer_id);
        let seller_handle = actor_handle(self, seller_id);
        let note = format!(
            "Traded on {} at {} (buyer {}, seller {})",
            venue_label(venue),
            format_usd_cents(price_cents),
            buyer_handle,
            seller_handle
        );
        let instance = self
            .inventory
            .instances
            .get_mut(instance_id)
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
        let seq = instance
            .provenance
            .entries
            .last()
            .map_or(1, |entry| entry.seq.saturating_add(1));
        push_entry(
            &mut instance.provenance.entries,
            PedigreeEntry {
                seq,
                at_ms: now,
                kind: "trade".to_string(),
                venue: Some(venue),
                price_cents: Some(price_cents),
                owner_id: buyer_handle.clone(),
                buyer_id: Some(buyer_handle),
                seller_id: Some(seller_handle),
                container_sku: None,
                big_pull: false,
                note,
            },
        );
        Ok(true)
    }

    /// Future hook: marks an eligible instance as `Featured` (Gazette/Newsroom,
    /// record sales, Vault Awards). Adds one pedigree entry and bounded premium.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn mark_instance_featured(
        &mut self,
        instance_id: &str,
        note: &str,
    ) -> Result<bool, WorldError> {
        if !self.activate_instance_provenance(instance_id)? {
            return Ok(false);
        }
        let owner_id = self
            .inventory
            .instances
            .get(instance_id)
            .map(|instance| instance.owner_id.clone())
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
        let already = self
            .inventory
            .instances
            .get(instance_id)
            .is_some_and(|instance| instance.provenance.featured);
        if already {
            return Ok(false);
        }
        let owner_handle = actor_handle(self, &owner_id);
        let now = self.world_time_ms;
        let sku = {
            let instance = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            instance.provenance.featured = true;
            let seq = instance
                .provenance
                .entries
                .last()
                .map_or(1, |entry| entry.seq.saturating_add(1));
            push_entry(
                &mut instance.provenance.entries,
                PedigreeEntry {
                    seq,
                    at_ms: now,
                    kind: "featured".to_string(),
                    venue: None,
                    price_cents: None,
                    owner_id: owner_handle,
                    buyer_id: None,
                    seller_id: None,
                    container_sku: None,
                    big_pull: false,
                    note: note.to_string(),
                },
            );
            instance.sku.clone()
        };
        let _ = self.refresh_sku_attribute_premium(&sku)?;
        self.emit_mib(MibSignal::AttentionSignal {
            sku: Some(sku),
            score_bps: 6_000,
            reason: "featured_pedigree".to_string(),
            related_id: Some(instance_id.to_string()),
        });
        Ok(true)
    }

    /// Bounded provenance premium (bps) currently applicable to an instance.
    #[must_use]
    pub fn provenance_premium_bps(&self, instance_id: &str) -> i64 {
        let Some(instance) = self.inventory.instances.get(instance_id) else {
            return 0;
        };
        let rules = &self.rules.provenance;
        let total_cap = i64::try_from(
            rules
                .premium_caps_bps
                .get("total_cap")
                .copied()
                .unwrap_or(1_500),
        )
        .unwrap_or(1_500);
        let val_cap = self.rules.valuation.fvm.attribute_premium_cap_bps.max(0);
        let mut total = 0i64;
        if let Some(cert) = &instance.provenance.certificate {
            total = total.saturating_add(cert.premium_bps);
        }
        if instance.provenance.featured {
            let featured = rules
                .premium_caps_bps
                .get("featured")
                .copied()
                .unwrap_or(500);
            total = total.saturating_add(i64::try_from(featured).unwrap_or(500));
        }
        total.clamp(0, total_cap.min(val_cap.max(0)))
    }

    /// Refreshes the per-SKU FVM attribute premium hook to the highest
    /// provenance premium among instances of that SKU (capped by config).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs.
    pub fn refresh_sku_attribute_premium(&mut self, sku: &str) -> Result<i64, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let mut max_premium = 0i64;
        for instance in self.inventory.instances.values() {
            if instance.sku == sku && instance.provenance.eligible {
                let premium = self.provenance_premium_bps(&instance.id);
                max_premium = max_premium.max(premium);
            }
        }
        if max_premium == 0
            && self
                .market
                .skus
                .get(sku)
                .is_some_and(|state| state.attribute_premium_bps == 0)
        {
            Ok(0)
        } else {
            self.set_attribute_premium_hook(sku, max_premium)
        }
    }

    /// Lazily activates provenance when the instance first became eligible
    /// and returns the public pedigree view. The activation marker is written
    /// at most once and the world revision is bumped when activation occurs.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn instance_pedigree(&mut self, instance_id: &str) -> Result<PedigreeView, WorldError> {
        self.refresh_instance_pedigree(instance_id)
            .map(|(view, _)| view)
    }

    /// Returns whether a read of `instance_id` would lazily activate
    /// provenance (the one-time eligibility backfill). Read-only handlers can
    /// use this to skip the mutating commit path when nothing would change.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn pedigree_needs_activation(&self, instance_id: &str) -> Result<bool, WorldError> {
        let instance = self.inventory.instances.get(instance_id).ok_or_else(|| {
            WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            }
        })?;
        Ok(self.sku_is_provenance_eligible(&instance.sku) && !instance.provenance.eligible)
    }

    /// Builds the public pedigree view without mutating world state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn pedigree_view(&self, instance_id: &str) -> Result<PedigreeView, WorldError> {
        let instance = self.inventory.instances.get(instance_id).ok_or_else(|| {
            WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            }
        })?;
        let premium_bps = self.provenance_premium_bps(instance_id);
        Ok(PedigreeView {
            instance_id: instance.id.clone(),
            sku: instance.sku.clone(),
            eligible: instance.provenance.eligible,
            activated_at_ms: instance.provenance.activated_at_ms,
            certificate: instance.provenance.certificate.clone(),
            featured: instance.provenance.featured,
            premium_bps,
            entries: instance.provenance.entries.clone(),
        })
    }

    /// Lazily activates eligible provenance and returns `(view, changed)`
    /// where `changed` is true only when this call performed the one-time
    /// activation/backfill. Read-only endpoints can persist when changed.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn refresh_instance_pedigree(
        &mut self,
        instance_id: &str,
    ) -> Result<(PedigreeView, bool), WorldError> {
        let Some(instance) = self.inventory.instances.get(instance_id) else {
            return Err(WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            });
        };
        let before = instance.provenance.eligible;
        let eligible_sku = self.activate_instance_provenance(instance_id)?;
        let after = self
            .inventory
            .instances
            .get(instance_id)
            .is_some_and(|instance| instance.provenance.eligible);
        let changed = eligible_sku && !before && after;
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        let view = self.pedigree_view(instance_id)?;
        Ok((view, changed))
    }
}
