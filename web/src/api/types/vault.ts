// VAULT730 storefront, campaigns/deals, checkout, buyback and intake.

import type { BoomView } from './core'
import type { AppliedSticker, InstanceProvenance, StickerPreview } from './inventory'
import type { TapeEntry } from './market'

export type IntakeState = 'open' | 'limited' | 'full' | 'reopening'
export type VaultSort =
  | 'name'
  | 'price_asc'
  | 'price_desc'
  | 'discount'
  | 'demand'
  | 'stock'
  | 'buyback'
  | 'promo'
  | 'below_steam'
  | 'price_to_steam_asc'

export interface PromoView {
  id: string
  kind: string
  sku: string
  discount_bps: number
  qty_limit: number
  qty_sold: number
  remaining_qty: number
  start_at_ms: number
  end_at_ms: number
  active: boolean
  /** Effective units purchasable at the promo price at the evaluated time; null when inactive. */
  promo_available_units?: number | null
  campaign_id?: string | null
  campaign_kind?: string | null
}

export interface CampaignFilterView {
  categories: string[]
  category: string | null
  collection: string | null
  promo_only: boolean
  max_price_cents: number | null
  sort: string
}

export interface CampaignCtaView {
  label: string
  link: string
  filter: CampaignFilterView
}

export interface CampaignDiscountView {
  min_bps: number
  max_bps: number
  actual_bps: number
}

export interface CampaignItemView {
  sku: string
  base_id: string
  name: string
  base_name: string
  image: string
  category: string
  rarity: string
  collection: string | null
  stackable: boolean
  reference_price_cents: number
  fvm_cents: number
  price_cents: number
  sale_price_cents: number
  discount_bps: number
  promo_id: string | null
  promo_discount_bps: number | null
  stock_units: number
  promo_remaining: number
  promo_available_units?: number
  promo_qty_limit?: number
  tradable?: boolean
}

export interface PromoCampaignView {
  id: string
  template_id: string
  kind: string
  state: string
  title: string
  subtitle: string
  eyebrow: string
  badge: string
  cta: CampaignCtaView
  discount_bps: CampaignDiscountView
  starts_at_ms: number
  ends_at_ms: number
  countdown_ms: number
  theme: string
  accent: string
  gradient: string
  banner_art: string
  category: string | null
  collection: string | null
  categories: string[]
  collections: string[]
  stock_total: number
  stock_left: number
  promo_available_units?: number
  featured_skus: string[]
  items: CampaignItemView[]
  boom_kinds: string[]
}

export interface CampaignsResponse {
  active: PromoCampaignView[]
  upcoming: PromoCampaignView[]
  items: PromoCampaignView[]
  total: number
  active_boom_kinds: string[]
  active_booms: BoomView[]
  revision: number
  world_time_ms: number
}

export interface DealSectionView {
  id: string
  title: string
  subtitle: string
  badge: string
  kind: string
  theme: string
  accent: string
  gradient: string
  campaign_id: string | null
  cta: CampaignCtaView
  items: CampaignItemView[]
  total: number
}

