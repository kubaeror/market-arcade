/* -------------------------------------------------------------------------- */
/* Task 15 — Quests, paths, journal and Armory                               */
/* -------------------------------------------------------------------------- */

export type QuestCategory =
  | 'campaign'
  | 'contact'
  | 'weekly'
  | 'daily'
  | 'job'
  | 'armory'
  | 'legacy'
  | string

export type QuestStatus =
  | 'available'
  | 'active'
  | 'choice_required'
  | 'completed'
  | 'claimed'
  | 'expired'
  | 'declined'

export interface ObjectiveFilters {
  venue?: string[] | null
  category?: string | null
  rarity?: string | null
  base_id?: string | null
  sku?: string | null
  wear?: string | null
  edition?: string | null
  promo?: boolean | null
  contact?: string | null
  event_kinds?: string[] | null
  source?: string | null
  quest_category?: string | null
  min_sticker_count?: number | null
  container_kind?: string | null
  article_channel?: string | null
  min_float_micro?: number | null
  max_float_micro?: number | null
}

export interface ObjectiveView {
  kind: string
  target_count: number
  current_count: number
  target_value_cents: number | null
  current_value_cents: number
  completed: boolean
  description: string | null
  filters: ObjectiveFilters | null
}

export interface LootSpec {
  category?: string | null
  rarity?: string | null
  base_id?: string | null
  sku?: string | null
  /** Additive server-resolved catalog display name for the loot target. */
  loot_name?: string | null
  quantity: number
  note?: string | null
}

export interface RewardDef {
  kind: string
  wallet?: string | null
  amount_cents?: number | null
  xp?: number | null
  trust_amount?: number | null
  contact?: string | null
  loot?: LootSpec | null
  title_id?: string | null
  credits?: number | null
}

export interface ChoiceEffectDef {
  kind: string
  contact?: string | null
  delta?: number | null
  flag?: string | null
  reward?: RewardDef | null
}

export interface ChoiceDef {
  id: string
  prompt: string
  effects: ChoiceEffectDef[]
  journal: string
}

export interface Prerequisites {
  quests?: string[]
  flags?: string[]
  trust?: Array<{ contact?: string; min_level?: number }>
}

export interface QuestView {
  id: string
  category: QuestCategory
  path: string | null
  title: string
  description: string
  giver: string
  chapter: number | null
  act: number | null
  status: QuestStatus
  visibility: string
  reset_group: string | null
  period_key: string | null
  accepted_at_ms: number | null
  completed_at_ms: number | null
  claimed_at_ms: number | null
  expires_at_ms: number | null
  chosen_choice: string | null
  objectives: ObjectiveView[]
  optional_objectives: ObjectiveView[]
  choices: ChoiceDef[]
  rewards: RewardDef[]
  prerequisites: Prerequisites
  time_limit_ms: number | null
  repeatable: boolean
  precomplete_on_activate: boolean
  requires_active_path: boolean
  contact_questline: string | null
  milestone: number | null
  journal: string
  tags: string[]
  tracked: boolean
  optional_done: boolean
  in_current_pool: boolean
}

export interface QuestActiveLimits {
  daily_active: number
  daily_max: number
  jobs_active: number
  jobs_max: number
}

export interface CampaignProgress {
  current_chapter: number
  current_act: number
  completed_chapters: number[]
  paths_unlocked: boolean
  legacy_unlocked: boolean
}

export interface QuestsResponse {
  items: QuestView[]
  total: number
  profile_xp?: number
  groups: Partial<Record<QuestCategory, QuestView[]>>
  tracked: string[]
  active_limits: QuestActiveLimits
  campaign: CampaignProgress
  active_path: string | null
  revision: number
  world_time_ms: number
}

export interface QuestClaimRewards {
  cash: Array<{ wallet: string; base_cents: number; amount_cents: number }>
  xp: number
  trust: Array<{ contact: string; amount: number; old_level: number; new_level: number }>
  armory_credits: number
  titles: string[]
  unlocked_contacts: string[]
  loot: Array<{
    sku: string
    qty: number
    instance_id: string | null
    stack_id: string | null
    cost_basis_cents: number
    unlock_at_ms: number
  }>
}

