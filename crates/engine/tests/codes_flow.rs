//! Pure engine tests for operator voucher codes: validation, redemption,
//! limits, per-profile-once, real-UTC expiry and revocation.

mod common;

use std::path::PathBuf;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::codes::NewCode;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_000_000_000_000;

fn new_world() -> World {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let (catalog, content) = common::load_catalog_and_content(&dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn create(world: &mut World, name: &str, difficulty: Difficulty, now: i64) -> String {
    world
        .create_profile(name, difficulty, None, now)
        .expect("profile created")
        .id
}

fn code_for(wallet: Wallet, amount: i64) -> NewCode {
    NewCode {
        code: None,
        wallet,
        amount_cents: amount,
        max_redemptions: None,
        per_profile_once: None,
        expires_at_ms: None,
        note: None,
    }
}

#[test]
fn codes_validation_redeem_limits_expiry_and_revocation() {
    let mut world = new_world();
    let first = create(&mut world, "First", Difficulty::Standard, T0);
    let second = create(&mut world, "Second", Difficulty::Standard, T0);

    // Validation errors.
    let mut invalid = code_for(Wallet::Market, 0);
    assert!(matches!(
        world.create_code(&invalid, T0),
        Err(WorldError::InvalidAmount(_))
    ));
    invalid = code_for(Wallet::Market, 100);
    invalid.max_redemptions = Some(0);
    assert!(matches!(
        world.create_code(&invalid, T0),
        Err(WorldError::InvalidCodeDefinition(_))
    ));
    let mut expired_new = code_for(Wallet::Market, 100);
    expired_new.expires_at_ms = Some(T0);
    assert!(matches!(
        world.create_code(&expired_new, T0),
        Err(WorldError::InvalidCodeDefinition(_))
    ));
    let mut custom = code_for(Wallet::Vault, 250);
    custom.code = Some("  promo-100 ".to_string());
    custom.max_redemptions = Some(2);
    let created = world.create_code(&custom, T0).expect("created");
    assert_eq!(created.code, "PROMO-100");
    assert_eq!(created.max_redemptions, 2);
    assert!(created.per_profile_once);
    assert!(matches!(
        world.create_code(&custom, T0),
        Err(WorldError::CodeExists)
    ));

    // Generated code shape and redemption normalization.
    let generated = world
        .create_code(&code_for(Wallet::Market, 500), T0)
        .expect("generated");
    assert!(generated.code.starts_with("VAULT-"));
    assert_eq!(generated.code.len(), 15);
    assert!(matches!(
        world.redeem_code("NOPE-0000-0000", &first, T0),
        Err(WorldError::InvalidCode)
    ));
    let messy = format!("  {}  ", generated.code.to_lowercase());
    let outcome = world.redeem_code(&messy, &first, T0 + 1).expect("redeem");
    assert_eq!(outcome.code, generated.code);
    assert_eq!(outcome.wallet, Wallet::Market);
    assert_eq!(outcome.amount_cents, 500);
    assert_eq!(outcome.remaining_redemptions, 0);
    let profile = world.profile(&first).expect("profile");
    assert_eq!(profile.balances.market_cents, 35_500);
    assert_eq!(profile.balances.vault_cents, 35_000);
    assert_eq!(profile.external_inflow_cents, 70_500);
    assert_eq!(profile.net_worth_cents(), 70_500);
    let notification = profile
        .notifications
        .iter()
        .find(|notification| notification.id == outcome.notification_id)
        .expect("redemption notification");
    assert_eq!(notification.kind, "code_redeemed");
    assert_eq!(
        notification.message,
        "Voucher code credited to your market balance."
    );
    assert!(!notification.message.contains(&generated.code));
    let journal = profile
        .journal
        .iter()
        .rev()
        .find(|entry| entry.kind == "code_redeemed")
        .expect("redemption journal entry");
    assert_eq!(journal.text, "Redeemed a voucher code.");
    assert!(!journal.text.contains(&generated.code));
    let ledger = world
        .ledger
        .iter()
        .find(|entry| entry.id == outcome.ledger_entry_id)
        .expect("ledger entry");
    assert_eq!(ledger.kind, engine::LedgerKind::CodeRedeem);
    assert_eq!(ledger.wallet, Wallet::Market);
    assert_eq!(ledger.amount_cents, 500);
    assert_eq!(ledger.balance_after_cents, 35_500);
    assert_eq!(ledger.reference.as_deref(), Some(generated.code.as_str()));
    assert!(ledger.is_external_inflow());

    assert!(matches!(
        world.redeem_code(&generated.code, &first, T0 + 2),
        Err(WorldError::CodeAlreadyRedeemed)
    ));
    assert!(matches!(
        world.redeem_code(&generated.code, &second, T0 + 2),
        Err(WorldError::CodeLimitReached)
    ));
}

#[test]
fn codes_second_profile_repeatable_expiry_revocation_and_revoke_errors() {
    let mut world = new_world();
    let first = create(&mut world, "First", Difficulty::Standard, T0);
    let second = create(&mut world, "Second", Difficulty::Standard, T0);
    let third = create(&mut world, "Third", Difficulty::Standard, T0);
    let mut promo = code_for(Wallet::Vault, 250);
    promo.code = Some("PROMO-100".to_string());
    promo.max_redemptions = Some(2);
    world.create_code(&promo, T0).expect("created");

    // Vault code with two global redemptions and per-profile once.
    world
        .redeem_code("promo-100", &first, T0 + 3)
        .expect("first use");
    assert_eq!(
        world.profile(&first).expect("p").balances.vault_cents,
        35_250
    );
    assert!(matches!(
        world.redeem_code("PROMO-100", &first, T0 + 4),
        Err(WorldError::CodeAlreadyRedeemed)
    ));
    world
        .redeem_code("PROMO-100", &second, T0 + 4)
        .expect("second use");
    assert!(matches!(
        world.redeem_code("PROMO-100", &third, T0 + 5),
        Err(WorldError::CodeLimitReached)
    ));

    // per_profile_once = false allows repeated uses by one profile up to limit.
    let mut repeatable = code_for(Wallet::Market, 100);
    repeatable.code = Some("REPEAT-ME".to_string());
    repeatable.max_redemptions = Some(2);
    repeatable.per_profile_once = Some(false);
    world.create_code(&repeatable, T0).expect("repeatable");
    world.redeem_code("repeat-me", &first, T0 + 6).expect("r1");
    world.redeem_code("repeat-me", &first, T0 + 7).expect("r2");
    assert!(matches!(
        world.redeem_code("repeat-me", &first, T0 + 8),
        Err(WorldError::CodeLimitReached)
    ));

    // Expiry uses real UTC milliseconds.
    let mut expiring = code_for(Wallet::Vault, 777);
    expiring.code = Some("EXPIRING".to_string());
    expiring.expires_at_ms = Some(T0 + 100);
    world.create_code(&expiring, T0).expect("expiring");
    assert_eq!(
        world
            .redeem_code("EXPIRING", &third, T0 + 99)
            .expect("before expiry")
            .amount_cents,
        777
    );
    let mut late = code_for(Wallet::Market, 888);
    late.code = Some("LATE-CODE".to_string());
    late.expires_at_ms = Some(T0 + 100);
    world.create_code(&late, T0 + 50).expect("late");
    assert!(matches!(
        world.redeem_code("LATE-CODE", &third, T0 + 100),
        Err(WorldError::CodeExpired)
    ));

    // Revocation.
    let mut revoked = code_for(Wallet::Market, 100);
    revoked.code = Some("REVOKE-ME".to_string());
    world.create_code(&revoked, T0).expect("revoke target");
    let revoked_code = world.revoke_code(" revoke-me ", T0 + 10).expect("revoke");
    assert!(revoked_code.revoked);
    assert_eq!(revoked_code.revoked_at_ms, Some(T0 + 10));
    assert!(matches!(
        world.redeem_code("REVOKE-ME", &third, T0 + 11),
        Err(WorldError::CodeRevoked)
    ));
    assert!(matches!(
        world.revoke_code("MISSING-CODE", T0 + 12),
        Err(WorldError::CodeNotFound)
    ));
    assert!(matches!(
        world.revoke_code("bad code!", T0 + 12),
        Err(WorldError::InvalidCode)
    ));
}

#[test]
fn generated_codes_are_unique_deterministic_and_advance_rng_counter() {
    let mut first_world = new_world();
    let mut second_world = new_world();
    let first_draws = first_world.rng.draws;
    let first = first_world
        .create_code(&code_for(Wallet::Market, 100), T0)
        .expect("first generated")
        .code;
    let second = first_world
        .create_code(&code_for(Wallet::Vault, 100), T0)
        .expect("second generated")
        .code;
    assert_ne!(
        first, second,
        "generated codes must not replay the same stream"
    );
    assert!(
        first_world.rng.draws > first_draws,
        "draws counter must advance"
    );
    let deterministic_first = second_world
        .create_code(&code_for(Wallet::Market, 100), T0)
        .expect("deterministic first")
        .code;
    let deterministic_second = second_world
        .create_code(&code_for(Wallet::Vault, 100), T0)
        .expect("deterministic second")
        .code;
    assert_eq!(first, deterministic_first);
    assert_eq!(second, deterministic_second);
}
