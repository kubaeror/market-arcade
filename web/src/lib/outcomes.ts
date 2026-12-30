/** Converts Container Bay opening outcomes into bulk-action payloads. */

import type { GameOutcomeRef, GameResultItemRef } from '../api/games'
import type { ContainerOutcome, InventoryItem } from '../api/types'
import { rarityColor } from './catalogFacets'
import { floatDisplayText } from './floatView'
import {
  isLockedForMarket,
  isLockedForNonMarket,
  lockBlockedReason,
  normalizeLockScope,
} from './locks'
import { itemDisplayName } from './skuDisplay'
import type { SellCandidate } from './sell'

export interface OutcomeLookup {
  name: string
  image: string
}

export function outcomeDisplayName(
  outcome: ContainerOutcome,
  lookup: ReadonlyMap<string, OutcomeLookup>,
): string {
  return itemDisplayName({
    display_name: outcome.display_name,
    name: lookup.get(outcome.sku)?.name,
    sku: outcome.sku,
    base_id: outcome.base_id,
  })
}

export interface OutcomeMoveSource {
  kind: string
  id: string
  sku: string
  name: string
  variantLine: string
  availableQty: number
  currentLockerId: string | null
}

function outcomeVariant(outcome: ContainerOutcome): string {
  const floatText = floatDisplayText({
    floatless:
      outcome.instance_id != null &&
      outcome.min_float_micro == null &&
      outcome.max_float_micro == null,
    float_micro: outcome.float_micro,
  })
  return [
    outcome.wear,
    outcome.edition && outcome.edition !== 'normal' ? outcome.edition : null,
    floatText ? `float ${floatText}` : null,
  ]
    .filter(Boolean)
    .join(' · ')
}

export function sellCandidatesFromOutcomes(
  outcomes: ContainerOutcome[],
  lookup: ReadonlyMap<string, OutcomeLookup>,
): SellCandidate[] {
  const candidates: SellCandidate[] = []
  for (const outcome of outcomes) {
    const name = outcomeDisplayName(outcome, lookup)
    const image = lookup.get(outcome.sku)?.image ?? ''
    const color = rarityColor(outcome.rarity)
    if (outcome.instance_id) {
      candidates.push({
        key: `outcome:instance:${outcome.instance_id}`,
        kind: 'instance',
        id: outcome.instance_id,
        sku: outcome.sku,
        name,
        variantLine: outcomeVariant(outcome),
        image,
        rarityColor: color,
        available: 1,
        locked: false,
        lockedMarket: false,
        lockedNonMarket: false,
        unlockAtMs: null,
        lockKind: null,
        status: 'available',
        unitValueCents: outcome.estimated_value_cents,
      })
    } else {
      const existing = candidates.find(
        (candidate) => candidate.kind === 'stack' && candidate.sku === outcome.sku,
      )
      if (existing) {
        existing.available += 1
      } else {
        candidates.push({
          key: `outcome:stack:${outcome.sku}`,
          kind: 'stack',
          id: `outcome-stack-${outcome.sku}`,
          sku: outcome.sku,
          name,
          variantLine: 'Stack from container outcomes',
          image,
          rarityColor: color,
          available: 1,
          locked: false,
          status: 'available',
          unitValueCents: outcome.estimated_value_cents,
        })
      }
    }
  }
  return candidates
}

export function moveSourcesFromOutcomes(
  outcomes: ContainerOutcome[],
  lookup: ReadonlyMap<string, OutcomeLookup>,
): OutcomeMoveSource[] {
  const byKey = new Map<string, OutcomeMoveSource>()
  outcomes.forEach((outcome, index) => {
    const isInstance = Boolean(outcome.instance_id)
    const id = outcome.instance_id ?? outcome.stack_id ?? `outcome-${index}`
    const kind = isInstance ? 'instance' : 'stack'
    const key = `${kind}:${id}`
    const existing = byKey.get(key)
    if (existing) {
      existing.availableQty += isInstance ? 0 : 1
      return
    }
    byKey.set(key, {
      kind,
      id,
      sku: outcome.sku,
      name: outcomeDisplayName(outcome, lookup),
      variantLine: isInstance ? outcomeVariant(outcome) : 'Container outcome stack',
      availableQty: 1,
      currentLockerId: null,
    })
  })
  return [...byKey.values()]
}

export interface OutcomeListingOptions {
  lockScope?: string | null
  lockUntilMs?: number | null
  nowMs?: number
}

