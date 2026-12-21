import { Navigate, Route, Routes, useLocation } from 'react-router-dom'

import { useBootstrap, useMe, useWorldStatus } from './hooks/queries'
import { AppShell, FullScreenLoader } from './components/layout/AppShell'
import { ProfilePickerPage } from './pages/profiles/ProfilePickerPage'
import { MarketPage } from './pages/market/MarketPage'
import { MarketDetailPage } from './pages/market/MarketDetailPage'
import { VaultPage } from './pages/vault/VaultPage'
import { VaultDetailPage } from './pages/vault/VaultDetailPage'
import { InventoryPage } from './pages/inventory/InventoryPage'
import { ContainerBayPage } from './pages/inventory/ContainerBayPage'
import { TradeUpPage } from './pages/tradeup/TradeUpPage'
import { ExchangePage } from './pages/exchange/ExchangePage'
import { NetworkPage } from './pages/network/NetworkPage'
import { QuestsPage } from './pages/quests/QuestsPage'
import { ArmoryPage } from './pages/armory/ArmoryPage'
import { PredictionsPage } from './pages/predictions/PredictionsPage'
import { PredictionDetailPage } from './pages/predictions/PredictionDetailPage'
import { CreditPage } from './pages/credit/CreditPage'
import { OfficePage } from './pages/office/OfficePage'
import { OfficePublicPage } from './pages/office/OfficePublicPage'
import { NewsroomPage } from './pages/news/NewsroomPage'
import { PortfolioPage } from './pages/portfolio/PortfolioPage'
import { ScreenerPage } from './pages/screener/ScreenerPage'
import { JournalPage } from './pages/journal/JournalPage'
import { ReplayPage } from './pages/replay/ReplayPage'
import { OperatorPage } from './pages/operator/OperatorPage'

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
    <Routes>
      <Route path="/" element={<HomeGate />} />
      <Route path="/profiles" element={<ProfilePickerPage />} />

      <Route element={<AppShell />}>
        <Route path="/market" element={<MarketPage />} />
        <Route path="/market/:sku" element={<MarketDetailPage />} />
        <Route path="/vault" element={<VaultPage />} />
        <Route path="/vault/:sku" element={<VaultDetailPage />} />
        <Route path="/vault730" element={<VaultLegacyRedirect />} />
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
  )
}
