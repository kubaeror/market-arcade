/** Quest, objective and reward presentation formatters. */

import type { ChoiceDef, ObjectiveView, Prerequisites, QuestStatus, RewardDef } from '../api/types'
import { formatQty, formatUsd, humanizeKey } from './format'
import { resolveSkuName, type SkuNameSource } from './itemNames'

const OBJECTIVE_LABELS: Record<string, string> = {
  trade_count: 'Complete market trades',
  trade_volume: 'Trade volume',
  realized_profit: 'Realized profit',
  vault_buyback: 'Sell items to VAULT730',
  vault_purchase: 'Buy from VAULT730',
  open_containers: 'Open containers',
  trade_up: 'Complete Trade-Up contracts',
  apply_sticker: 'Apply stickers',
  quiet_trade: 'Complete Quiet Desk deals',
  lot_buy: 'Buy Lot House lots',
  auction_win: 'Win Collector Auctions',
  wanted_fulfill: 'Fulfill Wanted ads',
  wanted_post: 'Post Wanted ads',
  exchange_trade: 'Complete Exchange trades',
  armory_pass: 'Activate Armory passes',
  armory_redeem: 'Redeem Armory offers',
  armory_credits: 'Earn Armory credits',
  prediction_trade: 'Trade predictions',
  credit_repay: 'Repay Credit loans',
  place_locker: 'Organize lockers',
  net_worth: 'Reach net worth',
  hold_float_percent: 'Hold float share',
  contact_trust: 'Earn contact trust',
  league_join: 'Join the Trader League',
  place_orders: 'Place resting orders',
  read_article: 'Read newsroom articles',
  witness_event: 'Witness world events',
  complete_quests: 'Complete quests',
  acquire_item: 'Acquire items',
}

export function objectiveKindLabel(kind: string): string {
  return OBJECTIVE_LABELS[kind] ?? humanizeKey(kind)
}

const CENTS_VALUE_KINDS = new Set(['trade_volume', 'realized_profit', 'net_worth'])

export interface ObjectiveDisplay {
  title: string
  current: string
  target: string
  percent: number
  detail: string
}

export function formatObjectiveObjective(objective: ObjectiveView): ObjectiveDisplay {
  const title = objective.description?.trim() || objectiveKindLabel(objective.kind)
  let current: string
  let target: string
  if (CENTS_VALUE_KINDS.has(objective.kind)) {
    target = formatUsd(objective.target_value_cents ?? 0)
    current = formatUsd(objective.current_value_cents)
  } else if (objective.kind === 'hold_float_percent') {
    target = `${objective.target_count}%`
    current = `${(objective.current_value_cents / 100).toFixed(1)}%`
  } else if (objective.kind === 'contact_trust') {
    target = `Level ${objective.target_count}`
    current = `Level ${objective.current_count}`
  } else if (objective.target_value_cents != null && objective.target_value_cents > 0) {
    target = formatUsd(objective.target_value_cents)
    current = formatUsd(objective.current_value_cents)
  } else {
    target = formatQty(objective.target_count)
    current = formatQty(objective.current_count)
  }
  const percent = objective.completed
    ? 100
    : CENTS_VALUE_KINDS.has(objective.kind) && objective.target_value_cents != null && objective.target_value_cents > 0
      ? Math.min(100, Math.round((objective.current_value_cents / objective.target_value_cents) * 100))
      : objective.kind === 'hold_float_percent' && objective.target_count > 0
        ? Math.min(100, Math.round((objective.current_value_cents / (objective.target_count * 100)) * 100))
        : objective.target_count > 0
          ? Math.min(100, Math.round((objective.current_count / objective.target_count) * 100))
          : 0
  const detail = `${current} / ${target}`
  return { title, current, target, percent: objective.completed ? 100 : percent, detail }
}

export interface RewardDisplay {
  label: string
  detail: string
  kind: string
}

