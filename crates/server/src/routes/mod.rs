//! API route modules. Each bounded domain owns one file and is registered in
//! `app::build_router`.

pub mod analyst;
pub mod armory;
pub mod booms;
pub mod calendar;
pub mod catalog;
pub mod client_errors;
pub mod codes;
pub mod collections;
pub mod contacts;
pub mod credit;
pub mod exchange;
pub mod health;
pub mod inventory;
pub mod items;
pub mod league;
pub mod lots;
pub mod market;
pub mod market_data;
pub mod metrics;
pub mod news;
pub mod office;
pub mod operator;
pub mod portfolio;
pub mod predictions;
pub mod profiles;
pub mod quests;
pub mod quiet;
pub mod rivals;
pub mod session;
pub mod sim;
pub mod test_helpers;
pub mod trade_journal;
pub mod vault;
pub mod wanted;
pub mod world;
