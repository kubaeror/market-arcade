use crate::market::book::{iceberg_view, ladder_view};
use crate::market::query_views::OrderStatusFilter;
use crate::market::views::{IcebergView, LadderView, OrderView};

impl crate::world::World {
    /// Lists orders belonging to `owner_id` filtered by status.
    #[must_use]
    pub fn orders_for_owner(&self, owner_id: &str, filter: OrderStatusFilter) -> Vec<OrderView> {
        let mut orders: Vec<&crate::market::state::Order> = self
            .market
            .book_index
            .all_ids_for_owner(owner_id)
            .filter_map(|id| self.market.orders.get(id))
            .filter(|order| {
                order.owner_id == owner_id
                    && match filter {
                        OrderStatusFilter::Open => order.status.is_open(),
                        OrderStatusFilter::History => order.status.is_terminal(),
                        OrderStatusFilter::All => true,
                    }
            })
            .collect();
        orders.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        orders
            .into_iter()
            .map(|order| self.enriched_order_view(order))
            .collect()
    }

    /// Lists ladders belonging to `owner_id` (newest first).
    #[must_use]
    pub fn ladders_for_owner(&self, owner_id: &str) -> Vec<LadderView> {
        let mut ladders: Vec<&crate::market::state::Ladder> = self
            .market
            .ladders
            .values()
            .filter(|ladder| ladder.owner_id == owner_id)
            .collect();
        ladders.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        ladders
            .into_iter()
            .map(|ladder| ladder_view(&self.market, ladder))
            .collect()
    }

    /// Lists iceberg groups belonging to `owner_id` (newest first).
    #[must_use]
    pub fn icebergs_for_owner(&self, owner_id: &str) -> Vec<IcebergView> {
        let mut groups: Vec<&crate::market::state::Iceberg> = self
            .market
            .icebergs
            .values()
            .filter(|group| group.owner_id == owner_id)
            .collect();
        groups.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        groups.into_iter().map(iceberg_view).collect()
    }

    /// Returns a single order view by id (public helper for tests/ops).
    #[must_use]
    pub fn order_view_by_id(&self, order_id: &str) -> Option<OrderView> {
        self.market
            .orders
            .get(order_id)
            .map(|order| self.enriched_order_view(order))
    }

    /// Whether a SKU is stackable (quantity-based) in this world.
    #[must_use]
    pub fn sku_is_stackable(&self, sku: &str) -> bool {
        self.market.seed(sku).is_some_and(|seed| seed.stackable)
    }
}