export function formatReward(
  reward: RewardDef,
  contactNames: Record<string, string> = {},
  lootNames?: SkuNameSource,
): RewardDisplay {
  switch (reward.kind) {
    case 'cash': {
      const wallet = reward.wallet === 'vault' ? 'Vault Balance' : 'Market Balance'
      return {
        kind: 'cash',
        label: formatUsd(reward.amount_cents ?? 0),
        detail: wallet,
      }
    }
    case 'xp':
      return { kind: 'xp', label: `${formatQty(reward.xp ?? 0)} XP`, detail: 'Profile & Armory pass XP' }
    case 'trust': {
      const contact = reward.contact ? contactNames[reward.contact] ?? reward.contact : 'Contact'
      return {
        kind: 'trust',
        label: `+${formatQty(reward.trust_amount ?? 0)} trust`,
        detail: contact,
      }
    }
    case 'armory_credits':
      return {
        kind: 'armory_credits',
        label: `${formatQty(reward.credits ?? 0)} Armory credits`,
        detail: 'Credits wallet',
      }
    case 'title':
      return { kind: 'title', label: reward.title_id ? humanizeKey(reward.title_id) : 'Title', detail: 'Title' }
    case 'unlock_contact': {
      const contact = reward.contact ? contactNames[reward.contact] ?? reward.contact : 'Contact'
      return { kind: 'unlock_contact', label: `Unlock ${contact}`, detail: 'Network contact' }
    }
    case 'loot': {
      const loot = reward.loot
      const explicitName = loot?.loot_name?.trim()
      const targetSku = loot?.sku ?? loot?.base_id ?? null
      const itemName =
        explicitName ||
        (targetSku ? resolveSkuName(targetSku, lootNames) : null) ||
        humanizeKey(loot?.category ?? loot?.rarity ?? 'Item')
      return {
        kind: 'loot',
        label: `${formatQty(loot?.quantity ?? 1)}× ${itemName}`,
        detail: loot?.note ?? 'Reward loot',
      }
    }
    default:
      return { kind: reward.kind, label: humanizeKey(reward.kind), detail: 'Reward' }
  }
}

export interface StatusMeta {
  label: string
  tone: 'neutral' | 'lavender' | 'profit' | 'loss' | 'outline' | 'info' | 'warn'
}

export function questStatusMeta(status: QuestStatus | string): StatusMeta {
  switch (status) {
    case 'available':
      return { label: 'Available', tone: 'info' }
    case 'active':
      return { label: 'Active', tone: 'lavender' }
    case 'choice_required':
      return { label: 'Choice required', tone: 'warn' }
    case 'completed':
      return { label: 'Ready to claim', tone: 'profit' }
    case 'claimed':
      return { label: 'Claimed', tone: 'neutral' }
    case 'expired':
      return { label: 'Expired', tone: 'outline' }
    case 'declined':
      return { label: 'Declined', tone: 'loss' }
    default:
      return { label: humanizeKey(String(status)), tone: 'neutral' }
  }
}

export function questCategoryLabel(category: string): string {
  switch (category) {
    case 'campaign':
      return 'Campaign'
    case 'contact':
      return 'Contact questline'
    case 'weekly':
      return 'Weekly mission'
    case 'daily':
      return 'Daily contract'
    case 'job':
      return 'Path job'
    case 'armory':
      return 'Armory challenge'
    case 'legacy':
      return 'Legacy contract'
    default:
      return humanizeKey(category)
  }
}

export function romanAct(act: number): string {
  return ['I', 'II', 'III', 'IV'][act - 1] ?? String(act)
}

export function choiceConsequenceHints(
  choice: ChoiceDef,
  contactNames: Record<string, string> = {},
  lootNames?: SkuNameSource,
): string[] {
  const hints: string[] = []
  for (const effect of choice.effects) {
    if (effect.kind === 'trust' && effect.contact) {
      const name = contactNames[effect.contact] ?? humanizeKey(effect.contact)
      const delta = effect.delta ?? 0
      hints.push(`${delta >= 0 ? '+' : ''}${delta} trust with ${name}`)
    } else if (effect.kind === 'set_flag' && effect.flag) {
      hints.push(`Sets story flag: ${humanizeKey(effect.flag)}`)
    } else if (effect.kind === 'reward' && effect.reward) {
      const reward = formatReward(effect.reward, contactNames, lootNames)
      hints.push(`Immediate reward: ${reward.label} (${reward.detail})`)
    }
  }
  return hints
}

export function prerequisiteSummary(prerequisites: Prerequisites): string[] {
  const parts: string[] = []
  if (prerequisites.quests?.length) {
    parts.push(`${prerequisites.quests.length} prerequisite quest${prerequisites.quests.length === 1 ? '' : 's'}`)
  }
  if (prerequisites.flags?.length) {
    parts.push(`Flags: ${prerequisites.flags.map(humanizeKey).join(', ')}`)
  }
  for (const trust of prerequisites.trust ?? []) {
    if (trust.contact && trust.min_level) {
      parts.push(`${humanizeKey(trust.contact)} trust L${trust.min_level}`)
    }
  }
  return parts
}

