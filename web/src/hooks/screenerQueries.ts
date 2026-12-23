import { useQuery } from '@tanstack/react-query'

import type {
  ScreenerConditionQuery,
  ScreenerScreenQuery,
} from '../api/types'
import { fetchScreener } from '../api/screener'
import { queryKeys } from '../api/queryKeys'
import type { SavedScreen, ScreenerConfig } from '../lib/screener'
import { normalizeConditionQueries } from '../lib/screenerRules'

/** Mirror of the server's empty-condition semantics (blank values ignored). */
function conditionQueries(conditions: ScreenerConfig['conditions']): ScreenerConditionQuery[] {
  return normalizeConditionQueries(conditions)
}

function screenQueries(screens: SavedScreen[]): ScreenerScreenQuery[] {
  return screens.map((screen) => ({
    id: screen.id,
    logic: screen.config.logic,
    conditions: conditionQueries(screen.config.conditions),
    include_skus: screen.alertEnabled,
  }))
}

export interface ScreenerRequestParams {
  config: ScreenerConfig
  search: string
  page: number
  screens: SavedScreen[]
  perPage?: number
  sort?: string
}

/**
 * Loads one compact, server-filtered Screener page plus saved-screen summaries
 * from `GET /api/screener` in a single request. Polls every 20s like the
 * previous dataset query; live invalidation skips the `screener` root.
 */
export function useScreenerData(params: ScreenerRequestParams, enabled = true) {
  const perPage = params.perPage ?? 50
  const sort = params.sort ?? 'top_volume'
  const conditions = conditionQueries(params.config.conditions)
  const screens = screenQueries(params.screens)
  const search = params.search.trim()
  const keyParams = {
    logic: params.config.logic,
    conditions,
    screens,
    search,
    page: params.page,
    perPage,
    sort,
  }
  return useQuery({
    queryKey: queryKeys.screenerQuery(keyParams),
    queryFn: () =>
      fetchScreener({
        page: params.page,
        perPage,
        logic: params.config.logic,
        conditions,
        search,
        sort,
        screens,
      }),
    enabled,
    staleTime: 0,
    refetchInterval: 20_000,
    // Keep the current page visible while only saved-screen summaries change
    // (save/toggle/update); never show a different page/config's rows.
    placeholderData: (previousData, previousQuery) => {
      const previous = previousQuery?.queryKey[1] as typeof keyParams | undefined
      if (!previous) {
        return undefined
      }
      const samePageView =
        previous.logic === keyParams.logic &&
        previous.search === keyParams.search &&
        previous.page === keyParams.page &&
        previous.perPage === keyParams.perPage &&
        previous.sort === keyParams.sort &&
        JSON.stringify(previous.conditions) === JSON.stringify(keyParams.conditions)
      return samePageView ? previousData : undefined
    },
  })
}
