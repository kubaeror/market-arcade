//! Prediction, Quiet indication and Armory offer activity helpers.

use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::progression::armory;
use engine::quiet::{QuietIndicationRequest, QuietIndicationSide};
use engine::world::World;

pub(in crate::harness::agent) fn prediction_buy(
    world: &mut World,
    profile: &str,
    index: u32,
    now_ms: i64,
) {
    let market_id = world
        .predictions
        .markets
        .values()
        .filter(|market| market.status == PredictionMarketStatus::Open)
        .map(|market| market.id.clone())
        .min();
    let Some(market_id) = market_id else {
        return;
    };
    let side = if index.is_multiple_of(2) {
        OutcomeSide::Yes
    } else {
        OutcomeSide::No
    };
    let _ = world.execute_prediction_trade(
        profile,
        &PredictionTradeRequest {
            market_id,
            side: side.as_str().to_string(),
            action: "buy".to_string(),
            amount_cents: Some(200),
            ..PredictionTradeRequest::default()
        },
        now_ms,
    );
}

pub(in crate::harness::agent) fn quiet_buy_indication(
    world: &mut World,
    profile: &str,
    now_ms: i64,
) -> bool {
    let Ok(indications) = world.quiet_indications(profile) else {
        return false;
    };
    let balance = world.profile(profile).map_or(0, |p| p.balances.vault_cents);
    let mut best: Option<(QuietIndicationRequest, (i64, i64))> = None;
    for indication in indications {
        if indication.side != QuietIndicationSide::Ask || indication.qty_remaining == 0 {
            continue;
        }
        // Use the existing indication/counterparty pricing as-is (never
        // rewrite market marks in the harness); verify the mark is positive
        // and bounded by the live catalog price ceiling.
        let fvm_cents = world
            .quote(&indication.sku, Some(profile))
            .map_or(0, |quote| quote.fvm_cents);
        let max_seed_price = world
            .catalog
            .skus
            .values()
            .map(|meta| meta.seed_price_cents)
            .max()
            .unwrap_or(0)
            .max(1);
        assert!(
            fvm_cents > 0 && fvm_cents <= max_seed_price.saturating_mul(2),
            "quiet indication `{}` FVM {fvm_cents} outside catalog-backed range (<= {})",
            indication.id,
            max_seed_price.saturating_mul(2)
        );
        let request = QuietIndicationRequest {
            indication_id: indication.id.clone(),
            qty: 1,
            give_instances: Vec::new(),
            give_stacks: Vec::new(),
        };
        let Ok(preview) = world.preview_quiet_indication(profile, &request) else {
            continue;
        };
        if preview.cut_cents <= 0
            || preview.profile_required_vault_cents <= 0
            || preview.profile_required_vault_cents > balance.saturating_sub(500)
        {
            continue;
        }
        let score = (preview.receive_fvm_cents, preview.cut_cents);
        let replace = best
            .as_ref()
            .is_none_or(|(existing_request, existing_score)| {
                let _ = existing_request;
                score > *existing_score
            });
        if replace {
            best = Some((request, score));
        }
    }
    let Some((request, _score)) = best else {
        return false;
    };
    let tape_before = world.tape.entries.len();
    if world
        .execute_quiet_indication(profile, &request, now_ms)
        .is_ok()
    {
        // Quiet Ledger privacy invariant: no public tape entry appears.
        assert_eq!(
            world.tape.entries.len(),
            tape_before,
            "quiet settlement must not append public tape entries"
        );
        return true;
    }
    false
}

pub(in crate::harness::agent) fn reachable_armory_offer(
    world: &World,
    profile: &str,
) -> Option<String> {
    let credits = world.armory_credits_for(profile);
    let rotation = armory::current_rotation_index(world);
    armory::armory_offers(world, rotation)
        .into_iter()
        .filter(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
        .min_by_key(|offer| offer.cost_credits)
        .map(|offer| offer.id)
}
