import { Suspense } from 'react'
import { Outlet } from 'react-router-dom'

import type { BootstrapResponse, MeResponse, WorldStatusResponse } from '../../api/types'
import { useBasket } from '../../context/BasketContext'
import { useVaultCart } from '../../context/VaultCartContext'
import type { useOfflineReport } from '../../hooks/queries'
import type { ConnectionState } from '../../hooks/useEventStream'
import { BasketDrawer } from './BasketDrawer'
import { CatchupOverlay } from './CatchupOverlay'
import { CategoryRail } from './CategoryRail'
import { CommandPalette } from './CommandPalette'
import { FirstStepsTour } from './FirstStepsTour'
import { InstantSellModal } from './InstantSellModal'
import { MobileNavDrawer } from './MobileNavDrawer'
import { NotificationsDrawer } from './NotificationsDrawer'
import { OfflineReportModal } from './OfflineReportModal'
import { OnboardingModal } from './OnboardingModal'
import { RedeemCodeModal } from './RedeemCodeModal'
import { RouteSkeleton } from './RouteSkeleton'
import { TickerStrip } from './TickerStrip'
import { TopBar } from './TopBar'
import { VaultCartDrawer } from '../vault/VaultCartDrawer'
import { QuestTracker } from '../quests/QuestTracker'

export interface ShellContentProps {
  me: MeResponse
  bootstrap: BootstrapResponse | undefined
  status: WorldStatusResponse
  worldTime: number
  connection: ConnectionState
  unreadCount: number
  readIds: number[]
  onMarkRead: (id: number) => void
  onMarkAllRead: (ids: number[]) => void
  railVariant: 'market' | 'vault' | 'trade' | null
  navOpen: boolean
  setNavOpen: (open: boolean) => void
  paletteOpen: boolean
  setPaletteOpen: (open: boolean) => void
  notificationsOpen: boolean
  setNotificationsOpen: (open: boolean) => void
  redeemOpen: boolean
  setRedeemOpen: (open: boolean) => void
  basketOpen: boolean
  setBasketOpen: (open: boolean) => void
  onLeave: () => void
  leaving: boolean
  onboardingOpen: boolean
  closeOnboarding: () => void
  tourOpen: boolean
  closeTour: () => void
  reportOpen: boolean
  reportRequested: boolean
  setReportRequested: (requested: boolean) => void
  reportQuery: ReturnType<typeof useOfflineReport>
  finishReport: () => void
  ackReportIfNeeded: () => void
  acking: boolean
  catchingUp: boolean
  vaultCartOpen: boolean
  setVaultCartOpen: (open: boolean) => void
  instantSellOpen: boolean
  setInstantSellOpen: (open: boolean) => void
}

export function ShellContent({
  me,
  bootstrap,
  status,
  worldTime,
  connection,
  unreadCount,
  readIds,
  onMarkRead,
  onMarkAllRead,
  railVariant,
  navOpen,
  setNavOpen,
  paletteOpen,
  setPaletteOpen,
  notificationsOpen,
  setNotificationsOpen,
  redeemOpen,
  setRedeemOpen,
  basketOpen,
  setBasketOpen,
  onLeave,
  leaving,
  onboardingOpen,
  closeOnboarding,
  tourOpen,
  closeTour,
  reportOpen,
  reportRequested,
  setReportRequested,
  reportQuery,
  finishReport,
  ackReportIfNeeded,
  acking,
  catchingUp,
  vaultCartOpen,
  setVaultCartOpen,
  instantSellOpen,
  setInstantSellOpen,
}: ShellContentProps) {
  const basket = useBasket()
  const vaultCart = useVaultCart()
  return (
    <div className="flex min-h-screen flex-col">
      <header className="sticky top-0 z-40">
        <TopBar
          bootstrap={bootstrap}
          status={status}
          me={me}
          worldTime={worldTime}
          connection={connection}
          unreadCount={unreadCount}
          basketCount={basket.count}
          vaultCartCount={vaultCart.totalUnits}
          onOpenVaultCart={() => setVaultCartOpen(true)}
          onOpenNav={() => setNavOpen(true)}
          onOpenPalette={() => setPaletteOpen(true)}
          onOpenNotifications={() => setNotificationsOpen(true)}
          onOpenRedeem={() => setRedeemOpen(true)}
          onOpenBasket={() => setBasketOpen(true)}
          onOpenReport={() => setReportRequested(true)}
          onOpenInstantSell={() => setInstantSellOpen(true)}
        />
        {railVariant && <CategoryRail categories={bootstrap?.categories} variant={railVariant} />}
      </header>

      <TickerStrip status={status} worldTime={worldTime} />

      <QuestTracker />

      <main className="min-h-[60vh] flex-1">
        <Suspense fallback={<RouteSkeleton />}>
          <Outlet />
        </Suspense>
      </main>

      <footer className="mt-8 border-t border-line px-4 py-6 lg:px-6">
        <p className="mx-auto max-w-[1720px] text-[11px] leading-relaxed text-text3">
          VAULT730 is a private, non-commercial fan project with no affiliation with Valve or
          CS.MONEY. Item names and imagery © Valve. Catalog data by ByMykel/CSGO-API (MIT). “Steam
          Price” is a simulated reference price, not the Steam Community Market price. No real money,
          no real trades — every amount shown is simulated.
        </p>
      </footer>

      <MobileNavDrawer
        open={navOpen}
        onClose={() => setNavOpen(false)}
        me={me}
        onLeave={onLeave}
        leaving={leaving}
        bootstrap={bootstrap}
        status={status}
        worldTime={worldTime}
        onOpenPalette={() => setPaletteOpen(true)}
        onOpenInstantSell={() => setInstantSellOpen(true)}
      />
      <NotificationsDrawer
        open={notificationsOpen}
        onClose={() => setNotificationsOpen(false)}
        notifications={me.recent_notifications}
        readIds={readIds}
        onMarkRead={onMarkRead}
        onMarkAllRead={onMarkAllRead}
      />
      <RedeemCodeModal open={redeemOpen} onClose={() => setRedeemOpen(false)} />
      <BasketDrawer open={basketOpen} onClose={() => setBasketOpen(false)} />
      <VaultCartDrawer open={vaultCartOpen} onClose={() => setVaultCartOpen(false)} />
      <InstantSellModal open={instantSellOpen} onClose={() => setInstantSellOpen(false)} />
      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        onRedeem={() => {
          setPaletteOpen(false)
          setRedeemOpen(true)
        }}
      />
      <OnboardingModal open={onboardingOpen} profileName={me.name} onClose={closeOnboarding} />
      <FirstStepsTour open={tourOpen} onClose={closeTour} />
      <OfflineReportModal
        open={reportOpen}
        onClose={finishReport}
        report={reportQuery.data?.report}
        loading={reportRequested && !catchingUp && reportQuery.isLoading && !reportQuery.data}
        error={reportQuery.isError ? reportQuery.error : null}
        onRetry={() => void reportQuery.refetch()}
        onAck={ackReportIfNeeded}
        acking={acking}
      />
      {catchingUp && <CatchupOverlay profileName={me.name} progress={status.catchup_progress} />}
    </div>
  )
}
