/**
 * Central safe storage module: namespaced localStorage/sessionStorage wrappers
 * and the single source of truth for every persisted browser key.
 *
 * Keys and serialization are intentionally stable — changing them would drop
 * existing user state (baskets, carts, saved views/screens/filters, read
 * fallbacks, onboarding flags, pending paths and tab-scoped operator keys).
 */

export type StorageKind = 'local' | 'session'

export type OfflineReportFlag = 'pending' | 'ready'

export const STORAGE_KEYS = {
  basket: (profileId: string) => `vault_basket_${profileId}`,
  vaultCart: (profileId: string) => `vault730_cart_${profileId}`,
  marketSavedViews: 'vault_market_saved_views',
  screenerScreens: (profileId: string) => `vault_screener_screens_${profileId}`,
  screenerAlerts: (profileId: string) => `vault_screener_alerts_${profileId}`,
  tradeSavedFilters: (profileId: string) => `vault_trade_saved_filters_${profileId}`,
  tradeRecentSearches: (profileId: string) => `vault_trade_recent_searches_${profileId}`,
  notificationRead: (profileId: string) => `vault_notif_read_${profileId}`,
  onboardingDone: (profileId: string) => `vault_onboarding_done_${profileId}`,
  offlineReportPending: (profileId: string) => `vault_report_pending_${profileId}`,
  pendingPath: 'vault_pending_path',
  operatorKey: 'vault_operator_key',
  questTrackerOpen: 'vault_quest_tracker_open',
} as const

function storageFor(storage: StorageKind): Storage {
  return storage === 'local' ? window.localStorage : window.sessionStorage
}

export function readJson<T>(key: string, fallback: T, storage: StorageKind = 'local'): T {
  try {
    const raw = storageFor(storage).getItem(key)
    if (!raw) {
      return fallback
    }
    return JSON.parse(raw) as T
  } catch {
    return fallback
  }
}

export function writeJson(key: string, value: unknown, storage: StorageKind = 'local'): void {
  try {
    storageFor(storage).setItem(key, JSON.stringify(value))
  } catch {
    // Storage can be unavailable (private mode, quota). UI degrades gracefully.
  }
}

export function readString(key: string, storage: StorageKind = 'local'): string | null {
  try {
    return storageFor(storage).getItem(key)
  } catch {
    return null
  }
}

export function writeString(key: string, value: string, storage: StorageKind = 'local'): void {
  try {
    storageFor(storage).setItem(key, value)
  } catch {
    // Ignore.
  }
}

export function removeString(key: string, storage: StorageKind = 'local'): void {
  try {
    storageFor(storage).removeItem(key)
  } catch {
    // Ignore.
  }
}

/* -------------------------------------------------------------------------- */
/* Profile-scoped Market basket                                               */
/* -------------------------------------------------------------------------- */

export function readBasket<T>(profileId: string, fallback: T[] = []): T[] {
  return readJson<T[]>(STORAGE_KEYS.basket(profileId), fallback)
}

export function writeBasket(profileId: string, items: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.basket(profileId), items)
}

/* -------------------------------------------------------------------------- */
/* Profile-scoped VAULT730 cart                                               */
/* -------------------------------------------------------------------------- */

export function readVaultCartRaw(profileId: string): unknown[] {
  return readJson<unknown[]>(STORAGE_KEYS.vaultCart(profileId), [])
}

export function writeVaultCart(profileId: string, lines: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.vaultCart(profileId), lines)
}

/* -------------------------------------------------------------------------- */
/* Saved views, screens, trade filters and recent searches                    */
/* -------------------------------------------------------------------------- */

export function readMarketSavedViews<T>(fallback: T[] = []): T[] {
  return readJson<T[]>(STORAGE_KEYS.marketSavedViews, fallback)
}

export function writeMarketSavedViews(views: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.marketSavedViews, views)
}

export function readScreenerScreens<T>(profileId: string, fallback: T[] = []): T[] {
  return readJson<T[]>(STORAGE_KEYS.screenerScreens(profileId), fallback)
}

export function writeScreenerScreens(profileId: string, screens: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.screenerScreens(profileId), screens)
}

export function readScreenerAlerts<T>(profileId: string, fallback: T): T {
  return readJson<T>(STORAGE_KEYS.screenerAlerts(profileId), fallback)
}

export function writeScreenerAlerts(profileId: string, state: unknown): void {
  writeJson(STORAGE_KEYS.screenerAlerts(profileId), state)
}

export function readStoredTradeSavedFilters<T>(profileId: string, fallback: T[] = []): T[] {
  return readJson<T[]>(STORAGE_KEYS.tradeSavedFilters(profileId), fallback)
}

export function writeStoredTradeSavedFilters(profileId: string, items: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.tradeSavedFilters(profileId), items)
}

export function readStoredRecentTradeSearches<T = string>(
  profileId: string,
  fallback: T[] = [],
): T[] {
  return readJson<T[]>(STORAGE_KEYS.tradeRecentSearches(profileId), fallback)
}

export function writeStoredRecentTradeSearches(profileId: string, searches: readonly unknown[]): void {
  writeJson(STORAGE_KEYS.tradeRecentSearches(profileId), searches)
}

/* -------------------------------------------------------------------------- */
/* Notification read fallback, onboarding and offline report flags            */
/* -------------------------------------------------------------------------- */

export function readNotificationReadIds(profileId: string): number[] {
  return readJson<number[]>(STORAGE_KEYS.notificationRead(profileId), [])
}

export function writeNotificationReadIds(profileId: string, ids: readonly number[]): void {
  writeJson(STORAGE_KEYS.notificationRead(profileId), ids)
}

export function readOnboardingDone(profileId: string): boolean {
  return readString(STORAGE_KEYS.onboardingDone(profileId), 'local') === '1'
}

export function markOnboardingDone(profileId: string): void {
  writeString(STORAGE_KEYS.onboardingDone(profileId), '1', 'local')
}

export function readOfflineReportPending(profileId: string): string | null {
  return readString(STORAGE_KEYS.offlineReportPending(profileId), 'session')
}

export function setOfflineReportPending(profileId: string, flag: OfflineReportFlag): void {
  writeString(STORAGE_KEYS.offlineReportPending(profileId), flag, 'session')
}

export function clearOfflineReportPending(profileId: string): void {
  removeString(STORAGE_KEYS.offlineReportPending(profileId), 'session')
}

/* -------------------------------------------------------------------------- */
/* Session-scoped pending path and operator key                               */
/* -------------------------------------------------------------------------- */

export function readPendingPath(): string | null {
  return readString(STORAGE_KEYS.pendingPath, 'session')
}

export function writePendingPath(path: string): void {
  writeString(STORAGE_KEYS.pendingPath, path, 'session')
}

export function clearPendingPath(): void {
  removeString(STORAGE_KEYS.pendingPath, 'session')
}

export function readOperatorKey(): string | null {
  return readString(STORAGE_KEYS.operatorKey, 'session')
}

export function writeOperatorKey(key: string): void {
  writeString(STORAGE_KEYS.operatorKey, key, 'session')
}

export function clearOperatorKey(): void {
  removeString(STORAGE_KEYS.operatorKey, 'session')
}

/* -------------------------------------------------------------------------- */
/* Local UI preference (quest tracker)                                        */
/* -------------------------------------------------------------------------- */

export function readQuestTrackerOpen(): boolean {
  return readString(STORAGE_KEYS.questTrackerOpen, 'local') !== '0'
}

export function writeQuestTrackerOpen(open: boolean): void {
  writeString(STORAGE_KEYS.questTrackerOpen, open ? '1' : '0', 'local')
}
