use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use crate::cow::CowSlotIdentity;
use crate::world::World;

#[derive(Clone)]
pub(super) struct DetachedStackLot {
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) basis_cents: i64,
}

struct AccountingPartition {
    identity: CowSlotIdentity,
    escrow_extra: HashMap<String, i64>,
    detached_stacks: HashMap<String, Vec<DetachedStackLot>>,
}

/// Transient per-partition cache of venue escrow/detached inventory scans
/// used by [`World::agent_financials`]. Ignored for snapshot/equality/clone
/// semantics; refreshed lazily when a relevant partition changes.
#[derive(Default)]
pub(crate) struct AccountingIndexCache {
    wanted: Option<Arc<AccountingPartition>>,
    lots: Option<Arc<AccountingPartition>>,
    quiet: Option<Arc<AccountingPartition>>,
    rfq: Option<Arc<AccountingPartition>>,
}

pub(super) struct AccountingIndexView<'a> {
    parts: [&'a AccountingPartition; 4],
}

impl AccountingIndexView<'_> {
    pub(super) fn escrow_extra(&self, actor_id: &str) -> i64 {
        self.parts.iter().fold(0i64, |total, part| {
            total.saturating_add(part.escrow_extra.get(actor_id).copied().unwrap_or(0))
        })
    }

    pub(super) fn visit_detached_stacks(
        &self,
        actor_id: &str,
        mut visit: impl FnMut(&DetachedStackLot),
    ) {
        for part in self.parts {
            if let Some(lots) = part.detached_stacks.get(actor_id) {
                for lot in lots {
                    visit(lot);
                }
            }
        }
    }
}

impl Clone for AccountingIndexCache {
    fn clone(&self) -> Self {
        Self {
            wanted: self.wanted.clone(),
            lots: self.lots.clone(),
            quiet: self.quiet.clone(),
            rfq: self.rfq.clone(),
        }
    }
}

impl PartialEq for AccountingIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for AccountingIndexCache {}

impl fmt::Debug for AccountingIndexCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountingIndexCache")
    }
}

impl World {
    pub(super) fn accounting_index(&self) -> Option<AccountingIndexView<'_>> {
        let wanted = self.accounting_index_cache.wanted.as_deref()?;
        let lots = self.accounting_index_cache.lots.as_deref()?;
        let quiet = self.accounting_index_cache.quiet.as_deref()?;
        let rfq = self.accounting_index_cache.rfq.as_deref()?;
        if wanted.identity == self.wanted_cache_identity()
            && lots.identity == self.lots.identity()
            && quiet.identity == self.quiet.identity()
            && rfq.identity == self.rfq.identity()
        {
            Some(AccountingIndexView {
                parts: [wanted, lots, quiet, rfq],
            })
        } else {
            None
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn ensure_accounting_index_cache(&mut self) {
        let wanted_id = self.wanted_cache_identity();
        if self
            .accounting_index_cache
            .wanted
            .as_deref()
            .is_none_or(|part| part.identity != wanted_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let wanted_lower = self
                .venue_expiry_cursors
                .wanted_ads
                .as_deref()
                .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
            for (_, ad) in self
                .wanted
                .ads
                .range::<str, _>((wanted_lower, std::ops::Bound::Unbounded))
            {
                if ad.poster_profile_id.is_none() && ad.status == crate::wanted::WantedStatus::Open
                {
                    let amount = ad.escrow_remaining_cents.max(0);
                    if amount > 0 {
                        if let Some(entry) = escrow_extra.get_mut(&ad.poster_id) {
                            *entry = entry.saturating_add(amount);
                        } else {
                            escrow_extra.insert(ad.poster_id.clone(), amount);
                        }
                    }
                }
            }
            self.accounting_index_cache.wanted = Some(Arc::new(AccountingPartition {
                identity: wanted_id,
                escrow_extra,
                detached_stacks: HashMap::new(),
            }));
        }
        let lots_id = self.lots.identity();
        if self
            .accounting_index_cache
            .lots
            .as_deref()
            .is_none_or(|part| part.identity != lots_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let mut detached_stacks: HashMap<String, Vec<DetachedStackLot>> = HashMap::new();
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
                for bid in &lot.bids {
                    if bid.status == crate::lots::LotBidStatus::Active {
                        let amount = bid.amount_cents.max(0);
                        if amount > 0 {
                            if let Some(entry) = escrow_extra.get_mut(&bid.bidder_id) {
                                *entry = entry.saturating_add(amount);
                            } else {
                                escrow_extra.insert(bid.bidder_id.clone(), amount);
                            }
                        }
                    }
                }
                if lot.is_live() {
                    for item in &lot.items {
                        if item.kind == "stack" && item.qty > 0 {
                            let detached =
                                if let Some(detached) = detached_stacks.get_mut(&lot.owner_id) {
                                    detached
                                } else {
                                    detached_stacks.entry(lot.owner_id.clone()).or_default()
                                };
                            detached.push(DetachedStackLot {
                                sku: item.sku.clone(),
                                qty: item.qty,
                                basis_cents: item.cost_basis_cents.max(0),
                            });
                        }
                    }
                }
            }
            self.accounting_index_cache.lots = Some(Arc::new(AccountingPartition {
                identity: lots_id,
                escrow_extra,
                detached_stacks,
            }));
        }
        let quiet_id = self.quiet.identity();
        if self
            .accounting_index_cache
            .quiet
            .as_deref()
            .is_none_or(|part| part.identity != quiet_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let mut detached_stacks: HashMap<String, Vec<DetachedStackLot>> = HashMap::new();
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
                let locked = escrow.locked_cash_cents.max(0);
                if locked > 0 {
                    if let Some(entry) = escrow_extra.get_mut(&deal.profile_id) {
                        *entry = entry.saturating_add(locked);
                    } else {
                        escrow_extra.insert(deal.profile_id.clone(), locked);
                    }
                }
                for lot in &escrow.stack_lots {
                    if lot.qty > 0 {
                        let detached =
                            if let Some(detached) = detached_stacks.get_mut(&deal.profile_id) {
                                detached
                            } else {
                                detached_stacks.entry(deal.profile_id.clone()).or_default()
                            };
                        detached.push(DetachedStackLot {
                            sku: lot.sku.clone(),
                            qty: lot.qty,
                            basis_cents: lot.cost_basis_cents.max(0),
                        });
                    }
                }
            }
            self.accounting_index_cache.quiet = Some(Arc::new(AccountingPartition {
                identity: quiet_id,
                escrow_extra,
                detached_stacks,
            }));
        }
        let rfq_id = self.rfq.identity();
        if self
            .accounting_index_cache
            .rfq
            .as_deref()
            .is_none_or(|part| part.identity != rfq_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            for quote in self.rfq.quotes.values() {
                if quote.status == "open" {
                    let amount = quote.escrow.cash_cents.max(0);
                    if amount > 0 {
                        let entry = escrow_extra.entry(quote.provider_id.clone()).or_insert(0);
                        *entry = entry.saturating_add(amount);
                    }
                }
            }
            self.accounting_index_cache.rfq = Some(Arc::new(AccountingPartition {
                identity: rfq_id,
                escrow_extra,
                detached_stacks: HashMap::new(),
            }));
        }
    }
}
