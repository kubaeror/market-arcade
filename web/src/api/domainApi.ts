/** Typed API clients for Task 16 domains (predictions, credit, office, news,
 * analyst, rivals, league, journal annotations, operator, regime, screener). */

import { api, request, type QueryParams } from './client'
import {
  normalizeLeaderboardQuery,
  type LeaderboardQueryParams,
  type NormalizedLeaderboardQuery,
} from '../lib/cursorPagination'
import type {
  ChallengeMutationResponse,
  ConsensusListResponse,
  ConsensusSnapshot,
  CreditActionRequest,
  CreditBorrowResult,
  CreditCollateralResult,
  CreditHistoryResponse,
  CreditPreviewResponse,
  CreditRatesResponse,
  CreditRepayResult,
  CreditSummaryResponse,
  EconomyLedgerResponse,
  GazetteDetailResponse,
  GazetteListResponse,
  LeaderboardResponse,
  LeagueJoinResponse,
  LeagueLeaveResponse,
  LeagueView,
  MarketItemSummary,
  MarketItemsResponse,
  NewsDetailResponse,
  NewsListResponse,
  NewsReadResponse,
  OfficeGuestbookResponse,
  OfficeLayout,
  OfficeLayoutSaveResponse,
  OfficePublicResponse,
  OfficeResponse,
  OfficeVisitResponse,
  OperatorCodesResponse,
  OperatorCreateCodeRequest,
  OperatorCreateCodeResponse,
  OperatorDeleteProfileResponse,
  OperatorEconomyMetricsResponse,
  OperatorEconomyPauseRequest,
  OperatorEconomyPauseResponse,
  OperatorEconomyPopulationRequest,
  OperatorEconomyPopulationResponse,
  OperatorEconomyStepRequest,
  OperatorEconomyStepResponse,
  OperatorProfilesResponse,
  OperatorResetWorldResponse,
  OperatorRetireProfileResponse,
  OperatorRevokeCodeResponse,
  OperatorWorldResponse,
  PredictionsResponse,
  PredictionDetailResponse,
  PredictionHistoryResponse,
  PredictionPositionsResponse,
  PredictionTradePreviewResponse,
  PredictionTradeRequest,
  PredictionTradeResponse,
  RivalProfileResponse,
  RivalsResponse,
  SentimentResponse,
  TradeJournalDeleteResponse,
  TradeJournalListResponse,
  TradeJournalNoteRequest,
  TradeJournalNoteResponse,
  WiresResponse,
} from './types'

export interface NewsListParams extends QueryParams {
  category?: string
  channel?: string
  section?: string
  sku?: string
  event_id?: string
  rumor?: boolean
  q?: string
  page?: number
  per_page?: number
  limit?: number
}

export interface ConsensusParams extends QueryParams {
  sku?: string
  category?: string
  page?: number
  per_page?: number
  limit?: number
  sort?: 'sku' | 'abs_change'
}

export const predictionsApi = {
  list: (status?: string, pagination: QueryParams = {}) =>
    api.get<PredictionsResponse>('/predictions', {
      ...(status && status !== 'all' ? { status } : {}),
      ...pagination,
    }),
  detail: (id: string) =>
    api.get<PredictionDetailResponse>(`/predictions/${encodeURIComponent(id)}`),
  history: (id: string, pagination: QueryParams = {}) =>
    api.get<PredictionHistoryResponse>(
      `/predictions/${encodeURIComponent(id)}/history`,
      pagination,
    ),
  positions: (pagination: QueryParams = {}) =>
    api.get<PredictionPositionsResponse>('/predictions/positions', pagination),
  previewTrade: (body: PredictionTradeRequest) =>
    api.post<PredictionTradePreviewResponse>('/predictions/trade/preview', body),
  trade: (body: PredictionTradeRequest) =>
    api.post<PredictionTradeResponse>('/predictions/trade', body),
}

