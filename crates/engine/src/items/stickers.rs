//! Sticker craft and scraping: apply 1–4 unapplied stickers from owned stacks
//! into empty slots of an unlocked unique instance, scrape one applied sticker
//! out of its slot (destroying it without refund or stack return), update cost
//! basis and expose the deterministic collector uplift helper.
//!
//! The implementation is split into request/result types (`types`),
//! validation/slot planning (`validation`), previews and uplift valuation
//! (`valuation`), craft application (`craft`) and scraping (`scrape`), while
//! this module keeps the public paths stable through re-exports.

mod craft;
mod scrape;
mod types;
mod validation;
mod valuation;

pub use craft::apply_seed_stickers;
pub use types::{
    StickerCraftPreview, StickerCraftRequest, StickerCraftResult, StickerLineRequest,
    StickerPlanItem, StickerPreview, StickerScrapePreview, StickerScrapeRequest,
    StickerScrapeResult,
};
pub use valuation::{
    sticker_cashout_uplift_cents, sticker_preview_for, sticker_previews_for_instance,
    sticker_tier_rate_bps, sticker_uplift_cents,
};
