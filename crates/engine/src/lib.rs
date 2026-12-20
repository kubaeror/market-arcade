//! VAULT730 deterministic game engine.
//!
//! The engine owns the world: state, clock, economy rules, market matching,
//! VAULT730 storefront, inventory, bots, events and progression. It is a pure
//! crate — no HTTP, no database, no external I/O — so the whole simulation is
//! reproducible from `(seed, commands)`.
//!
//! Every state change goes through a pure engine operation that returns a
//! structured result; the server never mutates state directly. The server also
//! only ever sees this crate's public API, which keeps a later split into a
//! separate process mechanical.
//!
//! The `World` type and its systems arrive in Task 4 and later tasks; this
//! crate is intentionally an empty shell until then.
