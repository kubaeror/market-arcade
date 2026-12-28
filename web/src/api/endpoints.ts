/** Typed endpoint functions matching docs/API.md. */

import { api, request, type QueryParams } from './client'
import {
  normalizeAgentDirectoryQuery,
  normalizeNotificationsQuery,
  normalizePortfolioHistoryQuery,
  normalizeTapeQuery,
  type AgentDirectoryQueryParams,
  type LeaderboardQueryParams,
  type NormalizedAgentDirectoryQuery,
} from '../lib/cursorPagination'
import type {
  ProfilePreferencesPatch,
  ProfilePreferencesResponse,
} from '../lib/bulkPresets'
import type {
  ActorDirectoryResponse,
  AgentDirectoryResponse,
  AgentPublicProfileResponse,
  LegacyHallResponse,
  NarrativesResponse,
  ApplyRulesResponse,
  ArmoryChallengesResponse,
  ArmoryHistoryView,
  ArmoryOffersResponse,
  ArmoryRedeemResult,
  ArmoryStatusView,
  BoomsOverviewResponse,
  BundlePreview,
  BuyPassResult,
  ContactDetail,
  CreateAuctionRequest,
  CreateBundleRequest,
  ExchangeOffer,
  ExchangeOfferRequest,
  ExchangeOffersResponse,
  ExchangePartnersResponse,
  ExchangePreview,
  JournalView,
  LotView,
  LotsResponse,
  MyLotsResponse,
  PartnerDetailResponse,
  PathView,
  PathsResponse,
  PortfolioHistoryResponse,
  QuietCounterpartiesResponse,
  QuietDeal,
  QuietDealRequest,
  QuietDealsResponse,
  QuietExposureView,
  QuietHistoryResponse,
  QuietIndicationRequest,
  QuietIndicationsResponse,
  QuietQuotePreview,
  QuietRequest,
  QuestChooseOutcome,
  QuestClaimOutcome,
  QuestView,
  QuestsResponse,
  TrackQuestResult,
  TradeFavoritesResponse,
  TradeItemsResponse,
  TradeSelectBudgetRequest,
  TradeSelectBudgetResponse,
  TradeSort,
  TradeSuggestRequest,
  TradeSuggestResponse,
  ShopCatalogResponse,
  ShopSort,
  ShopTradePreview,
  ShopTradeRequest,
  ShopTradeResult,
  WantedAd,
  WantedAdRequest,
  WantedAdsResponse,
  WantedFulfillRequest,
  WantedFulfillResult,
  WantedMatchesResponse,

  AutoBuyRuleRequest,
  AutoBuyRuleUpdate,
  AutoBuyRulesResponse,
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
  CampaignsResponse,
  DealsResponse,
  MarketDataStatusResponse,
  MarketFacetsResponse,
  MarketMoversResponse,
  MarketOrderProfile,
  MarketRfqAcceptResponse,
  MarketRfqQuoteResponse,
  MarketRfqRequestResponse,
  MarketRfqViewResponse,
  MarketSorPreviewResponse,
  RfqQuoteInput,
  RfqRequestInput,
  SorRequest,
  NotificationReadResponse,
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
  HallOfFameResponse,
  HeartbeatResponse,
  InventoryResponse,
  LadderPreviewResponse,
  LadderRequest,
  LeaveSessionResponse,
  LockerDeleteResponse,
  LockerMutationResponse,
  MarketItemDetail,
  MarketItemsResponse,
  CatalogLookupResponse,
  CollectionDetailResponse,
  CollectionsResponse,
  MeResponse,
  NotificationsResponse,
  MoveInventoryResponse,
  MoveInventoryRequest,
  MyOrdersResponse,
  OfflineReportResponse,
  OrderBookResponse,
  OrderPreviewResponse,
  OrderRequest,
  PedigreeViewResponse,
  PlaceLadderResponse,
  PriceAlertResponse,
  PublicProfileResponse,
  PlaceOrderResponse,
  ProfilesResponse,
  RedeemCodeResponse,
  RulesResponse,
  SelectSessionResponse,
  SpeedResponse,
  StickerCraftPreviewResponse,
  StickerCraftRequest,
  StickerCraftResultResponse,
  StickerScrapeRequest,
  StickerScrapeResultResponse,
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
  wear?: string
  edition?: string
  float_min_micro?: number
  float_max_micro?: number
}

