/* -------------------------------------------------------------------------- */
/* Task 15 — Exchange, Wanted, Quiet Desk, Lot House                         */
/* -------------------------------------------------------------------------- */

import type { StackLine } from './core'
import type { StickerPreview } from './inventory'

export type PartnerModel =
  | 'trade_desk'
  | 'collector'
  | 'flipper'
  | 'sniper'
  | 'whale'
  | 'fair_value'
  | 'generic'
  | 'profile'

export interface PartnerRef {
  id: string
  actor_id: string
  kind: string
  model: PartnerModel
  contact: string | null
  profile_id: string | null
  unlocked: boolean
}

export interface PartnerInfo extends PartnerRef {
  name: string
  margin_bps: number
  counter_max_shortfall_bps: number
  vault_balance_cents: number
  inventory_positions: number
}

export interface ExchangePartnersResponse {
  items: PartnerInfo[]
  total: number
  revision: number
  world_time_ms: number
}

export interface PartnerInventoryItem {
  kind: 'instance' | 'stack' | string
  instance_id: string | null
  sku: string
  qty: number
  float_micro: number | null
  wear: string | null
  edition: string | null
  pattern_tier: string | null
  sticker_count: number
  sticker_slots?: number
  sticker_slots_free?: number
  fvm_cents: number
  partner_value_cents: number
  name?: string
  base_name?: string
  image?: string
  category?: string
  category_name?: string
  rarity?: string
  rarity_name?: string
  rarity_color?: string
  collection?: string | null
  collection_name?: string | null
  wear_name?: string | null
  stickers?: StickerPreview[]
  reference_price_cents?: number
  discount_vs_reference_bps?: number
  unlock_at_ms?: number | null
  lock_scope?: string | null
  locked_market?: boolean
  locked_non_market?: boolean
  lock_kind?: string | null
}

export type TradeSort =
  | 'default'
  | 'below_steam'
  | 'price_to_steam_asc'
  | 'price_asc'
  | 'price_desc'
  | 'float_asc'
  | 'float_desc'
  | 'stickers_desc'
  | 'ending_soon'

export interface TradeInventoryItem {
  kind: 'instance' | 'stack' | string
  instance_id: string | null
  base_id: string
  sku: string
  qty: number
  name: string
  base_name: string
  image: string
  category: string
  category_name: string
  rarity: string
  rarity_name: string
  rarity_color: string
  collection: string | null
  collection_name: string | null
  wear: string | null
  wear_name: string | null
  edition: string | null
  pattern_tier: string | null
  pattern_label?: string | null
  pattern_seed?: number | null
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats). */
  floatless?: boolean
  stickers: StickerPreview[]
  sticker_count: number
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents and stacks). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  fvm_cents: number
  reference_price_cents: number
  partner_value_cents: number
  discount_vs_reference_bps: number
  below_steam: boolean
  unlock_at_ms: number | null
  /** Legacy Platform 2 (NonMarket) trade-lock flag; use per-platform flags for UI. */
  locked: boolean
  lock_scope?: string | null
  locked_market?: boolean
  locked_non_market?: boolean
  lock_kind?: string | null
}

export interface TradeFacetCount {
  id: string
  name: string
  count: number
}

export interface TradeFacets {
  categories: TradeFacetCount[]
  wears: TradeFacetCount[]
  editions: TradeFacetCount[]
  rarities: TradeFacetCount[]
  collections: TradeFacetCount[]
  pattern_tiers: TradeFacetCount[]
  below_steam_count: number
}

export interface TradeItemsResponse {
  partner: PartnerInfo
  items: TradeInventoryItem[]
  total: number
  limit?: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  facets: TradeFacets
  revision: number
  world_time_ms: number
}

export interface TradeSuggestRequest {
  partner?: string
  give_instances: string[]
  give_stacks: StackLine[]
  budget_cents?: number
  include_topup?: boolean
  limit?: number
}

