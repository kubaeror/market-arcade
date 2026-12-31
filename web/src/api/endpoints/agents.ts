/** Agent directory, profiles, narratives and legacy hall endpoints. */

import { api, type QueryParams } from '../client'
import {
  normalizeAgentDirectoryQuery,
  type AgentDirectoryQueryParams,
  type NormalizedAgentDirectoryQuery,
} from '../../lib/cursorPagination'
import type {
  AgentDirectoryResponse,
  AgentPublicProfileResponse,
  LegacyHallResponse,
  MarketEventsResponse,
  NarrativesResponse,
} from '../types'

export type AgentDirectoryParams = AgentDirectoryQueryParams

export const agentsApi = {
  directory: (params: AgentDirectoryParams = {}) => {
    const safe: NormalizedAgentDirectoryQuery = normalizeAgentDirectoryQuery(params)
    return api.get<AgentDirectoryResponse>('/agents', safe as unknown as QueryParams)
  },
  profile: (id: string) =>
    api.get<AgentPublicProfileResponse>(`/agents/${encodeURIComponent(id)}`),
  narratives: () => api.get<NarrativesResponse>('/narratives'),
  legacyHall: () => api.get<LegacyHallResponse>('/legacy-hall'),
  eventMarkets: () => api.get<MarketEventsResponse>('/event-markets'),
}
