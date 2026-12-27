import { Suspense, type ComponentType } from 'react'
import { Navigate, Route, Routes, useLocation } from 'react-router-dom'

import { useBootstrap, useMe, useWorldStatus } from './hooks/queries'
import { AppShell, FullScreenLoader } from './components/layout/AppShell'
import { lazyRoutePage, type RoutePageKey } from './lib/routeChunks'

/** Route-level code splitting: each page loads on demand and shares its
 * module promise with route intent/idle prefetching (`lib/routePrefetch`). */
function page(key: RoutePageKey, exportName: string) {
  return lazyRoutePage(key, exportName) as ComponentType
}

const ProfilePickerPage = page('profilePicker', 'ProfilePickerPage')
const MarketPage = page('market', 'MarketPage')
const MarketDetailPage = page('marketDetail', 'MarketDetailPage')
const GamesHubPage = page('gamesHub', 'GamesHubPage')
const GamesCasesPage = page('gamesCases', 'GamesCasesPage')
const GameCaseDetailPage = page('gamesCases', 'GameCaseDetailPage')
const GamesUpgraderPage = page('gamesUpgrader', 'GamesUpgraderPage')
const GamesHistoryPage = page('gamesHistory', 'GamesHistoryPage')
const GamesBattlesPage = page('gamesBattles', 'GamesBattlesPage')
const GamesProgressionPage = page('gamesProgression', 'GamesProgressionPage')
const GamesLeaderboardsPage = page('gamesLeaderboards', 'GamesLeaderboardsPage')
const CollectionsPage = page('collections', 'CollectionsPage')
const AgentDirectoryPage = page('directory', 'AgentDirectoryPage')
const LegacyHallPage = page('legacyHall', 'LegacyHallPage')
const HallOfFamePage = page('hallOfFame', 'HallOfFamePage')
const VaultPage = page('vault', 'VaultPage')
const VaultDetailPage = page('vaultDetail', 'VaultDetailPage')
const InventoryPage = page('inventory', 'InventoryPage')
const ContainerBayPage = page('containerBay', 'ContainerBayPage')
const TradeUpPage = page('tradeUp', 'TradeUpPage')
const ExchangePage = page('exchange', 'ExchangePage')
const TradePage = page('trade', 'TradePage')
const StickerBoomPage = page('stickerBoom', 'StickerBoomPage')
const NetworkPage = page('network', 'NetworkPage')
const QuestsPage = page('quests', 'QuestsPage')
const ArmoryPage = page('armory', 'ArmoryPage')
const PredictionsPage = page('predictions', 'PredictionsPage')
const PredictionDetailPage = page('predictionDetail', 'PredictionDetailPage')
const CreditPage = page('credit', 'CreditPage')
const OfficePage = page('office', 'OfficePage')
const OfficePublicPage = page('officePublic', 'OfficePublicPage')
const NewsroomPage = page('newsroom', 'NewsroomPage')
const PortfolioPage = page('portfolio', 'PortfolioPage')
const ScreenerPage = page('screener', 'ScreenerPage')
const JournalPage = page('journal', 'JournalPage')
const ReplayPage = page('replay', 'ReplayPage')
const LedgerPage = page('ledger', 'LedgerPage')
const OperatorPage = page('operator', 'OperatorPage')

function HomeGate() {
  const bootstrap = useBootstrap()
  const status = useWorldStatus()
  const activeHint = Boolean(
    status.data ? status.data.active_session : bootstrap.data?.active_session,
  )
  const me = useMe(activeHint)

  if (!status.data && !bootstrap.data && (status.isLoading || bootstrap.isLoading)) {
    return <FullScreenLoader label="Checking the world session…" />
  }
  if (activeHint) {
    if (me.isLoading) {
      return <FullScreenLoader label="Resuming your session…" />
    }
    if (me.data) {
      return <Navigate to="/market" replace />
    }
  }
  return <ProfilePickerPage />
}

function VaultLegacyRedirect() {
  const location = useLocation()
  return <Navigate to={{ pathname: '/vault', search: location.search }} replace />
}

/** Legacy Global Tape URL → Newsroom Tape tab (preserves filters such as sku). */
function TapeLegacyRedirect() {
  const location = useLocation()
  const params = new URLSearchParams(location.search)
  params.set('tab', 'tape')
  return <Navigate to={{ pathname: '/news', search: `?${params.toString()}` }} replace />
}

export function AppRoutes() {
  return (
    <Suspense fallback={<FullScreenLoader label="Loading VAULT730…" />}>
      <Routes>
        <Route path="/" element={<HomeGate />} />
        <Route path="/profiles" element={<ProfilePickerPage />} />

        <Route element={<AppShell />}>
          <Route path="/market" element={<MarketPage />} />
          <Route path="/market/:sku" element={<MarketDetailPage />} />
          <Route path="/games" element={<GamesHubPage />} />
          <Route path="/games/cases" element={<GamesCasesPage />} />
          <Route path="/games/cases/:caseId" element={<GameCaseDetailPage />} />
          <Route path="/games/upgrader" element={<GamesUpgraderPage />} />
          <Route path="/games/battles" element={<GamesBattlesPage />} />
          <Route path="/games/history" element={<GamesHistoryPage />} />
          <Route path="/games/progression" element={<GamesProgressionPage />} />
          <Route path="/games/leaderboards" element={<GamesLeaderboardsPage />} />
          <Route path="/collections" element={<CollectionsPage />} />
          <Route path="/directory" element={<AgentDirectoryPage />} />
          <Route path="/directory/:agentId" element={<AgentDirectoryPage />} />
          <Route path="/legacy-hall" element={<LegacyHallPage />} />
          <Route path="/hall-of-fame" element={<HallOfFamePage />} />
          <Route path="/vault" element={<VaultPage />} />
          <Route path="/vault/:sku" element={<VaultDetailPage />} />
          <Route path="/vault730" element={<VaultLegacyRedirect />} />
          <Route path="/trade" element={<TradePage />} />
          <Route path="/sticker-boom" element={<StickerBoomPage />} />
          <Route path="/exchange" element={<ExchangePage />} />
          <Route path="/inventory" element={<InventoryPage />} />
          <Route path="/inventory/containers" element={<ContainerBayPage />} />
          <Route path="/trade-up" element={<TradeUpPage />} />
          <Route path="/quests" element={<QuestsPage />} />
          <Route path="/network" element={<NetworkPage />} />
          <Route path="/armory" element={<ArmoryPage />} />
          <Route path="/predictions" element={<PredictionsPage />} />
          <Route path="/predictions/:id" element={<PredictionDetailPage />} />
          <Route path="/credit" element={<CreditPage />} />
          <Route path="/news" element={<NewsroomPage />} />
          <Route path="/portfolio" element={<PortfolioPage />} />
          <Route path="/tape" element={<TapeLegacyRedirect />} />
          <Route path="/office" element={<OfficePage />} />
          <Route path="/office/public/:profileId" element={<OfficePublicPage />} />
          <Route path="/journal" element={<JournalPage />} />
          <Route path="/screener" element={<ScreenerPage />} />
          <Route path="/replay" element={<ReplayPage />} />
          <Route path="/ledger" element={<LedgerPage />} />
          <Route path="/operator" element={<OperatorPage />} />
        </Route>

        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Suspense>
  )
}
