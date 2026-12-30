/** Market, order book and tape endpoints. */

import { api, request, type QueryParams } from '../client'
import { normalizeTapeQuery } from '../../lib/cursorPagination'
import type {
  BasketExecuteResponse,
  BasketPreviewResponse,
  BasketRequest,
  CancelLadderResponse,
  CancelOrderResponse,
  CandleInterval,
  CandlesResponse,
  CatalogLookupResponse,
  LadderPreviewResponse,
  LadderRequest,
  MarketFacetsResponse,
  MarketItemDetail,
  MarketItemsResponse,
  MarketMoversResponse,
  MarketOrderProfile,
  MarketRfqAcceptResponse,
  MarketRfqQuoteResponse,
  MarketRfqRequestResponse,
  MarketRfqViewResponse,
  MarketSorPreviewResponse,
  MyOrdersResponse,
  OrderBookResponse,
  OrderPreviewResponse,
  OrderRequest,
  PlaceLadderResponse,
  PlaceOrderResponse,
  RfqQuoteInput,
  RfqRequestInput,
  SorRequest,
  TapeResponse,
} from '../types'

export interface MarketItemsParams extends QueryParams {
  search?: string
  category?: string
  rarity?: string
  collection?: string
  wear?: string
  edition?: string
  sticker_type?: string
  sticker_effect?: string
  tournament?: string
  team?: string
  price_min_cents?: number
  price_max_cents?: number
  float_min_micro?: number
  float_max_micro?: number
  only_discounted?: boolean
  only_with_orders?: boolean
  only_listed?: boolean
  has_ask?: boolean
  sort?: string
  page?: number
  per_page?: number
  cursor?: string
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
  cursor?: string | number
  rollup_ms?: number
}

export type MarketItemsQuery = MarketItemsParams & QueryParams

export const marketApi = {
  items: (params: MarketItemsQuery) =>
    api.get<MarketItemsResponse>('/market/items', params),
  detail: (sku: string) => api.get<MarketItemDetail>(`/market/items/${encodeURIComponent(sku)}`),
  lookup: (skus: string[]) =>
    api.get<CatalogLookupResponse>('/catalog/lookup', { skus: skus.join(',') }),
  book: (sku: string) =>
    api.get<OrderBookResponse>(`/market/items/${encodeURIComponent(sku)}/book`),
  trades: (sku: string, params: TapeParams = {}) => {
    const safe = normalizeTapeQuery(params)
    return api.get<TapeResponse>(
      `/market/items/${encodeURIComponent(sku)}/trades`,
      { ...params, limit: safe.limit, cursor: safe.cursor, rollup_ms: safe.rollup_ms } as QueryParams,
    )
  },
  candles: (
    sku: string,
    interval: CandleInterval,
    limit = 200,
    options: { bucket_ticks?: number; cursor?: string } = {},
  ) => {
    const safeLimit =
      Number.isFinite(limit) && limit > 0 ? Math.min(500, Math.trunc(limit)) : 200
    const safeCursor =
      typeof options.cursor === 'string' &&
      options.cursor.trim().length > 0 &&
      new TextEncoder().encode(options.cursor.trim()).length <= 160
        ? options.cursor.trim()
        : undefined
    return api.get<CandlesResponse>(`/market/items/${encodeURIComponent(sku)}/candles`, {
      interval,
      limit: safeLimit,
      ...(options.bucket_ticks && options.bucket_ticks > 1
        ? { bucket_ticks: Math.min(10_000, Math.trunc(options.bucket_ticks)) }
        : {}),
      ...(safeCursor ? { cursor: safeCursor } : {}),
    })
  },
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
  tape: (params: TapeParams = {}) => {
    const safe = normalizeTapeQuery(params)
    return api.get<TapeResponse>(
      '/tape',
      { ...params, limit: safe.limit, cursor: safe.cursor, rollup_ms: safe.rollup_ms } as QueryParams,
    )
  },
  facets: () => api.get<MarketFacetsResponse>('/market/facets'),
  movers: (limit = 6) => api.get<MarketMoversResponse>('/market/movers', { limit }),
  orderProfile: () => api.get<MarketOrderProfile>('/market/order-profile'),
  sorPreview: (body: SorRequest) =>
    api.post<MarketSorPreviewResponse>('/market/sor/preview', body),
  rfq: () => api.get<MarketRfqViewResponse>('/market/rfq'),
  createRfqRequest: (body: RfqRequestInput, idempotencyKey?: string) =>
    request<MarketRfqRequestResponse>('/market/rfq/requests', {
      method: 'POST',
      body,
      ...(idempotencyKey ? { headers: { 'X-Idempotency-Key': idempotencyKey } } : {}),
    }),
  cancelRfqRequest: (id: string) =>
    api.post<MarketRfqRequestResponse>(
      `/market/rfq/requests/${encodeURIComponent(id)}/cancel`,
      {},
    ),
  submitRfqQuote: (requestId: string, body: RfqQuoteInput, idempotencyKey?: string) =>
    request<MarketRfqQuoteResponse>(
      `/market/rfq/requests/${encodeURIComponent(requestId)}/quotes`,
      {
        method: 'POST',
        body,
        ...(idempotencyKey ? { headers: { 'X-Idempotency-Key': idempotencyKey } } : {}),
      },
    ),
  cancelRfqQuote: (id: string) =>
    api.post<MarketRfqQuoteResponse>(
      `/market/rfq/quotes/${encodeURIComponent(id)}/cancel`,
      {},
    ),
  acceptRfqQuote: (id: string, idempotencyKey?: string) =>
    request<MarketRfqAcceptResponse>(
      `/market/rfq/quotes/${encodeURIComponent(id)}/accept`,
      {
        method: 'POST',
        body: {},
        ...(idempotencyKey ? { headers: { 'X-Idempotency-Key': idempotencyKey } } : {}),
      },
    ),
}
