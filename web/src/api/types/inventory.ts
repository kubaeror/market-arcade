// Lockers, inventory, auto-file, containers, trade-up, sticker craft and pedigree.

export interface Locker {
  id: string
  name: string
  icon: string
  color: string
}

export interface AppliedSticker {
  slot: number
  sticker_sku: string
  applied_at_ms: number
  cost_basis_cents: number
}

export interface StickerPreview {
  slot: number
  sticker_sku: string
  name: string
  image: string
  value_cents?: number
}

export interface InventoryItem {
  kind: 'stack' | 'instance' | string
  id: string
  instance_id: string | null
  stack_id: string | null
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
  collection: string | null
  collection_name: string | null
  qty: number
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats/badges/percentiles). */
  floatless?: boolean
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  wear_name: string | null
  edition: string | null
  pattern_label: string | null
  pattern_tier: string | null
  stickers: AppliedSticker[]
  sticker_previews?: StickerPreview[]
  /** Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for knives/gloves/agents and stacks). */
  sticker_slots?: number
  /** Remaining legal sticker slots. */
  sticker_slots_free?: number
  locked: boolean
  /** Stored lock platform scope (`market` | `non_market` | `both`; `both` is the neutral default). */
  lock_scope?: string | null
  /** Active lock for Market actions (authoritative per-platform flag). */
  locked_market?: boolean
  /** Active lock for Platform 2 (Vault/Trade) actions (authoritative per-platform flag). */
  locked_non_market?: boolean
  lock_kind: string | null
  unlock_at_ms: number | null
  escrow_order_id: string | null
  status: 'available' | 'locked' | 'listed' | string
  cost_basis_cents: number
  unit_cost_cents: number
  value_cents: number
  unit_value_cents: number
  pnl_cents: number
  acquired_at_ms: number
  source: string
  locker_id: string | null
  effective_locker_id: string | null
  tags: string[]
  provenance_eligible: boolean
  certificate?: Certificate | null
  provenance_premium_bps?: number
  item_type?: string
  container_type?: string | null
  is_container?: boolean
  container_key_sku?: string | null
  container_key_name?: string | null
  container_keys_owned?: number | null
  container_opens_available?: number | null
  container_ev_per_open_cents?: number | null
  promo_purchase?: boolean
  /** Effective server buyback quote in cents (`null` when Vault is not buying). */
  buyback_cents?: number | null
  tradable?: boolean
}

export interface InventoryLockerSummary {
  id: string
  name: string
  icon: string
  color: string
  is_main: boolean
  instance_count: number
  stack_count: number
  total_units: number
  total_value_cents: number
}

export interface InventoryGroup {
  key: string
  label: string
  items: InventoryItem[]
  total_units: number
  total_value_cents: number
  total_pnl_cents: number
}

export interface AutoFileConditions {
  category?: string | null
  container_type?: string | null
  rarity?: string | null
  collection?: string | null
  min_value_cents?: number | null
  tag?: string | null
  source?: string | null
  armory?: boolean | null
}

export interface AutoFileRule {
  id: string
  name?: string | null
  enabled: boolean
  locker_id: string
  conditions: AutoFileConditions
}

export interface AutoFileRuleInput {
  name?: string | null
  enabled?: boolean
  locker_id: string
  conditions: AutoFileConditions
}

export interface AutoFileRuleUpdate {
  name?: string | null
  enabled?: boolean
  locker_id?: string
  conditions?: AutoFileConditions
}

export interface AutoFileMove {
  kind: string
  item_id: string
  sku: string
  from_locker_id: string | null
  to_locker_id: string
  rule_id: string
}

export interface ApplyRulesResponse {
  revision: number
  world_time_ms: number
  dry_run: boolean
  moves: AutoFileMove[]
  moved_instances: number
  moved_stacks: number
}

export interface InventoryResponse {
  items: InventoryItem[]
  groups?: InventoryGroup[]
  total: number
  instance_count?: number
  stack_count?: number
  total_units?: number
  total_value_cents?: number
  total_cost_basis_cents?: number
  total_pnl_cents?: number
  lockers?: InventoryLockerSummary[]
  main_locker_id?: string | null
  group_by?: string
  sort?: string
  sort_dir?: string
  auto_file_rules?: AutoFileRule[]
  revision: number
  world_time_ms: number
}

export interface LockerMutationResponse {
  revision: number
  world_time_ms: number
  locker: Locker
  lockers: Locker[]
  auto_file_rules: AutoFileRule[]
}

export interface LockerDeleteResponse {
  revision: number
  world_time_ms: number
  locker_id: string
  moved_instances: number
  moved_stacks: number
  disabled_rules: number
  lockers: Locker[]
  auto_file_rules: AutoFileRule[]
}

export interface MoveInventoryRequest {
  instance_ids?: string[]
  stacks?: Array<{ stack_id: string; qty?: number | null }>
  locker_id?: string | null
}

export interface MoveInventoryResponse {
  revision: number
  world_time_ms: number
  moved_instances: string[]
  moved_stacks: string[]
  locker_id: string | null
  moved_stack_units: number
}

export interface RulesResponse {
  revision: number
  world_time_ms: number
  rules: AutoFileRule[]
  total: number
  rule?: AutoFileRule | null
}

export interface ContainerOpenRequest {
  sku: string
  qty?: number | null
  all_possible?: boolean | null
}

export interface ContainerOddsEntry {
  target_sku: string
  base_id: string
  target_name?: string
  target_image?: string
  rarity: string
  group: string
  probability_bps: number
  is_rare_special: boolean
  stat_trak_chance_bps: number
  stat_trak_sku: string | null
  estimated_value_cents: number
  estimated_stat_trak_value_cents: number | null
}

