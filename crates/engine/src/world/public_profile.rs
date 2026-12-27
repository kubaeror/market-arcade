//! Public trader profile / showcase read model. Cosmetic and public-tape data
//! only: never private orders, watchlists, quiet trades, balances history or
//! private notifications.

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::office::OfficeDisplayView;
use crate::world::World;

/// Public title badge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PublicTitleView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
}

/// One public tape print involving the profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PublicPrintView {
    pub tape_id: u64,
    pub world_time_ms: i64,
    pub sku: String,
    pub item_name: String,
    pub qty: u64,
    pub unit_price_cents: i64,
    pub gross_cents: i64,
    pub venue: String,
    pub side: String,
    pub role: String,
    /// Related entity ids (promo, event, order, …), e.g. `promo_*` for promo prints.
    #[serde(default)]
    pub related_ids: Vec<String>,
}

/// Public profile summary and showcase.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PublicProfileView {
    pub profile_id: String,
    pub name: String,
    pub avatar: crate::profile::Avatar,
    pub difficulty: String,
    pub created_at_ms: i64,
    pub titles: Vec<PublicTitleView>,
    pub achievements_count: usize,
    pub net_worth_cents: i64,
    pub realized_profit_cents: i64,
    pub login_streak_days: u32,
    pub best_login_streak_days: u32,
    pub division_id: Option<String>,
    pub division_name: Option<String>,
    pub office_theme: String,
    pub office_visits: u64,
    pub showcase: Vec<OfficeDisplayView>,
    pub recent_prints: Vec<PublicPrintView>,
    /// Live per-profile financial projection (net worth, `PnL`, fees).
    #[serde(default)]
    pub financials: crate::economy::AgentFinancials,
}

impl World {
    /// Builds the public profile/showcase view for any non-missing profile.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    #[allow(clippy::too_many_lines)]
    pub fn public_profile_view(&self, profile_id: &str) -> Result<PublicProfileView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let titles: Vec<PublicTitleView> = profile
            .titles
            .iter()
            .map(|title_id| {
                self.progression
                    .content
                    .titles
                    .iter()
                    .find(|title| title.id == *title_id)
                    .map_or_else(
                        || PublicTitleView {
                            id: title_id.clone(),
                            name: title_id.clone(),
                            description: String::new(),
                            kind: String::new(),
                        },
                        |title| PublicTitleView {
                            id: title.id.clone(),
                            name: title.name.clone(),
                            description: title.description.clone(),
                            kind: title.kind.clone(),
                        },
                    )
            })
            .collect();
        let membership = self
            .leagues
            .league
            .memberships
            .get(profile_id)
            .map(|membership| membership.division_id.clone());
        let division_name = membership.as_deref().map(|division_id| {
            self.leagues
                .content
                .league_divisions
                .iter()
                .find(|division| division.id == division_id)
                .map_or_else(|| division_id.to_string(), |division| division.name.clone())
        });
        let office = self.office_public_view(profile_id)?;
        let mut prints: Vec<PublicPrintView> = self
            .tape
            .entries
            .iter()
            .filter(|entry| entry.buyer_id == profile_id || entry.seller_id == profile_id)
            .map(|entry| PublicPrintView {
                tape_id: entry.id,
                world_time_ms: entry.world_time_ms,
                sku: entry.sku.clone(),
                item_name: self.item_display_name(&entry.sku),
                qty: entry.qty,
                unit_price_cents: entry.unit_price_cents,
                gross_cents: entry.gross_cents,
                venue: entry.venue.as_str().to_string(),
                side: entry
                    .side
                    .map_or_else(|| "trade".to_string(), |side| side.as_str().to_string()),
                role: if entry.buyer_id == profile_id {
                    "buyer".to_string()
                } else {
                    "seller".to_string()
                },
                related_ids: entry.related_ids.clone(),
            })
            .collect();
        prints.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| b.tape_id.cmp(&a.tape_id))
        });
        prints.truncate(8);
        Ok(PublicProfileView {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            avatar: profile.avatar.clone(),
            difficulty: profile.difficulty.as_str().to_string(),
            created_at_ms: profile.created_at_ms,
            titles,
            achievements_count: profile.achievements.len(),
            net_worth_cents: self
                .live_profile_net_worth_cents(profile_id)
                .unwrap_or_else(|| profile.net_worth_cents()),
            realized_profit_cents: self.profile_realized_pnl_cents(profile_id),
            login_streak_days: profile.login_streak_days,
            best_login_streak_days: profile.best_login_streak_days,
            division_id: membership,
            division_name,
            office_theme: office.theme_name,
            office_visits: office.visits,
            showcase: office.display_items,
            recent_prints: prints,
            financials: self.agent_financials(profile_id).unwrap_or_default(),
        })
    }
}
