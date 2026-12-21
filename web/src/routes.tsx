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
import { PlaceholderPage } from './pages/placeholders/PlaceholderPage'
import { OperatorPage } from './pages/placeholders/OperatorPage'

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
        <Route path="/predictions" element={<PlaceholderPage id="predictions" />} />
        <Route path="/news" element={<PlaceholderPage id="news" />} />
        <Route path="/portfolio" element={<PlaceholderPage id="portfolio" />} />
        <Route path="/tape" element={<PlaceholderPage id="tape" />} />
        <Route path="/office" element={<PlaceholderPage id="office" />} />
        <Route path="/journal" element={<PlaceholderPage id="journal" />} />
        <Route path="/operator" element={<OperatorPage />} />
      </Route>

      <Route path="*" element={<Navigate to="/" replace />} />
    </Routes>
  )
}
