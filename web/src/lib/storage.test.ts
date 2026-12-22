import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  STORAGE_KEYS,
  clearOfflineReportPending,
  clearOperatorKey,
  clearPendingPath,
  markOnboardingDone,
  readBasket,
  readJson,
  readMarketSavedViews,
  readNotificationReadIds,
  readOfflineReportPending,
  readOnboardingDone,
  readOperatorKey,
  readPendingPath,
  readQuestTrackerOpen,
  readScreenerAlerts,
  readScreenerScreens,
  readStoredRecentTradeSearches,
  readStoredTradeSavedFilters,
  readString,
  readVaultCartRaw,
  removeString,
  setOfflineReportPending,
  writeBasket,
  writeJson,
  writeMarketSavedViews,
  writeNotificationReadIds,
  writeOperatorKey,
  writePendingPath,
  writeQuestTrackerOpen,
  writeScreenerAlerts,
  writeScreenerScreens,
  writeStoredRecentTradeSearches,
  writeStoredTradeSavedFilters,
  writeString,
  writeVaultCart,
} from './storage'

afterEach(() => {
  window.localStorage.clear()
  window.sessionStorage.clear()
  vi.restoreAllMocks()
})

describe('storage keys', () => {
  it('preserves every persisted key name and profile scoping', () => {
    expect(STORAGE_KEYS.basket('p_1')).toBe('vault_basket_p_1')
    expect(STORAGE_KEYS.vaultCart('p_1')).toBe('vault730_cart_p_1')
    expect(STORAGE_KEYS.marketSavedViews).toBe('vault_market_saved_views')
    expect(STORAGE_KEYS.screenerScreens('p_1')).toBe('vault_screener_screens_p_1')
    expect(STORAGE_KEYS.screenerAlerts('p_1')).toBe('vault_screener_alerts_p_1')
    expect(STORAGE_KEYS.tradeSavedFilters('p_1')).toBe('vault_trade_saved_filters_p_1')
    expect(STORAGE_KEYS.tradeRecentSearches('p_1')).toBe('vault_trade_recent_searches_p_1')
    expect(STORAGE_KEYS.notificationRead('p_1')).toBe('vault_notif_read_p_1')
    expect(STORAGE_KEYS.onboardingDone('p_1')).toBe('vault_onboarding_done_p_1')
    expect(STORAGE_KEYS.offlineReportPending('p_1')).toBe('vault_report_pending_p_1')
    expect(STORAGE_KEYS.pendingPath).toBe('vault_pending_path')
    expect(STORAGE_KEYS.operatorKey).toBe('vault_operator_key')
    expect(STORAGE_KEYS.questTrackerOpen).toBe('vault_quest_tracker_open')
  })
})

describe('low-level safe wrappers', () => {
  it('round-trips JSON and strings and falls back on malformed data', () => {
    writeJson('k_json', { a: 1 })
    expect(readJson('k_json', null)).toEqual({ a: 1 })
    window.localStorage.setItem('k_bad', '{not json')
    expect(readJson('k_bad', { fallback: true })).toEqual({ fallback: true })
    expect(readString('missing')).toBeNull()

    writeString('k_str', 'value', 'session')
    expect(readString('k_str', 'session')).toBe('value')
    removeString('k_str', 'session')
    expect(readString('k_str', 'session')).toBeNull()
  })

  it('never throws when storage access fails', () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('blocked')
    })
    vi.spyOn(Storage.prototype, 'removeItem').mockImplementation(() => {
      throw new Error('blocked')
    })

    expect(readJson('any', [])).toEqual([])
    expect(readString('any')).toBeNull()
    expect(() => writeJson('any', {})).not.toThrow()
    expect(() => writeString('any', 'x')).not.toThrow()
    expect(() => removeString('any')).not.toThrow()
  })
})

