import { parseUsdToCents } from './format'
import type { ItemSelection } from './items'

/** Parses a USD top-up input; blank/zero means no top-up. */
export function parseTopup(raw: string): { cents: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: 0, error: null }
  }
  if (/^\$?0+(\.0{1,2})?$/.test(trimmed.replace(/[,\s]/g, ''))) {
    return { cents: 0, error: null }
  }
  const cents = parseUsdToCents(trimmed)
  return cents == null ? { cents: null, error: 'Enter a USD amount like 12.50' } : { cents, error: null }
}

export function selectionUnitCount(selection: ItemSelection): number {
  return selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)
}
