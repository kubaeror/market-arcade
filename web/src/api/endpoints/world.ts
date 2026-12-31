/** World, session, profile, contacts and portfolio endpoints. */

import { api, request, type QueryParams } from '../client'
import {
  normalizeNotificationsQuery,
  normalizePortfolioHistoryQuery,
} from '../../lib/cursorPagination'
import type {
  ProfilePreferencesPatch,
  ProfilePreferencesResponse,
} from '../../lib/bulkPresets'
import type {
  ActorDirectoryResponse,
  BootstrapResponse,
  CalendarResponse,
  CollectionDetailResponse,
  CollectionsResponse,
  ContactDetail,
  ContactsResponse,
  CreateProfileRequest,
  CreateProfileResponse,
  HallOfFameResponse,
  HeartbeatResponse,
  InventoryResponse,
  LeaveSessionResponse,
  MarketDataStatusResponse,
  MeResponse,
  NotificationReadResponse,
  NotificationsResponse,
  OfflineReportResponse,
  PortfolioHistoryResponse,
  PriceAlertResponse,
  ProfilesResponse,
  PublicProfileResponse,
  RedeemCodeResponse,
  SelectSessionResponse,
  SpeedResponse,
  WatchlistResponse,
  WorldStatusResponse,
} from '../types'
import type { InventoryParams } from './inventory'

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
