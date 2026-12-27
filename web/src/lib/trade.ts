/** Trade page presentation helpers (server values only, no pricing math). */

import type {
  ExchangeOfferRequest,
  ExchangeOfferStatus,
  InventoryItem,
  StickerPreview,
  TradeInventoryItem,
} from '../api/types'
import { formatFloatMicro, formatQty, parseUsdToCents } from './format'
import { formatLockRemaining } from './locks'
import { itemDisplayName } from './skuDisplay'

export interface TradeCardData {
  kind: string
  instance_id: string | null
  sku: string
  qty: number
  name: string
  base_name?: string
  image: string
  rarity?: string
  rarity_color: string
  rarity_name?: string
  category?: string
  category_name?: string
  collection_name?: string | null
  wear: string | null
  wear_name?: string | null
  edition: string | null
  float_micro: number | null
  /** Floatless unique SKU (suppress false 0.0000 floats). */
  floatless?: boolean
  pattern_tier?: string | null
  pattern_label?: string | null
  pattern_seed?: number | null
  stickers: StickerPreview[]
  sticker_count: number
  sticker_slots?: number
  sticker_slots_free?: number
  price_cents: number
  fvm_cents?: number | null
  reference_price_cents?: number | null
  discount_vs_reference_bps?: number
  below_steam?: boolean
  unlock_at_ms?: number | null
  locked?: boolean
  lock_scope?: string | null
  locked_market?: boolean | null
  locked_non_market?: boolean | null
  lock_kind?: string | null
  status?: string
}

/** CS.MONEY-style variant line: `ST / FN / 0.0673`, `SV / ...`, or `×N`. */
export function tradeVariantLine(item: {
  kind?: string
  edition?: string | null
  wear?: string | null
  float_micro?: number | null
  qty?: number
}): string {
  const parts: string[] = []
  if (item.edition === 'stattrak') {
    parts.push('ST')
  } else if (item.edition === 'souvenir') {
    parts.push('SV')
  }
  if (item.wear) {
    parts.push(item.wear.toUpperCase())
  }
  if (item.float_micro != null) {
    parts.push(formatFloatMicro(item.float_micro))
  }
  const qty = item.qty ?? 1
  if (item.kind === 'stack' || parts.length === 0) {
    parts.push(`×${formatQty(qty)}`)
  }
  return parts.join(' / ')
}

/** Compact trade-lock badge (`42 min`, `14h`, `2 days`). */
export function formatTradeLockRemaining(unlockAtMs: number | null | undefined, nowMs: number): string {
  return formatLockRemaining(unlockAtMs, nowMs)
}

export function cardFromTradeItem(item: TradeInventoryItem): TradeCardData {
  return {
    kind: item.kind,
    instance_id: item.instance_id,
    sku: item.sku,
    qty: item.qty,
    name: item.name,
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name,
    wear: item.wear,
    wear_name: item.wear_name ?? null,
    edition: item.edition,
    float_micro: item.float_micro,
    floatless: item.floatless,
    pattern_tier: item.pattern_tier,
    pattern_label: item.pattern_label ?? null,
    pattern_seed: item.pattern_seed ?? null,
    stickers: item.stickers ?? [],
    sticker_count: item.sticker_count ?? 0,
    sticker_slots: item.sticker_slots,
    sticker_slots_free: item.sticker_slots_free,
    price_cents: item.partner_value_cents,
    fvm_cents: item.fvm_cents,
    reference_price_cents: item.reference_price_cents,
    discount_vs_reference_bps: item.discount_vs_reference_bps,
    below_steam: item.below_steam,
    unlock_at_ms: item.unlock_at_ms,
    locked: item.locked,
    lock_scope: item.lock_scope,
    locked_market: item.locked_market,
    locked_non_market: item.locked_non_market,
    lock_kind: item.lock_kind,
  }
}

export function cardFromInventoryItem(item: InventoryItem): TradeCardData {
  const stickers: StickerPreview[] =
    item.sticker_previews ??
    (item.stickers ?? []).map((sticker) => ({
      slot: sticker.slot,
      sticker_sku: sticker.sticker_sku,
      name: itemDisplayName({ sku: sticker.sticker_sku }),
      image: '',
    }))
  return {
    kind: item.kind,
    instance_id: item.instance_id,
    sku: item.sku,
    qty: item.qty,
    name: item.name || itemDisplayName({ base_name: item.base_name, sku: item.sku }),
    base_name: item.base_name,
    image: item.image,
    rarity: item.rarity,
    rarity_color: item.rarity_color,
    rarity_name: item.rarity_name,
    category: item.category,
    category_name: item.category_name,
    collection_name: item.collection_name,
    wear: item.wear,
    wear_name: item.wear_name ?? null,
    edition: item.edition,
    float_micro: item.float_micro,
    floatless: item.floatless,
    pattern_tier: item.pattern_tier,
    pattern_label: item.pattern_label ?? null,
    stickers,
    sticker_count: stickers.length,
    sticker_slots: item.sticker_slots,
    sticker_slots_free: item.sticker_slots_free,
    price_cents: item.unit_value_cents,
    fvm_cents: item.unit_value_cents,
    locked: item.locked,
    lock_scope: item.lock_scope,
    locked_market: item.locked_market,
    locked_non_market: item.locked_non_market,
    lock_kind: item.lock_kind,
    unlock_at_ms: item.unlock_at_ms,
    status: item.status,
  } as TradeCardData
}

export function parseTopupInput(raw: string): { cents: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: 0, error: null }
  }
  if (/^\$?0+(\.0{1,2})?$/.test(trimmed.replace(/[,\s]/g, ''))) {
    return { cents: 0, error: null }
  }
  const cents = parseUsdToCents(trimmed)
  if (cents == null) {
    return { cents: null, error: 'Enter a USD amount like 12.50' }
  }
  return { cents, error: null }
}

export interface TradeOfferTerms {
  partnerId: string
  giveInstances: string[]
  giveStacks: Array<{ sku: string; qty: number }>
  receiveInstances: string[]
  receiveStacks: Array<{ sku: string; qty: number }>
  profileTopupCents: number
  partnerTopupCents: number
  message?: string
}

export function buildTradeOfferRequest(terms: TradeOfferTerms): ExchangeOfferRequest {
  return {
    partner_id: terms.partnerId,
    give_instances: terms.giveInstances,
    give_stacks: terms.giveStacks,
    receive_instances: terms.receiveInstances,
    receive_stacks: terms.receiveStacks,
    profile_topup_cents: terms.profileTopupCents,
    partner_topup_cents: terms.partnerTopupCents,
    message: terms.message ?? '',
  }
}

export function tradeStatusToast(status: ExchangeOfferStatus): {
  tone: 'success' | 'info' | 'warning'
  title: string
  message: string
} {
  switch (status) {
    case 'accepted':
      return {
        tone: 'success',
        title: 'Trade accepted',
        message: 'Items and any Vault top-up moved atomically.',
      }
    case 'countered':
      return {
        tone: 'warning',
        title: 'Partner countered',
        message: 'Review the requested top-up in your offers inbox.',
      }
    case 'declined':
      return {
        tone: 'warning',
        title: 'Trade declined',
        message: 'The partner declined these terms. Adjust the offer and try again.',
      }
    default:
      return {
        tone: 'info',
        title: 'Offer sent',
        message: 'Waiting in the other profile’s inbox for manual acceptance.',
      }
  }
}
