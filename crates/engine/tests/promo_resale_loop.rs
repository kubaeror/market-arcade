//! Batch P fix round 2: promo-aware bot buy-price caps across every channel
//! plus persisted post-promo cooling, ensuring promo-bought items cannot be
//! flipped to bots for guaranteed profit while a promo is active or cooling.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

#[path = "promo_resale_loop/support.rs"]
mod support;

#[path = "promo_resale_loop/overhang_and_cooling.rs"]
mod overhang_and_cooling;

#[path = "promo_resale_loop/resale_loop.rs"]
mod resale_loop;

#[path = "promo_resale_loop/bot_buy_caps.rs"]
mod bot_buy_caps;
