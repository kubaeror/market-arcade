//! Hero campaigns, deals sections, projected-time views and promo purchase guards.

use domain::enums::Difficulty;
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::mib::MibSignal;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, buyback_guard_cap,
    sku_quote,
};

use super::support::*;

#[test]
fn hero_campaigns_exist_fresh_with_real_discounted_stock() {
    let world = new_world();
    assert_eq!(world.revision, 1, "fresh seed must not bump revision");
    assert!(
        world
            .active_event_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom"),
        "fresh world must expose the bootstrap boom kind immediately: {:?}",
        world.active_event_kinds()
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "boom_sticker_boom"
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::DemandSignal { source, .. } if source.starts_with("vault_campaign_")
    )));
    let active = world.vault_active_campaign_views(None).expect("views");
    assert!(
        (4..=6).contains(&active.len()),
        "expected 4-6 active hero campaigns, got {}",
        active.len()
    );
    let upcoming = world.vault_upcoming_campaign_views(None).expect("upcoming");
    assert!(!upcoming.is_empty(), "expected scheduled upcoming campaign");
    assert_eq!(upcoming[0].state, "upcoming");
    assert!(upcoming[0].starts_at_ms > world.world_time_ms);
    let mut kinds = std::collections::BTreeSet::new();
    for campaign in &active {
        assert_eq!(campaign.state, "active");
        assert!(kinds.insert(campaign.kind.clone()), "duplicate active kind");
        assert!(!campaign.title.is_empty());
        assert!(!campaign.eyebrow.is_empty());
        assert!(!campaign.cta.label.is_empty());
        assert!(!campaign.cta.link.is_empty());
        assert!(campaign.cta.filter.promo_only);
        assert!(!campaign.theme.is_empty());
        assert!(campaign.accent.starts_with('#'));
        assert!(campaign.gradient.starts_with("linear-gradient"));
        assert!(campaign.stock_total > 0);
        assert!(campaign.stock_left > 0);
        assert!(campaign.stock_left <= campaign.stock_total);
        assert!(campaign.countdown_ms > 0);
        assert!(!campaign.featured_skus.is_empty());
        assert!(!campaign.items.is_empty());
        assert!(campaign.discount_bps.min_bps >= 1_500);
        assert!(campaign.discount_bps.actual_bps > 0);
        for item in &campaign.items {
            assert!(item.stock_units > 0, "{} featured out of stock", item.sku);
            assert!(item.price_cents > 0);
            assert!(item.sale_price_cents > 0);
            assert!(
                item.sale_price_cents < item.reference_price_cents,
                "{} is not actually discounted: sale {} ref {}",
                item.sku,
                item.sale_price_cents,
                item.reference_price_cents
            );
            assert!(item.discount_bps > 0);
            assert!(item.promo_id.is_some());
            assert!(!item.name.is_empty());
            assert!(!item.image.is_empty());
        }
        // Every campaign maps to real active promo records.
        let promo_count = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.campaign_id.as_deref() == Some(campaign.id.as_str()))
            .count();
        assert!(promo_count >= campaign.featured_skus.len());
    }
    assert!(
        kinds.contains("sticker_boom") || kinds.contains("capsule_case_sale"),
        "active hero campaign kinds: {kinds:?}"
    );
    // R14: every active promo quote respects the buyback guard.
    let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300);
    for promo in world.vault_active_promos() {
        let quote = sku_quote(&world, &promo.sku, None).expect("quote");
        assert!(quote.promo.is_some());
        if let Some(buyback) = quote.buyback_cents {
            assert!(buyback <= buyback_guard_cap(quote.sale_cents, margin));
        }
    }
}

