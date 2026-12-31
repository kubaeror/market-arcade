/** Exchange trade, offers and shop endpoints. */

import { api, request, type QueryParams } from '../client'
import type {
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangeOffersResponse,
  ExchangePartnersResponse,
  ExchangePreview,
  PartnerDetailResponse,
  ShopCatalogResponse,
  ShopSort,
  ShopTradePreview,
  ShopTradeRequest,
  ShopTradeResult,
  TradeFavoritesResponse,
  TradeItemsResponse,
  TradeSelectBudgetRequest,
  TradeSelectBudgetResponse,
  TradeSort,
  TradeSuggestRequest,
  TradeSuggestResponse,
} from '../types'

export interface TradeItemsParams extends QueryParams {
  partner?: string
  search?: string
  category?: string
  categories?: string
  wear?: string
  edition?: string
  rarity?: string
  collection?: string
  pattern_tier?: string
  min_price_cents?: number
  max_price_cents?: number
  min_discount_bps?: number
  only_below_steam?: boolean
  float_min_micro?: number
  float_max_micro?: number
  has_stickers?: boolean
  min_stickers?: number
  lock?: 'any' | 'instant' | 'locked' | 'ending_soon'
  ending_within_ms?: number
  favorites_only?: boolean
  sort?: TradeSort
  page?: number
  per_page?: number
}

export interface ShopItemsParams extends QueryParams {
  search?: string
  category?: string
  categories?: string
  rarity?: string
  collection?: string
  wear?: string
  edition?: string
  only_promo?: boolean
  only_sale?: boolean
  in_stock?: boolean
  min_price_cents?: number
  max_price_cents?: number
  min_discount_bps?: number
  sort?: ShopSort
  page?: number
  per_page?: number
}

export const exchangeApi = {
  partners: () => api.get<ExchangePartnersResponse>('/exchange/partners'),
  partner: (id: string) =>
    api.get<PartnerDetailResponse>(`/exchange/partners/${encodeURIComponent(id)}`),
  tradeItems: (params: TradeItemsParams = {}) =>
    api.get<TradeItemsResponse>('/exchange/trade/items', params),
  suggest: (body: TradeSuggestRequest) =>
    api.post<TradeSuggestResponse>('/exchange/trade/suggest', body),
  selectBudget: (body: TradeSelectBudgetRequest) =>
    api.post<TradeSelectBudgetResponse>('/exchange/trade/select-budget', body),
  favorites: () => api.get<TradeFavoritesResponse>('/exchange/trade/favorites'),
  toggleFavorite: (sku: string, favorite?: boolean) =>
    api.post<TradeFavoritesResponse>('/exchange/trade/favorites', {
      sku,
      favorite: favorite ?? null,
    }),
  preview: (body: ExchangeOfferRequest) =>
    api.post<ExchangePreview>('/exchange/preview', body),
  createOffer: (body: ExchangeOfferRequest) =>
    api.post<ExchangeOffer>('/exchange/offers', body),
  offers: (filter: 'all' | 'incoming' | 'outgoing' | 'open' = 'all') =>
    api.get<ExchangeOffersResponse>('/exchange/offers', { filter }),
  offer: (id: string) =>
    api.get<ExchangeOffer>(`/exchange/offers/${encodeURIComponent(id)}`),
  acceptOffer: (id: string) =>
    api.post<ExchangeOffer>(`/exchange/offers/${encodeURIComponent(id)}/accept`, {}),
  declineOffer: (id: string, reason?: string) =>
    api.post<ExchangeOffer>(
      `/exchange/offers/${encodeURIComponent(id)}/decline`,
      { reason: reason ?? null },
    ),
  counterOffer: (id: string, body: ExchangeOfferRequest) =>
    api.post<ExchangeOffer>(
      `/exchange/offers/${encodeURIComponent(id)}/counter`,
      body,
    ),
  cancelOffer: (id: string) =>
    api.post<ExchangeOffer>(`/exchange/offers/${encodeURIComponent(id)}/cancel`, {}),
  shopItems: (params: ShopItemsParams = {}) =>
    request<ShopCatalogResponse>('/exchange/shop/items', {
      method: 'GET',
      query: params,
      // Server sends ETag + no-cache; let the browser revalidate with If-None-Match.
      cache: 'no-cache',
    }),
  shopPreview: (body: ShopTradeRequest) =>
    request<ShopTradePreview>('/exchange/shop/preview', {
      method: 'POST',
      body,
    }),
  shopExecute: (body: ShopTradeRequest, idempotencyKey: string) =>
    request<ShopTradeResult>('/exchange/shop/execute', {
      method: 'POST',
      body,
      headers: { 'X-Idempotency-Key': idempotencyKey },
    }),
}
