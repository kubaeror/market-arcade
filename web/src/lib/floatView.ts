/**
 * Shared floatless presentation helpers aligned with the server
 * `FloatViewFields` contract. Server payloads mark floatless uniques with
 * `floatless: true` and null suppressed fields; these helpers defensively
 * suppress false `0.0000` floats, range badges and percentiles for them.
 */

import { formatFloatMicro } from './format'

export interface FloatViewInput {
  floatless?: boolean | null
  float_micro?: number | null
  preview_float_micro?: number | null
  float_percentile_bps?: number | null
  preview_float_percentile_bps?: number | null
  float_tier?: string | null
  preview_float_tier?: string | null
  float_badges?: readonly string[] | null
  preview_float_badges?: readonly string[] | null
}

export interface FloatViewFields {
  floatless: boolean
  float_micro: number | null
  float_percentile_bps: number | null
  float_tier: string | null
  float_badges: string[]
}

/** True when the row should suppress float/range/percentile presentation. */
export function isFloatless(input: { floatless?: boolean | null }): boolean {
  return input.floatless === true
}

/** Resolves display-safe float metadata from summary or instance fields. */
export function floatView(input: FloatViewInput): FloatViewFields {
  if (isFloatless(input)) {
    return {
      floatless: true,
      float_micro: null,
      float_percentile_bps: null,
      float_tier: null,
      float_badges: [],
    }
  }
  const floatMicro = input.float_micro ?? input.preview_float_micro ?? null
  const percentile = input.float_percentile_bps ?? input.preview_float_percentile_bps ?? null
  const tier = input.float_tier ?? input.preview_float_tier ?? null
  const badges = input.float_badges ?? input.preview_float_badges ?? []
  return {
    floatless: false,
    float_micro: floatMicro,
    float_percentile_bps: floatMicro == null ? null : percentile,
    float_tier: tier,
    float_badges: [...badges],
  }
}

/** Formatted float label, or `null` when the row is floatless/absent. */
export function floatDisplayText(input: FloatViewInput): string | null {
  const view = floatView(input)
  if (view.floatless || view.float_micro == null) {
    return null
  }
  return formatFloatMicro(view.float_micro)
}