#[test]
fn campaign_rotation_countdown_determinism_and_deals_rows() {
    let mut a = new_world();
    let b = new_world();
    let a_views = a.vault_active_campaign_views(None).expect("views");
    let b_views = b.vault_active_campaign_views(None).expect("views");
    assert_eq!(a_views, b_views, "campaigns must be deterministic by seed");
    let before_ids: Vec<String> = a_views.iter().map(|v| v.id.clone()).collect();
    let earliest_end = a_views
        .iter()
        .map(|v| v.ends_at_ms)
        .min()
        .expect("active campaign");
    let first_countdown = a_views
        .iter()
        .find(|v| v.ends_at_ms == earliest_end)
        .map_or(0, |v| v.countdown_ms);
    a.world_time_ms = earliest_end + 1;
    a.ensure_vault_campaigns();
    let after = a.vault_active_campaign_views(None).expect("rotated");
    assert!((4..=6).contains(&after.len()));
    assert!(
        after.iter().any(|view| !before_ids.contains(&view.id)),
        "expired campaigns must be rotated with new ids"
    );
    assert!(after.iter().all(|view| view.ends_at_ms > earliest_end));
    assert!(first_countdown > 0);
    // Countdown decreases as game time advances inside the window.
    let mut world = new_world();
    let view = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .next()
        .expect("campaign");
    let before = view.countdown_ms;
    world.world_time_ms += 60_000;
    let after_view = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .find(|v| v.id == view.id)
        .expect("same campaign");
    assert_eq!(after_view.countdown_ms, before - 60_000);

    // Deals rows: campaign sections plus Best Deals/knives/stickers/under $5,
    // every item a real discount with stock.
    let sections = world.vault_deal_sections(None, 5).expect("deals");
    assert!(sections.iter().any(|s| s.campaign_id.is_some()));
    assert!(sections.iter().any(|s| s.id == "best_deals"));
    assert!(sections.iter().any(|s| s.id == "knives_gloves"));
    assert!(sections.iter().any(|s| s.id == "stickers"));
    assert!(sections.iter().any(|s| s.id == "cases_capsules"));
    assert!(sections.iter().any(|s| s.id == "under_5"));
    for section in &sections {
        assert!(section.items.len() <= 5);
        for item in &section.items {
            assert!(item.stock_units > 0);
            assert!(item.sale_price_cents < item.reference_price_cents);
            assert!(item.discount_bps > 0);
            if item.promo_id.is_some() {
                assert!(item.promo_discount_bps.is_some());
                assert!(item.promo_remaining > 0);
            }
        }
    }
    let best = sections
        .iter()
        .find(|s| s.id == "best_deals")
        .expect("best deals");
    assert!(
        !best.items.is_empty(),
        "best_deals must contain promo deals"
    );
    assert!(
        best.items
            .iter()
            .all(|item| item.promo_id.is_some() && item.promo_discount_bps.is_some())
    );
    let generic_with_promo = sections
        .iter()
        .filter(|s| s.campaign_id.is_none() && s.id != "best_deals")
        .flat_map(|s| s.items.iter())
        .filter(|item| item.promo_id.is_some())
        .count();
    assert!(
        generic_with_promo > 0,
        "generic deals rows must carry active promo metadata"
    );
    let stickers = sections
        .iter()
        .find(|s| s.id == "stickers")
        .expect("stickers row");
    assert!(
        stickers
            .items
            .iter()
            .all(|item| item.category == "stickers")
    );
    assert!(stickers.cta.link.contains("category=stickers"));
    assert_eq!(stickers.cta.filter.category.as_deref(), Some("stickers"));
    let cases = sections
        .iter()
        .find(|s| s.id == "cases_capsules")
        .expect("cases row");
    assert!(
        cases
            .items
            .iter()
            .all(|item| item.category == "cases_capsules")
    );
    assert!(cases.cta.link.contains("category=cases_capsules"));
    assert_eq!(cases.cta.filter.category.as_deref(), Some("cases_capsules"));
    let knives_row = sections
        .iter()
        .find(|s| s.id == "knives_gloves")
        .expect("knives row");
    assert!(knives_row.cta.link.contains("categories=knives,gloves"));
    assert_eq!(
        knives_row.cta.filter.categories,
        vec!["knives".to_string(), "gloves".to_string()]
    );
    let ceiling_dollars: i64 = knives_row
        .title
        .strip_prefix("Knives below $")
        .expect("knives title prefix")
        .parse()
        .expect("knives ceiling dollars");
    assert!(ceiling_dollars > 0);
    assert!(
        knives_row
            .items
            .iter()
            .all(|item| item.sale_price_cents < ceiling_dollars * 100),
        "title ceiling must be strictly above every returned knife/glove price"
    );
    if let Some(max_cents) = knives_row
        .items
        .iter()
        .map(|item| item.sale_price_cents)
        .max()
    {
        assert_eq!(ceiling_dollars, max_cents / 100 + 1);
    }
    let under = sections
        .iter()
        .find(|s| s.id == "under_5")
        .expect("under 5 row");
    assert!(under.items.iter().all(|item| item.sale_price_cents <= 500));
    assert!(!under.cta.link.contains("category="));
}