export interface ContainerPreviewResponse {
  revision: number
  world_time_ms: number
  container_id: string
  sku: string
  name: string
  kind: string
  requires_key: boolean
  key_sku: string | null
  key_name: string | null
  container_qty: number
  key_qty: number
  max_opens: number
  possible_opens: number
  requested_qty: number
  can_open: boolean
  reason: string | null
  max_bulk_open: number
  ev_per_open_cents: number
  ev_total_cents: number
  odds: ContainerOddsEntry[]
  lock_ms: number
  lock_scope?: string | null
  big_pull_threshold_cents: number
}

export interface ContainerOutcome {
  sku: string
  base_id: string
  display_name?: string
  image?: string
  rarity: string
  group: string
  is_rare_special: boolean
  instance_id: string | null
  stack_id: string | null
  float_micro: number | null
  min_float_micro?: number | null
  max_float_micro?: number | null
  float_percentile_bps?: number | null
  float_tier?: string | null
  float_badges?: string[]
  wear: string | null
  edition: string | null
  pattern_seed: number | null
  pattern_label: string | null
  stat_trak: boolean
  estimated_value_cents: number
  cost_basis_cents: number
  big_pull: boolean
}

export interface ContainerOpenResultResponse {
  revision: number
  world_time_ms: number
  sku: string
  opened_qty: number
  consumed_containers: number
  consumed_keys: number
  key_sku: string | null
  results: ContainerOutcome[]
  total_estimated_value_cents: number
  best_value_cents: number
  big_pulls: number
  lock_until_ms: number
  lock_scope?: string | null
  message: string
}

export interface TradeUpRequest {
  instance_ids: string[]
}

export interface CollectionShare {
  collection: string | null
  inputs: number
  probability_bps: number
  eligible_outputs: number
}

export interface PossibleOutput {
  base_id: string
  name: string
  sku: string
  rarity: string
  wear: string
  edition: string
  float_micro: number
  probability_bps: number
  estimated_value_cents: number
}

export interface TradeUpPreviewResponse {
  revision: number
  world_time_ms: number
  instance_ids: string[]
  input_skus: string[]
  rarity: string
  contract_kind: 'standard' | 'covert' | string
  output_rarity: string
  edition: string
  stat_trak: boolean
  required_inputs: number
  input_cost_basis_cents: number
  normalized_float_avg_micro: number
  lock_ms: number
  collections: CollectionShare[]
  possible_outputs: PossibleOutput[]
  ev_cents: number
}

export interface TradeUpResultResponse {
  revision: number
  world_time_ms: number
  consumed_instance_ids: string[]
  collection: string | null
  output_instance_id: string
  output_sku: string
  output_base_id: string
  output_rarity: string
  float_micro: number
  wear: string
  edition: string
  pattern_seed: number
  pattern_label: string | null
  cost_basis_cents: number
  estimated_value_cents: number
  lock_until_ms: number
  normalized_float_avg_micro: number
  message: string
}

export interface StickerLineRequest {
  sku: string
  qty: number
}

export interface StickerCraftRequest {
  stickers: StickerLineRequest[]
}

export interface StickerPlanItem {
  slot: number
  sticker_sku: string
  cost_basis_cents: number
}

export interface StickerCraftPreviewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  slots_total: number
  slots_used: number
  slots_free: number
  requested_qty: number
  planned: StickerPlanItem[]
  sticker_cost_basis_cents: number
  current_basis_cents: number
  new_basis_cents: number
  current_value_cents: number
  new_value_cents: number
  sticker_uplift_cents: number
  sticker_premium_bps: number
}

export interface StickerCraftResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  applied: AppliedSticker[]
  applied_qty: number
  sticker_cost_basis_cents: number
  cost_basis_cents: number
  slots_used: number
  value_cents: number
  sticker_uplift_cents: number
  message: string
}

export interface StickerScrapeRequest {
  slot: number
}

export interface StickerScrapeResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  removed: AppliedSticker
  slots_used: number
  cost_basis_cents: number
  value_cents: number
  sticker_uplift_cents: number
  message: string
}

export type CertificateTier = 'verified' | 'choice' | 'masterwork'

export interface Certificate {
  id: string
  tier: CertificateTier | string
  score: number
  certified_at_ms: number
  premium_bps: number
}

export interface InstanceProvenance {
  eligible: boolean
  activated_at_ms: number | null
  backfilled: boolean
  certificate: Certificate | null
  featured: boolean
  entries: PedigreeEntry[]
}

export interface PedigreeEntry {
  seq: number
  at_ms: number
  kind: string
  venue: string | null
  price_cents: number | null
  owner_id: string
  buyer_id: string | null
  seller_id: string | null
  container_sku: string | null
  big_pull: boolean
  note: string
}

export interface PedigreeViewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  eligible: boolean
  activated_at_ms: number | null
  certificate: Certificate | null
  featured: boolean
  premium_bps: number
  entries: PedigreeEntry[]
}

export interface CertificationPreviewResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  fvm_cents: number
  eligible: boolean
  already_certified: boolean
  contact_unlocked: boolean
  trust_level: number
  required_trust: number
  tier: CertificateTier | string
  tier_label: string
  score: number
  premium_bps: number
  fee_cents: number
  fee_flat_cents: number
  fee_percent_cents: number
  fee_min_cents: number
  daily_used: number
  daily_limit: number
  can_certify: boolean
  reason: string | null
  vault_balance_cents: number
}

export interface CertificationResultResponse {
  revision: number
  world_time_ms: number
  instance_id: string
  sku: string
  certificate: Certificate
  fee_cents: number
  vault_balance_cents: number
  pedigree_entries: number
  sku_attribute_premium_bps: number
  message: string
}
