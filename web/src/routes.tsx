import { Navigate, Route, Routes } from 'react-router-dom'

import { useBootstrap, useMe, useWorldStatus } from './hooks/queries'
import { AppShell, FullScreenLoader } from './components/layout/AppShell'
import { ProfilePickerPage } from './pages/profiles/ProfilePickerPage'
import { MarketPage } from './pages/market/MarketPage'
import { MarketDetailPage } from './pages/market/MarketDetailPage'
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

export function AppRoutes() {
  return (
    <Routes>
      <Route path="/" element={<HomeGate />} />
      <Route path="/profiles" element={<ProfilePickerPage />} />

      <Route element={<AppShell />}>
        <Route path="/market" element={<MarketPage />} />
        <Route path="/market/:sku" element={<MarketDetailPage />} />
        <Route path="/vault730" element={<PlaceholderPage id="vault730" />} />
        <Route path="/exchange" element={<PlaceholderPage id="exchange" />} />
        <Route path="/inventory" element={<PlaceholderPage id="inventory" />} />
        <Route path="/quests" element={<PlaceholderPage id="quests" />} />
        <Route path="/network" element={<PlaceholderPage id="network" />} />
        <Route path="/armory" element={<PlaceholderPage id="armory" />} />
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
