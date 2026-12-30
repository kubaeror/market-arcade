use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::world::World;

/// Per-SKU real supply/float read model derived from the supply ledger plus
/// storage location flags (escrow/lock/collateral subsets).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SkuSupplyFloatView {
    /// SKU id.
    pub sku: String,
    /// Cumulative minted units.
    pub minted_units: u64,
    /// Cumulative burned units.
    pub burned_units: u64,
    /// Live units (`minted - burned`).
    pub live_units: u64,
    /// Live player-owned units.
    pub player_units: u64,
    /// Live agent/bot-owned units.
    pub agent_units: u64,
    /// Live house-owned units (including Vault Retail Book stock).
    pub house_units: u64,
    /// Live other-venue-owned units.
    pub venue_units: u64,
    /// Live concrete unique instances (subset of `live_units`).
    pub unique_units: u64,
    /// Live units currently held in venue escrow (order/iceberg/lot/Quiet).
    pub escrowed_units: u64,
    /// Live units with an active time lock (subset; may overlap escrow).
    pub locked_units: u64,
    /// Live units pledged as credit collateral (subset).
    pub collateral_units: u64,
    /// Live non-house circulating units (`live - house`).
    pub float_units: u64,
    /// Recorded deterministic lazy house baseline capacity plan.
    pub lazy_baseline_units: u64,
}

/// World-wide aggregate supply ledger read model for metrics/dashboards.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SupplyLedgerSummary {
    /// Number of SKUs with recorded ledger counters.
    pub skus: usize,
    /// Cumulative minted units across all SKUs.
    pub minted_units: u64,
    /// Cumulative burned units across all SKUs.
    pub burned_units: u64,
    /// Live units across all SKUs.
    pub live_units: u64,
    /// Live player-owned units.
    pub player_units: u64,
    /// Live agent/bot-owned units.
    pub agent_units: u64,
    /// Live house-owned units.
    pub house_units: u64,
    /// Live other-venue-owned units.
    pub venue_units: u64,
    /// Live concrete unique instances.
    pub unique_units: u64,
    /// Live units held in venue escrow.
    pub escrowed_units: u64,
    /// Live units with an active time lock.
    pub locked_units: u64,
    /// Live units pledged as credit collateral.
    pub collateral_units: u64,
    /// Live non-house circulating units (`live - house`).
    pub float_units: u64,
}

