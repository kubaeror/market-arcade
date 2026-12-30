use domain::enums::Wallet;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::prizes::OutcomeKind;
use crate::games::state::GameOutcomeWire;
use crate::world::World;

use super::execute::{GameResultSkippedGroup, GameResultSoldGroup, push_skipped_group};
use super::preview::{GameResultItemKind, GameResultItemRef, GameResultSellRequest};
use super::refs::{NormalizedResultRef, OutcomeRefGroup, ensure_active_actor};

/// Server-authoritative opt-in auto-sell summary returned after result creation
/// when the profile has a saved `auto_sell_threshold_cents` preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameAutoSellResult {
    /// Saved opt-in threshold in cents; eligible outcomes strictly below it sell.
    pub threshold_cents: i64,
    /// Actually sold groups aggregated by SKU.
    pub sold_groups: Vec<GameResultSoldGroup>,
    /// Protected/threshold-skipped groups aggregated by SKU and reason.
    pub skipped_groups: Vec<GameResultSkippedGroup>,
    /// Total proceeds credited to the recipient Vault balance immediately.
    pub total_proceeds_cents: i64,
    /// Vault Balance after auto-sell in cents.
    pub wallet_vault_after_cents: i64,
}

struct AutoSellCandidate {
    kind: GameResultItemKind,
    item_id: String,
    sku: String,
    display_name: Option<String>,
    qty: u32,
}

fn auto_sell_skip_reason(error: &WorldError) -> String {
    match error {
        WorldError::InvalidGameRequest(detail) if detail.contains("promo purchase") => {
            "promo_purchase".to_string()
        }
        WorldError::InvalidGameRequest(detail) if detail.contains("escrowed") => {
            "escrowed".to_string()
        }
        WorldError::InvalidGameRequest(detail) if detail.contains("not a game-origin result") => {
            "not_game_origin".to_string()
        }
        other => other.code().to_string(),
    }
}

