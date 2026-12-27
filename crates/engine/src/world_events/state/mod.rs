//! Persistent state for world events, newsroom/Gazette/wires, rivals, analyst
//! desk and leagues, split into focused state modules.

mod booms;
mod events;
mod news;
mod signals;
mod social;

pub use booms::*;
pub use events::*;
pub use news::*;
pub use signals::*;
pub use social::*;
