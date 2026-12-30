//! Provenance eligibility (rare & expensive only), pedigree entries, Quiet
//! Desk privacy, certification fees/caps/trust gating, tiers and one-time rule.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{ContactId, Difficulty, Venue};
use engine::items::provenance::CertificateTier;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
const COMMON: &str = "skin-24736fc09703_fn_normal";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn mint(world: &mut World, profile: &str, sku: &str, float: i64) -> String {
    world
        .mint_instance(
            profile,
            sku,
            float,
            Some("fn".into()),
            Some("normal".into()),
            500,
            "test",
            None,
            None,
        )
        .expect("mint")
}

fn unlock_iris(world: &mut World, profile: &str, level: u8) {
    let iris = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::IrisChen)
        .expect("iris");
    iris.unlocked = true;
    iris.level = level;
}

#[test]
fn eligibility_is_limited_to_rare_and_expensive_and_backfills_once() {
    let (mut world, profile) = setup("Provenance");
    assert!(!world.sku_is_provenance_eligible(COMMON));
    assert!(world.sku_is_provenance_eligible(KNIFE));
    let common_id = mint(&mut world, &profile, COMMON, 100_000);
    let knife_id = mint(&mut world, &profile, KNIFE, 50_000);
    // Common items never gain pedigree or certification.
    assert!(
        !world
            .record_creation_provenance(&common_id, "unboxed", None, false, "Common drop", &profile)
            .expect("common provenance")
    );
    let common_view = world.instance_pedigree(&common_id).expect("view");
    assert!(!common_view.eligible);
    assert!(common_view.entries.is_empty());
    let common_preview = world
        .preview_curator_certification(&profile, &common_id)
        .expect("preview");
    assert!(!common_preview.eligible);
    assert!(!common_preview.can_certify);
    assert_eq!(
        common_preview.reason.as_deref(),
        Some("provenance_ineligible")
    );
    assert_eq!(
        world
            .curator_certify(&profile, &common_id, T0)
            .expect_err("common cert")
            .code(),
        "provenance_ineligible"
    );
    // Eligible instance gets activation + creation entry with BIG PULL flag.
    assert!(
        world
            .record_creation_provenance(
                &knife_id,
                "unboxed",
                Some("crate-4669_stack"),
                true,
                "Unboxed by Tester",
                &profile
            )
            .expect("knife provenance")
    );
    let view = world.instance_pedigree(&knife_id).expect("view");
    assert!(view.eligible);
    assert!(view.activated_at_ms.is_some());
    assert_eq!(view.entries.len(), 2);
    assert_eq!(view.entries[0].kind, "activated");
    assert_eq!(view.entries[1].kind, "unboxed");
    assert!(view.entries[1].big_pull);
    assert_eq!(
        view.entries[1].container_sku.as_deref(),
        Some("crate-4669_stack")
    );
    // When eligibility flips later, backfill/activation is recorded exactly once.
    let later_id = mint(&mut world, &profile, KNIFE, 300_000);
    world.rules.provenance.min_fvm_cents = 10_000_000;
    assert!(
        !world
            .ensure_instance_provenance(&later_id)
            .expect("not yet eligible")
    );
    world.rules.provenance.min_fvm_cents = 5_000;
    assert!(
        world
            .ensure_instance_provenance(&later_id)
            .expect("activate")
    );
    let once = world.instance_pedigree(&later_id).expect("view");
    assert_eq!(once.entries.len(), 1);
    assert_eq!(once.entries[0].kind, "activated");
    assert!(
        world
            .ensure_instance_provenance(&later_id)
            .expect("idempotent")
    );
    assert_eq!(
        world
            .instance_pedigree(&later_id)
            .expect("view")
            .entries
            .len(),
        1
    );
}

