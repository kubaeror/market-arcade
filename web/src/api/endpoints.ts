/** Typed endpoint functions matching docs/API.md. */

import { api, type QueryParams } from './client'
import type {
  BasketExecuteResponse,
  BasketPreviewResponse,
  BasketRequest,
  BootstrapResponse,
  CalendarResponse,
  CancelLadderResponse,
  CancelOrderResponse,
  CandleInterval,
  CandlesResponse,
  ContactsResponse,
  CreateProfileRequest,
  CreateProfileResponse,
  HeartbeatResponse,
  InventoryResponse,
  LadderPreviewResponse,
  LadderRequest,
  LeaveSessionResponse,
  MarketItemDetail,
  MarketItemsResponse,
  MeResponse,
  MyOrdersResponse,
  OfflineReportResponse,
  OrderBookResponse,
  OrderPreviewResponse,
  OrderRequest,
  PlaceLadderResponse,
  PlaceOrderResponse,
  ProfilesResponse,
  RedeemCodeResponse,
  SelectSessionResponse,
  SpeedResponse,
  TapeResponse,
  WatchlistResponse,
  WorldStatusResponse,
} from './types'

export interface MarketItemsParams extends QueryParams {
  search?: string
  category?: string
  rarity?: string
  collection?: string
  wear?: string
  edition?: string
  price_min_cents?: number
  price_max_cents?: number
  float_min_micro?: number
  float_max_micro?: number
  only_discounted?: boolean
  only_with_orders?: boolean
  sort?: string
  page?: number
  per_page?: number
}

export interface TapeParams {
  sku?: string
  venue?: string
  actor?: string
  big_only?: boolean
  from_ms?: number
  to_ms?: number
  limit?: number
  before_id?: number
}

export const worldApi = {
  bootstrap: () => api.get<BootstrapResponse>('/bootstrap'),
  status: () => api.get<WorldStatusResponse>('/world/status'),
  profiles: () => api.get<ProfilesResponse>('/profiles'),
  createProfile: (body: CreateProfileRequest) => api.post<CreateProfileResponse>('/profiles', body),
  selectSession: (profileId: string, replace = false) =>
    api.post<SelectSessionResponse>('/session/select', { profile_id: profileId, replace }),
  leaveSession: () => api.post<LeaveSessionResponse>('/session/leave', {}),
  heartbeat: () => api.post<HeartbeatResponse>('/session/heartbeat', {}),
  setSpeed: (speed: number) => api.post<SpeedResponse>('/world/speed', { speed }),
  me: () => api.get<MeResponse>('/me'),
  redeemCode: (code: string) => api.post<RedeemCodeResponse>('/codes/redeem', { code }),
  offlineReport: () => api.get<OfflineReportResponse>('/offline-report'),
  ackOfflineReport: () => api.post<OfflineReportResponse>('/offline-report/ack', {}),
  calendar: () => api.get<CalendarResponse>('/calendar'),
}

export type MarketItemsQuery = MarketItemsParams & QueryParams

export const marketApi = {
  items: (params: MarketItemsQuery) =>
    api.get<MarketItemsResponse>('/market/items', params),
  detail: (sku: string) => api.get<MarketItemDetail>(`/market/items/${encodeURIComponent(sku)}`),
  book: (sku: string) =>
    api.get<OrderBookResponse>(`/market/items/${encodeURIComponent(sku)}/book`),
  trades: (sku: string, params: TapeParams = {}) =>
    api.get<TapeResponse>(
      `/market/items/${encodeURIComponent(sku)}/trades`,
      params as QueryParams,
    ),
  candles: (sku: string, interval: CandleInterval, limit = 200) =>
    api.get<CandlesResponse>(`/market/items/${encodeURIComponent(sku)}/candles`, {
      interval,
      limit,
    }),
  previewOrder: (body: OrderRequest) =>
    api.post<OrderPreviewResponse>('/market/orders/preview', body),
  placeOrder: (body: OrderRequest) => api.post<PlaceOrderResponse>('/market/orders', body),
  cancelOrder: (id: string) =>
    api.del<CancelOrderResponse>(`/market/orders/${encodeURIComponent(id)}`),
  myOrders: (status: 'open' | 'history' | 'all' = 'all') =>
    api.get<MyOrdersResponse>('/market/orders', { status }),
  previewLadder: (body: LadderRequest) =>
    api.post<LadderPreviewResponse>('/market/ladders/preview', body),
  createLadder: (body: LadderRequest) => api.post<PlaceLadderResponse>('/market/ladders', body),
  cancelLadder: (id: string) =>
    api.del<CancelLadderResponse>(`/market/ladders/${encodeURIComponent(id)}`),
  previewBasket: (body: BasketRequest) =>
    api.post<BasketPreviewResponse>('/market/baskets/preview', body),
  executeBasket: (body: BasketRequest) =>
    api.post<BasketExecuteResponse>('/market/baskets/execute', body),
  tape: (params: TapeParams = {}) => api.get<TapeResponse>('/tape', params as QueryParams),
}

export const portfolioApi = {
  watchlist: () => api.get<WatchlistResponse>('/watchlist'),
  toggleWatchlist: (sku: string, watched?: boolean) =>
    api.post<WatchlistResponse>('/watchlist', { sku, watched }),
  inventory: (params: Record<string, string | number | boolean> = {}) =>
    api.get<InventoryResponse>('/inventory', params),
}

export const contactsApi = {
  list: () => api.get<ContactsResponse>('/contacts'),
}
