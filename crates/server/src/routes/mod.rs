//! API route modules. Each bounded domain owns one file and is registered in
//! `app::build_router`.

pub mod codes;
pub mod exchange;
pub mod health;
pub mod inventory;
pub mod items;
pub mod lots;
pub mod market;
pub mod operator;
pub mod profiles;
pub mod quiet;
pub mod session;
pub mod vault;
pub mod wanted;
pub mod world;
