//! `data/content/agent_identities.json` — deterministic pools used by the
//! procedural firm identity generator (names, brands, labels, templates,
//! traits). The domain crate owns validation of pool sizes and safety.

use std::collections::BTreeMap;

use domain::content::AgentIdentityConfig;

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope,
};

/// Builds the committed generated-agent identity content envelope.
#[must_use]
#[allow(clippy::too_many_lines)]
pub fn build() -> ContentEnvelope<AgentIdentityConfig> {
    let archetype_labels = BTreeMap::from([
        (
            "market_maker".to_owned(),
            strings(&[
                "Two-Sided Desk",
                "Depth House",
                "Quote Guild",
                "Spread Works",
                "Anchor Book",
            ]),
        ),
        (
            "flipper".to_owned(),
            strings(&[
                "Flip Desk",
                "Turnaround Crew",
                "Spread Hunters",
                "Quick Turn Partners",
                "Margin Shift",
            ]),
        ),
        (
            "sniper".to_owned(),
            strings(&[
                "Fast Fill Desk",
                "First Look Crew",
                "Tick Hunters",
                "Reaction Desk",
                "Flash Bid Unit",
            ]),
        ),
        (
            "collector_fund".to_owned(),
            strings(&[
                "Vault Collection",
                "Rarity Fund",
                "Pattern Archive",
                "Specimen Trust",
                "Float Conservatory",
            ]),
        ),
        (
            "whale".to_owned(),
            strings(&[
                "Deep Pockets",
                "Flow Whale",
                "Block Desk",
                "Size Office",
                "Wave Capital",
            ]),
        ),
        (
            "casual_cohort".to_owned(),
            strings(&[
                "Weekend Crew",
                "Drop Club",
                "Regulars Table",
                "Community Pool",
                "Play Group",
            ]),
        ),
        (
            "unboxer_alchemist".to_owned(),
            strings(&[
                "Opening Bench",
                "Trade-Up Lab",
                "Case Studio",
                "Contract Workshop",
                "Container Atelier",
            ]),
        ),
        (
            "analyst".to_owned(),
            strings(&[
                "Research Desk",
                "Signal Office",
                "Market Notes",
                "Desk Research",
                "Tape Review",
            ]),
        ),
    ]);

    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: AgentIdentityConfig {
            note: "Deterministic ASCII-safe pools for procedural firm identities: name parts, brand prefixes/suffixes, archetype labels, bio/tagline templates and strategy traits. The engine composes unique names and personas from these pools; validation rejects undersized, duplicate or banned tokens.".to_owned(),
            first_name_parts: strings(&[
                "Alder", "Bram", "Celia", "Dax", "Elowen", "Finch", "Greta", "Hollis", "Iris",
                "Joren", "Kira", "Lorne", "Mabel", "Nolan", "Orla", "Pavel", "Quincy", "Rhea",
                "Soren", "Tessa", "Ulric", "Vera", "Wren", "Xander", "Yara", "Zane", "Bryn",
                "Cora", "Dorian", "Esme", "Fenn", "Gale",
            ]),
            second_name_parts: strings(&[
                "Ashby", "Blackwell", "Calder", "Dunmore", "Easton", "Fairfax", "Galen",
                "Harlow", "Ives", "Jardine", "Keller", "Larkin", "Mercer", "Northrup", "Orwell",
                "Pryce", "Quill", "Rowan", "Sable", "Thorne", "Underhill", "Vance", "Whitlock",
                "Yarrow", "Zeller", "Bane", "Crane", "Doyle", "Ellery", "Frost", "Grey", "Hale",
            ]),
            name_prefixes: strings(&[
                "North", "Iron", "Silver", "Cobalt", "Amber", "Granite", "Harbor", "Summit",
                "Cedar", "Quartz", "Velocity", "Meridian",
            ]),
            name_suffixes: strings(&[
                "Capital",
                "Group",
                "Exchange",
                "Partners",
                "Holdings",
                "Works",
                "Collective",
                "Syndicate",
                "Trading",
                "Desks",
                "Union",
                "Labs",
            ]),
            archetype_labels,
            bio_templates: strings(&[
                "{name} runs {archetype} as {label}, staying close to {category} flow and reading every shift in {category} depth.",
                "Founded as {label}, {name} mixes disciplined {trait} sizing with patient entries across {category} markets.",
                "{name} built {label} around a simple rule: respect {category} liquidity, size by {trait}, and never chase a thin book.",
                "Traders at {label} know {name} for steady {trait} execution and a soft spot for {category} deals before the crowd arrives.",
                "What began as a small {category} book is now {label}, where {name} blends {trait} pricing with a long horizon.",
                "{name} keeps {label} focused on {category} spreads, pairing {trait} risk limits with quick, careful fills.",
                "At {label}, {name} treats {category} inventory as a portfolio: measured {trait} exposure first, headline second.",
                "The desk called {label} was shaped by {name} through years of {category} cycles and a strict {trait} playbook.",
            ]),
            tagline_templates: strings(&[
                "Measured {trait} flow in every {category} book.",
                "Built for {category} depth, priced by discipline.",
                "Quiet entries, {trait} exits, repeat.",
                "{category} liquidity with a {trait} edge.",
                "Read the tape, respect the spread, size with {trait}.",
                "A {label} built on {category} patience.",
                "Every quote earns its place at {label}.",
                "Steady hands across {category} cycles.",
            ]),
            trait_vocabulary: strings(&[
                "patient_entry",
                "fast_reaction",
                "deep_liquidity",
                "tight_spread",
                "risk_averse",
                "risk_seeking",
                "momentum_reader",
                "value_hunter",
                "contrarian",
                "trend_follower",
                "inventory_skew_aware",
                "event_driven",
                "float_focused",
                "pattern_curator",
                "volume_scaler",
                "cost_disciplined",
                "long_horizon",
                "opportunistic",
                "news_sensitive",
                "flow_sensitive",
            ]),
        },
    }
}

fn strings(values: &[&str]) -> Vec<String> {
    values.iter().map(|value| (*value).to_owned()).collect()
}

/// Serializes the agent identity envelope as compact readable JSON.
#[must_use]
///
/// # Panics
/// Panics if serialization fails, which cannot happen for these fixed-content
/// structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("agent identities serialize")
}
