import { lazy, type ComponentType, type LazyExoticComponent } from 'react'

/** Page modules that are split into their own route chunks. */
export type RoutePageKey =
  | 'profilePicker'
  | 'market'
  | 'gamesHub'
  | 'gamesCases'
  | 'gamesUpgrader'
  | 'gamesHistory'
  | 'gamesBattles'
  | 'gamesProgression'
  | 'gamesLeaderboards'
  | 'marketDetail'
  | 'collections'
  | 'directory'
  | 'legacyHall'
  | 'hallOfFame'
  | 'vault'
  | 'vaultDetail'
  | 'inventory'
  | 'containerBay'
  | 'tradeUp'
  | 'exchange'
  | 'trade'
  | 'stickerBoom'
  | 'network'
  | 'quests'
  | 'armory'
  | 'predictions'
  | 'predictionDetail'
  | 'credit'
  | 'office'
  | 'officePublic'
  | 'newsroom'
  | 'portfolio'
  | 'screener'
  | 'journal'
  | 'replay'
  | 'ledger'
  | 'operator'

type PageModule = Record<string, unknown>
type PageLoader = () => Promise<PageModule>

const pageLoaders: Record<RoutePageKey, PageLoader> = {
  gamesHub: () => import('../pages/games/GamesHubPage'),
  gamesCases: () => import('../pages/games/GamesCasesPage'),
  gamesUpgrader: () => import('../pages/games/GamesUpgraderPage'),
  gamesHistory: () => import('../pages/games/GamesHistoryPage'),
  gamesBattles: () => import('../pages/games/GamesBattlesPage'),
  gamesProgression: () => import('../pages/games/GamesProgressionPage'),
  gamesLeaderboards: () => import('../pages/games/GamesLeaderboardsPage'),
  profilePicker: () => import('../pages/profiles/ProfilePickerPage'),
  market: () => import('../pages/market/MarketPage'),
  marketDetail: () => import('../pages/market/MarketDetailPage'),
  collections: () => import('../pages/collections/CollectionsPage'),
  directory: () => import('../pages/directory/AgentDirectoryPage'),
  legacyHall: () => import('../pages/directory/LegacyHall'),
  hallOfFame: () => import('../pages/hallOfFame/HallOfFamePage'),
  vault: () => import('../pages/vault/VaultPage'),
  vaultDetail: () => import('../pages/vault/VaultDetailPage'),
  inventory: () => import('../pages/inventory/InventoryPage'),
  containerBay: () => import('../pages/inventory/ContainerBayPage'),
  tradeUp: () => import('../pages/tradeup/TradeUpPage'),
  exchange: () => import('../pages/exchange/ExchangePage'),
  trade: () => import('../pages/trade/TradePage'),
  stickerBoom: () => import('../pages/booms/StickerBoomPage'),
  network: () => import('../pages/network/NetworkPage'),
  quests: () => import('../pages/quests/QuestsPage'),
  armory: () => import('../pages/armory/ArmoryPage'),
  predictions: () => import('../pages/predictions/PredictionsPage'),
  predictionDetail: () => import('../pages/predictions/PredictionDetailPage'),
  credit: () => import('../pages/credit/CreditPage'),
  office: () => import('../pages/office/OfficePage'),
  officePublic: () => import('../pages/office/OfficePublicPage'),
  newsroom: () => import('../pages/news/NewsroomPage'),
  portfolio: () => import('../pages/portfolio/PortfolioPage'),
  screener: () => import('../pages/screener/ScreenerPage'),
  journal: () => import('../pages/journal/JournalPage'),
  replay: () => import('../pages/replay/ReplayPage'),
  ledger: () => import('../pages/economy/LedgerPage'),
  operator: () => import('../pages/operator/OperatorPage'),
}

/** One shared module promise per route so route prefetch and React.lazy never
 * issue duplicate dynamic imports for the same page chunk. Rejected loads are
 * evicted so a later navigation can retry after a transient network failure. */
const modulePromises = new Map<RoutePageKey, Promise<PageModule>>()

export function loadRoutePage(key: RoutePageKey): Promise<PageModule> {
  const existing = modulePromises.get(key)
  if (existing) {
    return existing
  }
  const promise = pageLoaders[key]().catch((error: unknown) => {
    modulePromises.delete(key)
    throw error
  })
  modulePromises.set(key, promise)
  return promise
}

export function lazyRoutePage(
  key: RoutePageKey,
  exportName: string,
): LazyExoticComponent<ComponentType> {
  return lazy(async () => {
    const module = await loadRoutePage(key)
    return { default: module[exportName] as ComponentType }
  })
}
