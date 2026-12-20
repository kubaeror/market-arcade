//! Offline Report: bounded per-profile summary of what happened during an
//! offline catch-up (balances, P&L, fills, expiries, alerts, news, regimes,
//! liquidations, quiet leaks and locker/armory events).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::market::OrderSide;
use crate::profile::Balances;
use crate::world::World;

/// Baseline captured when a session starts before offline catch-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineBaseline {
    pub profile_id: String,
    pub start_world_ms: i64,
    pub end_world_ms: i64,
    pub start_real_ms: i64,
    pub elapsed_real_ms: i64,
    pub balances: Balances,
    pub escrow: Balances,
    pub inventory_fvm_cents: i64,
    pub inventory_cost_basis_cents: i64,
    pub prediction_value_cents: i64,
    pub debt_cents: i64,
    pub net_worth_cents: i64,
    pub external_inflow_cents: i64,
    pub realized_profit_cents: i64,
}

/// One fill involving the profile during catch-up.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineFill {
    pub tape_id: u64,
    pub at_ms: i64,
    pub sku: String,
    pub qty: u64,
    pub unit_price_cents: i64,
    pub gross_cents: i64,
    pub venue: String,
    pub side: Option<String>,
    pub role: String,
    pub fee_cents: i64,
    pub big_print: bool,
}

/// Aggregated ledger movement by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineLedgerSummary {
    pub count: u64,
    pub net_cents: i64,
}

/// Compact notification row kept in the report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineNotification {
    pub id: u64,
    pub at_ms: i64,
    pub world_time_ms: i64,
    pub kind: String,
    pub title: String,
    pub message: String,
}

/// Compact headline row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineHeadline {
    pub id: String,
    pub category: String,
    pub channel: String,
    pub headline: String,
    pub world_time_ms: i64,
    #[serde(default)]
    pub gazette_issue: Option<u64>,
}

/// Regime/index point captured in the window.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineRegimePoint {
    pub at_ms: i64,
    pub index_value_micros: i64,
    pub change_24h_bps: i64,
    pub regime: String,
}

/// Public quiet leak row (never private ledger details).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfflineQuietLeak {
    pub id: String,
    pub at_ms: i64,
    pub sku: String,
    pub tier: String,
    pub headline: String,
}

/// Full Offline Report stored as the latest report per profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct OfflineReport {
    #[serde(default)]
    pub profile_id: String,
    #[serde(default)]
    pub generated_at_ms: i64,
    #[serde(default)]
    pub elapsed_real_ms: i64,
    #[serde(default)]
    pub elapsed_game_ms: i64,
    #[serde(default)]
    pub ticks: u64,
    #[serde(default)]
    pub start_world_ms: i64,
    #[serde(default)]
    pub end_world_ms: i64,
    #[serde(default)]
    pub balances_before: Balances,
    #[serde(default)]
    pub balances_after: Balances,
    #[serde(default)]
    pub escrow_before: Balances,
    #[serde(default)]
    pub escrow_after: Balances,
    #[serde(default)]
    pub net_worth_before_cents: i64,
    #[serde(default)]
    pub net_worth_after_cents: i64,
    #[serde(default)]
    pub inventory_value_before_cents: i64,
    #[serde(default)]
    pub inventory_value_after_cents: i64,
    #[serde(default)]
    pub inventory_cost_basis_before_cents: i64,
    #[serde(default)]
    pub inventory_cost_basis_after_cents: i64,
    #[serde(default)]
    pub prediction_value_before_cents: i64,
    #[serde(default)]
    pub prediction_value_after_cents: i64,
    #[serde(default)]
    pub debt_before_cents: i64,
    #[serde(default)]
    pub debt_after_cents: i64,
    #[serde(default)]
    pub external_inflow_delta_cents: i64,
    #[serde(default)]
    pub realized_pnl_delta_cents: i64,
    #[serde(default)]
    pub unrealized_pnl_delta_cents: i64,
    #[serde(default)]
    pub fees_paid_cents: i64,
    #[serde(default)]
    pub fills: Vec<OfflineFill>,
    #[serde(default)]
    pub ledger_summary: BTreeMap<String, OfflineLedgerSummary>,
    #[serde(default)]
    pub expired_offers: Vec<String>,
    #[serde(default)]
    pub expired_wanted: Vec<String>,
    #[serde(default)]
    pub ended_lots: Vec<String>,
    #[serde(default)]
    pub watchlist_alerts: Vec<OfflineNotification>,
    #[serde(default)]
    pub promos: Vec<String>,
    #[serde(default)]
    pub index_history: Vec<OfflineRegimePoint>,
    #[serde(default)]
    pub regime_changes: Vec<String>,
    #[serde(default)]
    pub headlines: Vec<OfflineHeadline>,
    #[serde(default)]
    pub gazette_issues: Vec<u64>,
    #[serde(default)]
    pub armory_events: Vec<String>,
    #[serde(default)]
    pub liquidation_events: Vec<String>,
    #[serde(default)]
    pub margin_events: Vec<String>,
    #[serde(default)]
    pub quiet_leaks: Vec<OfflineQuietLeak>,
    #[serde(default)]
    pub locker_events: Vec<String>,
    #[serde(default)]
    pub notifications: Vec<OfflineNotification>,
    #[serde(default)]
    pub acknowledged: bool,
}