export const worldApi = {
  bootstrap: () => api.get<BootstrapResponse>('/bootstrap'),
  status: () => api.get<WorldStatusResponse>('/world/status'),
  actors: () => api.get<ActorDirectoryResponse>('/actors'),
  profiles: () => api.get<ProfilesResponse>('/profiles'),
  createProfile: (body: CreateProfileRequest) => api.post<CreateProfileResponse>('/profiles', body),
  selectSession: (profileId: string, replace = false) =>
    api.post<SelectSessionResponse>('/session/select', { profile_id: profileId, replace }),
  leaveSession: () => api.post<LeaveSessionResponse>('/session/leave', {}),
  heartbeat: () => api.post<HeartbeatResponse>('/session/heartbeat', {}),
  setSpeed: (speed: number) => api.post<SpeedResponse>('/world/speed', { speed }),
  me: () => api.get<MeResponse>('/me'),
  preferences: () => api.get<ProfilePreferencesResponse>('/me/preferences'),
  updatePreferences: (body: ProfilePreferencesPatch, idempotencyKey: string) =>
    request<ProfilePreferencesResponse>('/me/preferences', {
      method: 'PATCH',
      body,
      headers: { 'X-Idempotency-Key': idempotencyKey },
    }),
  redeemCode: (code: string) => api.post<RedeemCodeResponse>('/codes/redeem', { code }),
  offlineReport: () => api.get<OfflineReportResponse>('/offline-report'),
  ackOfflineReport: () => api.post<OfflineReportResponse>('/offline-report/ack', {}),
  calendar: () => api.get<CalendarResponse>('/calendar'),
  notifications: (params: {
    limit?: number
    query?: string
    cursor?: string | null
    unread?: boolean
    kind?: string
  } = {}) => {
    const safe = normalizeNotificationsQuery(params)
    return api.get<NotificationsResponse>(
      '/me/notifications',
      safe as unknown as QueryParams,
    )
  },
  markNotificationsRead: (body: { ids?: number[]; all?: boolean }) =>
    api.post<NotificationReadResponse>('/me/notifications/read', body),
  markNotificationRead: (id: number) =>
    api.post<NotificationReadResponse>(`/me/notifications/${id}/read`, {}),
  publicProfile: (id: string) =>
    api.get<PublicProfileResponse>(`/profiles/${encodeURIComponent(id)}/public`),
}

export type MarketItemsQuery = MarketItemsParams & QueryParams

export type AgentDirectoryParams = AgentDirectoryQueryParams
export type LeaderboardParams = LeaderboardQueryParams

export const agentsApi = {
  directory: (params: AgentDirectoryParams = {}) => {
    const safe: NormalizedAgentDirectoryQuery = normalizeAgentDirectoryQuery(params)
    return api.get<AgentDirectoryResponse>('/agents', safe as unknown as QueryParams)
  },
  profile: (id: string) =>
    api.get<AgentPublicProfileResponse>(`/agents/${encodeURIComponent(id)}`),
  narratives: () => api.get<NarrativesResponse>('/narratives'),
  legacyHall: () => api.get<LegacyHallResponse>('/legacy-hall'),
  eventMarkets: () => api.get<import('./types').MarketEventsResponse>('/event-markets'),
}

export interface VaultIntakeQuery extends QueryParams {
  page?: number
  per_page?: number
  category?: string
  skus?: string
}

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

export const collectionsApi = {
  list: () => api.get<CollectionsResponse>('/collections'),
  detail: (id: string) =>
    api.get<CollectionDetailResponse>(`/collections/${encodeURIComponent(id)}`),
}

export const hallOfFameApi = {
  get: () => api.get<HallOfFameResponse>('/hall-of-fame'),
}

export const marketDataApi = {
  status: () => api.get<MarketDataStatusResponse>('/market-data/status'),
}

