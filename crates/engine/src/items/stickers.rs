//! Sticker craft and scraping: apply 1–5 unapplied stickers from owned stacks
//! into empty slots of an eligible unlocked weapon skin, scrape one applied
//! sticker out of its slot (destroying it without refund or stack return),
//! update cost basis and expose the deterministic collector uplift helper.
//! Knives, gloves and agents have zero sticker slots.
//!
//! The implementation is split into request/result types (`types`),
//! eligibility (`eligibility`), validation/slot planning (`validation`),
//! previews and uplift valuation (`valuation`), craft application (`craft`)
//! and scraping (`scrape`), while this module keeps the public paths stable
//! through re-exports.

mod craft;
mod eligibility;
mod scrape;
mod types;
mod validation;
mod valuation;

pub use craft::apply_seed_stickers;
pub use eligibility::{
    WEAPON_STICKER_SLOTS, legal_stickers, sticker_slots_for_instance, sticker_slots_for_sku,
    sticker_slots_used, sticker_slots_used_for,
};
pub use types::{
    StickerCraftPreview, StickerCraftRequest, StickerCraftResult, StickerLineRequest,
    StickerPlanItem, StickerPreview, StickerScrapePreview, StickerScrapeRequest,
    StickerScrapeResult,
};
pub use valuation::{
    sticker_cashout_uplift_cents, sticker_preview_for, sticker_previews_for_instance,
    sticker_previews_for_legal_instance, sticker_single_slot_uplift_cents, sticker_tier_rate_bps,
    sticker_uplift_cents,
};
