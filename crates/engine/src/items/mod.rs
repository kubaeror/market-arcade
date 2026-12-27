//! Item systems (Task 6): Container Bay openings, Trade-Up contracts, sticker
//! craft and provenance/certification.

pub mod containers;
pub mod provenance;
pub mod stickers;
pub mod tradeup;

pub use containers::{
    ContainerOddsEntry, ContainerOpenRequest, ContainerOpenResult, ContainerOutcome,
    ContainerPreview,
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