export const portfolioApi = {
  history: (limit = 90, cursor?: string) => {
    const safe = normalizePortfolioHistoryQuery({ limit, cursor })
    return api.get<PortfolioHistoryResponse>(
      '/portfolio/history',
      safe as unknown as QueryParams,
    )
  },
  watchlist: () => api.get<WatchlistResponse>('/watchlist'),
  toggleWatchlist: (sku: string, watched?: boolean) =>
    api.post<WatchlistResponse>('/watchlist', { sku, watched }),
  priceAlerts: () => api.get<PriceAlertResponse>('/watchlist/alerts'),
  setPriceAlert: (sku: string, aboveCents: number | null, belowCents: number | null) =>
    api.post<PriceAlertResponse>('/watchlist/alerts', {
      sku,
      above_cents: aboveCents,
      below_cents: belowCents,
    }),
  removePriceAlert: (sku: string) =>
    api.del<PriceAlertResponse>(`/watchlist/alerts/${encodeURIComponent(sku)}`),
  inventory: (params: InventoryParams = {}) =>
    api.get<InventoryResponse>('/inventory', params),
}

export const contactsApi = {
  list: (params: { unlocked?: boolean; path?: string; service?: string } = {}) =>
    api.get<ContactsResponse>('/contacts', params),
  detail: (id: string) =>
    api.get<ContactDetail>(`/contacts/${encodeURIComponent(id)}`),
  markMessageRead: (id: string, messageId: number) =>
    api.post<{ revision: number; world_time_ms: number; contact_id: string; message_id: number; marked: boolean }>(
      `/contacts/${encodeURIComponent(id)}/messages/${messageId}/read`,
      {},
    ),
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
  stickerScrape: (instanceId: string, body: StickerScrapeRequest) =>
    api.post<StickerScrapeResultResponse>(
      `/items/${encodeURIComponent(instanceId)}/stickers/scrape`,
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

export const boomsApi = {
  overview: (limit = 12) => api.get<BoomsOverviewResponse>('/booms', { limit }),
}

export const wantedApi = {
  list: (
    params: {
      status?: string
      sku?: string
      base_id?: string
      poster?: string
      for_you?: boolean
      mine?: boolean
    } = {},
  ) => api.get<WantedAdsResponse>('/wanted', params),
  my: (params: { status?: string } = {}) => api.get<WantedAdsResponse>('/wanted/my', params),
  detail: (id: string) =>
    api.get<{ ad: WantedAdsResponse['items'][number]; revision: number; world_time_ms: number }>(
      `/wanted/${encodeURIComponent(id)}`,
    ),
  matches: (id: string) =>
    api.get<WantedMatchesResponse>(`/wanted/${encodeURIComponent(id)}/matches`),
  create: (body: WantedAdRequest) =>
    api.post<WantedAd>('/wanted', body),
  fulfill: (id: string, body: WantedFulfillRequest) =>
    api.post<WantedFulfillResult>(
      `/wanted/${encodeURIComponent(id)}/fulfill`,
      body,
    ),
  cancel: (id: string) =>
    api.post<WantedAd>(`/wanted/${encodeURIComponent(id)}/cancel`, {}),
}

export const quietApi = {
  indications: () => api.get<QuietIndicationsResponse>('/quiet/indications'),
  counterparties: () => api.get<QuietCounterpartiesResponse>('/quiet/counterparties'),
  exposure: () => api.get<QuietExposureView>('/quiet/exposure'),
  history: () => api.get<QuietHistoryResponse>('/quiet/history'),
  deals: (status?: string) =>
    api.get<QuietDealsResponse>('/quiet/deals', status ? { status } : {}),
  deal: (id: string) =>
    api.get<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}`),
  quote: (body: QuietRequest) =>
    api.post<QuietQuotePreview>('/quiet/quote', body),
  execute: (body: QuietRequest) =>
    api.post<QuietDeal>('/quiet/execute', body),
  offer: (body: QuietDealRequest) =>
    api.post<QuietDeal>('/quiet/offers', body),
  acceptDeal: (id: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/accept`, {}),
  declineDeal: (id: string, reason?: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/decline`, {
      reason: reason ?? null,
    }),
  cancelDeal: (id: string) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/cancel`, {}),
  counterDeal: (id: string, body: QuietDealRequest) =>
    api.post<QuietDeal>(`/quiet/deals/${encodeURIComponent(id)}/counter`, body),
  indicationQuote: (body: QuietIndicationRequest) =>
    api.post<QuietQuotePreview>('/quiet/quote', body),
  indicationExecute: (body: QuietIndicationRequest) =>
    api.post<QuietDeal>('/quiet/execute', body),
}

