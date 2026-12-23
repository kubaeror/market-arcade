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

/** Bounds mirrored by the server endpoint (`routes/screener.rs`). */
const SCREENER_MAX_SCREENS = 32
const SCREENER_MAX_SCREENS_QUERY_BYTES = 32_768

function normalizeConditions(conditions: ScreenerConditionQuery[]): ScreenerConditionQuery[] {
  return conditions
    .map((condition) => ({
      field: condition.field.trim(),
      op: condition.op.trim(),
      value: condition.value.trim(),
    }))
    .filter((condition) => condition.value !== '')
}

function normalizeScreens(screens: ScreenerScreenQuery[]): ScreenerScreenQuery[] {
  return screens.map((screen) => ({
    id: screen.id,
    logic: screen.logic,
    conditions: normalizeConditions(screen.conditions),
    include_skus: screen.include_skus,
  }))
}

function chunkScreens(screens: ScreenerScreenQuery[]): ScreenerScreenQuery[][] {
  const chunks: ScreenerScreenQuery[][] = []
  let current: ScreenerScreenQuery[] = []
  for (const screen of screens) {
    const candidate = [...current, screen]
    const bytes = JSON.stringify(candidate).length
    if (
      current.length > 0 &&
      (candidate.length > SCREENER_MAX_SCREENS ||
        bytes > SCREENER_MAX_SCREENS_QUERY_BYTES)
    ) {
      chunks.push(current)
      current = [screen]
    } else {
      current = candidate
    }
  }
  if (current.length > 0) {
    chunks.push(current)
  }
  return chunks
}

/** Fetches one compact, server-filtered/page Screener result in a single GET.
 * Saved screens beyond one bounded request batch are fetched via minimal
 * follow-up queries so saved-screen counts/alerts stay complete. */
export async function fetchScreener(request: ScreenerRequest): Promise<ScreenerResponse> {
  const conditions = normalizeConditions(request.conditions)
  const screens = normalizeScreens(request.screens)
  const batches = chunkScreens(screens)
  const firstBatch = batches[0] ?? []
  const first = await api.get<ScreenerResponse>('/screener', {
    page: request.page,
    per_page: request.perPage,
    logic: request.logic,
    sort: request.sort ?? 'top_volume',
    conditions: conditions.length > 0 ? JSON.stringify(conditions) : undefined,
    search: request.search?.trim() || undefined,
    screens: firstBatch.length > 0 ? JSON.stringify(firstBatch) : undefined,
  })
  if (batches.length <= 1) {
    return first
  }
  const rest = await Promise.all(
    batches.slice(1).map((batch) =>
      api.get<ScreenerResponse>('/screener', {
        page: 1,
        per_page: 1,
        logic: 'and',
        screens: JSON.stringify(batch),
      }),
    ),
  )
  return {
    ...first,
    screens: [...first.screens, ...rest.flatMap((response) => response.screens)],
  }
}
