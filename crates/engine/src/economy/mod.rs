//! Shared economy helpers: atomic account-to-account cash transfers,
//! conservation-friendly house fee routing and public actor labels.

mod transfers;

pub use transfers::{
    credit_existing_account, post_fee_to_house, post_transfer, post_transfer_cross,
    public_actor_label, transfer_notes,
};
