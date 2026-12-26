/**
 * Sell-to-VAULT730 candidate grouping and deterministic subset selection (§7.2).
 *
 * Groups owned sell candidates by SKU (shared grouping helpers) and picks
 * partial quantities highest buyback/value first. Server buyback preview and
 * execution remain authoritative for quotes, intake, quota, locks and atomic
 * settlement.
 */

import type { OwnedItem } from './grouping'
import { groupBySku, selectGroupSubset } from './grouping'
import {
  isAvailableForNonMarket,
  isListedOrEscrowed,
  isLockedOnAnyPlatform,
  lockBlockedReason,
} from './locks'
import type { SellCandidate } from './sell'
import { NON_TRADABLE_REASON, isItemTradable } from './tradability'
import { buybackBlockedReason, isBuybackBlocked } from './vault'

export interface SellIntakeStatus {
  intake_state: string
  category_state: string
}

export type SellIntakeMap = ReadonlyMap<string, SellIntakeStatus>

export interface SellGroupOptions {
  nowMs?: number
  intakeBySku?: SellIntakeMap
}

export interface SellGroup {
  sku: string
  displayName: string
  candidates: SellCandidate[]
  totalQty: number
  totalCount: number
  minUnitValueCents: number
  maxUnitValueCents: number
  totalValueCents: number
  /** Non-listed entries with an active lock (any platform). */
  lockedCount: number
  /** Entries listed in an open order or held in escrow. */
  listedCount: number
  /** Entries currently unselectable (locks, listings, intake or tradability). */
  nonTradableCount: number
  blockedCount: number
  promoCount: number
}

interface CandidateOwnedItem extends OwnedItem {
  candidate: SellCandidate
}

export type SellSelectionMap = Record<string, number>

function toOwned(candidate: SellCandidate): CandidateOwnedItem {
  return {
    candidate,
    kind: candidate.kind === 'stack' ? 'stack' : 'instance',
    id: candidate.id,
    instance_id: candidate.kind === 'instance' ? candidate.id : null,
    stack_id: candidate.kind === 'stack' ? candidate.id : null,
    sku: candidate.sku,
    name: candidate.name,
    display_name: candidate.name,
    qty: candidate.kind === 'stack' ? Math.max(0, Math.floor(candidate.available)) : 1,
    unit_value_cents: candidate.unitValueCents,
    // Promo units without a known capped quote are deprioritized rather than
    // ranked by FVM. Valid server quotes (including capped ones) win.
    buyback_cents:
      candidate.buybackCents ?? (candidate.promoPurchase ? 0 : null),
    locked: candidate.locked,
    locked_market: candidate.lockedMarket ?? null,
    locked_non_market: candidate.lockedNonMarket ?? null,
    unlock_at_ms: candidate.unlockAtMs ?? null,
    lock_kind: candidate.lockKind ?? null,
    status: candidate.status,
    tradable: candidate.tradable,
  }
}

/** Units represented by one sell candidate (stack quantity or 1 unique instance). */
export function sellCandidateUnits(candidate: SellCandidate): number {
  if (candidate.kind !== 'stack') {
    return 1
  }
  return Math.max(0, Math.floor(candidate.available))
}

/** Why a candidate cannot be sold right now, or null when selectable. */
export function sellCandidateBlockedReason(
  candidate: SellCandidate,
  intake: SellIntakeStatus | undefined,
  nowMs?: number,
): string | null {
  if (!isItemTradable(candidate)) {
    return NON_TRADABLE_REASON
  }
  if (intake && isBuybackBlocked(intake.intake_state, intake.category_state)) {
    return (
      buybackBlockedReason(intake.intake_state, intake.category_state) ??
      'Vault is not buying right now.'
    )
  }
  if (isListedOrEscrowed(candidate)) {
    return 'Listed in open order.'
  }
  if (!isAvailableForNonMarket(candidate, nowMs)) {
    return lockBlockedReason(candidate, 'non_market', nowMs) ?? 'Locked on Vault/Trade.'
  }
  return null
}

/** Groups candidates by SKU preserving first-seen SKU order. */
export function groupSellCandidates(
  candidates: SellCandidate[],
  options: SellGroupOptions = {},
): SellGroup[] {
  if (candidates.length === 0) {
    return []
  }
  const { nowMs, intakeBySku } = options
  const rawGroups = groupBySku(
    candidates.map(toOwned),
    { nowMs },
  )
  return rawGroups.map((raw) => {
    const list = raw.items.map((item) => item.candidate)
    let totalQty = 0
    let totalValueCents = 0
    let minUnitValueCents: number | null = null
    let maxUnitValueCents: number | null = null
    let lockedCount = 0
    let listedCount = 0
    let nonTradableCount = 0
    let blockedCount = 0
    let promoCount = 0
    for (const candidate of list) {
      const units = sellCandidateUnits(candidate)
      totalQty += units
      totalValueCents += units * candidate.unitValueCents
      minUnitValueCents =
        minUnitValueCents == null
          ? candidate.unitValueCents
          : Math.min(minUnitValueCents, candidate.unitValueCents)
      maxUnitValueCents =
        maxUnitValueCents == null
          ? candidate.unitValueCents
          : Math.max(maxUnitValueCents, candidate.unitValueCents)
      if (!isItemTradable(candidate)) {
        nonTradableCount += 1
      }
      if (isListedOrEscrowed(candidate)) {
        listedCount += 1
      } else if (isLockedOnAnyPlatform(candidate, nowMs)) {
        lockedCount += 1
      }
      if (
        sellCandidateBlockedReason(candidate, intakeBySku?.get(candidate.sku), nowMs) != null
      ) {
        blockedCount += 1
      }
      if (candidate.promoPurchase) {
        promoCount += 1
      }
    }
    return {
      sku: raw.sku,
      displayName: raw.displayName,
      candidates: list,
      totalQty,
      totalCount: list.length,
      minUnitValueCents: minUnitValueCents ?? 0,
      maxUnitValueCents: maxUnitValueCents ?? 0,
      totalValueCents,
      lockedCount,
      listedCount,
      nonTradableCount,
      blockedCount,
      promoCount,
    }
  })
}