describe('domain storage helpers', () => {
  it('persists basket and VAULT730 cart JSON per profile in localStorage', () => {
    writeBasket('p_1', [{ id: 'item-1', sku: 'sku-1' }])
    expect(readBasket('p_1')).toEqual([{ id: 'item-1', sku: 'sku-1' }])
    expect(readBasket('p_2')).toEqual([])
    expect(window.localStorage.getItem('vault_basket_p_1')).toBe(
      JSON.stringify([{ id: 'item-1', sku: 'sku-1' }]),
    )

    writeVaultCart('p_1', [{ id: 'line-1', qty: 2 }])
    expect(readVaultCartRaw('p_1')).toEqual([{ id: 'line-1', qty: 2 }])
    expect(window.localStorage.getItem('vault730_cart_p_1')).toBe(
      JSON.stringify([{ id: 'line-1', qty: 2 }]),
    )
    window.localStorage.setItem('vault730_cart_p_bad', 'not-json')
    expect(readVaultCartRaw('p_bad')).toEqual([])
  })

  it('persists saved views, screener state and trade filters in localStorage', () => {
    writeMarketSavedViews([{ id: 'view-1' }])
    expect(readMarketSavedViews()).toEqual([{ id: 'view-1' }])

    writeScreenerScreens('p_1', [{ id: 'screen-1' }])
    expect(readScreenerScreens('p_1')).toEqual([{ id: 'screen-1' }])
    writeScreenerAlerts('p_1', { seenByScreen: { screen_1: ['sku'] } })
    expect(readScreenerAlerts('p_1', { seenByScreen: {} })).toEqual({
      seenByScreen: { screen_1: ['sku'] },
    })

    writeStoredTradeSavedFilters('p_1', [{ id: 'saved-1' }])
    expect(readStoredTradeSavedFilters('p_1')).toEqual([{ id: 'saved-1' }])
    writeStoredRecentTradeSearches('p_1', ['knife', 'banana'])
    expect(readStoredRecentTradeSearches('p_1')).toEqual(['knife', 'banana'])
  })

  it('persists notification fallback, onboarding and report flags', () => {
    expect(readNotificationReadIds('p_1')).toEqual([])
    writeNotificationReadIds('p_1', [3, 7])
    expect(readNotificationReadIds('p_1')).toEqual([3, 7])
    expect(window.localStorage.getItem('vault_notif_read_p_1')).toBe('[3,7]')

    expect(readOnboardingDone('p_1')).toBe(false)
    markOnboardingDone('p_1')
    expect(readOnboardingDone('p_1')).toBe(true)
    expect(window.localStorage.getItem('vault_onboarding_done_p_1')).toBe('1')

    expect(readOfflineReportPending('p_1')).toBeNull()
    setOfflineReportPending('p_1', 'pending')
    expect(readOfflineReportPending('p_1')).toBe('pending')
    expect(window.sessionStorage.getItem('vault_report_pending_p_1')).toBe('pending')
    clearOfflineReportPending('p_1')
    expect(readOfflineReportPending('p_1')).toBeNull()
  })

  it('keeps pending path and operator key session-scoped', () => {
    writePendingPath('/market?search=knife')
    expect(readPendingPath()).toBe('/market?search=knife')
    expect(window.sessionStorage.getItem('vault_pending_path')).toBe('/market?search=knife')
    expect(window.localStorage.getItem('vault_pending_path')).toBeNull()
    clearPendingPath()
    expect(readPendingPath()).toBeNull()

    writeOperatorKey('secret-token')
    expect(readOperatorKey()).toBe('secret-token')
    expect(window.sessionStorage.getItem('vault_operator_key')).toBe('secret-token')
    expect(window.localStorage.getItem('vault_operator_key')).toBeNull()
    clearOperatorKey()
    expect(readOperatorKey()).toBeNull()
  })

  it('defaults the quest tracker to open and persists closed state', () => {
    expect(readQuestTrackerOpen()).toBe(true)
    writeQuestTrackerOpen(false)
    expect(readQuestTrackerOpen()).toBe(false)
    expect(window.localStorage.getItem('vault_quest_tracker_open')).toBe('0')
    writeQuestTrackerOpen(true)
    expect(window.localStorage.getItem('vault_quest_tracker_open')).toBe('1')
  })
})