#[test]
fn quiet_desk_transfers_never_appear_in_public_pedigree() {
    let (mut world, profile) = setup("Quiet");
    let knife_id = mint(&mut world, &profile, KNIFE, 50_000);
    let buyer = world
        .create_profile("Buyer", Difficulty::Standard, None, T0)
        .expect("buyer")
        .id;
    assert!(
        world
            .record_creation_provenance(&knife_id, "minted", None, false, "Minted", &profile)
            .expect("mint provenance")
    );
    let before = world
        .instance_pedigree(&knife_id)
        .expect("view")
        .entries
        .len();
    assert!(
        !world
            .record_public_trade_pedigree(&knife_id, Venue::Quiet, 99_999, &buyer, &profile)
            .expect("quiet ignored")
    );
    assert!(
        !world
            .record_public_trade_pedigree(&knife_id, Venue::Quiet, 1, &profile, &buyer)
            .expect("quiet ignored")
    );
    let quiet_view = world.instance_pedigree(&knife_id).expect("view");
    assert_eq!(quiet_view.entries.len(), before);
    assert!(
        quiet_view
            .entries
            .iter()
            .all(|entry| entry.venue != Some(Venue::Quiet))
    );
    assert!(
        quiet_view
            .entries
            .iter()
            .all(|entry| !entry.note.contains("Quiet"))
    );
    // A subsequent public venue trade records normally with venue/price/handles.
    assert!(
        world
            .record_public_trade_pedigree(&knife_id, Venue::VaultRetail, 56_000, &buyer, &profile)
            .expect("public trade")
    );
    let view = world.instance_pedigree(&knife_id).expect("view");
    assert_eq!(view.entries.len(), before + 1);
    let entry = view.entries.last().expect("last");
    assert_eq!(entry.venue, Some(Venue::VaultRetail));
    assert_eq!(entry.price_cents, Some(56_000));
    assert_eq!(entry.owner_id, "Buyer");
    assert_eq!(entry.buyer_id.as_deref(), Some("Buyer"));
    assert_eq!(entry.seller_id.as_deref(), Some("Quiet"));
    assert!(
        view.entries
            .iter()
            .all(|entry| entry.venue != Some(Venue::Quiet))
    );
}

#[test]
fn certification_fee_covers_premium_and_buyback_uplift_for_every_tier() {
    let (mut world, profile) = setup("PremiumInvariant");
    unlock_iris(&mut world, &profile, 3);
    // Masterwork (ruby pattern + low float), Choice (low float), Verified.
    let master = mint(&mut world, &profile, KNIFE, 50_000);
    if let Some(instance) = world.inventory.instances.get_mut(&master) {
        instance.pattern_tier = Some("ruby".into());
        instance.pattern_label = Some("Ruby".into());
    }
    let choice = mint(&mut world, &profile, KNIFE, 150_000);
    let verified = mint(&mut world, &profile, KNIFE, 500_000);
    for id in [master, choice, verified] {
        let instance = world
            .inventory
            .instances
            .get(&id)
            .expect("instance")
            .clone();
        let quote_before =
            engine::vault::instance_quote(&world, &instance, Some(&profile)).expect("quote before");
        let preview = world
            .preview_curator_certification(&profile, &id)
            .expect("preview");
        assert!(preview.can_certify, "{:?}: {preview:?}", preview.reason);
        let fvm_uplift =
            engine::vault::pricing::apply_premium(preview.fvm_cents, preview.premium_bps)
                - preview.fvm_cents;
        assert!(
            preview.fee_cents >= fvm_uplift,
            "{:?}: fee {} below FVM premium uplift {}",
            preview.tier,
            preview.fee_cents,
            fvm_uplift
        );
        let premium_base = world.certification_premium_base_cents(&instance.sku, preview.fvm_cents);
        assert_eq!(
            preview.fee_cents,
            world.certification_fee_cents_for_premium_base(
                preview.fvm_cents,
                premium_base,
                preview.premium_bps
            )
        );
        let result = world
            .curator_certify(&profile, &id, T0)
            .expect("certification succeeds");
        assert_eq!(result.fee_cents, preview.fee_cents);
        let certified = world
            .inventory
            .instances
            .get(&id)
            .expect("certified")
            .clone();
        let quote_after =
            engine::vault::instance_quote(&world, &certified, Some(&profile)).expect("quote after");
        if let (Some(before), Some(after)) = (quote_before.buyback_cents, quote_after.buyback_cents)
        {
            assert!(
                after.saturating_sub(before) <= preview.fee_cents,
                "{:?}: buyback uplift {} exceeds fee {}",
                preview.tier,
                after - before,
                preview.fee_cents
            );
        }
    }
}