export interface QuestClaimOutcome {
  quest: QuestView
  rewards: QuestClaimRewards
}

export interface QuestChooseOutcome {
  quest: QuestView
  rewards: QuestClaimRewards
}

export interface TrackQuestResult {
  quest_id: string
  tracked: string[]
}

export interface PathView {
  id: string
  name: string
  description: string
  fantasy: string
  title_reward: string
  patrons: string[]
  allies: string[]
  capstone_quest: string
  active: boolean
  capstone_completed: boolean
  unlockable: boolean
}

export interface PathsResponse {
  items: PathView[]
  total: number
  active_path: string | null
  campaign: CampaignProgress
  revision: number
  world_time_ms: number
}

export interface FlagView {
  id: string
  description: string
  set: boolean
}

export interface StoryEntry {
  id: number
  at_ms: number
  world_time_ms: number
  kind: string
  quest_id: string | null
  choice_id: string | null
  flag: string | null
  title_id: string | null
  text: string
}

export interface JournalView {
  campaign: CampaignProgress
  active_path: string | null
  paths: PathView[]
  flags: FlagView[]
  story: StoryEntry[]
  titles: string[]
  legacy_unlocked: boolean
}

export interface ArmoryOffer {
  id: string
  rotation_index: number
  theme: string
  sku: string
  base_id: string
  name: string
  category: string
  rarity: string
  collection: string | null
  item_type: string
  stackable: boolean
  qty: number
  cost_credits: number
  profile_limit: number
}

export interface ArmoryOfferView extends ArmoryOffer {
  estimated_fvm_cents: number
  redeemed: number
  remaining_limit: number
  affordable: boolean
  can_redeem: boolean
  value_limit_reached: boolean
}

export interface ArmoryRotationView {
  rotation_index: number
  theme: string
  started_at_ms: number
  ends_at_ms: number
  rotation_weeks: number
  remaining_ms: number
}

export interface ArmoryPass {
  id: string
  activated_at_ms: number
  xp_credit_progress: number
  completed: boolean
  completed_at_ms: number | null
  rotation_index: number
  credits_earned: number
}

export interface ArmoryPassesView {
  max_active_passes: number
  active_count: number
  free_slots: number
  pass_price_cents: number
  credits_per_pass: number
  xp_per_credit: number
  xp_target: number
  passes: ArmoryPass[]
}

export interface ArmoryStatusView {
  rotation: ArmoryRotationView
  passes: ArmoryPassesView
  credits: number
  xp_event_caps_per_day: Record<string, number>
  preview_lead_days: number
  offers: ArmoryOfferView[]
  offer_count: number
}

export interface ArmoryOffersResponse {
  items: ArmoryOfferView[]
  total: number
  rotation: ArmoryRotationView
  revision: number
  world_time_ms: number
}

export interface ArmoryChallengesResponse {
  items: QuestView[]
  total: number
  rotation: ArmoryRotationView
  revision: number
  world_time_ms: number
}

export interface ArmoryRedemption {
  id: string
  offer_id: string
  rotation_index: number
  sku: string
  qty: number
  cost_credits: number
  instance_id: string | null
  stack_id: string | null
  world_time_ms: number
  unlock_at_ms: number
}

export interface ArmoryRotationRecord {
  rotation_index: number
  observed_at_ms: number
  ends_at_ms: number
}

export interface ArmoryHistoryView {
  credits: number
  lifetime_credits_earned: number
  lifetime_credits_spent: number
  lifetime_redemptions: number
  redemptions: ArmoryRedemption[]
  rotations: ArmoryRotationRecord[]
}

export interface ArmoryRedeemResult {
  offer: ArmoryOffer
  redemption: ArmoryRedemption
  credits_after: number
  cost_basis_cents: number
}

export interface BuyPassResult {
  pass: ArmoryPass
  passes: ArmoryPassesView
  credits: number
}
