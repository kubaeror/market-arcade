//! Migration failure-path regression test (no live PostgreSQL required).

use std::time::Duration;

use persistence::{StoreError, run_migrations};

#[tokio::test]
async fn run_migrations_surfaces_migration_error_on_unreachable_database() {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(150))
        .connect_lazy("postgres://vault:vault@127.0.0.1:1/vault")
        .expect("lazy pool");
    let err = run_migrations(&pool)
        .await
        .expect_err("unreachable database must fail migration");
    assert!(
        matches!(err, StoreError::Migration(_)),
        "expected StoreError::Migration, got {err:?}"
    );
}