#[test]
fn certification_fee_covers_buyback_uplift_when_reference_far_exceeds_fvm() {
    let (mut world, profile) = setup("ReferenceEdge");
    unlock_iris(&mut world, &profile, 3);
    let id = mint(&mut world, &profile, KNIFE, 50_000);
    let fvm = world.sku_fvm_cents(KNIFE).max(1);
    let seed_price = world
        .market
        .seeds
        .get(KNIFE)
        .map_or(fvm, |seed| seed.seed_price_cents.max(1));
    let target_reference = seed_price.saturating_mul(2).max(fvm.saturating_mul(2));
    {
        let state = world.market.ensure_state(KNIFE).expect("market state");
        state.reference_price_cents = target_reference;
        state.reference_anchor_cents = target_reference;
        state.fvm_cents = fvm;
        state.fvm_tick_start_cents = fvm;
    }
    let reference = world.market_reference_price(KNIFE).expect("reference");
    let current_fvm = world.sku_fvm_cents(KNIFE).max(1);
    assert!(
        i128::from(reference) * 88 > i128::from(current_fvm) * 100,
        "fixture requires reference {reference} > FVM {current_fvm} / 0.88"
    );
    let instance = world
        .inventory
        .instances
        .get(&id)
        .expect("instance")
        .clone();
    let quote_before =
        engine::vault::instance_quote(&world, &instance, Some(&profile)).expect("quote before");
    let preview = world
        .preview_curator_certification(&profile, &id)
        .expect("preview");
    assert!(preview.can_certify, "{:?}: {preview:?}", preview.reason);
    assert_eq!(
        preview.fee_cents,
        world.certification_fee_cents_for_premium_base(
            preview.fvm_cents,
            reference,
            preview.premium_bps
        )
    );
    let result = world
        .curator_certify(&profile, &id, T0)
        .expect("certification succeeds");
    assert_eq!(result.fee_cents, preview.fee_cents);
    let certified = world
        .inventory
        .instances
        .get(&id)
        .expect("certified")
        .clone();
    let quote_after =
        engine::vault::instance_quote(&world, &certified, Some(&profile)).expect("quote after");
    let (Some(before), Some(after)) = (quote_before.buyback_cents, quote_after.buyback_cents)
    else {
        panic!("buyback quotes must exist for reference-edge fixture");
    };
    let buyback_uplift = after.saturating_sub(before);
    assert!(
        buyback_uplift > 0,
        "certificate must uplift reference-based buyback"
    );
    assert!(
        result.fee_cents >= buyback_uplift,
        "cert fee {} below reference-based buyback uplift {} (reference {reference}, FVM {current_fvm})",
        result.fee_cents,
        buyback_uplift
    );
}

