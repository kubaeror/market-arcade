import { Suspense, useMemo, useState, type ReactNode } from 'react'
import { Outlet } from 'react-router-dom'

import type {
  BootstrapResponse,
  MeResponse,
  OfflineReport,
  WorldStatusResponse,
} from '../../api/types'
import { useBasket } from '../../context/basket'
import { useVaultCart } from '../../context/vaultCart'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import type { useOfflineReport } from '../../hooks/queries'
import type { ConnectionState } from '../../hooks/useEventStream'
import { lazyNamed } from '../../lib/lazyNamed'
import { QuestTracker } from '../quests/QuestTracker'
import { CategoryRail } from './CategoryRail'
import { RouteSkeleton } from './RouteSkeleton'
import { TickerStrip } from './TickerStrip'
import { TopBar } from './TopBar'

const BasketDrawer = lazyNamed<{ open: boolean; onClose: () => void }>(
  () => import('./BasketDrawer'),
  'BasketDrawer',
)
const CatchupOverlay = lazyNamed<{
  profileName: string
  progress: WorldStatusResponse['catchup_progress']
}>(() => import('./CatchupOverlay'), 'CatchupOverlay')
const CommandPalette = lazyNamed<{
  open: boolean
  onClose: () => void
  onRedeem: () => void
}>(() => import('./CommandPalette'), 'CommandPalette')
const FirstStepsTour = lazyNamed<{ open: boolean; onClose: () => void }>(
  () => import('./FirstStepsTour'),
  'FirstStepsTour',
)
const InstantSellModal = lazyNamed<{ open: boolean; onClose: () => void }>(
  () => import('./InstantSellModal'),
  'InstantSellModal',
)
const MobileNavDrawer = lazyNamed<{
  open: boolean
  onClose: () => void
  me: MeResponse | undefined
  onLeave: () => void
  leaving: boolean
  bootstrap?: BootstrapResponse
  status?: WorldStatusResponse
  worldTime?: number
  onOpenPalette?: () => void
  onOpenInstantSell?: () => void
}>(() => import('./MobileNavDrawer'), 'MobileNavDrawer')
const NotificationsDrawer = lazyNamed<{
  open: boolean
  onClose: () => void
  notifications: MeResponse['recent_notifications']
  readIds: number[]
  onMarkRead: (id: number) => void
  onMarkAllRead: (ids: number[]) => void
}>(() => import('./NotificationsDrawer'), 'NotificationsDrawer')
const OfflineReportModal = lazyNamed<{
  open: boolean
  onClose: () => void
  report: OfflineReport | null | undefined
  loading: boolean
  error: unknown
  onRetry: () => void
  onAck: () => void
  acking: boolean
  names?: ReadonlyMap<string, string>
}>(() => import('./OfflineReportModal'), 'OfflineReportModal')
const OnboardingModal = lazyNamed<{
  open: boolean
  profileName: string
  onClose: () => void
}>(() => import('./OnboardingModal'), 'OnboardingModal')
const RedeemCodeModal = lazyNamed<{ open: boolean; onClose: () => void }>(
  () => import('./RedeemCodeModal'),
  'RedeemCodeModal',
)
const VaultCartDrawer = lazyNamed<{ open: boolean; onClose: () => void }>(
  () => import('../vault/VaultCartDrawer'),
  'VaultCartDrawer',
)

/** Mounts an overlay chunk only after its first open, then keeps it mounted so
 * close/reopen internal state (filters, forms) matches the eager behaviour. */
function useEverOpened(open: boolean): boolean {
  const [opened, setOpened] = useState(open)
  if (open && !opened) {
    setOpened(true)
  }
  return open || opened
}

function OverlaySlot({ mounted, children }: { mounted: boolean; children: ReactNode }) {
  if (!mounted) {
    return null
  }
  return <Suspense fallback={null}>{children}</Suspense>
}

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
  const navMounted = useEverOpened(navOpen)
  const paletteMounted = useEverOpened(paletteOpen)
  const notificationsMounted = useEverOpened(notificationsOpen)
  const redeemMounted = useEverOpened(redeemOpen)
  const basketMounted = useEverOpened(basketOpen)
  const vaultCartMounted = useEverOpened(vaultCartOpen)
  const instantSellMounted = useEverOpened(instantSellOpen)
  const onboardingMounted = useEverOpened(onboardingOpen)
  const tourMounted = useEverOpened(tourOpen)
  const reportMounted = useEverOpened(reportOpen)
  const catchupMounted = useEverOpened(catchingUp)
  const offlineReport = reportQuery.data?.report
  const reportSkus = useMemo(
    () => [
      ...(offlineReport?.fills ?? []).map((fill) => fill.sku),
      ...(offlineReport?.quiet_leaks ?? []).map((leak) => leak.sku),
    ],
    [offlineReport?.fills, offlineReport?.quiet_leaks],
  )
  const reportNames = useCatalogNames(reportSkus)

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

      <OverlaySlot mounted={navMounted}>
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
      </OverlaySlot>
      <OverlaySlot mounted={notificationsMounted}>
        <NotificationsDrawer
          open={notificationsOpen}
          onClose={() => setNotificationsOpen(false)}
          notifications={me.recent_notifications}
          readIds={readIds}
          onMarkRead={onMarkRead}
          onMarkAllRead={onMarkAllRead}
        />
      </OverlaySlot>
      <OverlaySlot mounted={redeemMounted}>
        <RedeemCodeModal open={redeemOpen} onClose={() => setRedeemOpen(false)} />
      </OverlaySlot>
      <OverlaySlot mounted={basketMounted}>
        <BasketDrawer open={basketOpen} onClose={() => setBasketOpen(false)} />
      </OverlaySlot>
      <OverlaySlot mounted={vaultCartMounted}>
        <VaultCartDrawer open={vaultCartOpen} onClose={() => setVaultCartOpen(false)} />
      </OverlaySlot>
      <OverlaySlot mounted={instantSellMounted}>
        <InstantSellModal open={instantSellOpen} onClose={() => setInstantSellOpen(false)} />
      </OverlaySlot>
      <OverlaySlot mounted={paletteMounted}>
        <CommandPalette
          open={paletteOpen}
          onClose={() => setPaletteOpen(false)}
          onRedeem={() => {
            setPaletteOpen(false)
            setRedeemOpen(true)
          }}
        />
      </OverlaySlot>
      <OverlaySlot mounted={onboardingMounted}>
        <OnboardingModal open={onboardingOpen} profileName={me.name} onClose={closeOnboarding} />
      </OverlaySlot>
      <OverlaySlot mounted={tourMounted}>
        <FirstStepsTour open={tourOpen} onClose={closeTour} />
      </OverlaySlot>
      <OverlaySlot mounted={reportMounted}>
        <OfflineReportModal
          open={reportOpen}
          onClose={finishReport}
          report={reportQuery.data?.report}
          loading={reportRequested && !catchingUp && reportQuery.isLoading && !reportQuery.data}
          error={reportQuery.isError ? reportQuery.error : null}
          onRetry={() => void reportQuery.refetch()}
          onAck={ackReportIfNeeded}
          acking={acking}
          names={reportNames}
        />
      </OverlaySlot>
      <OverlaySlot mounted={catchupMounted}>
        {catchingUp && <CatchupOverlay profileName={me.name} progress={status.catchup_progress} />}
      </OverlaySlot>
    </div>
  )
}