export interface TradeSuggestion {
  kind: string
  receive_instances: string[]
  receive_stacks: StackLine[]
  receive_lines: ExchangeLineQuote[]
  receive_items: TradeInventoryItem[]
  partner_value_cents: number
  give_value_cents: number
  commission_cents: number
  profile_topup_cents: number
  profile_required_vault_cents: number
  vault_balance_after_cents: number
  decision: PartnerDecision
  fit_bps: number
  score: number
  topup_needed: boolean
}

export interface TradeSuggestResponse {
  revision: number
  world_time_ms: number
  partner: PartnerRef
  give_value_cents: number
  commission_bps: number
  vault_balance_cents: number
  topup_budget_cents: number
  total_budget_cents: number
  include_topup: boolean
  suggestions: TradeSuggestion[]
  upgrade_targets: TradeSuggestion[]
}

export interface TradeSelectBudgetRequest {
  partner?: string
  side?: 'receive' | 'give'
  budget_cents?: number
  max_per_category?: number
  categories?: string[]
  qty?: number
}

export interface TradeSelectBudgetResponse {
  revision: number
  world_time_ms: number
  partner: PartnerRef
  side: string
  selected_instances: string[]
  selected_stacks: StackLine[]
  selected_items: TradeInventoryItem[]
  total_value_cents: number
  selected_units: number
  budget_cents: number
  max_per_category: number
  per_category: Record<string, number>
}

export interface TradeFavoritesResponse {
  revision: number
  world_time_ms: number
  items: string[]
  total: number
  sku?: string | null
  favorite?: boolean | null
}

export interface PartnerDetailResponse {
  partner: PartnerInfo
  inventory: PartnerInventoryItem[]
  revision: number
  world_time_ms: number
}