interface ListingEntryArgs {
  kind: 'instance' | 'stack'
  id: string
  sku: string
  name: string
  image: string
  rarity: string
  qty: number
  unitValueCents: number
  costBasisCents?: number
  instanceId?: string | null
  stackId?: string | null
  locked?: boolean
  lockScope?: string | null
  lockedMarket?: boolean
  lockedNonMarket?: boolean
  unlockAtMs?: number | null
  lockKind?: string | null
  status?: string
  tradable?: boolean
  promoPurchase?: boolean
  floatMicro?: number | null
  floatless?: boolean
  wear?: string | null
  edition?: string | null
  patternLabel?: string | null
  source?: string
}

function listingEntry(args: ListingEntryArgs): InventoryItem {
  const scope = normalizeLockScope(args.lockScope) ?? 'both'
  const costBasisCents = args.costBasisCents ?? args.unitValueCents * args.qty
  const unitCostCents =
    args.qty > 0 ? Math.round(costBasisCents / args.qty) : args.unitValueCents
  return {
    kind: args.kind,
    id: args.id,
    instance_id: args.instanceId ?? null,
    stack_id: args.stackId ?? null,
    sku: args.sku,
    base_id: args.sku,
    name: args.name,
    base_name: args.name,
    image: args.image || 'placeholder-item.svg',
    category: '',
    category_name: '',
    rarity: args.rarity,
    rarity_name: args.rarity,
    rarity_color: rarityColor(args.rarity),
    collection: null,
    collection_name: null,
    qty: args.qty,
    float_micro: args.floatMicro ?? null,
    floatless: args.floatless,
    wear: args.wear ?? null,
    wear_name: null,
    edition: args.edition ?? null,
    pattern_label: args.patternLabel ?? null,
    pattern_tier: null,
    stickers: [],
    locked: args.locked ?? false,
    lock_scope: scope,
    locked_market: args.lockedMarket,
    locked_non_market: args.lockedNonMarket,
    lock_kind: args.lockKind ?? null,
    unlock_at_ms: args.unlockAtMs ?? null,
    escrow_order_id: null,
    status: args.status ?? (args.locked ? 'locked' : 'available'),
    cost_basis_cents: costBasisCents,
    unit_cost_cents: unitCostCents,
    value_cents: args.unitValueCents * args.qty,
    unit_value_cents: args.unitValueCents,
    pnl_cents: 0,
    acquired_at_ms: 0,
    source: args.source ?? 'container',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    promo_purchase: args.promoPurchase ?? false,
    tradable: args.tradable ?? true,
  }
}

/**
 * Converts container outcomes into exact-id inventory-shaped entries for the
 * real bulk Market listing modal (output locks stay enforced per platform).
 */
export function listingEntriesFromOutcomes(
  outcomes: ContainerOutcome[],
  lookup: ReadonlyMap<string, OutcomeLookup>,
  options: OutcomeListingOptions = {},
): InventoryItem[] {
  const scope = normalizeLockScope(options.lockScope ?? 'market') ?? 'market'
  const lockUntil = options.lockUntilMs ?? null
  const lockActive = lockUntil != null && lockUntil > (options.nowMs ?? 0)
  const lockedMarket = lockActive && (scope === 'market' || scope === 'both')
  const lockedNonMarket = lockActive && (scope === 'non_market' || scope === 'both')
  return outcomes.map((outcome, index) => {
    const isInstance = outcome.instance_id != null
    const id = outcome.instance_id ?? outcome.stack_id ?? `outcome-stack-${outcome.sku}-${index}`
    return listingEntry({
      kind: isInstance ? 'instance' : 'stack',
      id,
      instanceId: isInstance ? id : null,
      stackId: isInstance ? null : (outcome.stack_id ?? id),
      sku: outcome.sku,
      name: outcomeDisplayName(outcome, lookup),
      image: outcome.image || lookup.get(outcome.sku)?.image || 'placeholder-item.svg',
      rarity: outcome.rarity,
      qty: 1,
      unitValueCents: outcome.estimated_value_cents,
      costBasisCents: outcome.cost_basis_cents,
      locked: lockActive,
      lockScope: scope,
      lockedMarket,
      lockedNonMarket,
      unlockAtMs: lockActive ? lockUntil : null,
      lockKind: lockActive ? 'container' : null,
      status: lockActive ? 'locked' : 'available',
      floatMicro: outcome.float_micro,
      floatless: isInstance && outcome.min_float_micro == null && outcome.max_float_micro == null,
      wear: outcome.wear,
      edition: outcome.edition,
      patternLabel: outcome.pattern_label,
      source: 'container',
    })
  })
}

