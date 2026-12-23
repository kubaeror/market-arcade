import { api } from './client'
import type {
  ScreenerConditionQuery,
  ScreenerResponse,
  ScreenerScreenQuery,
} from './types'
import {
  SCREENER_MAX_CONDITIONS_QUERY_BYTES,
  SCREENER_MAX_SCREENS,
  SCREENER_MAX_SCREENS_QUERY_BYTES,
  normalizeConditionQueries,
  savedScreenValidationError,
  screenerConfigValidationError,
} from '../lib/screenerRules'

export interface ScreenerRequest {
  page: number
  perPage: number
  logic: 'and' | 'or'
  conditions: ScreenerConditionQuery[]
  search?: string
  sort?: string
  screens: ScreenerScreenQuery[]
}

/** Client-side validation error (non-retryable, rendered by ErrorState). */
export class ScreenerValidationError extends Error {
  readonly status = 400

  constructor(message: string) {
    super(message)
    this.name = 'ScreenerValidationError'
  }
}

function normalizeScreens(screens: ScreenerScreenQuery[]): ScreenerScreenQuery[] {
  return screens.map((screen) => ({
    id: screen.id.trim(),
    logic: screen.logic,
    conditions: normalizeConditionQueries(screen.conditions),
    include_skus: screen.include_skus,
  }))
}

function chunkScreens(screens: ScreenerScreenQuery[]): ScreenerScreenQuery[][] {
  const chunks: ScreenerScreenQuery[][] = []
  let current: ScreenerScreenQuery[] = []
  for (const screen of screens) {
    if (JSON.stringify([screen]).length > SCREENER_MAX_SCREENS_QUERY_BYTES) {
      throw new ScreenerValidationError('Saved screen query is too large.')
    }
    const candidate = [...current, screen]
    const bytes = JSON.stringify(candidate).length
    if (
      current.length > 0 &&
      (candidate.length > SCREENER_MAX_SCREENS || bytes > SCREENER_MAX_SCREENS_QUERY_BYTES)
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
 * Invalid conditions/screens fail locally with a visible message instead of
 * being silently truncated or sent as a 400. Saved screens beyond one bounded
 * request batch are fetched via minimal follow-up queries so saved-screen
 * counts/alerts stay complete. */
export async function fetchScreener(request: ScreenerRequest): Promise<ScreenerResponse> {
  const configError = screenerConfigValidationError({
    logic: request.logic,
    conditions: request.conditions,
  })
  if (configError) {
    throw new ScreenerValidationError(configError)
  }
  const seenScreenIds = new Set<string>()
  for (const screen of request.screens) {
    const screenError = savedScreenValidationError({
      id: screen.id,
      config: { logic: screen.logic, conditions: screen.conditions },
    })
    if (screenError) {
      throw new ScreenerValidationError(`Saved screen “${screen.id}”: ${screenError}`)
    }
    const id = screen.id.trim()
    if (seenScreenIds.has(id)) {
      throw new ScreenerValidationError(`Duplicate saved screen id “${id}”.`)
    }
    seenScreenIds.add(id)
  }
  const conditions = normalizeConditionQueries(request.conditions)
  const conditionsParam = conditions.length > 0 ? JSON.stringify(conditions) : undefined
  if (conditionsParam && conditionsParam.length > SCREENER_MAX_CONDITIONS_QUERY_BYTES) {
    throw new ScreenerValidationError('Conditions query is too large.')
  }
  const screens = normalizeScreens(request.screens)
  const batches = chunkScreens(screens)
  const firstBatch = batches[0] ?? []
  const first = await api.get<ScreenerResponse>('/screener', {
    page: request.page,
    per_page: request.perPage,
    logic: request.logic,
    sort: request.sort ?? 'top_volume',
    conditions: conditionsParam,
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