impl World {
    /// Opt-in auto-sell of newly created game outcome items (T24).
    ///
    /// Returns `Ok(None)` unless the profile saved a positive
    /// `auto_sell_threshold_cents` preference (default off) and outcomes are
    /// non-empty. Protected outcomes (promo, locked, escrowed/collateral,
    /// non-tradable, non-game-origin or unavailable buyback) are skipped with
    /// structured reasons; eligible outcomes strictly below the threshold are
    /// sold atomically through the existing exact-ref batch sell path and
    /// proceeds credit the recipient Vault balance immediately.
    ///
    /// # Errors
    ///
    /// Returns profile errors; per-outcome validation and buyback failures are
    /// reported as skipped groups instead of failing result creation.
    #[allow(clippy::too_many_lines)]
    pub fn auto_sell_game_results(
        &mut self,
        profile_id: &str,
        outcomes: &[GameOutcomeWire],
        now_ms: i64,
    ) -> Result<Option<GameAutoSellResult>, WorldError> {
        let actor = ensure_active_actor(self, profile_id)?;
        if !actor.is_profile() {
            return Ok(None);
        }
        let actor_id = actor.id.clone();
        let preferences = self.game_preferences(&actor_id)?;
        let Some(threshold_cents) = preferences.auto_sell_threshold_cents else {
            return Ok(None);
        };
        if outcomes.is_empty() {
            return Ok(None);
        }

        let mut ref_groups: Vec<OutcomeRefGroup> = Vec::new();
        for outcome in outcomes {
            let kind = match outcome.kind {
                OutcomeKind::Instance => GameResultItemKind::Instance,
                OutcomeKind::Stack => GameResultItemKind::Stack,
            };
            if let Some(existing) = ref_groups
                .iter_mut()
                .find(|entry| entry.kind == kind && entry.item_id == outcome.item_id)
            {
                existing.qty = existing.qty.saturating_add(1);
                if existing.display_name.is_none() {
                    existing.display_name.clone_from(&outcome.display_name);
                }
                continue;
            }
            ref_groups.push(OutcomeRefGroup {
                kind,
                item_id: outcome.item_id.clone(),
                sku: outcome.sku.clone(),
                display_name: outcome.display_name.clone(),
                qty: 1,
            });
        }

        let mut candidates: Vec<AutoSellCandidate> = Vec::new();
        let mut skipped_raw: Vec<(String, Option<String>, u32, String)> = Vec::new();
        for group in &ref_groups {
            let resolved_ref = NormalizedResultRef {
                kind: group.kind,
                item_id: group.item_id.clone(),
                qty: group.qty,
            };
            match self.resolve_result_ref(&actor_id, &resolved_ref) {
                Ok(resolved) => {
                    let display_name = self
                        .catalog
                        .display_name_for_sku(&resolved.sku)
                        .or_else(|| group.display_name.clone());
                    if resolved.value_cents >= threshold_cents {
                        skipped_raw.push((
                            resolved.sku,
                            display_name,
                            resolved.qty,
                            "threshold_not_met".to_string(),
                        ));
                    } else {
                        candidates.push(AutoSellCandidate {
                            kind: resolved.kind,
                            item_id: resolved.item_id,
                            sku: resolved.sku,
                            display_name,
                            qty: resolved.qty,
                        });
                    }
                }
                Err(ref_error) => {
                    let sku = ref_error.sku.unwrap_or_else(|| group.sku.clone());
                    let display_name = self
                        .catalog
                        .display_name_for_sku(&sku)
                        .or_else(|| group.display_name.clone());
                    skipped_raw.push((
                        sku,
                        display_name,
                        group.qty,
                        auto_sell_skip_reason(&ref_error.error),
                    ));
                }
            }
        }

        let ref_for_candidate = |candidate: &AutoSellCandidate| GameResultItemRef {
            kind: candidate.kind,
            item_id: candidate.item_id.clone(),
            qty: Some(match candidate.kind {
                GameResultItemKind::Instance => 1,
                GameResultItemKind::Stack => candidate.qty,
            }),
        };

        if !candidates.is_empty() {
            let preview_refs: Vec<GameResultItemRef> =
                candidates.iter().map(ref_for_candidate).collect();
            match self.sell_game_results_preview(
                &actor_id,
                &GameResultSellRequest {
                    items: preview_refs,
                    threshold_cents: None,
                },
            ) {
                Ok(preview) => {
                    let mut kept = Vec::new();
                    for candidate in candidates {
                        let line = preview
                            .lines
                            .iter()
                            .find(|line| {
                                line.kind == candidate.kind && line.item_id == candidate.item_id
                            })
                            .cloned();
                        if let Some(line) = line {
                            if let Some(error) = &line.error {
                                skipped_raw.push((
                                    candidate.sku,
                                    candidate.display_name,
                                    candidate.qty,
                                    error.code.clone(),
                                ));
                                continue;
                            }
                            if !line.selected {
                                skipped_raw.push((
                                    candidate.sku,
                                    candidate.display_name,
                                    candidate.qty,
                                    line.skip_reason.unwrap_or_else(|| "skipped".to_string()),
                                ));
                                continue;
                            }
                        }
                        kept.push(candidate);
                    }
                    candidates = kept;
                }
                Err(err) => {
                    let reason = auto_sell_skip_reason(&err);
                    for candidate in candidates.drain(..) {
                        skipped_raw.push((
                            candidate.sku,
                            candidate.display_name,
                            candidate.qty,
                            reason.clone(),
                        ));
                    }
                }
            }
        }

        let mut sold_groups = Vec::new();
        let mut total_proceeds_cents = 0_i64;
        let mut wallet_vault_after_cents = self.venue_balance(&actor_id, Wallet::Vault);
        if !candidates.is_empty() {
            let sell_refs: Vec<GameResultItemRef> =
                candidates.iter().map(ref_for_candidate).collect();
            match self.sell_game_results_to_vault(
                &actor_id,
                &GameResultSellRequest {
                    items: sell_refs,
                    threshold_cents: None,
                },
                now_ms,
            ) {
                Ok(result) => {
                    sold_groups.extend(result.sold_groups);
                    skipped_raw.extend(
                        result
                            .skipped_groups
                            .into_iter()
                            .map(|group| (group.sku, group.display_name, group.qty, group.reason)),
                    );
                    total_proceeds_cents = result.total_proceeds_cents;
                    wallet_vault_after_cents = result.wallet_vault_after_cents;
                }
                Err(err) => {
                    let reason = auto_sell_skip_reason(&err);
                    for candidate in candidates {
                        skipped_raw.push((
                            candidate.sku,
                            candidate.display_name,
                            candidate.qty,
                            reason.clone(),
                        ));
                    }
                }
            }
        }
        let mut skipped_groups = Vec::new();
        for (sku, display_name, qty, reason) in skipped_raw {
            push_skipped_group(&mut skipped_groups, &sku, display_name, qty, &reason);
        }
        Ok(Some(GameAutoSellResult {
            threshold_cents,
            sold_groups,
            skipped_groups,
            total_proceeds_cents,
            wallet_vault_after_cents,
        }))
    }
}
