/**
 * Pure replay helpers for compact game history tuples and motion preferences.
 * Replay never calls a mutation or derives RNG values; it renders stored audit
 * tuples exactly as recorded by the server.
 */

import type { CompactOutcome, GameOutcomeWire } from '../api/games'

/** Decodes a compact persisted outcome tuple into the wire-shaped outcome. */
export function decodeCompactOutcome(tuple: CompactOutcome): GameOutcomeWire {
  const [kind, item_id, sku, estimated_value_cents, roll_bps, float_micro, pattern_tier, pattern_seed] =
    tuple
  return {
    kind: kind === 'i' ? 'instance' : 'stack',
    item_id,
    sku,
    estimated_value_cents,
    roll_bps,
    float_micro,
    pattern_tier,
    pattern_seed,
  }
}

export function resolveCaseName(
  caseId: string,
  caseNames?: ReadonlyMap<string, string> | null,
): string {
  const resolved = caseNames?.get(caseId)?.trim()
  return resolved ? resolved : caseId || 'Unknown case'
}

export function prefersReducedMotion(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false
  }
  try {
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches
  } catch {
    return false
  }
}