export interface CreditBorrowRequest {
  principal_cents: number
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditCollateralRequest {
  instance_ids?: string[]
  stacks?: Array<{ sku: string; qty: number }>
}

export interface CreditRepayRequest {
  amount_cents: number | null
}

export interface CreditBorrowResponse {
  revision: number
  world_time_ms: number
  borrowed: CreditBorrowResult
}

export interface CreditRepayResponse {
  revision: number
  world_time_ms: number
  repaid: CreditRepayResult
}

export interface CreditCollateralResponse {
  revision: number
  world_time_ms: number
  collateral: CreditCollateralResult
}

export const creditApi = {
  summary: () => api.get<CreditSummaryResponse>('/credit'),
  rates: () => api.get<CreditRatesResponse>('/credit/rates'),
  history: () => api.get<CreditHistoryResponse>('/credit/history'),
  preview: (body: CreditActionRequest) =>
    api.post<CreditPreviewResponse>('/credit/preview', body),
  borrow: (body: CreditBorrowRequest) =>
    api.post<CreditBorrowResponse>('/credit/borrow', body),
  repay: (body: CreditRepayRequest) => api.post<CreditRepayResponse>('/credit/repay', body),
  collateralAdd: (body: CreditCollateralRequest) =>
    api.post<CreditCollateralResponse>('/credit/collateral/add', body),
  collateralRemove: (body: CreditCollateralRequest) =>
    api.post<CreditCollateralResponse>('/credit/collateral/remove', body),
}

export interface EconomyLedgerParams extends QueryParams {
  limit?: number
  cursor?: string
  kind?: string
  wallet?: string
  profile_id?: string
}

export const economyApi = {
  ledger: (params: EconomyLedgerParams = {}) =>
    api.get<EconomyLedgerResponse>('/me/economy/ledger', params),
}

export const officeApi = {
  get: () => api.get<OfficeResponse>('/office'),
  saveLayout: (layout: OfficeLayout) =>
    api.put<OfficeLayoutSaveResponse>('/office/layout', layout),
  publicOffice: (profileId: string) =>
    api.get<OfficePublicResponse>(
      `/office/public/${encodeURIComponent(profileId)}`,
    ),
  refreshGuestbook: () =>
    api.post<OfficeGuestbookResponse>('/office/refresh-guestbook', {}),
  visit: (profileId: string) =>
    api.post<OfficeVisitResponse>('/office/visit', { profile_id: profileId }),
}

export const newsApi = {
  list: (params: NewsListParams = {}) => api.get<NewsListResponse>('/news', params),
  detail: (id: string) => api.get<NewsDetailResponse>(`/news/${encodeURIComponent(id)}`),
  markRead: (id: string) =>
    api.post<NewsReadResponse>(`/news/${encodeURIComponent(id)}/read`, {}),
  gazetteList: () => api.get<GazetteListResponse>('/gazette'),
  gazetteIssue: (issue: number | string) =>
    api.get<GazetteDetailResponse>(`/gazette/${encodeURIComponent(String(issue))}`),
  wires: (channel?: string, beforeId?: number, limit = 50) =>
    api.get<WiresResponse>('/wires', { channel, before_id: beforeId, limit }),
  regime: () => api.get<import('./types').RegimeResponse>('/regime'),
  float: (sku: string) =>
    api.get<import('./types').FloatResponse>(`/float/${encodeURIComponent(sku)}`),
}

export const analystApi = {
  consensus: (params: ConsensusParams = {}) =>
    api.get<ConsensusListResponse>('/analyst/consensus', params),
  sentiment: () => api.get<SentimentResponse>('/analyst/sentiment'),
  trackRecords: () => api.get<import('./types').AnalystTrackRecordsResponse>('/analyst/track-records'),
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

export const rivalsApi = {
  list: () => api.get<RivalsResponse>('/rivals'),
  rival: (firmId: string) =>
    api.get<RivalProfileResponse>(`/rivals/${encodeURIComponent(firmId)}`),
  offerChallenge: (rivalId: string, templateId: string) =>
    api.post<ChallengeMutationResponse>('/challenges/offer', {
      rival_id: rivalId,
      template_id: templateId,
    }),
  accept: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/accept`,
      {},
    ),
  decline: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/decline`,
      {},
    ),
  claim: (id: string) =>
    api.post<ChallengeMutationResponse>(
      `/challenges/${encodeURIComponent(id)}/claim`,
      {},
    ),
}

export const leagueApi = {
  view: () => api.get<LeagueView>('/league'),
  join: () => api.post<LeagueJoinResponse>('/league/join', {}),
  leave: () => api.post<LeagueLeaveResponse>('/league/leave', {}),
  leaderboard: (params: LeaderboardQueryParams = {}) => {
    const safe: NormalizedLeaderboardQuery = normalizeLeaderboardQuery(params)
    return api.get<LeaderboardResponse>('/leaderboard', safe as unknown as QueryParams)
  },
}

export const tradeJournalApi = {
  list: () => api.get<TradeJournalListResponse>('/trade-journal'),
  put: (entryId: string, body: TradeJournalNoteRequest) =>
    api.put<TradeJournalNoteResponse>(
      `/trade-journal/${encodeURIComponent(entryId)}`,
      body,
    ),
  remove: (entryId: string) =>
    api.del<TradeJournalDeleteResponse>(
      `/trade-journal/${encodeURIComponent(entryId)}`,
    ),
}

export const operatorApi = {
  codes: (key: string) =>
    request<OperatorCodesResponse>('/operator/codes', { headers: operatorHeaders(key) }),
  createCode: (key: string, body: OperatorCreateCodeRequest) =>
    request<OperatorCreateCodeResponse>('/operator/codes', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  revokeCode: (key: string, code: string) =>
    request<OperatorRevokeCodeResponse>(`/operator/codes/${encodeURIComponent(code)}/revoke`, {
      method: 'POST',
      body: {},
      headers: operatorHeaders(key),
    }),
  profiles: (key: string) =>
    request<OperatorProfilesResponse>('/operator/profiles', {
      headers: operatorHeaders(key),
    }),
  retireProfile: (key: string, id: string) =>
    request<OperatorRetireProfileResponse>(
      `/operator/profiles/${encodeURIComponent(id)}/retire`,
      { method: 'POST', body: {}, headers: operatorHeaders(key) },
    ),
  deleteProfile: (key: string, id: string, confirmName: string) =>
    request<OperatorDeleteProfileResponse>(
      `/operator/profiles/${encodeURIComponent(id)}/delete`,
      {
        method: 'POST',
        body: { confirm_name: confirmName },
        headers: operatorHeaders(key),
      },
    ),
  world: (key: string) =>
    request<OperatorWorldResponse>('/operator/world', {
      headers: operatorHeaders(key),
    }),
  resetWorld: (key: string, body: { confirm: string; seed?: number }) =>
    request<OperatorResetWorldResponse>('/operator/world/reset', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  economyMetrics: (key: string) =>
    request<OperatorEconomyMetricsResponse>('/operator/economy/metrics', {
      headers: operatorHeaders(key),
    }),
  economyLedger: (key: string, params: EconomyLedgerParams = {}) =>
    request<EconomyLedgerResponse>('/operator/economy/ledger', {
      headers: operatorHeaders(key),
      query: params,
    }),
  pauseEconomy: (key: string, body: OperatorEconomyPauseRequest) =>
    request<OperatorEconomyPauseResponse>('/operator/economy/pause', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  stepEconomy: (key: string, body: OperatorEconomyStepRequest) =>
    request<OperatorEconomyStepResponse>('/operator/economy/step', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
  populationControl: (key: string, body: OperatorEconomyPopulationRequest) =>
    request<OperatorEconomyPopulationResponse>('/operator/economy/population', {
      method: 'POST',
      body,
      headers: operatorHeaders(key),
    }),
}

function operatorHeaders(key: string): Record<string, string> {
  return { Authorization: `Bearer ${key}` }
}

/** Fetches every market SKU summary across bounded pages (100 per page). */
export async function fetchAllMarketItems(): Promise<MarketItemSummary[]> {
  const first = await api.get<MarketItemsResponse>('/market/items', {
    page: 1,
    per_page: 100,
    sort: 'top_volume',
  })
  const items = [...first.items]
  const extraPages: number[] = []
  for (let page = 2; page <= first.total_pages; page += 1) {
    extraPages.push(page)
  }
  if (extraPages.length > 0) {
    const rest = await Promise.all(
      extraPages.map((page) =>
        api.get<MarketItemsResponse>('/market/items', {
          page,
          per_page: 100,
          sort: 'top_volume',
        }),
      ),
    )
    for (const response of rest) {
      items.push(...response.items)
    }
  }
  return items
}
