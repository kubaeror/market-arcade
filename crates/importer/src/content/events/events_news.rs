use super::{
    BTreeMap, CredibilityTier, GazetteSection, HeadlineTemplate, NewsChannel, NewsContent, Rumor,
    WireTemplate,
};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn news_content() -> NewsContent {
    NewsContent {
        channels: vec![
            channel("unboxing_wire", "Unboxing Wire", "real-time", "hype"),
            channel("armory_wire", "Armory Wire", "real-time", "crisp"),
            channel("liquidation_wire", "Liquidation Wire", "real-time", "dry"),
            channel("market_wire", "Market Wire", "real-time", "lively"),
            channel("gazette", "The Vault Gazette", "weekly", "editorial"),
            channel(
                "newsroom_headlines",
                "Newsroom Headlines",
                "real-time",
                "neutral",
            ),
        ],
        wire_templates: vec![
            wire(
                "wire_unbox_big_pull",
                "unboxing_wire",
                "container_open",
                "{handle} unboxed {item} from {container} — valued at {value}.",
            ),
            wire(
                "wire_unbox_batch",
                "unboxing_wire",
                "container_open_batch",
                "{handle} opened {count} {container}s; best pull {item}.",
            ),
            wire(
                "wire_armory_pass",
                "armory_wire",
                "armory_pass",
                "{count} Armory Passes activated since the rotation started.",
            ),
            wire(
                "wire_armory_redeem",
                "armory_wire",
                "armory_redeem",
                "Top redemption this rotation: {item} at {credits} credits.",
            ),
            wire(
                "wire_armory_rotation",
                "armory_wire",
                "armory_rotation",
                "Rotation #{n} is live: {theme}. Old offers leave at the next cycle.",
            ),
            wire(
                "wire_liquidation_start",
                "liquidation_wire",
                "bankruptcy_wave",
                "{firm} enters liquidation; {lots} lots pending at the desk.",
            ),
            wire(
                "wire_liquidation_sold",
                "liquidation_wire",
                "lot_sold",
                "Liquidation lot {lot} sold for {value} via {handle}.",
            ),
            wire(
                "wire_market_big_print",
                "market_wire",
                "big_print",
                "BIG PRINT: {qty} {item} at {price} by {handle}.",
            ),
            wire(
                "wire_market_comment",
                "market_wire",
                "market_comment",
                "{author}: \"{comment}\"",
            ),
            wire(
                "wire_gazette_obituary",
                "gazette",
                "firm_bankrupt",
                "Obituary: {firm} ({archetype}) closed its books this week. Former firm.",
            ),
            wire(
                "wire_gazette_record",
                "gazette",
                "record_break",
                "Record: {item} changed hands at {price}, the week's biggest flip by {handle}.",
            ),
            wire(
                "wire_market_armory_drop",
                "market_wire",
                "armory_drop",
                "{event}: fresh Armory offers lift {category} attention across the desks.",
            ),
            wire(
                "wire_market_flash_sale",
                "market_wire",
                "vault_flash_sale",
                "{event}: storefront flash discounts on {category} draw heavy demand.",
            ),
        ],
        headline_templates: vec![
            headline(
                "head_move_up",
                "movers",
                "{item} jumps {pct} after {context}.",
            ),
            headline(
                "head_move_down",
                "movers",
                "{item} slides {pct} as {context}.",
            ),
            headline(
                "head_whale",
                "whale_watch",
                "Whale Watch: {handle} absorbed {pct} of tracked float in {item}.",
            ),
            headline(
                "head_dump",
                "whale_watch",
                "{handle} unwinds {pct} of {item} float; asks deepen.",
            ),
            headline("head_event", "calendar", "{event} begins {when}: {summary}"),
            headline(
                "head_rumor",
                "rumor_mill",
                "Rumor ({credibility}): {rumor_text}",
            ),
            headline(
                "head_promo",
                "in_the_vault",
                "In the Vault: {item} at {discount} off Steam Price, {stock} left.",
            ),
            headline(
                "head_regime",
                "market_pulse",
                "Market regime shifts to {regime} after {trigger}.",
            ),
            headline(
                "head_boom",
                "calendar",
                "{event} sweeps {category}: {summary}",
            ),
            headline(
                "head_rumor_verdict",
                "rumor_mill",
                "{event}: {credibility} verdict on {rumor_text}",
            ),
            headline(
                "head_vault_today",
                "in_the_vault",
                "Daily Vault recap: {regime} tape with {item} leading.",
            ),
        ],
        gazette_sections: vec![
            gazette_section(
                "gaz_cover",
                "Cover Story",
                "The week's biggest story, with charts and related SKUs.",
            ),
            gazette_section(
                "gaz_prints",
                "Biggest Prints",
                "The week's largest public prints and flips.",
            ),
            gazette_section(
                "gaz_firms",
                "Firm Reports",
                "Selected firms report P&L, top positions and outlook.",
            ),
            gazette_section(
                "gaz_obituaries",
                "Obituaries",
                "Failed firms, liquidation outcomes and lessons.",
            ),
            gazette_section(
                "gaz_armory",
                "Armory Review",
                "Pass activity, redemptions and rotation outlook.",
            ),
            gazette_section(
                "gaz_rumor",
                "Rumour Verdict",
                "Which rumors were confirmed or denied this week.",
            ),
            gazette_section(
                "gaz_league",
                "League Tables",
                "Weekly division standings, promotions and demotions.",
            ),
            gazette_section(
                "gaz_rival",
                "Rival Watch",
                "Rivalry duels: auctions, float fights and challenge results.",
            ),
        ],
        placeholder_vocabulary: BTreeMap::from([
            (
                "{handle}".to_owned(),
                "Profile, bot firm or contact display handle.".to_owned(),
            ),
            (
                "{item}".to_owned(),
                "Full display name of the SKU or base item.".to_owned(),
            ),
            (
                "{container}".to_owned(),
                "Container display name.".to_owned(),
            ),
            (
                "{value}".to_owned(),
                "USD amount formatted by the frontend.".to_owned(),
            ),
            (
                "{price}".to_owned(),
                "Unit price formatted by the frontend.".to_owned(),
            ),
            (
                "{pct}".to_owned(),
                "Percentage with one decimal.".to_owned(),
            ),
            ("{discount}".to_owned(), "Percentage discount.".to_owned()),
            ("{count}".to_owned(), "Integer count.".to_owned()),
            ("{qty}".to_owned(), "Trade quantity in units.".to_owned()),
            ("{credits}".to_owned(), "Armory credits count.".to_owned()),
            ("{event}".to_owned(), "Event display name.".to_owned()),
            ("{when}".to_owned(), "Game-time date/time.".to_owned()),
            (
                "{regime}".to_owned(),
                "Market regime display name.".to_owned(),
            ),
            (
                "{credibility}".to_owned(),
                "Rumor credibility tier label.".to_owned(),
            ),
            ("{rumor_text}".to_owned(), "Rumor headline text.".to_owned()),
            ("{firm}".to_owned(), "Bot firm display name.".to_owned()),
            ("{archetype}".to_owned(), "Firm archetype label.".to_owned()),
            ("{author}".to_owned(), "Market Wire author name.".to_owned()),
            (
                "{comment}".to_owned(),
                "Short voice line from firms.json.".to_owned(),
            ),
            (
                "{theme}".to_owned(),
                "Armory rotation theme label.".to_owned(),
            ),
            ("{n}".to_owned(), "Rotation or issue number.".to_owned()),
            ("{lot}".to_owned(), "Lot title.".to_owned()),
            ("{lots}".to_owned(), "Lot count.".to_owned()),
            ("{summary}".to_owned(), "One-line event summary.".to_owned()),
            (
                "{context}".to_owned(),
                "Short cause description from the event.".to_owned(),
            ),
            (
                "{trigger}".to_owned(),
                "Regime trigger description.".to_owned(),
            ),
            ("{stock}".to_owned(), "Promo stock remaining.".to_owned()),
            (
                "{category}".to_owned(),
                "Catalog category display name.".to_owned(),
            ),
            (
                "{collection}".to_owned(),
                "Collection display name.".to_owned(),
            ),
            (
                "{direction}".to_owned(),
                "Price direction label, e.g. \"up\" or \"down\".".to_owned(),
            ),
            (
                "{rarity}".to_owned(),
                "Rarity display name (e.g. Covert).".to_owned(),
            ),
            ("{sticker}".to_owned(), "Sticker display name.".to_owned()),
            ("{rival}".to_owned(), "Rival firm display name.".to_owned()),
            (
                "{rumor}".to_owned(),
                "Rumor topic display label.".to_owned(),
            ),
            (
                "{threshold}".to_owned(),
                "Price threshold formatted by the frontend.".to_owned(),
            ),
        ]),
    }
}

