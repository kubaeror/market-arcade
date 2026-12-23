//! Scripted-agent state and action helpers (Vault checkout, Market trade,
//! Quiet indication, loan/bundle, predictions and Armory) for the harness.

use std::collections::{BTreeMap, BTreeSet};

use engine::vault::IntakeState;

mod activity;
mod credit;
mod market;
mod setup;

pub(super) use activity::{prediction_buy, quiet_buy_indication, reachable_armory_offer};
pub(super) use credit::attempt_credit_and_bundle;
pub(super) use market::{market_sell_if_unlocked, market_trade};
pub(super) use setup::{record_vault_states, setup_world, theme_average_fvm};

const T0: i64 = 7 * 86_400_000 * 1000;
pub(super) const CHUNK_TICKS: u64 = 12;

#[allow(clippy::struct_excessive_bools)]
pub(super) struct ScriptProfile {
    pub(super) primary: String,
    pub(super) secondary: String,
    pub(super) stack_collateral: Option<String>,
    pub(super) stack_lot: Option<String>,
    pub(super) credit_attempted: bool,
    pub(super) credit_repay_attempted: bool,
    pub(super) credit_repaid: bool,
    pub(super) injected_external_inflow_cents: i64,
    pub(super) bundle_attempted: bool,
    pub(super) prediction_buys: u32,
    pub(super) quiet_deals_target: u32,
    pub(super) quiet_attempts: u32,
    pub(super) market_trades: u32,
    pub(super) armory_redeem_attempts: u32,
    pub(super) previous_states: BTreeMap<String, IntakeState>,
    pub(super) full_episodes: u64,
    pub(super) first_profit_tick: Option<u64>,
    pub(super) peak_credit_util: i64,
    pub(super) peak_credit_outstanding: i64,
    pub(super) peak_active_promos: u64,
    pub(super) theme_skus: BTreeSet<String>,
    pub(super) initial_theme_fvm: i64,
}

#[cfg(test)]
mod tests {
    use super::{T0, attempt_credit_and_bundle, quiet_buy_indication, setup_world};
    use domain::enums::Difficulty;
    use std::path::{Path, PathBuf};

    fn data_dir() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
    }

    #[test]
    fn quiet_fixture_uses_existing_prices_without_rewriting_market_marks() {
        let (catalog, content) = crate::harness::load_data(&data_dir()).expect("data");
        let (mut world, state) =
            setup_world(&catalog, &content, Difficulty::Standard).expect("world");
        // Advance past the first indication expiry so a second deterministic
        // Quiet round includes a meaningfully priced stackable ask.
        world.advance_ticks(145);
        let markets_before = world.market.skus.clone();
        let now = world.world_time_ms;
        assert!(quiet_buy_indication(&mut world, &state.primary, now));
        assert_eq!(
            world.market.skus, markets_before,
            "quiet harness must not rewrite market valuation fields"
        );
        let entry = world
            .quiet
            .ledger
            .iter()
            .rev()
            .find(|entry| entry.profile_id == state.primary)
            .expect("quiet ledger entry");
        assert!(entry.cut_cents > 0, "selected Quiet trade must have a cut");
        assert!(entry.receive_value_cents > 0);
    }

    #[test]
    fn credit_fixture_books_external_inflow_and_repays_loan() {
        let (catalog, content) = crate::harness::load_data(&data_dir()).expect("data");
        let (mut world, mut state) =
            setup_world(&catalog, &content, Difficulty::Standard).expect("world");
        assert!(state.injected_external_inflow_cents > 0);
        assert!(
            world
                .profile(&state.primary)
                .expect("profile")
                .external_inflow_cents
                >= state.injected_external_inflow_cents
        );
        // Borrow at T0, then advance into the repayment window so the test
        // exercises a real elapsed-time lifecycle rather than borrowing and
        // repaying at the same instant.
        attempt_credit_and_bundle(&mut world, &mut state).expect("credit borrow");
        assert!(state.credit_attempted);
        assert!(!state.credit_repaid, "repayment must wait for its window");
        let opened = world.credit_summary(&state.primary);
        assert!(opened.loan.is_some(), "scripted loan must open at T0");
        let outstanding_opened = world.credit.house_credit_outstanding_cents;
        assert!(outstanding_opened > 0);
        world.world_time_ms = T0 + 20 * 3_600_000;
        attempt_credit_and_bundle(&mut world, &mut state).expect("credit lifecycle");
        assert!(state.credit_repaid, "scripted repayment must execute");
        let summary = world.credit_summary(&state.primary);
        assert!(
            summary.loan.is_none(),
            "loan must be closed after repayment"
        );
        assert_eq!(
            world.profile(&state.primary).expect("profile").debt_cents,
            0
        );
        assert!(
            world.credit.house_credit_outstanding_cents < outstanding_opened,
            "house outstanding must fall after repayment"
        );
        assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    }
}
