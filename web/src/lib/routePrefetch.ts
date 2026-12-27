import { loadRoutePage, type RoutePageKey } from './routeChunks'

export interface NetworkInformationLike {
  saveData?: boolean
  effectiveType?: string
}

const EXACT_ROUTES: Record<string, RoutePageKey> = {
  '/': 'profilePicker',
  '/profiles': 'profilePicker',
  '/market': 'market',
  '/games': 'gamesHub',
  '/games/cases': 'gamesCases',
  '/games/upgrader': 'gamesUpgrader',
  '/games/history': 'gamesHistory',
  '/games/battles': 'gamesBattles',
  '/games/progression': 'gamesProgression',
  '/games/leaderboards': 'gamesLeaderboards',
  '/collections': 'collections',
  '/directory': 'directory',
  '/legacy-hall': 'legacyHall',
  '/hall-of-fame': 'hallOfFame',
  '/vault': 'vault',
  '/vault730': 'vault',
  '/trade': 'trade',
  '/sticker-boom': 'stickerBoom',
  '/exchange': 'exchange',
  '/inventory': 'inventory',
  '/inventory/containers': 'containerBay',
  '/trade-up': 'tradeUp',
  '/quests': 'quests',
  '/network': 'network',
  '/armory': 'armory',
  '/predictions': 'predictions',
  '/credit': 'credit',
  '/news': 'newsroom',
  '/tape': 'newsroom',
  '/portfolio': 'portfolio',
  '/office': 'office',
  '/journal': 'journal',
  '/screener': 'screener',
  '/replay': 'replay',
  '/ledger': 'ledger',
  '/operator': 'operator',
}

const DYNAMIC_ROUTES: Array<[RegExp, RoutePageKey]> = [
  [/^\/market\/[^/]+$/, 'marketDetail'],
  [/^\/directory\/[^/]+$/, 'directory'],
  [/^\/games\/cases\/[^/]+$/, 'gamesCases'],
  [/^\/vault\/[^/]+$/, 'vaultDetail'],
  [/^\/predictions\/[^/]+$/, 'predictionDetail'],
  [/^\/office\/public\/[^/]+$/, 'officePublic'],
]

/** Primary navigation routes worth warming during browser idle time. */
export const PRIMARY_PREFETCH_PATHS = [
  '/market',
  '/games',
  '/games/upgrader',
  '/games/history',
  '/games/battles',
  '/games/progression',
  '/games/leaderboards',
  '/collections',
  '/hall-of-fame',
  '/vault',
  '/trade',
  '/inventory',
  '/quests',
  '/network',
  '/armory',
  '/predictions',
  '/news',
  '/portfolio',
] as const

/** Respect Save-Data and slow 2G connections before speculative downloads. */
export function prefetchAllowed(connection?: NetworkInformationLike | null): boolean {
  if (!connection) {
    return true
  }
  if (connection.saveData) {
    return false
  }
  return connection.effectiveType !== 'slow-2g' && connection.effectiveType !== '2g'
}

function currentConnection(): NetworkInformationLike | undefined {
  if (typeof navigator === 'undefined') {
    return undefined
  }
  return (navigator as Navigator & { connection?: NetworkInformationLike }).connection
}

/** Maps an app URL (path, with optional query/hash) to its page chunk key. */
export function pageKeyForPath(path: string): RoutePageKey | null {
  const rawPath = path.split(/[?#]/, 1)[0] ?? '/'
  const normalized =
    rawPath.length > 1 ? rawPath.replace(/\/+$/, '') : rawPath || '/'
  const exact = EXACT_ROUTES[normalized]
  if (exact) {
    return exact
  }
  for (const [pattern, key] of DYNAMIC_ROUTES) {
    if (pattern.test(normalized)) {
      return key
    }
  }
  return null
}

/** Starts loading the page chunk for a route. Never rejects (a failed
 * speculative load must not surface as an unhandled rejection). */
export function prefetchRoute(
  path: string,
  connection: NetworkInformationLike | null | undefined = currentConnection(),
): Promise<unknown> | null {
  if (!prefetchAllowed(connection)) {
    return null
  }
  const key = pageKeyForPath(path)
  if (!key) {
    return null
  }
  return loadRoutePage(key).catch(() => undefined)
}

/** Link event handlers that warm a route chunk on hover/focus/touch intent. */
export function routePrefetchHandlers(
  path: string,
  prefetch: (to: string) => unknown = prefetchRoute,
) {
  const run = () => {
    void prefetch(path)
  }
  return {
    onPointerEnter: run,
    onPointerDown: run,
    onTouchStart: run,
    onFocus: run,
  }
}

export interface IdlePrefetchOptions {
  connection?: NetworkInformationLike | null
  prefetch?: (path: string) => unknown
  timeoutMs?: number
}

/** Warms primary nav route chunks once the browser is idle (or after a short
 * fallback delay when requestIdleCallback is unavailable). Returns a cleanup. */
export function scheduleIdleRoutePrefetch(
  paths: readonly string[] = PRIMARY_PREFETCH_PATHS,
  options: IdlePrefetchOptions = {},
): () => void {
  const connection =
    options.connection === undefined ? currentConnection() : options.connection
  if (!prefetchAllowed(connection) || typeof window === 'undefined') {
    return () => {}
  }
  const prefetch = options.prefetch ?? prefetchRoute
  const run = () => {
    for (const path of paths) {
      void prefetch(path)
    }
  }
  const idleWindow = window as Window & {
    requestIdleCallback?: (callback: () => void, options?: { timeout?: number }) => number
    cancelIdleCallback?: (handle: number) => void
  }
  if (typeof idleWindow.requestIdleCallback === 'function') {
    const handle = idleWindow.requestIdleCallback(run, { timeout: 2_500 })
    return () => idleWindow.cancelIdleCallback?.(handle)
  }
  const timer = window.setTimeout(run, options.timeoutMs ?? 2_500)
  return () => window.clearTimeout(timer)
}
