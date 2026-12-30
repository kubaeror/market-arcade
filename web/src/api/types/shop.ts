// ---------------------------------------------------------------------------
// VAULT730 Shop trade mode (Phase D1 backend contract)
// ---------------------------------------------------------------------------

import type { CheckoutChange, PromoView } from './vault'

export type ShopSort =
  | 'name_asc'
  | 'name_desc'
  | 'price_asc'
  | 'price_desc'
  | 'discount_desc'

export interface ShopFacetCount {
  id: string
  name: string
  count: number
}

export interface ShopFacets {
  categories: ShopFacetCount[]
  rarities: ShopFacetCount[]
  collections: ShopFacetCount[]
  wears: ShopFacetCount[]
  editions: ShopFacetCount[]
}

export interface ShopCatalogItem {
  sku: string
  base_id: string
  name: string
  base_name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  collection?: string | null
  collection_name?: string | null
  wear?: string | null
  wear_name?: string | null
  edition?: string | null
  edition_name?: string | null
  stackable: boolean
  /** Floatless unique SKU (no authored float bounds; suppress false 0.0000 floats). */
  floatless: boolean
  /** Stackables and floatless uniques accept SKU + quantity purchase lines. */
  bulk_purchasable: boolean
  kind: string
  reference_price_cents: number
  fvm_cents: number
  normal_sale_cents: number
  sale_cents: number
  discount_vs_reference_bps: number
  promo_savings_cents: number
  promo?: PromoView | null
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_end_at_ms?: number | null
  promo_ends_in_ms?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
  promo_available_units?: number | null
  stock_units: number
  purchasable_stock_units: number
  effective_available_units: number
  in_stock: boolean
  delivery_lock_ms: number
  tradable: boolean
}

export interface ShopCatalogResponse {
  items: ShopCatalogItem[]
  total: number
  limit?: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  facets: ShopFacets
  revision: number
  world_time_ms: number
}

export interface ShopGiveStackLine {
  sku: string
  qty: number
}

export interface ShopReceiveItemRequest {
  instance_id?: string
  sku?: string
  qty?: number
  expected_unit_price_cents?: number
}

/** Request body for `POST /api/exchange/shop/preview` and `/execute`. */
export interface ShopTradeRequest {
  give_instances: string[]
  give_stacks: ShopGiveStackLine[]
  receive_items: ShopReceiveItemRequest[]
  expected_give_value_cents?: number
  expected_receive_value_cents?: number
  expected_topup_cents?: number
}

export interface ShopGiveLineView {
  index: number
  kind: 'instance' | 'stack' | string
  instance_id?: string | null
  sku: string
  qty: number
  unit_fvm_cents: number
  unit_value_cents: number
  line_value_cents: number
  promo_purchase: boolean
  promo_guard_cap_cents?: number | null
}

export interface ShopReceiveLineView {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id?: string | null
  sku: string
  qty: number
  valid: boolean
  reason?: string | null
  available: number
  stock_units: number
  normal_unit_price_cents: number
  unit_price_cents: number
  promo_savings_cents: number
  line_total_cents: number
  promo?: PromoView | null
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_end_at_ms?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
  promo_available_units?: number | null
}

export interface ShopTradeIssue {
  code: string
  message: string
  sku?: string | null
  display_name?: string | null
  instance_id?: string | null
}

export interface ShopTradePreview {
  revision: number
  world_time_ms: number
  valid: boolean
  can_execute: boolean
  all_available: boolean
  sufficient_balance: boolean
  give_lines: ShopGiveLineView[]
  receive_lines: ShopReceiveLineView[]
  changed_lines: CheckoutChange[]
  issues: ShopTradeIssue[]
  give_value_cents: number
  receive_value_cents: number
  promo_savings_cents: number
  required_topup_cents: number
  excess_give_value_cents: number
  give_exceeds_receive: boolean
  wallet_vault_cents: number
  vault_balance_after_cents: number
  shortfall_cents: number
  give_item_count: number
  receive_item_count: number
  expected_give_value_cents?: number | null
  expected_receive_value_cents?: number | null
  expected_topup_cents?: number | null
}

export interface ShopReceivedLineResult {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty; ids in `purchased_instances`). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id?: string | null
  stack_id?: string | null
  sku: string
  qty: number
  normal_unit_price_cents: number
  unit_price_cents: number
  promo_savings_cents: number
  line_total_cents: number
  promo_id?: string | null
  promo_discount_bps?: number | null
  promo_remaining_qty?: number | null
  promo_qty_limit?: number | null
}

export interface ShopTradeStackResult {
  stack_id: string
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface ShopGivenStackResult {
  sku: string
  qty: number
  line_value_cents: number
  house_stack_id: string
}

export interface ShopTradeResult {
  revision: number
  world_time_ms: number
  give_lines: ShopGiveLineView[]
  receive_lines: ShopReceivedLineResult[]
  give_value_cents: number
  receive_value_cents: number
  promo_savings_cents: number
  required_topup_cents: number
  balance_before_cents: number
  balance_after_cents: number
  ledger_entry_id: number
  lock_until_ms: number
  tape_entry_ids: number[]
  purchased_instances: string[]
  purchased_stacks: ShopTradeStackResult[]
  removed_instances: string[]
  removed_stacks: ShopGivenStackResult[]
  give_item_count: number
  receive_item_count: number
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
}
