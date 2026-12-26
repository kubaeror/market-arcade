/** Shared presentation helpers for public trade prints (tape entries). */

import type { BadgeTone } from '../components/ui/Badge'

export interface PrintSideTag {
  label: 'BUY' | 'SELL' | 'TRADE'
  tone: BadgeTone
}

/** Maps a print side to its compact badge label/tone; unknown sides stay neutral. */
export function printSideTag(side: string | null | undefined): PrintSideTag {
  switch ((side ?? '').toLowerCase()) {
    case 'buy':
      return { label: 'BUY', tone: 'profit' }
    case 'sell':
      return { label: 'SELL', tone: 'loss' }
    default:
      return { label: 'TRADE', tone: 'neutral' }
  }
}

/** True when the print's related entity ids reference a VAULT730 promo. */
export function printIsPromo(relatedIds: readonly string[] | null | undefined): boolean {
  return (relatedIds ?? []).some((id) => id.startsWith('promo_'))
}

export const PROMO_PRINT_TITLE =
  'This print executed at an active VAULT730 promo price'
