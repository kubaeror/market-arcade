/** Converts Container Bay opening outcomes into bulk-action payloads. */

import type { ContainerOutcome } from '../api/types'
import { rarityColor } from './catalogFacets'
import { floatDisplayText } from './floatView'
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

export function marketLinksFromOutcomes(
  outcomes: ContainerOutcome[],
  lookup: ReadonlyMap<string, OutcomeLookup>,
): Array<{ sku: string; name: string }> {
  const bySku = new Map<string, { sku: string; name: string }>()
  for (const outcome of outcomes) {
    if (bySku.has(outcome.sku)) {
      continue
    }
    bySku.set(outcome.sku, {
      sku: outcome.sku,
      name: outcomeDisplayName(outcome, lookup),
    })
  }
  return [...bySku.values()]
}