#[test]
fn projected_time_views_are_consistent_and_non_mutating() {
    let world = new_world();
    let stored = world.world_time_ms;
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let shown = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .next()
        .expect("active campaign");
    let future = shown.ends_at_ms + 1;
    let active_future = world
        .vault_active_campaign_views_at(None, future)
        .expect("future views");
    assert!(!active_future.iter().any(|view| view.id == shown.id));
    let all_future = world
        .vault_campaign_views_at(true, None, future)
        .expect("all future");
    let stale = all_future
        .iter()
        .find(|view| view.id == shown.id)
        .expect("campaign history");
    assert_eq!(stale.state, "ended");
    assert_eq!(stale.countdown_ms, 0);
    let later_shown = world
        .vault_campaign_views_at(false, None, stored + 60_000)
        .expect("later")
        .into_iter()
        .find(|view| view.id == shown.id);
    if let Some(later) = later_shown {
        assert!(later.countdown_ms < shown.countdown_ms);
    }
    let boom = world
        .active_boom_views()
        .into_iter()
        .next()
        .expect("active boom");
    let boom_future = boom.ends_at_ms + 1;
    assert!(
        world
            .active_boom_views_at(boom_future)
            .iter()
            .all(|view| view.id != boom.id)
    );
    assert!(!world.active_boom_kinds_at(boom_future).contains(&boom.kind));
    let summary = world.vault_campaign_summary_at(boom_future);
    assert!(
        !summary
            .active_boom_kinds
            .iter()
            .any(|kind| kind == &boom.kind)
    );
    assert_eq!(
        summary.active_campaigns,
        world
            .vault_active_campaign_views_at(None, boom_future)
            .expect("active future")
            .len()
    );
    let deals = world
        .vault_deal_sections_at(None, 4, boom_future)
        .expect("deals future");
    for section in &deals {
        for item in &section.items {
            assert!(item.sale_price_cents < item.reference_price_cents);
            assert!(item.stock_units > 0);
        }
    }
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot,
        "projected-time reads must not mutate world state"
    );
}

#[test]
fn r14_promo_purchase_marker_survives_locker_move_and_caps_buyback() {
    let mut world = new_world_at(730, T0);
    let alice = world
        .create_profile("Promo Marker", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let campaign = world
        .vault_active_campaign_views(Some(&alice))
        .expect("campaigns")
        .into_iter()
        .find(|campaign| {
            campaign.items.iter().any(|item| {
                item.stackable && item.stock_units > 0 && item.sale_price_cents <= 20_000
            })
        })
        .expect("campaign with affordable stackable");
    let item = campaign
        .items
        .iter()
        .find(|item| item.stackable && item.stock_units > 0 && item.sale_price_cents <= 20_000)
        .expect("item");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(item.sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(item.sale_price_cents),
        }],
        expected_total_cents: Some(item.sale_price_cents),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .expect("promo checkout");
    let stack = purchased.purchased_stacks[0].clone();
    assert_eq!(purchased.total_cents, item.sale_price_cents);
    assert!(
        world
            .inventory
            .stacks
            .get(&stack.stack_id)
            .is_some_and(|stack| stack.promo_purchase),
        "promo purchase must set promo_purchase marker"
    );
    world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id: stack.stack_id.clone(),
                    qty: None,
                }],
                locker_id: Some("locker_2".to_string()),
            },
        )
        .expect("move stack to locker");
    let moved = world
        .inventory
        .stacks
        .get(&stack.stack_id)
        .expect("moved stack");
    assert_eq!(moved.locker_id.as_deref(), Some("locker_2"));
    assert!(moved.promo_purchase, "marker must survive locker move");
    let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300);
    world.advance_ticks(7);
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(item.sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&alice, &buyback_request)
        .expect("buyback preview");
    assert!(
        preview.total_cents <= buyback_guard_cap(purchased.total_cents, margin),
        "promo-purchased stack payout must be capped by purchase basis guard"
    );
    assert!(
        preview.total_cents < purchased.total_cents,
        "promo-buy then buyback must lose money"
    );
}

