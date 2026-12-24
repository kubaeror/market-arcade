import { afterEach, describe, expect, it, vi } from 'vitest'

import { loadRoutePage } from './routeChunks'
import {
  pageKeyForPath,
  prefetchAllowed,
  prefetchRoute,
  PRIMARY_PREFETCH_PATHS,
  routePrefetchHandlers,
  scheduleIdleRoutePrefetch,
} from './routePrefetch'

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('route chunk prefetching', () => {
  it('maps app paths and dynamic deep links to page chunks', () => {
    expect(pageKeyForPath('/market')).toBe('market')
    expect(pageKeyForPath('/collections')).toBe('collections')
    expect(pageKeyForPath('/hall-of-fame')).toBe('hallOfFame')
    expect(pageKeyForPath('/market/sku-1?intent=buy')).toBe('marketDetail')
    expect(pageKeyForPath('/market/sku-1/')).toBe('marketDetail')
    expect(pageKeyForPath('/vault/sku%20one')).toBe('vaultDetail')
    expect(pageKeyForPath('/predictions/pred_1')).toBe('predictionDetail')
    expect(pageKeyForPath('/office/public/p_1?x=1')).toBe('officePublic')
    expect(pageKeyForPath('/news?tab=tape')).toBe('newsroom')
    expect(pageKeyForPath('/tape')).toBe('newsroom')
    expect(pageKeyForPath('/vault730')).toBe('vault')
    expect(pageKeyForPath('/inventory/containers')).toBe('containerBay')
    expect(pageKeyForPath('/profiles')).toBe('profilePicker')
    expect(pageKeyForPath('/games')).toBe('gamesHub')
    expect(pageKeyForPath('/games/')).toBe('gamesHub')
    expect(pageKeyForPath('/games/cases')).toBe('gamesCases')
    expect(pageKeyForPath('/games/cases/gcase_0001')).toBe('gamesCases')
    expect(pageKeyForPath('/games/cases/gcase_0001?foo=1')).toBe('gamesCases')
    expect(pageKeyForPath('/games/history')).toBe('gamesHistory')
    expect(pageKeyForPath('/games/history/')).toBe('gamesHistory')
    expect(pageKeyForPath('/games/upgrader')).toBe('gamesUpgrader')
    expect(pageKeyForPath('/games/upgrader/')).toBe('gamesUpgrader')
    expect(pageKeyForPath('/games/battles')).toBe('gamesBattles')
    expect(pageKeyForPath('/games/battles/')).toBe('gamesBattles')
    expect(pageKeyForPath('/games/progression')).toBe('gamesProgression')
    expect(pageKeyForPath('/games/progression/')).toBe('gamesProgression')
    expect(pageKeyForPath('/games/leaderboards')).toBe('gamesLeaderboards')
    expect(pageKeyForPath('/games/leaderboards/')).toBe('gamesLeaderboards')
    expect(pageKeyForPath('/does-not-exist')).toBeNull()
  })

  it('prefetches the Games hub, cases, history, upgrader and battles route chunks', async () => {
    const hub = await loadRoutePage('gamesHub')
    expect(typeof hub.GamesHubPage).toBe('function')
    const cases = await loadRoutePage('gamesCases')
    expect(typeof cases.GamesCasesPage).toBe('function')
    expect(typeof cases.GameCaseDetailPage).toBe('function')
    const history = await loadRoutePage('gamesHistory')
    expect(typeof history.GamesHistoryPage).toBe('function')
    const upgrader = await loadRoutePage('gamesUpgrader')
    expect(typeof upgrader.GamesUpgraderPage).toBe('function')
    const battles = await loadRoutePage('gamesBattles')
    expect(typeof battles.GamesBattlesPage).toBe('function')
    const progression = await loadRoutePage('gamesProgression')
    expect(typeof progression.GamesProgressionPage).toBe('function')
    const leaderboards = await loadRoutePage('gamesLeaderboards')
    expect(typeof leaderboards.GamesLeaderboardsPage).toBe('function')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games/history')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games/upgrader')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games/battles')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games/progression')
    expect(PRIMARY_PREFETCH_PATHS).toContain('/games/leaderboards')
  })

  it('respects Save-Data and slow 2G connections', () => {
    expect(prefetchAllowed(undefined)).toBe(true)
    expect(prefetchAllowed({ effectiveType: '4g' })).toBe(true)
    expect(prefetchAllowed({ effectiveType: '2g' })).toBe(false)
    expect(prefetchAllowed({ effectiveType: 'slow-2g' })).toBe(false)
    expect(prefetchAllowed({ saveData: true, effectiveType: '4g' })).toBe(false)
  })

  it('shares one module promise between lazy routes and prefetch calls', async () => {
    const first = loadRoutePage('market')
    const second = loadRoutePage('market')
    expect(first).toBe(second)
    const module = await first
    expect(typeof module.MarketPage).toBe('function')
    await expect(prefetchRoute('/market', {})).resolves.toBe(module)
    expect(prefetchRoute('/market', { saveData: true })).toBeNull()
  })

  it('prefetches on pointer, touch and focus intent handlers', () => {
    const prefetch = vi.fn()
    const handlers = routePrefetchHandlers('/vault', prefetch)
    handlers.onPointerEnter()
    handlers.onPointerDown()
    handlers.onTouchStart()
    handlers.onFocus()
    expect(prefetch).toHaveBeenCalledTimes(4)
    expect(prefetch).toHaveBeenCalledWith('/vault')
  })

  it('schedules idle prefetch through requestIdleCallback and cleans up', () => {
    const prefetch = vi.fn()
    const cancel = vi.fn()
    let idleCallback: (() => void) | undefined
    const requestIdleCallback = vi.fn((callback: () => void) => {
      idleCallback = callback
      return 42
    })
    const originalRequest = window.requestIdleCallback
    const originalCancel = window.cancelIdleCallback
    Object.defineProperty(window, 'requestIdleCallback', {
      value: requestIdleCallback,
      configurable: true,
    })
    Object.defineProperty(window, 'cancelIdleCallback', {
      value: cancel,
      configurable: true,
    })
    try {
      const cleanup = scheduleIdleRoutePrefetch(['/market', '/vault'], {
        connection: {},
        prefetch,
      })
      expect(requestIdleCallback).toHaveBeenCalledWith(expect.any(Function), { timeout: 2_500 })
      expect(prefetch).not.toHaveBeenCalled()
      idleCallback?.()
      expect(prefetch.mock.calls.map(([path]) => path)).toEqual(['/market', '/vault'])
      cleanup()
      expect(cancel).toHaveBeenCalledWith(42)
    } finally {
      Object.defineProperty(window, 'requestIdleCallback', {
        value: originalRequest,
        configurable: true,
      })
      Object.defineProperty(window, 'cancelIdleCallback', {
        value: originalCancel,
        configurable: true,
      })
    }
  })

  it('skips idle prefetch on data-saver connections and falls back to a timer', () => {
    const prefetch = vi.fn()
    const cleanupSkipped = scheduleIdleRoutePrefetch(['/market'], {
      connection: { saveData: true },
      prefetch,
    })
    cleanupSkipped()
    expect(prefetch).not.toHaveBeenCalled()

    vi.useFakeTimers()
    const originalRequest = window.requestIdleCallback
    Object.defineProperty(window, 'requestIdleCallback', {
      value: undefined,
      configurable: true,
    })
    try {
      const cleanup = scheduleIdleRoutePrefetch(['/vault'], {
        connection: {},
        prefetch,
        timeoutMs: 50,
      })
      vi.advanceTimersByTime(49)
      expect(prefetch).not.toHaveBeenCalled()
      vi.advanceTimersByTime(1)
      expect(prefetch).toHaveBeenCalledWith('/vault')
      cleanup()
    } finally {
      Object.defineProperty(window, 'requestIdleCallback', {
        value: originalRequest,
        configurable: true,
      })
    }
  })
})
