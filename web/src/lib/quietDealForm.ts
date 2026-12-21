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

/** Parses a percent-of-FVM input (0.01–300%) into basis points. */
export function parsePct(raw: string): { bps: number | null; error: string | null } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { bps: null, error: null }
  }
  if (!/^\d+(\.\d{0,2})?$/.test(trimmed)) {
    return { bps: null, error: 'Enter a percent like 98.50' }
  }
  const pct = Number(trimmed)
  const bps = Math.round(pct * 100)
  if (bps < 1 || bps > 30_000) {
    return { bps: null, error: 'Percent of FVM must be between 0.01 and 300.' }
  }
  return { bps, error: null }
}

/** Formats basis points back into the compact percent input form. */
export function bpsToInput(bps: number): string {
  const pct = bps / 100
  return Number.isInteger(pct) ? String(pct) : pct.toFixed(2).replace(/0+$/, '').replace(/\.$/, '')
}

export function selectionUnitCount(selection: ItemSelection): number {
  return selection.instances.length + selection.stacks.reduce((sum, line) => sum + line.qty, 0)
}
