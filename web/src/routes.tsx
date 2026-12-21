import { Suspense, lazy, type ComponentType } from 'react'
import { Navigate, Route, Routes, useLocation } from 'react-router-dom'

import { useBootstrap, useMe, useWorldStatus } from './hooks/queries'
import { AppShell, FullScreenLoader } from './components/layout/AppShell'

/** Route-level code splitting: each page loads on demand to keep the shell chunk small. */
function lazyPage(loader: () => Promise<Record<string, unknown>>, exportName: string) {
  return lazy(async () => {
    const module = await loader()
    return { default: module[exportName] as ComponentType }
  })
}

const ProfilePickerPage = lazyPage(() => import('./pages/profiles/ProfilePickerPage'), 'ProfilePickerPage')
const MarketPage = lazyPage(() => import('./pages/market/MarketPage'), 'MarketPage')
const MarketDetailPage = lazyPage(() => import('./pages/market/MarketDetailPage'), 'MarketDetailPage')
const VaultPage = lazyPage(() => import('./pages/vault/VaultPage'), 'VaultPage')
const VaultDetailPage = lazyPage(() => import('./pages/vault/VaultDetailPage'), 'VaultDetailPage')
const InventoryPage = lazyPage(() => import('./pages/inventory/InventoryPage'), 'InventoryPage')
const ContainerBayPage = lazyPage(() => import('./pages/inventory/ContainerBayPage'), 'ContainerBayPage')
const TradeUpPage = lazyPage(() => import('./pages/tradeup/TradeUpPage'), 'TradeUpPage')
const ExchangePage = lazyPage(() => import('./pages/exchange/ExchangePage'), 'ExchangePage')
const TradePage = lazyPage(() => import('./pages/trade/TradePage'), 'TradePage')
const StickerBoomPage = lazyPage(() => import('./pages/booms/StickerBoomPage'), 'StickerBoomPage')
const NetworkPage = lazyPage(() => import('./pages/network/NetworkPage'), 'NetworkPage')
const QuestsPage = lazyPage(() => import('./pages/quests/QuestsPage'), 'QuestsPage')
const ArmoryPage = lazyPage(() => import('./pages/armory/ArmoryPage'), 'ArmoryPage')
const PredictionsPage = lazyPage(() => import('./pages/predictions/PredictionsPage'), 'PredictionsPage')
const PredictionDetailPage = lazyPage(
  () => import('./pages/predictions/PredictionDetailPage'),
  'PredictionDetailPage',
)
const CreditPage = lazyPage(() => import('./pages/credit/CreditPage'), 'CreditPage')
const OfficePage = lazyPage(() => import('./pages/office/OfficePage'), 'OfficePage')
const OfficePublicPage = lazyPage(() => import('./pages/office/OfficePublicPage'), 'OfficePublicPage')
const NewsroomPage = lazyPage(() => import('./pages/news/NewsroomPage'), 'NewsroomPage')
const PortfolioPage = lazyPage(() => import('./pages/portfolio/PortfolioPage'), 'PortfolioPage')
const ScreenerPage = lazyPage(() => import('./pages/screener/ScreenerPage'), 'ScreenerPage')
const JournalPage = lazyPage(() => import('./pages/journal/JournalPage'), 'JournalPage')
const ReplayPage = lazyPage(() => import('./pages/replay/ReplayPage'), 'ReplayPage')
const OperatorPage = lazyPage(() => import('./pages/operator/OperatorPage'), 'OperatorPage')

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
          <Route path="/operator" element={<OperatorPage />} />
        </Route>

        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </Suspense>
  )
}