export interface ExchangeOfferRequest {
  partner_id: string
  give_instances: string[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_stacks: StackLine[]
  profile_topup_cents: number
  partner_topup_cents: number
  message: string
}

export type PartnerDecision = 'accept' | 'counter' | 'decline' | 'manual'

export interface ExchangeLineQuote {
  side: 'give' | 'receive' | string
  instance_id: string | null
  sku: string
  display_name?: string | null
  qty: number
  fvm_cents: number
  partner_value_cents: number
}

export interface ExchangePreview {
  partner: PartnerRef
  give_lines: ExchangeLineQuote[]
  receive_lines: ExchangeLineQuote[]
  profile_gives_value_cents: number
  partner_gives_value_cents: number
  commission_bps: number
  commission_cents: number
  profile_topup_cents: number
  partner_topup_cents: number
  profile_required_vault_cents: number
  partner_required_vault_cents: number
  profile_vault_balance_cents: number
  partner_vault_balance_cents: number
  profile_can_afford: boolean
  partner_can_afford: boolean
  items_valid: boolean
  decision: PartnerDecision
  counter_profile_topup_cents: number | null
  reason: string | null
  /** Resolved public counterparty label and balance change if accepted (additive). */
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  expires_at_ms: number
}

export interface ExchangeSettlement {
  offer_id: string
  given_value_cents: number
  partner_gives_value_cents: number
  commission_cents: number
  profile_topup_cents: number
  partner_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  tape_ids: number[]
  ledger_ids: number[]
  profile_label?: string | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  settled_at_ms: number
}

export type ExchangeOfferStatus =
  | 'pending'
  | 'accepted'
  | 'countered'
  | 'declined'
  | 'cancelled'
  | 'expired'

export interface OfferInstanceSummary {
  instance_id: string
  sku: string
  display_name?: string | null
  image?: string | null
  rarity?: string | null
  rarity_name?: string | null
  rarity_color?: string | null
  float_micro?: number | null
  wear?: string | null
  edition?: string | null
  pattern_tier?: string | null
  pattern_label?: string | null
}

export interface ExchangeOffer {
  id: string
  profile_id: string
  partner_id: string
  partner_actor: string
  model: PartnerModel
  initiator: 'profile' | 'partner'
  status: ExchangeOfferStatus
  profile_gives_instances: string[]
  profile_gives_stacks: StackLine[]
  profile_receives_instances: string[]
  profile_receives_stacks: StackLine[]
  profile_topup_cents: number
  partner_topup_cents: number
  commission_bps: number
  commission_cents: number
  profile_gives_value_cents: number
  partner_gives_value_cents: number
  message: string
  decline_reason: string | null
  counter_profile_topup_cents: number | null
  counter_of: string | null
  created_at_ms: number
  expires_at_ms: number
  settlement: ExchangeSettlement | null
  /** Resolved partner/profile unique-instance summaries for offer tiles. */
  instance_details?: OfferInstanceSummary[]
}

export interface ExchangeOffersResponse {
  items: ExchangeOffer[]
  total: number
  revision: number
  world_time_ms: number
}

export interface WantedCriteria {
  sku?: string | null
  base_id?: string | null
  wear?: string | null
  edition?: string | null
  float_min_micro?: number | null
  float_max_micro?: number | null
  pattern_tier?: string | null
  min_stickers?: number | null
  required_sticker_sku?: string | null
  required_sticker_slot?: number | null
  certified_only?: boolean
  featured_only?: boolean
  crafted_only?: boolean
}

export type WantedStatus = 'open' | 'filled' | 'cancelled' | 'expired'

export interface WantedFill {
  id: string
  seller_id: string
  qty: number
  total_cents: number
  instance_ids: string[]
  stacks: StackLine[]
  at_ms: number
}

export interface WantedAd {
  id: string
  poster_id: string
  poster_kind: 'profile' | 'contact' | 'bot' | string
  poster_profile_id: string | null
  title: string
  criteria: WantedCriteria
  quantity: number
  remaining: number
  filled_units: number
  price_per_unit_cents: number
  partial_fill: boolean
  escrow_remaining_cents: number
  status: WantedStatus
  created_at_ms: number
  expires_at_ms: number
  fills: WantedFill[]
}

export interface WantedAdView extends WantedAd {
  sku_display_name?: string | null
  base_display_name?: string | null
  required_sticker_display_name?: string | null
  match_units: number
  for_you: boolean
}

export interface WantedAdsResponse {
  items: WantedAdView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface WantedMatchesResponse {
  ad_id: string
  matches: Array<{
    kind: 'instance' | 'stack' | string
    instance_id: string | null
    sku: string
    qty: number
  }>
  total_matches: number
  total_units: number
  revision: number
  world_time_ms: number
}

export interface WantedAdRequest {
  criteria: WantedCriteria
  quantity: number
  price_per_unit_cents: number
  partial_fill: boolean
  duration_ms?: number | null
  title: string
}

export interface WantedFulfillRequest {
  instance_ids: string[]
  stacks: StackLine[]
}

export interface WantedFulfillResult {
  ad_id: string
  qty: number
  payout_cents: number
  commission_cents: number
  realized_pnl_cents: number
  buyer_id: string
  seller_id: string
  tape_ids: number[]
  remaining_units: number
  status: WantedStatus
  delivered_instance_ids: string[]
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
}

export type QuietArchetype =
  | 'impatient_fund'
  | 'discreet_collector'
  | 'stealth_accumulator'
  | 'liquidity_seeker'
  | 'rebalancing_desk'

export interface QuietIndication {
  id: string
  counterparty_id: string
  label: string
  side: 'bid' | 'ask'
  sku: string
  /** Additive server-resolved catalog display name. */
  display_name?: string | null
  stackable: boolean
  qty_total: number
  qty_remaining: number
  pct_bps: number
  created_at_ms: number
  expires_at_ms: number
}

export interface QuietIndicationsResponse {
  items: QuietIndication[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietExposureView {
  profile_id: string
  exposure: number
  cooling_off: boolean
  cooling_off_threshold: number
  resume_threshold: number
  penalty_bps: number
  leak_count: number
  last_leak_tier: string | null
}

export interface QuietDealRequest {
  counterparty_id?: string | null
  give_instances: string[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_stacks: StackLine[]
  profile_topup_cents: number
  counterparty_topup_cents: number
  message?: string | null
}

export interface QuietIndicationRequest {
  indication_id: string
  qty: number
  give_instances: string[]
  give_stacks: StackLine[]
}

export type QuietRequest = QuietDealRequest | QuietIndicationRequest

export interface QuietQuotePreview {
  counterparty_id: string
  label: string
  archetype: string
  give_fvm_cents: number
  receive_fvm_cents: number
  give_pct_bps: number
  receive_pct_bps: number
  give_value_cents: number
  receive_value_cents: number
  cut_bps: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  profile_required_vault_cents: number
  profile_vault_balance_cents: number
  counterparty_vault_balance_cents: number
  cost_basis_pool_cents: number
  decision: 'accept' | 'counter' | 'decline'
  counter_profile_topup_cents: number | null
  exposure_before: number
  exposure_after: number
  leak_chance_bps: number
  cooling_off: boolean
  penalty_bps: number
  depth_limit_units: number
  ticket_limit_units: number
  expires_at_ms: number
  reason: string | null
}

export interface QuietBasisStackLot {
  sku: string
  qty: number
  cost_basis_cents: number
  origin_source: string
  promo_purchase: boolean
}

export interface QuietDealEscrow {
  instance_ids: string[]
  stack_lots: QuietBasisStackLot[]
  locked_cash_cents: number
}

export interface QuietDealSettlement {
  deal_id: string
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  exposure_after: number
  leak_id: string | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  settled_at_ms: number
}

export type QuietDealStatus =
  | 'pending_partner'
  | 'countered'
  | 'pending_profile'
  | 'settled'
  | 'declined'
  | 'cancelled'
  | 'expired'

export interface QuietInstanceSummary {
  instance_id: string
  sku: string
  display_name?: string | null
  qty: number
}

export interface QuietDeal {
  id: string
  serial: number
  profile_id: string
  counterparty_id: string
  label: string
  archetype: QuietArchetype
  initiator: string
  status: QuietDealStatus
  indication_id: string | null
  give_instances: string[]
  give_instance_summaries?: QuietInstanceSummary[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_instance_summaries?: QuietInstanceSummary[]
  receive_stacks: StackLine[]
  give_pct_bps: number
  receive_pct_bps: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  counter_profile_topup_cents: number | null
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  cut_bps: number
  cut_cents: number
  expires_at_ms: number
  created_at_ms: number
  message: string | null
  decline_reason: string | null
  escrow: QuietDealEscrow | null
  settlement: QuietDealSettlement | null
}

export interface QuietDealsResponse {
  items: QuietDeal[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietLedgerEntry {
  id: string
  deal_id: string
  profile_id: string
  counterparty_id: string
  label: string
  archetype: QuietArchetype
  initiator: string
  give_instances: string[]
  give_instance_summaries?: QuietInstanceSummary[]
  give_stacks: StackLine[]
  receive_instances: string[]
  receive_instance_summaries?: QuietInstanceSummary[]
  receive_stacks: StackLine[]
  give_fvm_cents: number
  receive_fvm_cents: number
  give_value_cents: number
  receive_value_cents: number
  give_pct_bps: number
  receive_pct_bps: number
  cut_bps: number
  cut_cents: number
  profile_topup_cents: number
  counterparty_topup_cents: number
  realized_pnl_cents: number
  cash_income_cents: number
  received_cost_basis_cents: number
  exposure_before: number
  exposure_after: number
  leaked: boolean
  leak_tier: string | null
  leaked_at_ms: number | null
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  at_ms: number
}

export interface QuietHistoryResponse {
  items: QuietLedgerEntry[]
  total: number
  revision: number
  world_time_ms: number
}

export interface QuietCounterpartyItem {
  kind: string
  instance_id: string | null
  sku: string
  /** Additive server-resolved catalog display name. */
  display_name?: string | null
  qty: number
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats). */
  floatless?: boolean
  wear: string | null
  edition: string | null
  pattern_tier: string | null
  sticker_count: number
  fvm_cents: number
}

export interface QuietCounterpartyInventory {
  id: string
  label: string
  archetype: QuietArchetype
  capital_cents: number
  items: QuietCounterpartyItem[]
}

export interface QuietCounterpartiesResponse {
  items: QuietCounterpartyInventory[]
  total: number
  revision: number
  world_time_ms: number
}

export type LotKind = 'bundle_buy_now' | 'collector_auction' | 'liquidation'
export type LotStatus = 'live' | 'settled' | 'unsold' | 'cancelled'
export type LotBidStatus = 'active' | 'outbid' | 'won' | 'refunded'

export interface LotItemView {
  kind: string
  instance_id: string | null
  sku: string
  qty: number
  fvm_cents: number
}

export interface LotBid {
  id: string
  bidder_id: string
  amount_cents: number
  at_ms: number
  status: LotBidStatus
}

export interface LotAllocation {
  instance_id: string | null
  sku: string
  qty: number
  price_cents: number
}

export interface LotSettlement {
  lot_id: string
  buyer_id: string
  seller_id: string
  hammer_cents: number
  commission_cents: number
  seller_proceeds_cents: number
  listing_fee_cents: number
  allocations: LotAllocation[]
  tape_ids: number[]
  buyer_label?: string | null
  seller_label?: string | null
  buyer_balance_delta_cents?: number | null
  seller_balance_delta_cents?: number | null
  at_ms: number
}

export interface LotView {
  id: string
  kind: LotKind
  status: LotStatus
  owner_id: string
  owner_profile_id: string | null
  title: string
  description: string
  item_count: number
  unit_count: number
  items: LotItemView[]
  preview_locked: boolean
  preview_requires_trust: number | null
  bid_requires_trust: number | null
  can_preview: boolean
  price_cents: number | null
  start_price_cents: number
  reserve_price_cents: number | null
  buy_now_cents: number | null
  current_price_cents: number
  min_increment_cents: number
  min_next_bid_cents: number | null
  highest_bidder_id: string | null
  highest_bid_cents: number | null
  created_at_ms: number
  end_at_ms: number
  extensions: number
  bid_count: number
  bids: LotBid[]
  watcher_count: number
  watching: boolean
  listing_fee_cents: number
  source: string
  reason: string | null
  settlement: LotSettlement | null
  closed_at_ms: number | null
}

export interface LotsResponse {
  items: LotView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface BundlePreview {
  fvm_total_cents: number
  suggested_price_cents: number
  suggested_discount_bps: number
  item_count: number
  unit_count: number
  duration_ms: number
  price_warning: string | null
}

export interface CreateBundleRequest {
  instances: string[]
  stacks: StackLine[]
  price_cents: number
  duration_days: number
  title?: string
  description?: string
}

export interface CreateAuctionRequest {
  title: string
  description: string
  instances: string[]
  stacks: StackLine[]
  start_price_cents: number
  reserve_price_cents?: number | null
  buy_now_cents?: number | null
  duration_ms: number
}

export interface MyBidView {
  lot_id: string
  bid_id: string
  amount_cents: number
  status: LotBidStatus
  at_ms: number
  kind: LotKind
  title: string
  lot_status: LotStatus
  current_price_cents: number
  end_at_ms: number
}

export interface MyLotsResponse {
  lots: LotView[]
  bids: MyBidView[]
  watching: LotView[]
  total_lots: number
  total_bids: number
  total_watching: number
  revision: number
  world_time_ms: number
}