#[test]
fn curator_certification_fees_tiers_caps_gating_and_daily_limit() {
    let (mut world, profile) = setup("Collector");
    // Build three instances with different deterministic tiers.
    let master_id = mint(&mut world, &profile, KNIFE, 50_000);
    if let Some(instance) = world.inventory.instances.get_mut(&master_id) {
        instance.pattern_tier = Some("ruby".into());
        instance.pattern_label = Some("Ruby".into());
    }
    let choice_id = mint(&mut world, &profile, KNIFE, 150_000);
    let verified_id = mint(&mut world, &profile, KNIFE, 500_000);
    let fourth_id = mint(&mut world, &profile, KNIFE, 500_000);

    // Iris must be unlocked at trust L3.
    let preview = world
        .preview_curator_certification(&profile, &master_id)
        .expect("preview");
    assert_eq!(preview.reason.as_deref(), Some("contact_locked"));
    assert_eq!(
        world
            .curator_certify(&profile, &master_id, T0)
            .expect_err("locked")
            .code(),
        "contact_locked"
    );
    unlock_iris(&mut world, &profile, 2);
    let preview = world
        .preview_curator_certification(&profile, &master_id)
        .expect("preview");
    assert_eq!(preview.reason.as_deref(), Some("trust_too_low"));
    assert_eq!(preview.tier, CertificateTier::Masterwork);
    assert_eq!(
        world
            .curator_certify(&profile, &master_id, T0)
            .expect_err("trust")
            .code(),
        "trust_too_low"
    );
    unlock_iris(&mut world, &profile, 3);
    let preview = world
        .preview_curator_certification(&profile, &master_id)
        .expect("preview");
    assert!(preview.can_certify);
    assert_eq!(preview.tier, CertificateTier::Masterwork);
    assert_eq!(preview.tier_label, "Masterwork");
    let fee = preview.fee_cents;
    assert!(fee >= 500);
    let fvm = preview.fvm_cents;
    let percent = engine::valuation::mul_div_sat(fvm, 150, 10_000);
    let premium_fee = engine::valuation::mul_div_sat(fvm, preview.premium_bps, 10_000);
    assert_eq!(fee, 500.max(percent.max(200)).max(premium_fee));
    assert!(
        fee >= premium_fee,
        "certification fee must cover the premium uplift granted on FVM"
    );
    let balance_before = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    let fees_before = world.vault.house.treasury.fees_cents;
    let reserve_before = world.vault_reserve_cents();
    let quote_before = world.quote(KNIFE, None).expect("quote").fvm_cents;
    let result = world
        .curator_certify(&profile, &master_id, T0)
        .expect("certify");
    assert_eq!(result.fee_cents, fee);
    assert_eq!(result.certificate.tier, CertificateTier::Masterwork);
    assert_eq!(result.certificate.premium_bps, 1_200);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before - fee
    );
    assert_eq!(world.vault.house.treasury.fees_cents, fees_before + fee);
    assert_eq!(
        world.vault_reserve_cents(),
        reserve_before + fee,
        "certification fee must be credited to the House Treasury reserve (conservation)"
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == profile
            && entry.kind == engine::ledger::LedgerKind::Fee
            && entry.amount_cents == -fee
            && entry.reference.as_deref() == Some(result.certificate.id.as_str())
    }));
    assert!(result.pedigree_entries >= 1);
    assert_eq!(
        world
            .market
            .skus
            .get(KNIFE)
            .map_or(0, |state| state.attribute_premium_bps),
        1_200
    );
    let quote_after = world.quote(KNIFE, None).expect("quote").fvm_cents;
    assert!(quote_after >= quote_before);
    // One certificate per item, even when retried.
    let again = world
        .preview_curator_certification(&profile, &master_id)
        .expect("preview");
    assert_eq!(again.reason.as_deref(), Some("already_certified"));
    let balance_after = world
        .profile(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    assert_eq!(
        world
            .curator_certify(&profile, &master_id, T0)
            .expect_err("second cert")
            .code(),
        "already_certified"
    );
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .balances
            .vault_cents,
        balance_after
    );
    // Deterministic tiers for the other instances.
    let choice = world
        .preview_curator_certification(&profile, &choice_id)
        .expect("choice preview");
    assert_eq!(choice.tier, CertificateTier::Choice);
    assert_eq!(choice.premium_bps, 800);
    let verified = world
        .preview_curator_certification(&profile, &verified_id)
        .expect("verified preview");
    assert_eq!(verified.tier, CertificateTier::Verified);
    assert_eq!(verified.premium_bps, 300);
    // Daily cap of 3 certifications per game day.
    world
        .curator_certify(&profile, &choice_id, T0)
        .expect("second cert");
    world
        .curator_certify(&profile, &verified_id, T0)
        .expect("third cert");
    let capped = world
        .preview_curator_certification(&profile, &fourth_id)
        .expect("capped preview");
    assert_eq!(capped.reason.as_deref(), Some("certification_limit"));
    assert_eq!(
        world
            .curator_certify(&profile, &fourth_id, T0)
            .expect_err("limit")
            .code(),
        "certification_limit"
    );
    // Next game day resets the cap.
    world.world_time_ms += 86_400_000;
    let next_day = world
        .preview_curator_certification(&profile, &fourth_id)
        .expect("next day preview");
    assert_eq!(next_day.daily_used, 0);
    assert!(next_day.can_certify);
    world
        .curator_certify(&profile, &fourth_id, T0)
        .expect("next day cert");
    // Premium caps: featured + Masterwork capped by total_cap (1500 bps) and FVM hook.
    let _ = world.mark_instance_featured(&master_id, "Featured in Gazetted");
    assert!(world.provenance_premium_bps(&master_id) <= 1_500);
    assert_eq!(world.provenance_premium_bps(&master_id), 1_500);
    assert!(
        world
            .market
            .skus
            .get(KNIFE)
            .map_or(0, |state| state.attribute_premium_bps)
            <= 1_500
    );
    // Insufficient funds is reported without mutating state.
    let broke_id = world
        .create_profile("Broke", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    unlock_iris(&mut world, &broke_id, 3);
    let broke_asset = mint(&mut world, &broke_id, KNIFE, 50_000);
    world
        .profile_mut(&broke_id)
        .expect("profile")
        .balances
        .vault_cents = 0;
    let preview = world
        .preview_curator_certification(&broke_id, &broke_asset)
        .expect("preview");
    assert_eq!(preview.reason.as_deref(), Some("insufficient_funds"));
    assert_eq!(
        world
            .curator_certify(&broke_id, &broke_asset, T0)
            .expect_err("funds")
            .code(),
        "insufficient_funds"
    );
}

