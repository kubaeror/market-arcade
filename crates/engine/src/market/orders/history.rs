//! Bounded terminal order history pruning.
//!
//! The market snapshot keeps every open order plus a bounded history of
//! terminal orders so public history/diagnostics remain useful without letting
//! order-book scans grow linearly with simulation time.

use std::collections::BTreeSet;

use crate::world::World;

/// Maximum terminal (filled/cancelled) orders retained in the snapshot.
pub(crate) const MAX_TERMINAL_ORDERS: usize = 1_000;
/// Hysteresis threshold before scanning/pruning order history.
const PRUNE_THRESHOLD: usize = 1_600;

impl World {
    /// Prunes the oldest unreferenced terminal orders when retained terminal
    /// history crosses the hysteresis threshold. Open orders, active ladder
    /// children and current iceberg tips are never removed.
    pub(crate) fn prune_terminal_orders(&mut self) {
        let open = self.market.book_index.open_order_count();
        let terminal_count = self.market.orders.len().saturating_sub(open);
        if terminal_count <= PRUNE_THRESHOLD {
            return;
        }
        let mut protected: BTreeSet<String> = BTreeSet::new();
        for ladder in self.market.ladders.values() {
            if !ladder.cancelled {
                protected.extend(ladder.child_order_ids.iter().cloned());
            }
        }
        for group in self.market.icebergs.values() {
            if let Some(order_id) = &group.current_order_id
                && group.status == crate::market::state::IcebergStatus::Open
            {
                protected.insert(order_id.clone());
            }
        }
        let mut terminal: Vec<(i64, String)> = self
            .market
            .orders
            .values()
            .filter(|order| order.status.is_terminal() && !protected.contains(&order.id))
            .map(|order| (order.updated_at_ms, order.id.clone()))
            .collect();
        if terminal.len() <= MAX_TERMINAL_ORDERS {
            return;
        }
        terminal.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let excess = terminal.len() - MAX_TERMINAL_ORDERS;
        for (_, order_id) in terminal.into_iter().take(excess) {
            self.market.remove_stored_order(&order_id);
        }
    }
}
