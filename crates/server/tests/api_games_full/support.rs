use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::games::{GameCaseFamily, GameCaseRarity, GamesArtifact, PoolType};
use domain::pricebook::{Availability, PriceBook, PriceBookEntry};
use engine::games::{CompactOutcome, GameRecord, OutcomeKind};
use engine::progression::time::week_index;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::Value;
use server::bootstrap::{
    BootstrapError, bootstrap_with_store, load_catalog_data, load_content_data,
};
use server::pricebook::load_pricebook_data;
use server::state::AppState;
use tower::ServiceExt;

use crate::common::{TestResponse, full_data_dir, send_json, test_config_with_dir};

pub(super) struct FullInputs {
    pub(super) catalog: Catalog,
    pub(super) content: ContentBundle,
    pub(super) book: PriceBook,
}

pub(super) fn full_inputs() -> &'static FullInputs {
    static FULL: OnceLock<FullInputs> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = full_data_dir();
        let catalog = load_catalog_data(&dir).expect("load full catalog");
        let content = load_content_data(&dir.join("content")).expect("load full content");
        let book = load_pricebook_data(&dir)
            .expect("load full pricebook")
            .expect("pricebook present")
            .book;
        FullInputs {
            catalog,
            content,
            book,
        }
    })
}

pub(super) async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

pub(super) fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(super) fn temp_full_data_dir(
    games_json: &str,
    pricebook_json: Option<&str>,
) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let full = full_data_dir();
    for name in ["catalog.json", "content", "images"] {
        std::os::unix::fs::symlink(full.join(name), dir.path().join(name))
            .unwrap_or_else(|err| panic!("symlink {name}: {err}"));
    }
    fs::write(dir.path().join("games.json"), games_json).expect("write games.json");
    if let Some(book) = pricebook_json {
        fs::write(dir.path().join("pricebook.json"), book).expect("write pricebook.json");
    }
    dir
}

pub(super) async fn bootstrap_dir(dir: &Path) -> Result<server::state::AppState, BootstrapError> {
    bootstrap_with_store(
        test_config_with_dir(4242, dir.to_path_buf()),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
}

pub(super) fn pick_drop_and_hero(artifact: &GamesArtifact, catalog: &Catalog) -> (String, String) {
    let hero_sku = artifact
        .cases
        .iter()
        .flat_map(|case| case.theme.hero_skus.iter())
        .find(|sku| catalog.skus.iter().any(|entry| entry.id == **sku))
        .expect("hero sku in catalog")
        .clone();
    let drop_sku = artifact
        .cases
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.clone()))
        .find(|sku| *sku != hero_sku && catalog.skus.iter().any(|entry| entry.id == *sku))
        .expect("drop sku in catalog");
    (drop_sku, hero_sku)
}

fn pricebook_key(catalog: &Catalog, sku_id: &str) -> (String, Option<String>) {
    let sku = catalog
        .skus
        .iter()
        .find(|sku| sku.id == sku_id)
        .expect("sku in catalog");
    (
        sku.market_hash_name.clone().expect("market hash name"),
        domain::games::pricebook_version_for(sku.phase.as_deref()).map(str::to_string),
    )
}

fn entry_mut<'a>(
    book: &'a mut PriceBook,
    catalog: &Catalog,
    sku_id: &str,
) -> &'a mut PriceBookEntry {
    let (market_hash_name, version) = pricebook_key(catalog, sku_id);
    book.entries
        .iter_mut()
        .find(|entry| entry.market_hash_name == market_hash_name && entry.version == version)
        .expect("pricebook entry")
}

#[derive(Debug, Clone, Copy)]
pub(super) enum BookMutation {
    SuggestedOnly,
    Unavailable,
    ZeroQuantity,
    MedianZero,
    Removed,
}

