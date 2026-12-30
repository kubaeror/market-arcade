//! Item systems (Task 6): Container Bay openings, Trade-Up contracts, sticker
//! craft and provenance/certification.

pub mod containers;
pub mod provenance;
pub mod stickers;
pub mod tradeup;

pub use containers::{
    ContainerOddsEntry, ContainerOpenRequest, ContainerOpenResult, ContainerOutcome,
    ContainerPreview, container_ev_per_open_for_catalog, container_ev_per_open_with_price,
    container_ev_within_ceiling, container_open_required_acquisition_cents,
    container_row_expected_value_cents,
};
pub use provenance::{
    Certificate, CertificateTier, CertificationPreview, CertificationResult, InstanceProvenance,
    PedigreeEntry, PedigreeView,
};
pub use stickers::{
    StickerCraftPreview, StickerCraftRequest, StickerCraftResult, StickerLineRequest,
    StickerPlanItem, StickerPreview, StickerScrapePreview, StickerScrapeRequest,
    StickerScrapeResult, WEAPON_STICKER_SLOTS, apply_seed_stickers, legal_stickers,
    sticker_preview_for, sticker_previews_for_instance, sticker_previews_for_legal_instance,
    sticker_slots_for_instance, sticker_slots_for_sku, sticker_slots_used, sticker_slots_used_for,
};
pub use tradeup::{CollectionShare, PossibleOutput, TradeUpPreview, TradeUpRequest, TradeUpResult};
