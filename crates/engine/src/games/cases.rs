//! Game case read models and atomic case-opening execution.

use crate::error::WorldError;
use crate::games::catalog::GameCaseDetail;
use crate::games::catalog::{BattleRulesView, GameCaseQuery, GameCasesOverview, UpgraderRulesView};
use crate::world::World;

impl World {
    /// Public game case catalog overview with filters, sorting, availability,
    /// Case of the Day and live EV/RTP.
    ///
    /// When no games artifact is attached this returns the unavailable shape
    /// without requiring pricing data.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when an attached catalog has a
    /// case drop SKU without usable pricing, and valuation errors for invalid
    /// catalog metadata.
    pub fn games_overview(&self, query: &GameCaseQuery) -> Result<GameCasesOverview, WorldError> {
        if !self.games_catalog.is_available() {
            return Ok(GameCasesOverview {
                available: false,
                games_version: None,
                case_count: 0,
                current_season: None,
                case_of_day: None,
                cases: Vec::new(),
                upgrader_rules: UpgraderRulesView::default(),
                battle_rules: BattleRulesView::default(),
            });
        }
        self.games_catalog.overview(self, query)
    }

    /// Full detail for one game case, including unavailable locked cases.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] without an attached catalog,
    /// [`WorldError::GameCaseNotFound`] for unknown ids, and fail-closed
    /// pricing/valuation errors.
    pub fn game_case_detail(&self, case_id: &str) -> Result<GameCaseDetail, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let case = self
            .games_catalog
            .case(case_id)
            .ok_or_else(|| WorldError::GameCaseNotFound(case_id.to_string()))?;
        self.games_catalog.case_detail(self, case)
    }
}
