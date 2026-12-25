//! VAULT730 Games Arcade offline artifact tooling.
//!
//! - [`blueprint`]: committed 100-case blueprint model/loader (pinned SHA-256)
//! - [`progression`]: fixed Arcade Pass tiers, missions, achievements/titles
//! - [`generate`]: deterministic artifact generation and shared EV checks
//! - [`validate`]: full artifact validation against catalog/PriceBook/content
//! - [`docs`]: deterministic `docs/GAMES.md` renderer

pub mod blueprint;
pub mod docs;
pub mod generate;
pub mod progression;
pub mod validate;

pub use blueprint::{BLUEPRINT_SHA256, GamesBlueprint, load_blueprint};
pub use docs::render_games_doc;
pub use generate::{GamesValidationSummary, generate_games_artifact, write_games_outputs};
pub use validate::{validate_games_dir, validate_games_file};