pub(super) fn mutate_book(
    book: &mut PriceBook,
    catalog: &Catalog,
    sku_id: &str,
    mutation: BookMutation,
) {
    if matches!(mutation, BookMutation::Removed) {
        let (market_hash_name, version) = pricebook_key(catalog, sku_id);
        let index = book
            .entries
            .iter()
            .position(|entry| {
                entry.market_hash_name == market_hash_name && entry.version == version
            })
            .expect("pricebook entry");
        book.entries.remove(index);
        return;
    }
    let entry = entry_mut(book, catalog, sku_id);
    match mutation {
        BookMutation::SuggestedOnly => {
            entry.quantity = 0;
            entry.availability = Availability::SuggestedOnly;
            entry.suggested_price_cents = Some(100);
            entry.min_price_cents = None;
            entry.median_price_cents = None;
            entry.mean_price_cents = None;
            entry.max_price_cents = None;
        }
        BookMutation::Unavailable => {
            entry.quantity = 0;
            entry.availability = Availability::Unavailable;
            entry.suggested_price_cents = None;
            entry.min_price_cents = None;
            entry.median_price_cents = None;
            entry.mean_price_cents = None;
            entry.max_price_cents = None;
        }
        BookMutation::ZeroQuantity => {
            entry.quantity = 0;
        }
        BookMutation::MedianZero => {
            entry.median_price_cents = Some(0);
        }
        BookMutation::Removed => unreachable!("removed handled above"),
    }
}

pub(super) fn sample_case_open_record() -> GameRecord {
    GameRecord::CaseOpen {
        id: "game_000001".to_string(),
        serial: 1,
        at_ms: 1_700_006_400_001,
        world_time_ms: 1_700_006_400_000,
        case_id: "gcase_0001".to_string(),
        family: GameCaseFamily::Standard,
        rarity: GameCaseRarity::Common,
        pool_type: PoolType::Mixed,
        qty: 1,
        price_per_open_cents: 100,
        total_cost_cents: 100,
        outcomes: vec![CompactOutcome {
            kind: OutcomeKind::Stack,
            item_id: "stack_000001".to_string(),
            sku: "sticker-34_stack".to_string(),
            estimated_value_cents: 500,
            roll_bps: 999,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
        }],
        total_estimated_value_cents: 500,
        best_value_cents: 500,
        big_pull_count: 1,
    }
}

pub(super) struct RawHttpResponse {
    pub(super) status: StatusCode,
    headers: HeaderMap,
    pub(super) bytes: Vec<u8>,
}

impl RawHttpResponse {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

pub(super) async fn request_raw_http(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> RawHttpResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request builds"),
        None => builder.body(Body::empty()).expect("request builds"),
    };
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawHttpResponse {
        status,
        headers,
        bytes,
    }
}

pub(super) async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

pub(super) async fn set_full_smoke_vault_balance(state: &AppState, profile_id: &str, cents: i64) {
    state
        .commit_mutation(|world| {
            if let Some(profile) = world.profile_mut(profile_id) {
                profile.balances.vault_cents = cents;
            }
            Ok(())
        })
        .await
        .expect("fund profile");
}

/// Explicit full-data bot setup for the smoke battles: initialize the seeded
/// ecosystem and guarantee active non-analyst firms cover test entry fees.
pub(super) async fn seed_full_smoke_bots(state: &AppState) {
    state
        .commit_mutation(|world| {
            world.ensure_bots_initialized(world.world_time_ms);
            let week = week_index(world.world_time_ms);
            let updates: Vec<(String, String)> = world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && !bot.is_analyst)
                .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
                .collect();
            for (firm_id, actor_id) in updates {
                if let Some(bot) = world.bots.bots.get_mut(&firm_id) {
                    bot.weekly_budget_cents = bot.weekly_budget_cents.max(100_000_000);
                    bot.weekly_budget_overridden = true;
                    bot.weekly_spent_cents = 0;
                    bot.week_index = week;
                    bot.status = "active".to_string();
                }
                let account = world.venue_accounts.accounts.entry(actor_id).or_default();
                account.vault_cents = account.vault_cents.max(100_000_000);
            }
            Ok(())
        })
        .await
        .expect("seed smoke bots");
}

pub(super) fn outcome_slot(outcomes: &[Value], index: usize) -> &Value {
    outcomes
        .get(index)
        .unwrap_or_else(|| panic!("missing outcome {index}"))
}
