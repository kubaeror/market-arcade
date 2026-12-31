use super::*;
use crate::world::initialize_new_world;

#[test]
fn effective_buyback_matches_sku_quote_for_anonymous_viewer() {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let now_ms = 1_700_006_400_000;
    let world =
        initialize_new_world(&catalog, &content, &content.config, 730, now_ms).expect("world");
    let skus: Vec<String> = world.catalog.skus.keys().cloned().collect();
    assert!(!skus.is_empty());
    let pricing_ctx = BuybackPricingContext::new(&world);
    for sku in skus {
        let quote = sku_quote(&world, &sku, None).expect("quote");
        assert_eq!(
            effective_buyback_cents(&world, &sku),
            quote.buyback_cents,
            "lightweight buyback mismatch for {sku}"
        );
        let discount = world.vault_active_promo_discount_bps_at(&sku, world.world_time_ms);
        assert_eq!(
            effective_buyback_cents_with_context(&world, &sku, discount, &pricing_ctx),
            quote.buyback_cents,
            "context buyback mismatch for {sku}"
        );
    }
}