fn channel(id: &str, name: &str, cadence: &str, tone: &str) -> NewsChannel {
    NewsChannel {
        id: id.to_owned(),
        name: name.to_owned(),
        cadence: cadence.to_owned(),
        tone: tone.to_owned(),
    }
}

fn wire(id: &str, channel: &str, trigger: &str, template: &str) -> WireTemplate {
    WireTemplate {
        id: id.to_owned(),
        channel: channel.to_owned(),
        trigger: trigger.to_owned(),
        template: template.to_owned(),
    }
}

fn headline(id: &str, section: &str, template: &str) -> HeadlineTemplate {
    HeadlineTemplate {
        id: id.to_owned(),
        section: section.to_owned(),
        template: template.to_owned(),
    }
}

fn gazette_section(id: &str, name: &str, description: &str) -> GazetteSection {
    GazetteSection {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

pub(super) fn rumors() -> Vec<Rumor> {
    vec![
        rumor(
            "rumor_new_collection",
            "new_collection",
            "A new collection is coming to the next Operation.",
            &[
                "A {collection}-themed operation is said to be in the works.",
                "Wholesale channels mention {category} restocks for an upcoming theme.",
            ],
            900,
        ),
        rumor(
            "rumor_case_discontinued",
            "case_discontinued",
            "A case is about to leave the active drop pool.",
            &[
                "{container} may leave the drop pool soon.",
                "Suppliers are holding {container} stock.",
            ],
            700,
        ),
        rumor(
            "rumor_balance_change",
            "balance_change",
            "A weapon balance patch is coming.",
            &[
                "Balance notes leak: {category} changes incoming.",
                "Pros are testing a patch that touches {category}.",
            ],
            800,
        ),
        rumor(
            "rumor_armory_rotation",
            "armory_rotation",
            "The next Armory rotation theme.",
            &[
                "The next rotation is themed around {theme}.",
                "Armory previews hint at {category} offers.",
            ],
            800,
        ),
        rumor(
            "rumor_price_target",
            "price_target",
            "A price target for a specific item.",
            &[
                "Analysts whisper {item} is headed {direction}.",
                "A desk set a {direction} target on {item}.",
            ],
            600,
        ),
        rumor(
            "rumor_whale_move",
            "whale_move",
            "A whale is accumulating or dumping a position.",
            &[
                "A large holder is quietly building in {item}.",
                "{handle} may be unwinding {item}.",
            ],
            600,
        ),
    ]
}

fn rumor(id: &str, topic: &str, description: &str, templates: &[&str], base_weight: u64) -> Rumor {
    Rumor {
        id: id.to_owned(),
        topic: topic.to_owned(),
        description: description.to_owned(),
        credibility_tiers: vec![
            CredibilityTier {
                tier: "unverified".to_owned(),
                weight_bps: base_weight,
            },
            CredibilityTier {
                tier: "low".to_owned(),
                weight_bps: base_weight / 2,
            },
            CredibilityTier {
                tier: "medium".to_owned(),
                weight_bps: base_weight / 4,
            },
            CredibilityTier {
                tier: "high".to_owned(),
                weight_bps: base_weight / 8,
            },
        ],
        headline_templates: templates.iter().map(|t| (*t).to_owned()).collect(),
        confirm_event: "rumor_confirmed".to_owned(),
        deny_event: "rumor_denied".to_owned(),
    }
}