#[test]
fn existing_instances_auto_activate_when_fvm_crosses_threshold_once() {
    const REDLINE: &str = "skin-91a429af4a60_mw_normal";
    let (mut world, profile) = setup("LaterActivation");
    // Mint below-threshold eligible-class instances (FVM ~$21 < $50 threshold).
    let tick_id = mint(&mut world, &profile, REDLINE, 200_000);
    assert!(!world.sku_is_provenance_eligible(REDLINE));
    let below = world.instance_pedigree(&tick_id).expect("below view");
    assert!(!below.eligible);
    assert!(below.activated_at_ms.is_none());
    assert!(below.entries.is_empty());
    let preview_below = world
        .preview_curator_certification(&profile, &tick_id)
        .expect("preview below");
    assert!(!preview_below.eligible);
    assert_eq!(
        preview_below.reason.as_deref(),
        Some("provenance_ineligible")
    );

    // Raise the stored FVM above the threshold (simulates market movement /
    // reference repricing crossing provenance.min_fvm_cents).
    {
        let state = world.market.ensure_state(REDLINE).expect("market state");
        state.fvm_cents = 6_000;
        state.fvm_tick_start_cents = 6_000;
    }
    assert!(world.sku_is_provenance_eligible(REDLINE));
    // Certification preview agrees immediately with sku eligibility.
    let preview_above = world
        .preview_curator_certification(&profile, &tick_id)
        .expect("preview above");
    assert!(preview_above.eligible);
    assert_ne!(
        preview_above.reason.as_deref(),
        Some("provenance_ineligible")
    );

    // Tick activation: one-time activation/backfill marker on the existing
    // profile-owned instance.
    world.advance_ticks(1);
    let after_tick = world.instance_pedigree(&tick_id).expect("tick view");
    assert!(after_tick.eligible);
    let activated_at = after_tick.activated_at_ms.expect("activation timestamp");
    assert!(activated_at >= T0);
    assert_eq!(after_tick.entries.len(), 1);
    assert_eq!(after_tick.entries[0].kind, "activated");
    assert_eq!(after_tick.entries[0].at_ms, activated_at);
    // Idempotent across further ticks: no duplicate backfill entries/timestamp.
    world.advance_ticks(2);
    let again = world.instance_pedigree(&tick_id).expect("tick view again");
    assert_eq!(again.activated_at_ms, Some(activated_at));
    assert_eq!(again.entries.len(), 1);
    // Quiet transfers remain excluded even after activation.
    assert!(
        !world
            .record_public_trade_pedigree(&tick_id, Venue::Quiet, 123, &profile, &profile)
            .expect("quiet ignored")
    );
    let quiet_check = world.instance_pedigree(&tick_id).expect("view");
    assert_eq!(quiet_check.entries.len(), 1);
    assert!(
        quiet_check
            .entries
            .iter()
            .all(|entry| entry.venue != Some(Venue::Quiet))
    );

    // Lazy pedigree read activation without waiting for a tick. Lower FVM
    // again, mint a fresh below-threshold instance, then raise FVM and read
    // its pedigree directly (no tick has run since the rise).
    {
        let state = world.market.ensure_state(REDLINE).expect("market state");
        state.fvm_cents = 2_000;
        state.fvm_tick_start_cents = 2_000;
    }
    let lazy_id = mint(&mut world, &profile, REDLINE, 300_000);
    assert!(
        !world
            .instance_pedigree(&lazy_id)
            .expect("below lazy")
            .eligible
    );
    {
        let state = world.market.ensure_state(REDLINE).expect("market state");
        state.fvm_cents = 6_000;
        state.fvm_tick_start_cents = 6_000;
    }
    let (lazy_view, changed) = world
        .refresh_instance_pedigree(&lazy_id)
        .expect("lazy refresh");
    assert!(changed);
    assert!(lazy_view.eligible);
    let lazy_at = lazy_view
        .activated_at_ms
        .expect("lazy activation timestamp");
    assert_eq!(lazy_view.entries.len(), 1);
    assert_eq!(lazy_view.entries[0].kind, "activated");
    let (second_view, changed_again) = world
        .refresh_instance_pedigree(&lazy_id)
        .expect("lazy refresh second");
    assert!(!changed_again);
    assert_eq!(second_view.activated_at_ms, Some(lazy_at));
    assert_eq!(second_view.entries.len(), 1);
    // Public immutable-style view matches the refreshed view.
    let read_view = world
        .instance_pedigree(&lazy_id)
        .expect("instance_pedigree");
    assert_eq!(read_view, second_view);
    // Quiet transfer after lazy activation still adds no entry.
    assert!(
        !world
            .record_public_trade_pedigree(&lazy_id, Venue::Quiet, 999, &profile, &profile)
            .expect("quiet ignored")
    );
    assert_eq!(
        world
            .instance_pedigree(&lazy_id)
            .expect("view")
            .entries
            .len(),
        1
    );
}

