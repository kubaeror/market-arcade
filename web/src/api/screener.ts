import { api } from './client'
import type {
  ScreenerConditionQuery,
  ScreenerResponse,
  ScreenerScreenQuery,
} from './types'

export interface ScreenerRequest {
  page: number
  perPage: number
  logic: 'and' | 'or'
  conditions: ScreenerConditionQuery[]
  search?: string
  sort?: string
  screens: ScreenerScreenQuery[]
}

/** Validated bounds mirrored by the server endpoint (`routes/screener.rs`). */
export const SCREENER_MAX_CONDITIONS = 32
export const SCREENER_MAX_SCREENS = 32
export const SCREENER_MAX_SCREEN_CONDITIONS = 32

function normalizeConditions(conditions: ScreenerConditionQuery[]): ScreenerConditionQuery[] {
  return conditions
    .map((condition) => ({
      field: condition.field.trim(),
      op: condition.op.trim(),
      value: condition.value.trim(),
    }))
    .filter((condition) => condition.value !== '')
    .slice(0, SCREENER_MAX_CONDITIONS)
}

/** Fetches one compact, server-filtered/page Screener result in a single GET. */
export function fetchScreener(request: ScreenerRequest): Promise<ScreenerResponse> {
  const conditions = normalizeConditions(request.conditions)
  const screens = request.screens.slice(0, SCREENER_MAX_SCREENS).map((screen) => ({
    id: screen.id,
    logic: screen.logic,
    conditions: normalizeConditions(screen.conditions).slice(0, SCREENER_MAX_SCREEN_CONDITIONS),
    include_skus: screen.include_skus,
  }))
  return api.get<ScreenerResponse>('/screener', {
    page: request.page,
    per_page: request.perPage,
    logic: request.logic,
    sort: request.sort ?? 'top_volume',
    conditions: conditions.length > 0 ? JSON.stringify(conditions) : undefined,
    search: request.search?.trim() || undefined,
    screens: screens.length > 0 ? JSON.stringify(screens) : undefined,
  })
}