impl World {
    pub(crate) fn offline_profile_inventory_cost_basis(&self, profile_id: &str) -> i64 {
        let mut total = 0i64;
        for instance in self.inventory.instances.values() {
            if instance.owner_id == profile_id {
                total = total.saturating_add(instance.cost_basis_cents.max(0));
            }
        }
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == profile_id && stack.qty > 0 {
                total = total.saturating_add(stack.cost_basis_total_cents.max(0));
            }
        }
        total
    }

    /// Captures a baseline for the profile before offline ticks run.
    pub fn capture_offline_baseline(
        &mut self,
        profile_id: &str,
        start_world_ms: i64,
        end_world_ms: i64,
        start_real_ms: i64,
        elapsed_real_ms: i64,
    ) -> OfflineBaseline {
        let _ = self.refresh_profile_inventory_fvm(profile_id);
        let (balances, escrow, inventory_fvm, prediction_value, debt, net_worth, external) =
            self.profile(profile_id).map_or(
                (Balances::default(), Balances::default(), 0, 0, 0, 0, 0),
                |profile| {
                    (
                        profile.balances,
                        profile.escrow,
                        profile.inventory_fvm_cents,
                        profile.prediction_value_cents,
                        profile.debt_cents,
                        profile.net_worth_cents(),
                        profile.external_inflow_cents,
                    )
                },
            );
        let realized = self
            .player_progression(profile_id)
            .map_or(0, |state| state.stats.realized_profit_cents);
        let cost_basis = self.offline_profile_inventory_cost_basis(profile_id);
        OfflineBaseline {
            profile_id: profile_id.to_string(),
            start_world_ms,
            end_world_ms,
            start_real_ms,
            elapsed_real_ms,
            balances,
            escrow,
            inventory_fvm_cents: inventory_fvm,
            inventory_cost_basis_cents: cost_basis,
            prediction_value_cents: prediction_value,
            debt_cents: debt,
            net_worth_cents: net_worth,
            external_inflow_cents: external,
            realized_profit_cents: realized,
        }
    }

    /// Builds and stores the bounded latest Offline Report for a profile.
    #[allow(clippy::too_many_lines)]
    pub fn build_and_store_offline_report(
        &mut self,
        baseline: &OfflineBaseline,
        now_real_ms: i64,
    ) -> OfflineReport {
        let profile_id = baseline.profile_id.clone();
        let start = baseline.start_world_ms;
        let end = self.world_time_ms.max(baseline.end_world_ms);
        let _ = self.refresh_profile_inventory_fvm(&profile_id);
        let profile = self.profile(&profile_id).cloned();
        let balances_after = profile.as_ref().map_or(Balances::default(), |p| p.balances);
        let escrow_after = profile.as_ref().map_or(Balances::default(), |p| p.escrow);
        let inventory_fvm_after = profile.as_ref().map_or(0, |p| p.inventory_fvm_cents);
        let prediction_after = profile.as_ref().map_or(0, |p| p.prediction_value_cents);
        let debt_after = profile.as_ref().map_or(0, |p| p.debt_cents);
        let net_worth_after = profile
            .as_ref()
            .map_or(0, crate::profile::Profile::net_worth_cents);
        let external_after = profile.as_ref().map_or(0, |p| p.external_inflow_cents);
        let cost_basis_after = self.offline_profile_inventory_cost_basis(&profile_id);
        let realized_after = self
            .player_progression(&profile_id)
            .map_or(0, |state| state.stats.realized_profit_cents);
        let unrealized_before = baseline
            .inventory_fvm_cents
            .saturating_add(baseline.prediction_value_cents)
            .saturating_sub(baseline.inventory_cost_basis_cents);
        let unrealized_after = inventory_fvm_after
            .saturating_add(prediction_after)
            .saturating_sub(cost_basis_after);
        let mut fills = Vec::new();
        for entry in &self.tape.entries {
            if entry.world_time_ms <= start || entry.world_time_ms > end {
                continue;
            }
            let (role, fee) = if entry.buyer_id == profile_id {
                ("buyer", 0)
            } else if entry.seller_id == profile_id {
                ("seller", entry.fee_cents)
            } else {
                continue;
            };
            fills.push(OfflineFill {
                tape_id: entry.id,
                at_ms: entry.world_time_ms,
                sku: entry.sku.clone(),
                qty: entry.qty,
                unit_price_cents: entry.unit_price_cents,
                gross_cents: entry.gross_cents,
                venue: entry.venue.as_str().to_string(),
                side: entry.side.map(|side| match side {
                    OrderSide::Buy => "buy".to_string(),
                    OrderSide::Sell => "sell".to_string(),
                }),
                role: role.to_string(),
                fee_cents: fee,
                big_print: entry.big_print,
            });
        }
        if fills.len() > 200 {
            let overflow = fills.len() - 200;
            fills.drain(0..overflow);
        }
        let mut ledger_summary: BTreeMap<String, OfflineLedgerSummary> = BTreeMap::new();
        let mut fees_paid = 0i64;
        for entry in &self.ledger {
            if entry.profile_id != profile_id
                || entry.world_time_ms <= start
                || entry.world_time_ms > end
            {
                continue;
            }
            let key = format!("{:?}", entry.kind);
            let slot = ledger_summary.entry(key).or_default();
            slot.count = slot.count.saturating_add(1);
            slot.net_cents = slot.net_cents.saturating_add(entry.amount_cents);
            if matches!(
                entry.kind,
                crate::ledger::LedgerKind::Fee | crate::ledger::LedgerKind::CreditFee
            ) && entry.amount_cents < 0
            {
                fees_paid = fees_paid.saturating_add(entry.amount_cents.saturating_neg());
            }
        }
        let mut expired_offers = Vec::new();
        for offer in self.exchange.offers.values() {
            if offer.involves_profile(&profile_id)
                && offer.status == crate::exchange::OfferStatus::Expired
                && offer.expires_at_ms > start
                && offer.expires_at_ms <= end
            {
                expired_offers.push(offer.id.clone());
            }
        }
        let mut expired_wanted = Vec::new();
        for ad in self.wanted.ads.values() {
            if ad.poster_profile_id.as_deref() == Some(profile_id.as_str())
                && ad.status == crate::wanted::WantedStatus::Expired
                && ad.expires_at_ms > start
                && ad.expires_at_ms <= end
            {
                expired_wanted.push(ad.id.clone());
            }
        }
        let mut ended_lots = Vec::new();
        for lot in self.lots.lots.values() {
            if (lot.owner_profile_id.as_deref() == Some(profile_id.as_str())
                || lot.bids.iter().any(|bid| {
                    bid.bidder_id == profile_id && bid.status == crate::lots::LotBidStatus::Won
                }))
                && lot.end_at_ms > start
                && lot.end_at_ms <= end
            {
                ended_lots.push(format!("{}:{}", lot.id, lot.status.as_str()));
            }
        }
        let mut notifications = Vec::new();
        if let Some(profile) = &profile {
            for note in &profile.notifications {
                if note.world_time_ms <= start || note.world_time_ms > end {
                    continue;
                }
                notifications.push(OfflineNotification {
                    id: note.id,
                    at_ms: note.at_ms,
                    world_time_ms: note.world_time_ms,
                    kind: note.kind.clone(),
                    title: note.title.clone(),
                    message: note.message.clone(),
                });
            }
        }
        if notifications.len() > 80 {
            let overflow = notifications.len() - 80;
            notifications.drain(0..overflow);
        }
        let watchlist_alerts: Vec<OfflineNotification> = notifications
            .iter()
            .filter(|note| note.kind.starts_with("watchlist_"))
            .cloned()
            .collect();
        let mut promos: Vec<String> = Vec::new();
        for promo in &self.vault.promos {
            if promo.created_at_ms > start
                && promo.created_at_ms <= end
                && profile
                    .as_ref()
                    .is_some_and(|profile| profile.watchlist.contains(&promo.sku))
            {
                promos.push(format!(
                    "{} {} {} ({} bps)",
                    promo.id, promo.sku, promo.kind, promo.discount_bps
                ));
            }
        }
        let index_history: Vec<OfflineRegimePoint> = self
            .bots
            .index_history
            .iter()
            .filter(|point| point.at_ms > start && point.at_ms <= end)
            .map(|point| OfflineRegimePoint {
                at_ms: point.at_ms,
                index_value_micros: point.index_value_micros,
                change_24h_bps: point.change_24h_bps,
                regime: point.regime.clone(),
            })
            .collect();
        let regime_changes: Vec<String> = self
            .bots
            .regime
            .changes
            .iter()
            .filter(|change| change.at_ms > start && change.at_ms <= end)
            .map(|change| {
                format!(
                    "{} -> {} at {} (index {}, 24h {} bps)",
                    change.from,
                    change.to,
                    change.at_ms,
                    change.index_value_micros,
                    change.change_24h_bps
                )
            })
            .collect();
        let mut headlines = Vec::new();
        for article in &self.world_events.articles {
            if article.world_time_ms > start && article.world_time_ms <= end {
                headlines.push(OfflineHeadline {
                    id: article.id.clone(),
                    category: article.category.clone(),
                    channel: article.channel.clone(),
                    headline: article.headline.clone(),
                    world_time_ms: article.world_time_ms,
                    gazette_issue: article.gazette_issue,
                });
            }
        }
        headlines.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        headlines.truncate(20);
        let gazette_issues: Vec<u64> = self
            .world_events
            .gazette_issues
            .iter()
            .filter(|issue| issue.published_at_ms > start && issue.published_at_ms <= end)
            .map(|issue| issue.issue_number)
            .collect();
        let mut armory_events = Vec::new();
        if let Some(state) = self.player_progression(&profile_id) {
            for pass in &state.armory.passes {
                if pass.activated_at_ms > start && pass.activated_at_ms <= end {
                    armory_events.push(format!("pass {} activated", pass.id));
                }
            }
            for redemption in &state.armory.redemptions {
                if redemption.world_time_ms > start && redemption.world_time_ms <= end {
                    armory_events.push(format!(
                        "redeemed {} x {} for {} credits",
                        redemption.qty, redemption.sku, redemption.cost_credits
                    ));
                }
            }
        }
        for rotation in &self.progression.armory.rotation_history {
            if rotation.observed_at_ms > start && rotation.observed_at_ms <= end {
                armory_events.push(format!("rotation {} started", rotation.rotation_index));
            }
        }
        let mut margin_events = Vec::new();
        let mut liquidation_events = Vec::new();
        if let Some(account) = self.credit.accounts.get(&profile_id) {
            for entry in &account.history {
                if entry.at_ms > start && entry.at_ms <= end {
                    match entry.kind.as_str() {
                        "margin_call" | "margin_cure" => {
                            margin_events.push(format!("{} {}", entry.kind, entry.note));
                        }
                        "liquidation" => {
                            liquidation_events.push(format!(
                                "liquidation {} cents ({} bps) {}",
                                entry.amount_cents, entry.ltv_bps, entry.note
                            ));
                        }
                        _ => {}
                    }
                }
            }
        }
        let quiet_leaks: Vec<OfflineQuietLeak> = self
            .quiet
            .leaks
            .iter()
            .filter(|leak| leak.at_ms > start && leak.at_ms <= end)
            .map(|leak| OfflineQuietLeak {
                id: leak.id.clone(),
                at_ms: leak.at_ms,
                sku: leak.sku.clone(),
                tier: leak.tier.as_str().to_string(),
                headline: leak.headline.clone(),
            })
            .collect();
        let mut locker_events = Vec::new();
        if let Some(profile) = &profile {
            for entry in &profile.journal {
                if entry.world_time_ms > start
                    && entry.world_time_ms <= end
                    && (entry.kind.contains("locker") || entry.kind.contains("auto_file"))
                {
                    locker_events.push(entry.text.clone());
                }
            }
        }
        let report = OfflineReport {
            profile_id,
            generated_at_ms: now_real_ms,
            elapsed_real_ms: baseline.elapsed_real_ms,
            elapsed_game_ms: end.saturating_sub(start),
            ticks: self.ticks_between(start, end),
            start_world_ms: start,
            end_world_ms: end,
            balances_before: baseline.balances,
            balances_after,
            escrow_before: baseline.escrow,
            escrow_after,
            net_worth_before_cents: baseline.net_worth_cents,
            net_worth_after_cents: net_worth_after,
            inventory_value_before_cents: baseline.inventory_fvm_cents,
            inventory_value_after_cents: inventory_fvm_after,
            inventory_cost_basis_before_cents: baseline.inventory_cost_basis_cents,
            inventory_cost_basis_after_cents: cost_basis_after,
            prediction_value_before_cents: baseline.prediction_value_cents,
            prediction_value_after_cents: prediction_after,
            debt_before_cents: baseline.debt_cents,
            debt_after_cents: debt_after,
            external_inflow_delta_cents: external_after
                .saturating_sub(baseline.external_inflow_cents),
            realized_pnl_delta_cents: realized_after.saturating_sub(baseline.realized_profit_cents),
            unrealized_pnl_delta_cents: unrealized_after.saturating_sub(unrealized_before),
            fees_paid_cents: fees_paid,
            fills,
            ledger_summary,
            expired_offers,
            expired_wanted,
            ended_lots,
            watchlist_alerts,
            promos,
            index_history,
            regime_changes,
            headlines,
            gazette_issues,
            armory_events,
            liquidation_events,
            margin_events,
            quiet_leaks,
            locker_events,
            notifications,
            acknowledged: false,
        };
        self.offline_reports
            .insert(baseline.profile_id.clone(), report.clone());
        report
    }

    /// Marks the latest Offline Report acknowledged.
    pub fn ack_offline_report(&mut self, profile_id: &str) -> Option<OfflineReport> {
        let report = self.offline_reports.get_mut(profile_id)?;
        report.acknowledged = true;
        let cloned = report.clone();
        self.revision = self.revision.saturating_add(1);
        Some(cloned)
    }

    /// Latest stored Offline Report for a profile.
    #[must_use]
    pub fn latest_offline_report(&self, profile_id: &str) -> Option<OfflineReport> {
        self.offline_reports.get(profile_id).cloned()
    }
}