function canonicalOutcomeKey(outcome: Pick<GameOutcomeRef, 'kind' | 'item_id'>): string {
  return `${outcome.kind}:${outcome.item_id}`
}

/** Dedupes exact server refs: repeated canonical stack ids carry summed qty;
 * unique instances remain individual qty-1 refs. */
export function outcomeRefsFor(outcomes: GameOutcomeRef[]): GameResultItemRef[] {
  const refs = new Map<string, GameResultItemRef>()
  for (const outcome of outcomes) {
    const key = canonicalOutcomeKey(outcome)
    const existing = refs.get(key)
    if (existing) {
      if (outcome.kind === 'stack') {
        existing.qty = (existing.qty ?? 1) + 1
      }
      continue
    }
    refs.set(key, {
      kind: outcome.kind,
      item_id: outcome.item_id,
      qty: 1,
    })
  }
  return [...refs.values()]
}

export function commonBlockReasons(outcome: GameOutcomeRef): string[] {
  const reasons: string[] = []
  if (outcome.promo) {
    reasons.push('Promo purchase cannot be sold through game result actions')
  }
  if (outcome.available === false) {
    reasons.push(outcome.unavailable_reason || 'Unavailable result item')
  }
  if (!outcome.sku?.trim()) {
    reasons.push('Missing SKU')
  }
  return reasons
}

/** Vault sell / batch sell is Platform 2: only Vault/Trade locks block it. */
export function sellBlockReasons(outcome: GameOutcomeRef, nowMs?: number | null): string[] {
  const reasons = commonBlockReasons(outcome)
  if (isLockedForNonMarket(outcome, nowMs)) {
    reasons.push(lockBlockedReason(outcome, 'non_market', nowMs) ?? 'Locked on Vault/Trade')
  }
  return reasons
}

/** Market listing is Platform 1: only Market locks block it. */
export function marketBlockReasons(outcome: GameOutcomeRef, nowMs?: number | null): string[] {
  const reasons = commonBlockReasons(outcome)
  if (isLockedForMarket(outcome, nowMs)) {
    reasons.push(lockBlockedReason(outcome, 'market', nowMs) ?? 'Locked on Market')
  }
  return reasons
}

/**
 * Converts game result outcome refs into exact-id inventory-shaped entries
 * for the real bulk Market listing modal.
 */
export function listingEntriesFromGameOutcomes(
  outcomes: GameOutcomeRef[],
  options: { nameForSku?: (sku: string) => string | undefined; nowMs?: number } = {},
): InventoryItem[] {
  const grouped = new Map<string, { outcome: GameOutcomeRef; qty: number }>()
  for (const outcome of outcomes) {
    const key = `${outcome.kind}:${outcome.item_id}`
    const existing = grouped.get(key)
    if (existing) {
      existing.qty += 1
    } else {
      grouped.set(key, { outcome, qty: 1 })
    }
  }
  return [...grouped.values()].map(({ outcome, qty }) => {
    const name = itemDisplayName({
      display_name: outcome.display_name,
      name: options.nameForSku?.(outcome.sku),
      sku: outcome.sku,
    })
    const anyLocked =
      outcome.locked === true ||
      outcome.locked_market === true ||
      outcome.locked_non_market === true
    return listingEntry({
      kind: outcome.kind,
      id: outcome.item_id,
      instanceId: outcome.kind === 'instance' ? outcome.item_id : null,
      stackId: outcome.kind === 'stack' ? outcome.item_id : null,
      sku: outcome.sku,
      name,
      image: 'placeholder-item.svg',
      rarity: '',
      qty: outcome.kind === 'stack' ? qty : 1,
      unitValueCents: outcome.estimated_value_cents ?? 0,
      locked: anyLocked,
      lockScope: outcome.lock_scope,
      lockedMarket: outcome.locked_market ?? undefined,
      lockedNonMarket: outcome.locked_non_market ?? undefined,
      unlockAtMs: outcome.unlock_at_ms ?? null,
      status: anyLocked ? 'locked' : 'available',
      tradable: outcome.available !== false && !outcome.promo,
      promoPurchase: outcome.promo === true,
      source: 'game',
    })
  })
}