impl World {
    /// Computes `(escrowed, locked, collateral)` live-unit subset counts for
    /// one SKU across all item storage locations: inventory, Market order/
    /// iceberg escrow lots, live Lot House positions and Quiet deal escrow
    /// lots. Unique instances in venue escrow remain in inventory with an
    /// escrow marker so they are counted once.
    #[allow(clippy::too_many_lines)]
    fn supply_storage_unit_flags(&self, sku: &str) -> (u64, u64, u64) {
        let now = self.world_time_ms;
        let mut escrowed = 0u64;
        let mut locked = 0u64;
        let mut collateral = 0u64;
        for instance in self.inventory.instances.values() {
            if instance.sku != sku {
                continue;
            }
            if instance.escrow_order_id.is_some() {
                escrowed = escrowed.saturating_add(1);
            }
            if instance.collateral_id.is_some() {
                collateral = collateral.saturating_add(1);
            }
            if instance.is_locked_for_optional(now, None) {
                locked = locked.saturating_add(1);
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.sku != sku || stack.qty == 0 {
                continue;
            }
            if stack.collateral_id.is_some() {
                collateral = collateral.saturating_add(stack.qty);
            }
            if stack.is_locked_for_optional(now, None) {
                locked = locked.saturating_add(stack.qty);
            }
        }
        for order in self.market.orders.values() {
            for lot in &order.escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        for iceberg in self.market.icebergs.values() {
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        let lots_lower = self
            .venue_expiry_cursors
            .lots_live
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, lot) in self
            .lots
            .lots
            .range::<str, _>((lots_lower, std::ops::Bound::Unbounded))
        {
            if !lot.is_live() {
                continue;
            }
            for item in &lot.items {
                if item.kind != "stack" || item.sku != sku || item.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(item.qty);
                if item.collateral_id.is_some() {
                    collateral = collateral.saturating_add(item.qty);
                }
                if item.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(item.qty);
                }
            }
        }
        let quiet_lower = self
            .venue_expiry_cursors
            .quiet_deals
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, deal) in self
            .quiet
            .deals
            .range::<str, _>((quiet_lower, std::ops::Bound::Unbounded))
        {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for lot in &escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.collateral_id.is_some() {
                    collateral = collateral.saturating_add(lot.qty);
                }
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        for quote in self.rfq.quotes.values() {
            for lot in &quote.escrow.stack_lots {
                if lot.sku != sku || lot.qty == 0 {
                    continue;
                }
                escrowed = escrowed.saturating_add(lot.qty);
                if lot.unlock_at_ms.is_some_and(|until| until > now) {
                    locked = locked.saturating_add(lot.qty);
                }
            }
        }
        (escrowed, locked, collateral)
    }

    /// Real ledger-derived supply/float view for one SKU.
    #[must_use]
    pub fn supply_float_view(&self, sku: &str) -> SkuSupplyFloatView {
        let (escrowed_units, locked_units, collateral_units) = self.supply_storage_unit_flags(sku);
        self.supply_float_view_with_flags(sku, escrowed_units, locked_units, collateral_units)
    }

    /// Builds a compact per-SKU storage subset flag map with one pass over
    /// all item storage (used by bulk/read-model/tick callers).
    #[must_use]
    pub fn supply_storage_flag_map(&self) -> BTreeMap<String, (u64, u64, u64)> {
        let mut out: BTreeMap<String, (u64, u64, u64)> = BTreeMap::new();
        self.scan_storage_flags(|sku, escrow, lock, coll| {
            let entry = out.entry(sku.to_string()).or_insert((0, 0, 0));
            entry.0 = entry.0.saturating_add(escrow);
            entry.1 = entry.1.saturating_add(lock);
            entry.2 = entry.2.saturating_add(coll);
        });
        out
    }

    #[allow(clippy::too_many_lines)]
    fn scan_storage_flags(&self, mut add: impl FnMut(&str, u64, u64, u64)) {
        let now = self.world_time_ms;
        for instance in self.inventory.instances.values() {
            let escrow = u64::from(instance.escrow_order_id.is_some());
            let coll = u64::from(instance.collateral_id.is_some());
            let lock = u64::from(instance.unlock_at_ms.is_some_and(|until| until > now));
            if escrow > 0 || coll > 0 || lock > 0 {
                add(&instance.sku, escrow, lock, coll);
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.qty == 0 {
                continue;
            }
            let coll = u64::from(stack.collateral_id.is_some()).saturating_mul(stack.qty);
            let lock = u64::from(stack.unlock_at_ms.is_some_and(|until| until > now))
                .saturating_mul(stack.qty);
            if coll > 0 || lock > 0 {
                add(&stack.sku, 0, lock, coll);
            }
        }
        for order in self.market.orders.values() {
            if order.escrow.stack_lots.is_empty() {
                continue;
            }
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
            }
        }
        for iceberg in self.market.icebergs.values() {
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
            }
        }
        let lots_lower = self
            .venue_expiry_cursors
            .lots_live
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, lot) in self
            .lots
            .lots
            .range::<str, _>((lots_lower, std::ops::Bound::Unbounded))
        {
            if !lot.is_live() {
                continue;
            }
            for item in &lot.items {
                if item.kind != "stack" || item.qty == 0 {
                    continue;
                }
                let coll = u64::from(item.collateral_id.is_some()).saturating_mul(item.qty);
                let lock = u64::from(item.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(item.qty);
                add(&item.sku, item.qty, lock, coll);
            }
        }
        let quiet_lower = self
            .venue_expiry_cursors
            .quiet_deals
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        for (_, deal) in self
            .quiet
            .deals
            .range::<str, _>((quiet_lower, std::ops::Bound::Unbounded))
        {
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for lot in &escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let coll = u64::from(lot.collateral_id.is_some()).saturating_mul(lot.qty);
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, coll);
            }
        }
        for quote in self.rfq.quotes.values() {
            for lot in &quote.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let lock = u64::from(lot.unlock_at_ms.is_some_and(|until| until > now))
                    .saturating_mul(lot.qty);
                add(&lot.sku, lot.qty, lock, 0);
            }
        }
    }

    /// Real ledger-derived supply/float view for one SKU using explicit
    /// storage subset flags (from [`Self::supply_storage_flag_map`]).
    #[must_use]
    pub fn supply_float_view_with_flags(
        &self,
        sku: &str,
        escrowed_units: u64,
        locked_units: u64,
        collateral_units: u64,
    ) -> SkuSupplyFloatView {
        let supply = self
            .supply_ledger
            .sku_supply(sku)
            .cloned()
            .unwrap_or_default();
        let live_units = supply.live_units();
        SkuSupplyFloatView {
            sku: sku.to_string(),
            minted_units: supply.minted_units,
            burned_units: supply.burned_units,
            live_units,
            player_units: supply.player_units,
            agent_units: supply.agent_units,
            house_units: supply.house_units,
            venue_units: supply.venue_units,
            unique_units: supply.unique_units,
            escrowed_units,
            locked_units,
            collateral_units,
            float_units: live_units.saturating_sub(supply.house_units),
            lazy_baseline_units: supply.lazy_house_issued_units,
        }
    }

    /// Real ledger-derived supply/float views for a bounded set of SKUs using
    /// one storage scan shared across all entries.
    #[must_use]
    pub fn supply_float_views_for_skus(
        &self,
        skus: &[String],
    ) -> BTreeMap<String, SkuSupplyFloatView> {
        let mut wanted_index: SelectedSkuMap<'_> = SelectedSkuMap::default();
        wanted_index.reserve(skus.len());
        for (index, sku) in skus.iter().enumerate() {
            wanted_index.entry(sku.as_str()).or_insert(index);
        }
        let mut flags: Vec<(u64, u64, u64)> = vec![(0, 0, 0); skus.len()];
        self.scan_storage_flags(|sku, escrow, lock, coll| {
            if let Some(&index) = wanted_index.get(sku) {
                let entry = &mut flags[index];
                entry.0 = entry.0.saturating_add(escrow);
                entry.1 = entry.1.saturating_add(lock);
                entry.2 = entry.2.saturating_add(coll);
            }
        });
        let mut out = BTreeMap::new();
        for sku in skus {
            let (escrow, lock, coll) = wanted_index
                .get(sku.as_str())
                .and_then(|&index| flags.get(index).copied())
                .unwrap_or((0, 0, 0));
            out.insert(
                sku.clone(),
                self.supply_float_view_with_flags(sku, escrow, lock, coll),
            );
        }
        out
    }

    /// World-wide aggregate supply/float ledger view.
    #[must_use]
    pub fn supply_ledger_summary(&self) -> SupplyLedgerSummary {
        let flags = self.supply_storage_flag_map();
        let mut out = SupplyLedgerSummary {
            skus: self.supply_ledger.skus.len(),
            ..SupplyLedgerSummary::default()
        };
        for (sku, supply) in &self.supply_ledger.skus {
            let (escrowed, locked, collateral) = flags.get(sku).copied().unwrap_or((0, 0, 0));
            out.minted_units = out.minted_units.saturating_add(supply.minted_units);
            out.burned_units = out.burned_units.saturating_add(supply.burned_units);
            out.live_units = out.live_units.saturating_add(supply.live_units());
            out.player_units = out.player_units.saturating_add(supply.player_units);
            out.agent_units = out.agent_units.saturating_add(supply.agent_units);
            out.house_units = out.house_units.saturating_add(supply.house_units);
            out.venue_units = out.venue_units.saturating_add(supply.venue_units);
            out.unique_units = out.unique_units.saturating_add(supply.unique_units);
            out.escrowed_units = out.escrowed_units.saturating_add(escrowed);
            out.locked_units = out.locked_units.saturating_add(locked);
            out.collateral_units = out.collateral_units.saturating_add(collateral);
            out.float_units = out
                .float_units
                .saturating_add(supply.live_units().saturating_sub(supply.house_units));
        }
        out
    }
}