export interface DealsResponse {
  sections: DealSectionView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface VaultItemSummary {
  sku: string
  base_id: string
  name: string
  base_name: string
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
  kind: string
  stackable: boolean
  /** Floatless unique SKU (no authored float bounds; suppress false 0.0000 floats). */
  floatless: boolean
  /** Stackables and floatless uniques accept SKU + quantity checkout lines. */
  bulk_purchasable: boolean
  image: string
  liquidity_tier: string
  tags: string[]
  provenance_class: string
  provenance_eligible: boolean
  reference_price_cents: number
  fvm_cents: number
  sale_cents: number
  buyback_cents: number | null
  buyback_available: boolean
  stock_units: number
  soft_cap_units: number
  hard_cap_units: number
  target_units_micro: number
  stock_health_bps: number
  days_of_supply: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  demand_score_bps: number
  demand_label: string
  promo: PromoView | null
  promo_available_units?: number | null
  /** Additive offer-book summary (multi-offer ask range/count/depth; future T36). */
  offer_count?: number | null
  ask_min_cents?: number | null
  ask_max_cents?: number | null
  offer_depth_units?: number | null
  discount_vs_reference_bps: number
  preview_float_micro?: number | null
  preview_float_percentile_bps?: number | null
  preview_float_tier?: string | null
  preview_float_badges?: string[]
  preview_wear?: string | null
  preview_edition?: string | null
  preview_stickers?: StickerPreview[]
  delivery_lock_ms?: number
  promo_purchase?: boolean
  tradable?: boolean
}

export interface VaultItemsResponse {
  items: VaultItemSummary[]
  total: number
  page: number
  per_page: number
  total_pages: number
  next_cursor?: string | null
  revision: number
  world_time_ms: number
}

export interface VaultVariantSummary {
  sku: string
  name: string
  wear: string | null
  edition: string | null
  image: string
  sale_cents: number
  buyback_cents: number | null
  stock_units: number
  intake_state: IntakeState | string
}

export interface VaultInstanceSummary {
  id: string
  /** `null` for floatless unique instances (never render a false 0.0000 float). */
  float_micro: number | null
  /** Whether the SKU is a floatless unique variant. */
  floatless?: boolean
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  edition: string | null
  pattern_seed: number | null
  pattern_label: string | null
  pattern_tier: string | null
  stickers: AppliedSticker[]
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  /** Display previews of applied stickers on this instance (server-resolved names/images). */
  sticker_previews?: StickerPreview[]
  provenance: InstanceProvenance
  sale_cents: number
  buyback_cents: number | null
  promo_id: string | null
  /** Deterministic u32 offer id for selection/validation. */
  offer_id?: number
  /** Slot/level id (u32, supports slots above 255). */
  slot_id?: number
  /** 1-based ask level index best-first. */
  level?: number
  /** Unit price in cents (same as sale_cents). */
  price_cents?: number
  /** Executable quantity at this offer (1 for unique instances). */
  available_qty?: number
  owner_actor_id?: string
  owner_label?: string
  source?: string
  executable?: boolean
  generation?: number
  revision?: number
  issued_tick?: number
  expires_tick?: number
  ttl_ticks?: number
  expires_at_ms?: number
}

export interface VaultOfferSummary {
  offer_id: number
  slot_id: number
  level: number
  price_cents: number
  available_qty: number
  owner_actor_id: string
  owner_label: string
  source: string
  executable: boolean
  generation: number
  revision: number
  issued_tick: number
  expires_tick: number
  ttl_ticks: number
  expires_at_ms: number
  kind: 'instance' | 'stack_level' | string
  instance_id?: string | null
  float_micro?: number | null
  floatless: boolean
  wear: string | null
  edition: string | null
  pattern_seed?: number | null
  pattern_label?: string | null
  pattern_tier?: string | null
  promo_id?: string | null
}

export interface VaultOfferLevel {
  level: number
  price_cents: number
  qty: number
  cumulative_qty: number
  offer_id: number
  owner_actor_id: string
  owner_label: string
  source: string
  executable: boolean
  generation: number
  revision: number
  issued_tick: number
  expires_tick: number
  ttl_ticks: number
  expires_at_ms: number
  promo_id?: string | null
}

export interface VaultSkuQuote {
  sku: string
  stackable: boolean
  stock_units: number
  target_units_micro: number
  soft_cap_units: number
  hard_cap_units: number
  stock_health_bps: number
  days_of_supply: number
  demand_score_bps: number
  intake_state: IntakeState | string
  category: string
  category_state: IntakeState | string
  promo: PromoView | null
  promo_available_units?: number | null
  sale_cents: number
  buyback_cents: number | null
  normal_buyback_cents: number | null
  buyback_suspended: boolean
  tier_multiplier_bps: number
  reserve_multiplier_bps: number
  buyback_margin_bps: number
  min_buyback_margin_bps: number
}

export interface QuotaSummary {
  used_units: number
  used_value_cents: number
  used_sku_units: Record<string, number>
  limit_units: number
  limit_value_cents: number
  per_sku_limit_units: number
  mina_bonus_bps: number
  window_ms: number
  reset_at_ms: number | null
}

export interface VaultPricePoint {
  at_ms: number
  sale_cents: number
  buyback_cents: number | null
  fvm_cents: number
  promo_id?: string | null
}

export interface VaultItemDetail extends VaultItemSummary {
  description: string | null
  variants: VaultVariantSummary[]
  instances: VaultInstanceSummary[]
  quote: VaultSkuQuote
  quota: QuotaSummary | null
  history: VaultPricePoint[]
  recent_trades: TapeEntry[]
  offers?: VaultOfferSummary[]
  offers_truncated?: boolean
  ask_levels?: VaultOfferLevel[]
  bid_levels?: VaultOfferLevel[]
  offer_generation?: number
  offer_revision?: number
  offer_issued_tick?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  buyback_depth_units?: number
  revision: number
  world_time_ms: number
}

export interface VaultCategorySummary {
  category: string
  name: string
  units: number
  max_units: number
  fvm_cents: number
  max_fvm_cents: number
  capital_share_bps: number
  max_share_house_bps: number
  at_cap: boolean
  near_cap: boolean
  state: IntakeState | string
}

export interface VaultIntakeSkuSummary {
  sku: string
  category: string
  stock_units: number
  target_units_micro: number
  soft_cap_units: number
  hard_cap_units: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  demand_score_bps: number
  demand_label: string
  days_of_supply: number
}

export interface VaultIntakeResponse {
  categories: VaultCategorySummary[]
  items: VaultIntakeSkuSummary[]
  total: number
  page: number
  per_page: number
  total_pages: number
  user_quota: QuotaSummary | null
  quota_reset_at_ms: number | null
  window_ms: number
  revision: number
  world_time_ms: number
}

export interface VaultPromosResponse {
  items: PromoView[]
  total: number
  revision: number
  world_time_ms: number
}

export interface CheckoutLineRequest {
  instance_id?: string | null
  sku?: string | null
  qty?: number | null
  expected_unit_price_cents?: number | null
  offer_id?: number | null
  offer_ids?: number[] | null
  expected_generation?: number | null
  max_price_cents?: number | null
}

export interface CheckoutRequest {
  items: CheckoutLineRequest[]
  expected_total_cents?: number | null
  accept_changed?: boolean
  offer_generation?: number | null
  max_slippage_bps?: number | null
}

export interface CheckoutLineView {
  index: number
  /** `instance`, `stack`, or `bulk` (floatless unique SKU + qty). */
  kind: 'instance' | 'stack' | 'bulk' | string
  instance_id: string | null
  sku: string
  qty: number
  unit_price_cents: number
  promo_id: string | null
  promo_discount_bps: number | null
  promo_available_units?: number | null
  promo_qty_limit?: number | null
  available: number
  valid: boolean
  line_total_cents: number
  reason: string | null
  selected_offer_ids?: number[]
  offer_generation?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  weighted_average_price_cents?: number
  slippage_bps?: number
  offer_source?: string
}

export interface CheckoutChange {
  index: number
  sku: string
  display_name?: string | null
  instance_id: string | null
  expected_unit_price_cents: number | null
  current_unit_price_cents: number
  available: number
  reason: string
  message: string
}

export interface CheckoutPreviewResponse {
  revision: number
  world_time_ms: number
  lines: CheckoutLineView[]
  changed_lines: CheckoutChange[]
  total_cents: number
  expected_total_cents: number | null
  total_changed: boolean
  all_available: boolean
  balance_cents: number
  sufficient: boolean
  shortfall_cents: number
  item_count: number
  requires_confirmation: boolean
  offer_generation?: number
  offer_revision?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  max_slippage_bps?: number | null
}

export interface CheckoutStackResult {
  stack_id: string
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface CheckoutResultResponse {
  revision: number
  world_time_ms: number
  purchased_instances: string[]
  purchased_stacks: CheckoutStackResult[]
  total_cents: number
  balance_before_cents?: number
  balance_after_cents: number
  ledger_entry_id: number
  lock_until_ms: number
  item_count: number
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  purchased_offer_ids?: number[]
  counterparty_actor_id?: string | null
  counterparty_source?: string | null
  offer_owner_actor_id?: string | null
  offer_owner_label?: string | null
  offer_source?: string | null
}

export interface BuybackLineRequest {
  instance_id?: string | null
  sku?: string | null
  qty?: number | null
  offer_id?: number | null
  expected_generation?: number | null
  min_price_cents?: number | null
}

export interface BuybackRequest {
  items: BuybackLineRequest[]
}

export interface BuybackLineQuote {
  index: number
  kind: string
  instance_id: string | null
  sku: string
  display_name?: string | null
  qty: number
  unit_price_cents: number
  line_total_cents: number
  retail_sale_cents: number
  intake_state: IntakeState | string
  category_state: IntakeState | string
  selected_offer_id?: number | null
  offer_generation?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
}

export interface BuybackPreviewResponse {
  revision: number
  world_time_ms: number
  lines: BuybackLineQuote[]
  total_cents: number
  item_count: number
  quota: QuotaSummary
  reserve_cents: number
  reserve_after_cents: number
  balance_cents: number
  quota_reset_at_ms: number | null
  offer_generation?: number
  offer_revision?: number
  offer_expires_tick?: number
  offer_expires_at_ms?: number
  offer_ttl_ticks?: number
  offer_source?: string
  bid_depth_units?: number
}

export interface BuybackStackSold {
  sku: string
  qty: number
  unit_price_cents: number
  total_cents: number
}

export interface BuybackResultResponse {
  revision: number
  world_time_ms: number
  sold_instances: string[]
  sold_stacks: BuybackStackSold[]
  total_cents: number
  balance_before_cents?: number
  balance_after_cents: number
  reserve_after_cents: number
  ledger_entry_id: number
  quota: QuotaSummary
  message: string
  counterparty_label?: string | null
  profile_balance_delta_cents?: number | null
  counterparty_balance_delta_cents?: number | null
  sold_offer_ids?: number[]
  counterparty_actor_id?: string | null
  counterparty_source?: string | null
  offer_owner_actor_id?: string | null
  offer_owner_label?: string | null
  offer_source?: string | null
}