#[test]
fn promo_to_market_and_wanted_loop_is_not_guaranteed_profit() {
    let mut world = new_world_at(730, T0);
    let alice = world
        .create_profile("Promo Loop", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let _ = world.advance_ticks(12);
    // Pick the deepest active stackable campaign promo within balance.
    let balance = world.profile(&alice).expect("profile").balances.vault_cents;
    let mut chosen: Option<(String, String, i64, u64)> = None;
    for promo in world.vault_active_promos_at(world.world_time_ms) {
        let Some(meta) = world.catalog.sku(&promo.sku) else {
            continue;
        };
        if !meta.stackable
            || promo.campaign_id.is_none()
            || world.vault_stock_units(&promo.sku) == 0
        {
            continue;
        }
        let Ok(quote) = sku_quote(&world, &promo.sku, Some(&alice)) else {
            continue;
        };
        if quote.sale_cents <= balance / 2
            && quote.sale_cents > 0
            && chosen
                .as_ref()
                .is_none_or(|(_, _, _, disc)| promo.discount_bps > *disc)
        {
            chosen = Some((
                promo.sku.clone(),
                promo.id.clone(),
                quote.sale_cents,
                promo.discount_bps,
            ));
        }
    }
    let (sku, promo_id, sale_price, discount_bps) = chosen.expect("promo candidate");
    assert!(discount_bps >= 2_000);
    // Invariant: no resting bot buy order / bot wanted ad on active promo SKUs
    // is priced above the Vault promo sale quote.
    for promo in world.vault_active_promos_at(world.world_time_ms) {
        let Ok(quote) = sku_quote(&world, &promo.sku, None) else {
            continue;
        };
        for order in world.market.orders.values().filter(|order| {
            order.status.is_open()
                && order.sku == promo.sku
                && order.side == engine::market::OrderSide::Buy
        }) {
            assert!(
                order.price_cents.unwrap_or(0) <= quote.sale_cents,
                "bot buy order {} above promo sale on {}",
                order.id,
                promo.sku
            );
        }
        for ad in world.wanted.ads.values().filter(|ad| {
            ad.status == engine::wanted::WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(promo.sku.as_str())
        }) {
            assert!(
                ad.price_per_unit_cents <= quote.sale_cents,
                "bot wanted ad {} above promo sale on {}",
                ad.id,
                promo.sku
            );
        }
    }
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(sale_price),
        }],
        expected_total_cents: Some(sale_price),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .expect("promo checkout");
    assert_eq!(purchased.total_cents, sale_price);
    let market_before = world
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    world.advance_ticks(7);
    let still_active = world
        .vault_active_promo_at(&sku, world.world_time_ms)
        .is_some_and(|promo| promo.id == promo_id);
    if still_active {
        let sell_request = engine::market::requests::OrderRequest {
            kind: "market".to_string(),
            side: "sell".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..Default::default()
        };
        if let Ok(preview) = world.preview_order(&alice, &sell_request)
            && preview.immediate_fill_qty > 0
            && let Some(confirm) = preview.confirm_price_cents
        {
            let sell_request = engine::market::requests::OrderRequest {
                min_price_per_unit_cents: Some(confirm),
                ..sell_request
            };
            let _ = world.place_order(&alice, &sell_request, world.world_time_ms);
        }
        let market_net = world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents
            - market_before;
        assert!(
            market_net <= 0,
            "immediate market resale of active promo must not be guaranteed profit (sale {sale_price}, net {market_net})"
        );
    }
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    if let Ok(preview) = world.preview_buyback(&alice, &buyback_request) {
        assert!(
            preview.total_cents < purchased.total_cents,
            "buyback after promo purchase must lose money"
        );
    }
}

#[test]
fn upcoming_campaign_activation_cancels_overpriced_bot_wanted_ads() {
    use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};

    let mut world = new_world_at(730, T0);
    let upcoming = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| world.vault_campaign_state(campaign, world.world_time_ms) == "upcoming")
        .cloned()
        .expect("upcoming campaign");
    let sku = upcoming
        .featured_skus
        .first()
        .cloned()
        .expect("featured sku");
    let reference = world
        .quote(&sku, None)
        .expect("quote")
        .reference_price_cents;
    let poster = "bot_promo_poster";
    engine::economy::open_venue_account(&mut world, poster).expect("explicit poster account");
    engine::economy::fund_external_contribution(
        &mut world,
        poster,
        domain::enums::Wallet::Vault,
        reference.saturating_mul(4),
        engine::economy::ExternalFundingKind::Other,
        Some("test_promo_poster_funding".to_string()),
        "test funding",
        T0,
    )
    .expect("tracked poster funding");
    let ad = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: reference.max(1),
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Bot over promo".to_string(),
            },
            world.world_time_ms,
        )
        .expect("bot wanted ad");
    assert_eq!(ad.poster_kind, "bot");
    assert_eq!(ad.status, WantedStatus::Open);
    world.world_time_ms = upcoming.starts_at_ms.saturating_add(1);
    world.ensure_vault_campaigns();
    let stored = world.wanted.ads.get(&ad.id).expect("ad stored");
    assert_eq!(
        stored.status,
        WantedStatus::Cancelled,
        "activation must cancel bot wanted ads priced above the promo sale"
    );
    assert_eq!(stored.escrow_remaining_cents, 0);
}