/// Fast local hasher for the bounded selected-SKU membership table used by
/// bulk float views (word-at-a-time over internal SKU ids; lookup-only map).
#[derive(Default)]
pub(super) struct SelectedSkuHasher(u64);

impl std::hash::Hasher for SelectedSkuHasher {
    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> 32)
    }

    fn write(&mut self, bytes: &[u8]) {
        let mut hash = self.0 ^ 0xCBF2_9CE4_8422_2325u64 ^ u64::try_from(bytes.len()).unwrap_or(0);
        let (chunks, remainder) = bytes.as_chunks::<8>();
        for chunk in chunks {
            let word = u64::from_le_bytes(*chunk);
            hash = (hash ^ word).wrapping_mul(0x0000_0100_0000_01B3);
            hash = hash.rotate_left(27);
        }
        if !remainder.is_empty() {
            let mut tail = [0u8; 8];
            tail[..remainder.len()].copy_from_slice(remainder);
            let word = u64::from_le_bytes(tail);
            hash = (hash ^ word).wrapping_mul(0x0000_0100_0000_01B3);
        }
        self.0 = hash;
    }

    fn write_u8(&mut self, byte: u8) {
        self.0 = (self.0 ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    }

    fn write_usize(&mut self, value: usize) {
        self.write(&u64::try_from(value).unwrap_or(u64::MAX).to_le_bytes());
    }
}

type SelectedSkuMap<'a> =
    std::collections::HashMap<&'a str, usize, std::hash::BuildHasherDefault<SelectedSkuHasher>>;
