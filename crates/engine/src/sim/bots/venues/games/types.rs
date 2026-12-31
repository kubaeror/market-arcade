pub(super) const EV_RATIO_BASELINE_BPS: i64 = 8_500;
pub(super) const CASE_SCAN_LIMIT: usize = 100;
pub(super) const MAX_DEMAND_SCORE_BPS: i64 = 10_000;

/// One NPC demand action family. Ordered canonically for deterministic gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum GameDemandAction {
    /// Open one or bulk game cases.
    CaseOpen,
    /// Execute a case battle.
    Battle,
    /// Execute an Upgrader attempt.
    Upgrader,
    /// Open/consume containers and keys.
    ContainerOpen,
    /// Execute a trade-up contract.
    TradeUp,
    /// Craft/apply stickers.
    StickerCraft,
    /// Scrape an applied sticker.
    StickerScrape,
    /// Buy an Armory Pass.
    ArmoryPass,
    /// Redeem an Armory offer.
    ArmoryRedeem,
}

impl GameDemandAction {
    /// Stable `snake_case` action key used in scoring/metrics/tests.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CaseOpen => "case_open",
            Self::Battle => "battle",
            Self::Upgrader => "upgrader",
            Self::ContainerOpen => "container_open",
            Self::TradeUp => "trade_up",
            Self::StickerCraft => "sticker_craft",
            Self::StickerScrape => "sticker_scrape",
            Self::ArmoryPass => "armory_pass",
            Self::ArmoryRedeem => "armory_redeem",
        }
    }

    /// Parses a stable action key.
    #[must_use]
    pub fn parse(action: &str) -> Option<Self> {
        match action.trim() {
            "case_open" | "case" | "cases" => Some(Self::CaseOpen),
            "battle" | "battles" => Some(Self::Battle),
            "upgrader" | "upgrade" => Some(Self::Upgrader),
            "container_open" | "container" | "containers" => Some(Self::ContainerOpen),
            "trade_up" | "tradeup" => Some(Self::TradeUp),
            "sticker_craft" | "sticker" => Some(Self::StickerCraft),
            "sticker_scrape" | "scrape" => Some(Self::StickerScrape),
            "armory_pass" | "armory" => Some(Self::ArmoryPass),
            "armory_redeem" | "redeem" => Some(Self::ArmoryRedeem),
            _ => None,
        }
    }

    pub(super) fn config_enabled(self, cfg: &domain::content::SimulationGameDemandConfig) -> bool {
        if !cfg.enabled {
            return false;
        }
        match self {
            Self::CaseOpen => cfg.cases_enabled,
            Self::Battle => cfg.battles_enabled,
            Self::Upgrader => cfg.upgrader_enabled,
            Self::ContainerOpen
            | Self::TradeUp
            | Self::StickerCraft
            | Self::StickerScrape
            | Self::ArmoryPass
            | Self::ArmoryRedeem => true,
        }
    }
}

#[derive(Debug, Clone)]
pub(super) struct DemandTicket {
    pub(super) actor_id: String,
    pub(super) action: GameDemandAction,
    pub(super) day: u64,
    pub(super) before_balance_cents: i64,
    pub(super) before_revision: u64,
    pub(super) inventory_value_cents: i64,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct DemandExecution {
    pub(super) succeeded: bool,
    pub(super) spend_cents: i64,
}
