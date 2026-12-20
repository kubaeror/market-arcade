//! API route modules. Each bounded domain owns one file and is registered in
//! `app::build_router`.

pub mod codes;
pub mod health;
pub mod market;
pub mod operator;
pub mod profiles;
pub mod session;
pub mod world;
