/** Typed endpoint functions matching docs/API.md. */

import { api, type QueryParams } from './client'
import type {
  ApplyRulesResponse,
  AutoFileRule,
  AutoFileRuleInput,
  AutoFileRuleUpdate,
  BasketExecuteResponse,
  BasketPreviewResponse,
  BasketRequest,
  BootstrapResponse,
  BuybackPreviewResponse,
  BuybackRequest,
  BuybackResultResponse,
  CalendarResponse,
  CancelLadderResponse,
  CancelOrderResponse,
  CandleInterval,
  CandlesResponse,
  CertificationPreviewResponse,
  CertificationResultResponse,
  CheckoutPreviewResponse,
  CheckoutRequest,
  CheckoutResultResponse,
  ContactsResponse,
  ContainerOpenRequest,
  ContainerOpenResultResponse,
  ContainerPreviewResponse,
  CreateProfileRequest,
  CreateProfileResponse,
  HeartbeatResponse,
  InventoryResponse,
  LadderPreviewResponse,
  LadderRequest,
  LeaveSessionResponse,
  LockerDeleteResponse,
  LockerMutationResponse,
  MarketItemDetail,
  MarketItemsResponse,
  MeResponse,
  MoveInventoryResponse,
  MoveInventoryRequest,
  MyOrdersResponse,
  OfflineReportResponse,
  OrderBookResponse,
  OrderPreviewResponse,
  OrderRequest,
  PedigreeViewResponse,
  PlaceLadderResponse,
  PlaceOrderResponse,
  ProfilesResponse,
  RedeemCodeResponse,
  RulesResponse,
  SelectSessionResponse,
  SpeedResponse,
  StickerCraftPreviewResponse,
  StickerCraftRequest,
  StickerCraftResultResponse,
  TapeResponse,
  TradeUpPreviewResponse,
  TradeUpRequest,
  TradeUpResultResponse,
  VaultIntakeResponse,
  VaultItemDetail,
  VaultItemsResponse,
  VaultPromosResponse,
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

export interface VaultItemsParams extends QueryParams {
  search?: string
  category?: string
  rarity?: string
  collection?: string
  wear?: string
  edition?: string
  min_price_cents?: number
  max_price_cents?: number
  min_discount_bps?: number
  only_sale?: boolean
  in_stock?: boolean
  intake_state?: string
  sort?: string
  page?: number
  per_page?: number
}

export interface InventoryParams extends QueryParams {
  group_by?: string
  sort?: string
  sort_dir?: string
  category?: string
  rarity?: string
  collection?: string
  locker_id?: string
  status?: string
  source?: string
  kind?: string
  search?: string
  min_value_cents?: number
  max_value_cents?: number
  has_stickers?: boolean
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
  inventory: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory', params),
}

export const contactsApi = {
  list: () => api.get<ContactsResponse>('/contacts'),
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
  intake: () => api.get<VaultIntakeResponse>('/vault/intake'),
  promos: (includeHistory = false) =>
    api.get<VaultPromosResponse>('/vault/promos', includeHistory ? { include_history: true } : {}),
}

export const inventoryApi = {
  list: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory', params),
  groups: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory/groups', params),
  createLocker: (body: { name: string; icon: string; color: string }) =>
    api.post<LockerMutationResponse>('/inventory/lockers', body),
  updateLocker: (id: string, body: { name?: string; icon?: string; color?: string }) =>
    api.patch<LockerMutationResponse>(`/inventory/lockers/${encodeURIComponent(id)}`, body),
  deleteLocker: (id: string) =>
    api.del<LockerDeleteResponse>(`/inventory/lockers/${encodeURIComponent(id)}`),
  move: (body: MoveInventoryRequest) =>
    api.post<MoveInventoryResponse>('/inventory/move', body),
  rules: () => api.get<RulesResponse>('/inventory/rules'),
  createRule: (body: AutoFileRuleInput) =>
    api.post<RulesResponse>('/inventory/rules', body),
  updateRule: (id: string, body: AutoFileRuleUpdate) =>
    api.put<RulesResponse>(`/inventory/rules/${encodeURIComponent(id)}`, body),
  deleteRule: (id: string) =>
    api.del<RulesResponse>(`/inventory/rules/${encodeURIComponent(id)}`),
  reorderRules: (ruleIds: string[]) =>
    api.post<RulesResponse>('/inventory/rules/reorder', { rule_ids: ruleIds }),
  applyRules: (dryRun: boolean) =>
    api.post<ApplyRulesResponse>('/inventory/rules/apply', { dry_run: dryRun }),
}

export const containersApi = {
  preview: (body: ContainerOpenRequest) =>
    api.post<ContainerPreviewResponse>('/containers/preview', body),
  open: (body: ContainerOpenRequest) =>
    api.post<ContainerOpenResultResponse>('/containers/open', body),
}

export const tradeupsApi = {
  preview: (body: TradeUpRequest) =>
    api.post<TradeUpPreviewResponse>('/tradeups/preview', body),
  execute: (body: TradeUpRequest) =>
    api.post<TradeUpResultResponse>('/tradeups/execute', body),
}

export const itemSystemsApi = {
  stickerPreview: (instanceId: string, body: StickerCraftRequest) =>
    api.post<StickerCraftPreviewResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/preview`,
      body,
    ),
  stickerApply: (instanceId: string, body: StickerCraftRequest) =>
    api.post<StickerCraftResultResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/apply`,
      body,
    ),
  pedigree: (instanceId: string) =>
    api.get<PedigreeViewResponse>(`/items/${encodeURIComponent(instanceId)}/pedigree`),
  certifyPreview: (instanceId: string) =>
    api.post<CertificationPreviewResponse>('/certify/preview', { instance_id: instanceId }),
  certifyExecute: (instanceId: string) =>
    api.post<CertificationResultResponse>('/certify/execute', { instance_id: instanceId }),
}

export type { AutoFileRule }
