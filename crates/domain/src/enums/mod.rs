//! Shared vocabulary enums used across engine, persistence and server.
//!
//! String representations match `docs/CONTENT.md` and the JSON data files so
//! values can be serialized directly into snapshots and API payloads.

mod basic;
mod contacts;
mod progression;

pub use basic::{Difficulty, LockKind, LockScope, SkillPath, TradePlatform, Venue, Wallet};
pub use contacts::ContactId;
pub use progression::{ObjectiveKind, RewardKind};

#[cfg(test)]
mod tests {
    use super::{
        ContactId, Difficulty, LockKind, ObjectiveKind, RewardKind, SkillPath, Venue, Wallet,
    };

    #[test]
    fn difficulty_and_wallet_roundtrip() {
        for difficulty in Difficulty::ALL {
            let json = serde_json::to_string(&difficulty).unwrap();
            assert_eq!(json, format!("\"{}\"", difficulty.as_str()));
            let parsed: Difficulty = serde_json::from_str(&json).unwrap();
            assert_eq!(parsed, difficulty);
            assert_eq!(Difficulty::parse(difficulty.as_str()).unwrap(), difficulty);
        }
        assert!(Difficulty::parse("nightmare").is_err());
        for wallet in Wallet::ALL {
            let json = serde_json::to_string(&wallet).unwrap();
            assert_eq!(json, format!("\"{}\"", wallet.as_str()));
            assert_eq!(Wallet::parse(wallet.as_str()).unwrap(), wallet);
        }
        assert!(Wallet::parse("cash").is_err());
    }

    #[test]
    fn contact_ids_match_content_files() {
        assert_eq!(ContactId::ALL.len(), 12);
        for id in ContactId::ALL {
            assert_eq!(ContactId::parse(id.as_str()).unwrap(), id);
            let json = serde_json::to_string(&id).unwrap();
            assert_eq!(json, format!("\"{}\"", id.as_str()));
        }
        assert!(ContactId::parse("nobody").is_err());
    }

    #[test]
    fn objective_and_reward_vocabularies_cover_docs() {
        assert_eq!(ObjectiveKind::ALL.len(), 29);
        for kind in ObjectiveKind::ALL {
            assert_eq!(ObjectiveKind::parse(kind.as_str()).unwrap(), kind);
            let json = serde_json::to_string(&kind).unwrap();
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
        }
        assert!(ObjectiveKind::parse("teleport").is_err());
        assert_eq!(RewardKind::ALL.len(), 7);
        for kind in RewardKind::ALL {
            assert_eq!(RewardKind::parse(kind.as_str()).unwrap(), kind);
        }
        assert!(RewardKind::parse("gold").is_err());
    }

    #[test]
    fn venues_paths_and_locks_have_stable_keys() {
        assert_eq!(Venue::ALL.len(), 10);
        for venue in Venue::ALL {
            assert_eq!(venue.as_str().parse::<Venue>().unwrap(), venue);
        }
        assert!("casino".parse::<Venue>().is_err());
        assert_eq!(SkillPath::ALL.len(), 4);
        assert!(!LockKind::Purchase.uses_reward_duration());
        assert!(LockKind::Container.uses_reward_duration());
        assert_eq!(LockKind::Armory.as_str(), "armory");
    }
}