#[test]
fn provenance_tick_scan_is_bounded_and_cursor_resumes_without_skipping() {
    use engine::items::provenance::PROVENANCE_SCAN_BATCH;
    // Part A: activation limit reached mid-batch must not skip the remainder.
    let (mut world, profile) = setup("CursorResume");
    for instance in world.inventory.instances.values_mut() {
        instance.provenance.eligible = true;
    }
    world.vault.provenance_pending.clear();
    let mut new_ids = Vec::new();
    for _ in 0..3 {
        new_ids.push(mint(&mut world, &profile, KNIFE, 100_000));
    }
    // Newly minted ids are the three highest consecutive ids in the map.
    let all_ids: Vec<String> = world.inventory.instances.keys().cloned().collect();
    assert_eq!(&all_ids[all_ids.len() - 3..], &new_ids[..]);
    let predecessor = all_ids[all_ids.len() - 4].clone();
    // Clear the pending queue to exercise the cursor path directly.
    world.vault.provenance_pending.clear();
    world.vault.provenance_scan_after = Some(predecessor);
    // Limit 1 activates only the first new instance; cursor must stop there,
    // not jump to the end of the planned scan slice/wrap.
    assert_eq!(world.refresh_provenance_tick(1), 1);
    assert!(world.inventory.instances[&new_ids[0]].provenance.eligible);
    assert!(!world.inventory.instances[&new_ids[1]].provenance.eligible);
    assert!(!world.inventory.instances[&new_ids[2]].provenance.eligible);
    assert_eq!(
        world.vault.provenance_scan_after.as_deref(),
        Some(new_ids[0].as_str())
    );
    assert_eq!(world.refresh_provenance_tick(1), 1);
    assert!(world.inventory.instances[&new_ids[1]].provenance.eligible);
    assert!(!world.inventory.instances[&new_ids[2]].provenance.eligible);
    assert_eq!(
        world.vault.provenance_scan_after.as_deref(),
        Some(new_ids[1].as_str())
    );
    assert_eq!(world.refresh_provenance_tick(1), 1);
    assert!(world.inventory.instances[&new_ids[2]].provenance.eligible);
    assert_eq!(
        world.vault.provenance_scan_after.as_deref(),
        Some(new_ids[2].as_str())
    );
    for id in &new_ids {
        let (entries_len, kind, activated_at) = {
            let inst = &world.inventory.instances[id];
            (
                inst.provenance.entries.len(),
                inst.provenance.entries[0].kind.clone(),
                inst.provenance.activated_at_ms,
            )
        };
        assert_eq!(entries_len, 1);
        assert_eq!(kind, "activated");
        assert_eq!(
            activated_at,
            world.instance_pedigree(id).expect("view").activated_at_ms
        );
    }

    // Part B: each tick examines at most PROVENANCE_SCAN_BATCH instances and
    // advances the cursor by one bounded slice; the scan is O(bound) and finds
    // a candidate just beyond the first slice on the next tick.
    let (mut world2, profile2) = setup("BoundedSlice");
    for instance in world2.inventory.instances.values_mut() {
        instance.provenance.eligible = true;
    }
    world2.vault.provenance_pending.clear();
    let ids_sorted: Vec<String> = world2.inventory.instances.keys().cloned().collect();
    let total = ids_sorted.len();
    assert!(total > PROVENANCE_SCAN_BATCH + 2);
    let (target_index, target_id) = ids_sorted
        .iter()
        .enumerate()
        .skip(PROVENANCE_SCAN_BATCH)
        .find_map(|(index, id)| {
            let sku = world2.inventory.instances[id].sku.clone();
            world2
                .sku_is_provenance_eligible(&sku)
                .then(|| (index, id.clone()))
        })
        .expect("eligible-sku seeded instance beyond first slice");
    {
        let target = world2
            .inventory
            .instances
            .get_mut(&target_id)
            .expect("target");
        target.provenance.eligible = false;
        target.provenance.activated_at_ms = None;
        target.provenance.backfilled = false;
        target.provenance.entries.clear();
    }
    let _ = profile2;
    world2.vault.provenance_scan_after = None;
    // First tick scans only the first bounded slice (indices 0..BATCH) and
    // cannot reach the target beyond it; cursor stops at the last examined id.
    assert_eq!(world2.refresh_provenance_tick(64), 0);
    assert_eq!(
        world2.vault.provenance_scan_after.as_deref(),
        Some(ids_sorted[PROVENANCE_SCAN_BATCH - 1].as_str())
    );
    assert!(!world2.inventory.instances[&target_id].provenance.eligible);
    // Bounded number of ticks is enough to reach every instance.
    let max_ticks = total.div_ceil(PROVENANCE_SCAN_BATCH) + 2;
    let mut ticks = 1usize;
    while ticks < max_ticks && !world2.inventory.instances[&target_id].provenance.eligible {
        let _ = world2.refresh_provenance_tick(64);
        ticks += 1;
    }
    assert!(
        world2.inventory.instances[&target_id].provenance.eligible,
        "target at index {target_index} should activate within {max_ticks} bounded ticks (used {ticks})"
    );
    let target = &world2.inventory.instances[&target_id];
    assert_eq!(target.provenance.entries.len(), 1);
    assert_eq!(target.provenance.entries[0].kind, "activated");
    assert!(target.provenance.activated_at_ms.is_some());
    // Further ticks do not duplicate the activation marker.
    world2.refresh_provenance_tick(64);
    assert_eq!(
        world2.inventory.instances[&target_id]
            .provenance
            .entries
            .len(),
        1
    );
}