/** Total eligible units available in a group (excludes blocked/locked/non-tradable). */
export function sellGroupAvailableQty(
  group: SellGroup,
  options: SellGroupOptions = {},
): number {
  const { nowMs, intakeBySku } = options
  return group.candidates.reduce((sum, candidate) => {
    if (sellCandidateBlockedReason(candidate, intakeBySku?.get(candidate.sku), nowMs) != null) {
      return sum
    }
    return sum + sellCandidateUnits(candidate)
  }, 0)
}

/** Selected units for one candidate clamped to eligibility and available units. */
export function sellCandidateSelectedQty(
  candidate: SellCandidate,
  selection: SellSelectionMap,
  options: SellGroupOptions = {},
): number {
  const { nowMs, intakeBySku } = options
  if (sellCandidateBlockedReason(candidate, intakeBySku?.get(candidate.sku), nowMs) != null) {
    return 0
  }
  const requested = selection[candidate.key] ?? 0
  if (!Number.isFinite(requested) || requested <= 0) {
    return 0
  }
  if (candidate.kind === 'stack') {
    return Math.min(sellCandidateUnits(candidate), Math.floor(requested))
  }
  return 1
}

export function sellGroupSelectedQty(
  group: SellGroup,
  selection: SellSelectionMap,
  options: SellGroupOptions = {},
): number {
  return group.candidates.reduce(
    (sum, candidate) => sum + sellCandidateSelectedQty(candidate, selection, options),
    0,
  )
}

export function sellGroupSelectedValueCents(
  group: SellGroup,
  selection: SellSelectionMap,
  options: SellGroupOptions = {},
): number {
  return group.candidates.reduce(
    (sum, candidate) =>
      sum +
      sellCandidateSelectedQty(candidate, selection, options) * candidate.unitValueCents,
    0,
  )
}

/**
 * Deterministic partial selection for a group: highest buyback/unit value
 * first (shared `select` semantics), returning a candidate.key -> qty map.
 */
export function selectSellGroupSelection(
  group: SellGroup,
  qty: number,
  options: SellGroupOptions = {},
): SellSelectionMap {
  const { nowMs, intakeBySku } = options
  const eligible = group.candidates.filter(
    (candidate) =>
      sellCandidateBlockedReason(candidate, intakeBySku?.get(candidate.sku), nowMs) == null,
  )
  if (eligible.length === 0 || qty <= 0) {
    return {}
  }
  const raw = groupBySku(
    eligible.map(toOwned),
    { nowMs },
  )[0]
  if (!raw) {
    return {}
  }
  const subset = selectGroupSubset(raw, qty, 'sell', { nowMs })
  const picks: SellSelectionMap = {}
  for (const item of subset.instances) {
    picks[item.candidate.key] = 1
  }
  for (const entry of subset.stacks) {
    picks[entry.item.candidate.key] = entry.qty
  }
  return picks
}

/** Replaces the selection for every candidate in a group with the given map. */
export function withSellGroupSelection(
  current: SellSelectionMap,
  group: SellGroup,
  nextGroupSelection: SellSelectionMap,
): SellSelectionMap {
  const next: SellSelectionMap = { ...current }
  for (const candidate of group.candidates) {
    delete next[candidate.key]
  }
  for (const [key, qty] of Object.entries(nextGroupSelection)) {
    if (qty > 0) {
      next[key] = qty
    }
  }
  return next
}

/** Whether a group is blocked in some way (all candidates blocked). */
export function sellGroupFullyBlocked(
  group: SellGroup,
  options: SellGroupOptions = {},
): boolean {
  return sellGroupAvailableQty(group, options) <= 0
}

/** First visible blocked reason for a fully blocked group. */
export function sellGroupBlockedReason(
  group: SellGroup,
  options: SellGroupOptions = {},
): string | null {
  const { nowMs, intakeBySku } = options
  for (const candidate of group.candidates) {
    const reason = sellCandidateBlockedReason(candidate, intakeBySku?.get(candidate.sku), nowMs)
    if (reason != null) {
      return reason
    }
  }
  return null
}
