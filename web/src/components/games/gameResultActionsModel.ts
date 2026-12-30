import type { GameOutcomeRef } from '../../api/games'
import { itemDisplayName } from '../../lib/skuDisplay'

export const MAX_THRESHOLD_CENTS = 1_000_000_000

export type DialogState =
  | { kind: 'single' }
  | { kind: 'batch'; mode: 'all' | 'below'; scopeSku?: string }
  | { kind: 'auto' }

export function outcomeName(
  outcome: GameOutcomeRef,
  nameForSku?: (sku: string) => string | undefined,
): string {
  return itemDisplayName({
    display_name: outcome.display_name,
    name: nameForSku?.(outcome.sku),
    sku: outcome.sku,
  })
}

export function canonicalOutcomeKey(outcome: Pick<GameOutcomeRef, 'kind' | 'item_id'>): string {
  return `${outcome.kind}:${outcome.item_id}`
}

export interface PreviewLineGroup {
  sku: string
  name: string
  itemIds: string[]
  qty: number
  selectedQty: number
  skippedQty: number
  quoteCents: number
  intrinsicMinCents: number | null
  intrinsicMaxCents: number | null
  skipReasons: string[]
  errors: string[]
}
