/** Vault shop, checkout, buyback, intake and promos endpoints. */

import { api, type QueryParams } from '../client'
import type {
  BuybackPreviewResponse,
  BuybackRequest,
  BuybackResultResponse,
  CampaignsResponse,
  CheckoutPreviewResponse,
  CheckoutRequest,
  CheckoutResultResponse,
  DealsResponse,
  VaultIntakeResponse,
  VaultItemDetail,
  VaultItemsResponse,
  VaultPromosResponse,
} from '../types'

export interface VaultItemsParams extends QueryParams {
  search?: string
  category?: string
  categories?: string
  rarity?: string
  collection?: string
  wear?: string
  edition?: string
  min_price_cents?: number
  max_price_cents?: number
  min_discount_bps?: number
  only_sale?: boolean
  below_steam?: boolean
  only_promo?: boolean
  in_stock?: boolean
  intake_state?: string
  sort?: string
  page?: number
  per_page?: number
  cursor?: string
}

export interface VaultIntakeQuery extends QueryParams {
  page?: number
  per_page?: number
  category?: string
  skus?: string
}

export const vaultApi = {
  items: (params: VaultItemsParams = {}) =>
    api.get<VaultItemsResponse>('/vault/items', params),
  detail: (sku: string) =>
    api.get<VaultItemDetail>(`/vault/items/${encodeURIComponent(sku)}`),
  checkoutPreview: (body: CheckoutRequest) =>
    api.post<CheckoutPreviewResponse>('/vault/checkout/preview', body),
  revalidateCart: (body: CheckoutRequest) =>
    api.post<CheckoutPreviewResponse>('/vault/cart/revalidate', body),
  checkout: (body: CheckoutRequest) =>
    api.post<CheckoutResultResponse>('/vault/checkout', body),
  buybackPreview: (body: BuybackRequest) =>
    api.post<BuybackPreviewResponse>('/vault/buyback/preview', body),
  buyback: (body: BuybackRequest) =>
    api.post<BuybackResultResponse>('/vault/buyback', body),
  intake: (params: VaultIntakeQuery = {}) =>
    api.get<VaultIntakeResponse>('/vault/intake', params),
  promos: (includeHistory = false) =>
    api.get<VaultPromosResponse>('/vault/promos', includeHistory ? { include_history: true } : {}),
  campaigns: (includeEnded = false) =>
    api.get<CampaignsResponse>('/vault/campaigns', includeEnded ? { include_ended: true } : {}),
  deals: (limit = 8) => api.get<DealsResponse>('/vault/deals', { limit }),
}