export const lotsApi = {
  list: (
    params: {
      kind?: string
      status?: string
      owner?: string
      watching?: boolean
      search?: string
    } = {},
  ) => api.get<LotsResponse>('/lots', params),
  detail: (id: string) =>
    api.get<LotView>(`/lots/${encodeURIComponent(id)}`),
  previewBundle: (body: Partial<CreateBundleRequest> & Pick<CreateBundleRequest, 'instances' | 'stacks'>) =>
    api.post<BundlePreview>('/lots/preview', body),
  createBundle: (body: CreateBundleRequest) =>
    api.post<LotView>('/lots/bundles', body),
  createAuction: (body: CreateAuctionRequest) =>
    api.post<LotView>('/lots/auctions', body),
  placeBid: (id: string, amountCents: number) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/bids`, {
      amount_cents: amountCents,
    }),
  buyNow: (id: string) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/buy-now`, {}),
  cancel: (id: string) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/cancel`, {}),
  watch: (id: string, watching: boolean) =>
    api.post<LotView>(`/lots/${encodeURIComponent(id)}/watch`, { watching }),
  my: () => api.get<MyLotsResponse>('/lots/my'),
}

export const questsApi = {
  list: (
    params: {
      group?: string
      status?: string
      giver?: string
      path?: string
      chapter?: number
      tracked?: boolean
    } = {},
  ) => api.get<QuestsResponse>('/quests', params),
  detail: (id: string) =>
    api.get<QuestView>(`/quests/${encodeURIComponent(id)}`),
  accept: (id: string) =>
    api.post<QuestView>(`/quests/${encodeURIComponent(id)}/accept`, {}),
  claim: (id: string) =>
    api.post<QuestClaimOutcome>(`/quests/${encodeURIComponent(id)}/claim`, {}),
  choose: (id: string, choice: string) =>
    api.post<QuestChooseOutcome>(`/quests/${encodeURIComponent(id)}/choose`, {
      choice,
    }),
  decline: (id: string) =>
    api.post<QuestView>(`/quests/${encodeURIComponent(id)}/decline`, {}),
  track: (id: string, tracked: boolean) =>
    api.post<TrackQuestResult>(`/quests/${encodeURIComponent(id)}/track`, {
      tracked,
    }),
  paths: () => api.get<PathsResponse>('/paths'),
  declarePath: (path: string) =>
    api.post<PathView>('/paths/declare', { path }),
  journal: () => api.get<JournalView>('/journal'),
}

export const armoryApi = {
  status: () => api.get<ArmoryStatusView>('/armory'),
  offers: () => api.get<ArmoryOffersResponse>('/armory/offers'),
  challenges: () => api.get<ArmoryChallengesResponse>('/armory/challenges'),
  history: () => api.get<ArmoryHistoryView>('/armory/history'),
  buyPass: () => api.post<BuyPassResult>('/armory/passes', {}),
  redeem: (offerId: string) =>
    api.post<ArmoryRedeemResult>(
      `/armory/offers/${encodeURIComponent(offerId)}/redeem`,
      {},
    ),
}

export const autoBuyApi = {
  list: () => api.get<AutoBuyRulesResponse>('/me/auto-buy-rules'),
  create: (body: AutoBuyRuleRequest) =>
    api.post<AutoBuyRulesResponse>('/me/auto-buy-rules', body),
  update: (id: string, body: AutoBuyRuleUpdate) =>
    api.patch<AutoBuyRulesResponse>(`/me/auto-buy-rules/${encodeURIComponent(id)}`, body),
  toggle: (id: string, enabled?: boolean) =>
    api.post<AutoBuyRulesResponse>(
      `/me/auto-buy-rules/${encodeURIComponent(id)}/toggle`,
      enabled === undefined ? {} : { enabled },
    ),
  remove: (id: string) =>
    api.del<AutoBuyRulesResponse>(`/me/auto-buy-rules/${encodeURIComponent(id)}`),
}
