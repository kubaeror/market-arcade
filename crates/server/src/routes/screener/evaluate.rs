use std::cmp::Ordering;

use crate::dto::screener::ScreenerRow;

use super::query::{Condition, Field, Logic, Op};

fn numeric_value(row: &ScreenerRow, field: Field) -> Option<i64> {
    match field {
        Field::PriceCents => row.price_cents,
        Field::DiscountVsReferenceBps => row.discount_vs_reference_bps,
        Field::SpreadBps => row.spread_bps,
        Field::Change24hBps => row.change_24h_bps,
        Field::Change7dBps => row.change_7d_bps,
        Field::Volume24hGrossCents => Some(row.volume_24h_gross_cents),
        Field::DemandScoreBps => Some(row.demand_score_bps),
        Field::ConsensusExpectedChangeBps => row.consensus_expected_change_bps,
        Field::ConsensusBullishBps => row.consensus_bullish_bps,
        Field::ConsensusConfidenceBps => row.consensus_confidence_bps,
        Field::ConfidenceBps => Some(row.confidence_bps),
        Field::IntakeState | Field::DemandLabel | Field::Category | Field::Rarity => None,
    }
}

fn text_value(row: &ScreenerRow, field: Field) -> &str {
    match field {
        Field::IntakeState => row.intake_state.as_str(),
        Field::DemandLabel => row.demand_label.as_str(),
        Field::Category => row.category.as_str(),
        Field::Rarity => row.rarity.as_str(),
        _ => "",
    }
}

#[allow(clippy::cast_precision_loss)]
fn numeric_condition_matches(raw: Option<i64>, op: Op, value: &str) -> bool {
    let Some(raw) = raw else {
        return false;
    };
    let Ok(target) = value.parse::<f64>() else {
        return false;
    };
    if !target.is_finite() {
        return false;
    }
    let lhs = raw as f64;
    let ordering = lhs.total_cmp(&target);
    match op {
        Op::Gte => ordering != Ordering::Less,
        Op::Lte => ordering != Ordering::Greater,
        Op::Eq => ordering == Ordering::Equal,
        Op::Neq => ordering != Ordering::Equal,
        Op::Contains => raw.to_string().contains(value),
    }
}

fn text_condition_matches(raw: &str, op: Op, value: &str) -> bool {
    let text = raw.to_lowercase();
    let needle = value.to_lowercase();
    if needle.is_empty() {
        return true;
    }
    match op {
        Op::Eq => text == needle,
        Op::Neq => text != needle,
        Op::Contains => text.contains(&needle),
        Op::Gte | Op::Lte => false,
    }
}

fn condition_matches(row: &ScreenerRow, condition: &Condition) -> bool {
    if condition.field.is_text() {
        text_condition_matches(
            text_value(row, condition.field),
            condition.op,
            &condition.value,
        )
    } else {
        numeric_condition_matches(
            numeric_value(row, condition.field),
            condition.op,
            &condition.value,
        )
    }
}

pub(super) fn conditions_match(row: &ScreenerRow, conditions: &[Condition], logic: Logic) -> bool {
    if conditions.is_empty() {
        return true;
    }
    match logic {
        Logic::And => conditions
            .iter()
            .all(|condition| condition_matches(row, condition)),
        Logic::Or => conditions
            .iter()
            .any(|condition| condition_matches(row, condition)),
    }
}

pub(super) fn row_matches_search(row: &ScreenerRow, needle: &str) -> bool {
    format!(
        "{} {} {} {}",
        row.name, row.sku, row.category_name, row.rarity_name
    )
    .to_lowercase()
    .contains(needle)
}

pub(super) fn compare_rows(a: &ScreenerRow, b: &ScreenerRow, sort: &str) -> Ordering {
    let ordering = match sort {
        "best_price" | "price_asc" => a
            .price_cents
            .unwrap_or(a.reference_price_cents)
            .cmp(&b.price_cents.unwrap_or(b.reference_price_cents)),
        "price_desc" => b
            .price_cents
            .unwrap_or(b.reference_price_cents)
            .cmp(&a.price_cents.unwrap_or(a.reference_price_cents)),
        "biggest_discount" => b
            .discount_vs_reference_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.discount_vs_reference_bps.unwrap_or(i64::MIN)),
        "biggest_spread" => b
            .spread_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.spread_bps.unwrap_or(i64::MIN)),
        "newly_listed" => b.newly_listed_at_ms.cmp(&a.newly_listed_at_ms),
        "top_volume" => b
            .volume_24h_gross_cents
            .cmp(&a.volume_24h_gross_cents)
            .then_with(|| b.volume_24h_qty.cmp(&a.volume_24h_qty)),
        "below_steam" => b
            .discount_vs_reference_bps
            .unwrap_or(i64::MIN)
            .cmp(&a.discount_vs_reference_bps.unwrap_or(i64::MIN))
            .then_with(|| b.best_ask_cents.is_some().cmp(&a.best_ask_cents.is_some())),
        "price_to_steam_asc" => {
            let a_price = i128::from(a.price_cents.unwrap_or(a.reference_price_cents));
            let b_price = i128::from(b.price_cents.unwrap_or(b.reference_price_cents));
            let lhs = a_price * i128::from(b.reference_price_cents.max(1));
            let rhs = b_price * i128::from(a.reference_price_cents.max(1));
            lhs.cmp(&rhs)
        }
        _ => Ordering::Equal,
    };
    ordering.then_with(|| a.sku.cmp(&b.sku))
}
