/** Analyst consensus, sentiment and track-record endpoints. */

import { api, type QueryParams } from '../client'
import type {
  AnalystTrackRecordsResponse,
  ConsensusListResponse,
  ConsensusSnapshot,
  SentimentResponse,
} from '../types'

export interface ConsensusParams extends QueryParams {
  sku?: string
  category?: string
  page?: number
  per_page?: number
  limit?: number
  sort?: 'sku' | 'abs_change'
}

export const analystApi = {
  consensus: (params: ConsensusParams = {}) =>
    api.get<ConsensusListResponse>('/analyst/consensus', params),
  sentiment: () => api.get<SentimentResponse>('/analyst/sentiment'),
  trackRecords: () => api.get<AnalystTrackRecordsResponse>('/analyst/track-records'),
}

/** Fetches the top consensus movers by absolute expected 7-day change. */
export async function fetchConsensusMovers(limit = 5): Promise<{
  items: ConsensusListResponse['items']
  analysts: ConsensusListResponse['analysts']
  revision: number
  world_time_ms: number
}> {
  const response = await analystApi.consensus({
    page: 1,
    per_page: limit,
    sort: 'abs_change',
  })
  return {
    items: response.items,
    analysts: response.analysts,
    revision: response.revision,
    world_time_ms: response.world_time_ms,
  }
}

/** Fetches every consensus row across bounded pages (max 500 per page). */
export async function fetchAllConsensus(): Promise<{
  items: ConsensusSnapshot[]
  analysts: ConsensusListResponse['analysts']
  revision: number
  world_time_ms: number
}> {
  const first = await analystApi.consensus({ page: 1, per_page: 500 })
  const items = [...first.items]
  const extraPages: number[] = []
  for (let page = 2; page <= first.total_pages; page += 1) {
    extraPages.push(page)
  }
  if (extraPages.length > 0) {
    const rest = await Promise.all(
      extraPages.map((page) => analystApi.consensus({ page, per_page: 500 })),
    )
    for (const response of rest) {
      items.push(...response.items)
    }
  }
  return {
    items,
    analysts: first.analysts,
    revision: first.revision,
    world_time_ms: first.world_time_ms,
  }
}
