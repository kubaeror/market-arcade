/** Shared Screener query bounds and client-side validation mirroring the
 * server (`crates/server/src/routes/screener.rs`). */

export const SCREENER_MAX_CONDITIONS = 32
export const SCREENER_MAX_CONDITION_VALUE_LENGTH = 128
export const SCREENER_MAX_SCREEN_CONDITIONS = 32
export const SCREENER_MAX_SCREENS = 8
export const SCREENER_MAX_SCREEN_ID_LENGTH = 64
export const SCREENER_MAX_CONDITIONS_QUERY_BYTES = 16_384
export const SCREENER_MAX_SCREENS_QUERY_BYTES = 32_768

const FIELD_IDS = new Set([
  'price_cents',
  'discount_vs_reference_bps',
  'spread_bps',
  'change_24h_bps',
  'change_7d_bps',
  'volume_24h_gross_cents',
  'demand_score_bps',
  'consensus_expected_change_bps',
  'consensus_bullish_bps',
  'consensus_confidence_bps',
  'confidence_bps',
  'intake_state',
  'demand_label',
  'category',
  'rarity',
])

const OPERATOR_IDS = new Set(['gte', 'lte', 'eq', 'neq', 'contains'])

export interface ScreenerConditionLike {
  field: string
  op: string
  value: string
}

export interface ScreenerConfigLike {
  logic: string
  conditions: readonly ScreenerConditionLike[]
}

export interface SavedScreenLike {
  id: string
  config: ScreenerConfigLike
}

/** Trims/filters blank condition values exactly like the request builder and
 * the server's empty-value handling. */
export function normalizeConditionQueries<T extends ScreenerConditionLike>(
  conditions: readonly T[],
): Array<{ field: string; op: string; value: string }> {
  if (!Array.isArray(conditions)) {
    return []
  }
  return conditions
    .map((condition) => ({
      field: condition.field.trim(),
      op: condition.op.trim(),
      value: condition.value.trim(),
    }))
    .filter((condition) => condition.value !== '')
}

/** Returns a client validation message for a condition list, or null when
 * the normalized list fits the server contract. */
export function conditionsValidationError(
  conditions: readonly ScreenerConditionLike[],
  maxConditions = SCREENER_MAX_CONDITIONS,
): string | null {
  if (!Array.isArray(conditions)) {
    return 'Invalid condition list.'
  }
  const normalized = normalizeConditionQueries(conditions)
  if (normalized.length > maxConditions) {
    return `At most ${maxConditions} conditions are allowed.`
  }
  for (const condition of normalized) {
    if (!FIELD_IDS.has(condition.field)) {
      return `Unknown condition field “${condition.field}”.`
    }
    if (!OPERATOR_IDS.has(condition.op)) {
      return `Unknown condition operator “${condition.op}”.`
    }
    if (condition.value.length > SCREENER_MAX_CONDITION_VALUE_LENGTH) {
      return `Condition values must be ${SCREENER_MAX_CONDITION_VALUE_LENGTH} characters or fewer.`
    }
  }
  return null
}

export function screenerConfigValidationError(config: ScreenerConfigLike): string | null {
  if (config.logic !== 'and' && config.logic !== 'or') {
    return 'Condition logic must be AND or OR.'
  }
  return conditionsValidationError(config.conditions, SCREENER_MAX_CONDITIONS)
}

export function savedScreenValidationError(screen: SavedScreenLike): string | null {
  if (!screen || typeof screen.id !== 'string' || !screen.config) {
    return 'Invalid saved screen data.'
  }
  const id = screen.id.trim()
  if (id.length === 0 || id.length > SCREENER_MAX_SCREEN_ID_LENGTH) {
    return `Saved screen id must be 1–${SCREENER_MAX_SCREEN_ID_LENGTH} characters.`
  }
  if (screen.config.logic !== 'and' && screen.config.logic !== 'or') {
    return 'Condition logic must be AND or OR.'
  }
  return conditionsValidationError(
    screen.config.conditions,
    SCREENER_MAX_SCREEN_CONDITIONS,
  )
}
