//! Migration failure-path regression test (no live PostgreSQL required).

use persistence::{Database, StoreError};

#[tokio::test]
async fn run_migrations_surfaces_migration_error_on_unreachable_database() {
    let database = Database::connect_lazy("postgres://vault:vault@127.0.0.1:1/vault")
        .expect("lazy database handle");
    let err = database
        .run_migrations()
        .await
        .expect_err("unreachable database must fail migration");
    assert!(
        matches!(err, StoreError::Migration(_)),
        "expected StoreError::Migration, got {err:?}"
    );
}
