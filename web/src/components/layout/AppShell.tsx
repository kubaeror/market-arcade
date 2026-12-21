import { Suspense, useEffect, useMemo, useState } from 'react'
import { Navigate, Outlet, useLocation, useNavigate } from 'react-router-dom'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { RefreshCw } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { worldApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import {
  useBootstrap,
  useLeaveSession,
  useMe,
  useOfflineReport,
  useWorldStatus,
} from '../../hooks/queries'
import { useEventStreamState } from '../../hooks/useEventStream'
import { useHeartbeat } from '../../hooks/useHeartbeat'
import { useWorldClock } from '../../hooks/useWorldClock'
import { BasketProvider, useBasket } from '../../context/BasketContext'
import { VaultCartProvider, useVaultCart } from '../../context/VaultCartContext'
import { readJson, readString, removeString, writeJson, writeString } from '../../lib/storage'
import { ErrorState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { BasketDrawer } from './BasketDrawer'
import { VaultCartDrawer } from '../vault/VaultCartDrawer'
import { CategoryRail } from './CategoryRail'
import { CatchupOverlay } from './CatchupOverlay'
import { CommandPalette } from './CommandPalette'
import { MobileNavDrawer } from './MobileNavDrawer'
import { NotificationsDrawer } from './NotificationsDrawer'
import { OfflineReportModal } from './OfflineReportModal'
import { OnboardingModal } from './OnboardingModal'
import { RedeemCodeModal } from './RedeemCodeModal'
import { TickerStrip } from './TickerStrip'
import { TopBar } from './TopBar'
import { QuestTracker } from '../quests/QuestTracker'
import { RouteSkeleton } from './RouteSkeleton'

export function FullScreenLoader({ label }: { label: string }) {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-4 p-6">
      <div className="relative flex size-16 items-center justify-center rounded-2xl border border-gold/30 bg-surface shadow-[0_0_50px_-18px_rgba(245,196,81,0.7)]">
        <img src="/vault-mark.svg" alt="" className="size-11" />
        <span className="absolute inset-0 animate-ping rounded-2xl border border-gold/20" aria-hidden />
      </div>
      <div className="text-center">
        <p className="font-display text-lg font-bold tracking-tight">
          VAULT<span className="text-gold">730</span>
        </p>
        <p className="mt-1 flex items-center justify-center gap-2 text-xs text-text3" role="status">
          <RefreshCw className="size-3.5 animate-spin" aria-hidden /> {label}
        </p>
      </div>
    </div>
  )
}

export function AppShell() {
  const location = useLocation()
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const toast = useToast()
  const bootstrap = useBootstrap()
  const statusQuery = useWorldStatus()
  const sessionHint = Boolean(
    statusQuery.data ? statusQuery.data.active_session : bootstrap.data?.active_session,
  )
  const meQuery = useMe(sessionHint)
  const status = statusQuery.data
  const me = meQuery.data

  const activeSession = status?.active_session ?? null
  useHeartbeat(
    Boolean(me && activeSession),
    bootstrap.data?.clock.heartbeat_seconds ?? 10,
  )
  const worldTime = useWorldClock(
    status?.world_time_ms,
    status?.speed ?? 1,
    Boolean(activeSession),
    Boolean(status?.catching_up),
  )
  const { connection } = useEventStreamState()

  const [navOpen, setNavOpen] = useState(false)
  const [paletteOpen, setPaletteOpen] = useState(false)
  const [notificationsOpen, setNotificationsOpen] = useState(false)
  const [redeemOpen, setRedeemOpen] = useState(false)
  const [basketOpen, setBasketOpen] = useState(false)
  const [vaultCartOpen, setVaultCartOpen] = useState(false)

  // Storefront cart/redeem shortcuts can be triggered from pages and modals.
  const [onboardingOpen, setOnboardingOpen] = useState(false)
  useEffect(() => {
    const onOpenCart = () => setVaultCartOpen(true)
    const onOpenRedeem = () => setRedeemOpen(true)
    const onOpenOnboarding = () => setOnboardingOpen(true)
    window.addEventListener('vault:open-cart', onOpenCart)
    window.addEventListener('vault:open-redeem', onOpenRedeem)
    window.addEventListener('vault:open-onboarding', onOpenOnboarding)
    return () => {
      window.removeEventListener('vault:open-cart', onOpenCart)
      window.removeEventListener('vault:open-redeem', onOpenRedeem)
      window.removeEventListener('vault:open-onboarding', onOpenOnboarding)
    }
  }, [])
  const [onboardingCheckedId, setOnboardingCheckedId] = useState<string | null>(null)

  // Notification read state is local (the API exposes recent notifications but
  // no mark-read route yet); keyed per profile in localStorage.
  const [readState, setReadState] = useState<{ profileId: string; ids: number[] }>({
    profileId: '',
    ids: [],
  })
  const readIds = useMemo(() => {
    if (!me) {
      return []
    }
    if (readState.profileId === me.id) {
      return readState.ids
    }
    return readJson<number[]>(`vault_notif_read_${me.id}`, [])
  }, [me, readState])
  const unreadCount = useMemo(() => {
    if (!me) {
      return 0
    }
    const set = new Set(readIds)
    return me.recent_notifications.filter((item) => !item.read && !set.has(item.id)).length
  }, [me, readIds])

  const persistRead = (ids: number[]) => {
    if (!me) {
      return
    }
    setReadState({ profileId: me.id, ids })
    writeJson(`vault_notif_read_${me.id}`, ids)
  }
  const markRead = (id: number) => {
    if (!me) {
      return
    }
    if (readState.profileId !== me.id) {
      const initial = readJson<number[]>(`vault_notif_read_${me.id}`, [])
      persistRead([...new Set([...initial, id])])
    } else if (!readIds.includes(id)) {
      persistRead([...readIds, id])
    }
  }
  const markAllRead = (ids: number[]) => {
    if (!me) {
      return
    }
    persistRead([...new Set([...readIds, ...ids])])
  }

  // Onboarding: show once per profile on first visit to the app shell.
  useEffect(() => {
    if (!me || onboardingCheckedId === me.id) {
      return
    }
    setOnboardingCheckedId(me.id)
    if (readString(`vault_onboarding_done_${me.id}`, 'local') !== '1') {
      setOnboardingOpen(true)
    }
  }, [me, onboardingCheckedId])

  const closeOnboarding = () => {
    if (me) {
      writeString(`vault_onboarding_done_${me.id}`, '1', 'local')
    }
    setOnboardingOpen(false)
  }

  // Offline report entry point (auto after catch-up or from profile menu).
  const [reportRequested, setReportRequested] = useState(false)
  const [reportFlagChecked, setReportFlagChecked] = useState(false)
  const catchingUp = Boolean(status?.catching_up)
  useEffect(() => {
    if (!me || reportFlagChecked) {
      return
    }
    setReportFlagChecked(true)
    if (readString(`vault_report_pending_${me.id}`, 'session')) {
      setReportRequested(true)
    }
  }, [me, reportFlagChecked])
  const reportQuery = useOfflineReport(reportRequested && !catchingUp && Boolean(me))
  const [reportOpen, setReportOpen] = useState(false)
  useEffect(() => {
    if (reportRequested && !catchingUp && (reportQuery.isSuccess || reportQuery.isError)) {
      setReportOpen(true)
    }
  }, [reportRequested, catchingUp, reportQuery.isSuccess, reportQuery.isError])
  const ackReport = useMutation({
    mutationFn: () => worldApi.ackOfflineReport(),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    },
  })
  const finishReport = () => {
    setReportOpen(false)
    setReportRequested(false)
    if (me) {
      removeString(`vault_report_pending_${me.id}`, 'session')
    }
  }
  const ackReportIfNeeded = () => {
    const report = reportQuery.data?.report
    if (report && !report.acknowledged && !ackReport.isPending) {
      ackReport.mutate()
    }
  }

  // Leave session from the mobile navigation drawer.
  const leaveSession = useLeaveSession()
  const handleLeave = () => {
    leaveSession.mutate(undefined, {
      onSuccess: () => {
        setNavOpen(false)
        toast.info('Session ended. The world is paused at x1.', 'Left session')
        navigate('/profiles')
      },
      onError: (error) => toast.error(errorMessage(error), 'Could not leave session'),
    })
  }

  // Global command palette shortcut (⌘K / Ctrl+K).
  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key.toLowerCase() === 'k') {
        event.preventDefault()
        setPaletteOpen((open) => !open)
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [])

  if (statusQuery.isError && !status) {
    return (
      <div className="mx-auto flex min-h-screen max-w-xl items-center justify-center px-4">
        <ErrorState
          error={statusQuery.error}
          title="World server unavailable"
          onRetry={() => void statusQuery.refetch()}
        />
      </div>
    )
  }

  if (!status) {
    return <FullScreenLoader label="Connecting to the world…" />
  }

  if (!status.active_session) {
    if (statusQuery.isFetching) {
      return <FullScreenLoader label="Syncing session…" />
    }
    return <Navigate to="/profiles" replace />
  }

  if (meQuery.isError && !me) {
    return <Navigate to="/profiles" replace />
  }

  if (!me) {
    return <FullScreenLoader label="Loading your profile…" />
  }

  const railVariant = location.pathname.startsWith('/vault')
    ? 'vault'
    : location.pathname.startsWith('/market')
      ? 'market'
      : null

  return (
    <VaultCartProvider profileId={me.id}>
      <BasketProvider profileId={me.id}>
        <ShellContent
        me={me}
        bootstrap={bootstrap.data}
        status={status}
        worldTime={worldTime}
        connection={connection}
        unreadCount={unreadCount}
        readIds={readIds}
        onMarkRead={markRead}
        onMarkAllRead={markAllRead}
        railVariant={railVariant}
        navOpen={navOpen}
        setNavOpen={setNavOpen}
        paletteOpen={paletteOpen}
        setPaletteOpen={setPaletteOpen}
        notificationsOpen={notificationsOpen}
        setNotificationsOpen={setNotificationsOpen}
        redeemOpen={redeemOpen}
        setRedeemOpen={setRedeemOpen}
        basketOpen={basketOpen}
        setBasketOpen={setBasketOpen}
        onLeave={handleLeave}
        leaving={leaveSession.isPending}
        onboardingOpen={onboardingOpen}
        closeOnboarding={closeOnboarding}
        reportOpen={reportOpen}
        reportRequested={reportRequested}
        setReportRequested={setReportRequested}
        reportQuery={reportQuery}
        finishReport={finishReport}
        ackReportIfNeeded={ackReportIfNeeded}
        acking={ackReport.isPending}
        catchingUp={catchingUp}
        vaultCartOpen={vaultCartOpen}
        setVaultCartOpen={setVaultCartOpen}
        />
      </BasketProvider>
    </VaultCartProvider>
  )
}

interface ShellContentProps {
  me: NonNullable<ReturnType<typeof useMe>['data']>
  bootstrap: ReturnType<typeof useBootstrap>['data']
  status: NonNullable<ReturnType<typeof useWorldStatus>['data']>
  worldTime: number
  connection: ReturnType<typeof useEventStreamState>['connection']
  unreadCount: number
  readIds: number[]
  onMarkRead: (id: number) => void
  onMarkAllRead: (ids: number[]) => void
  railVariant: 'market' | 'vault' | null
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
}

function ShellContent({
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
        />
        {railVariant && (
          <CategoryRail categories={bootstrap?.categories} variant={railVariant} />
        )}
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
        bootstrap={bootstrap ?? undefined}
        status={status}
        worldTime={worldTime}
        onOpenPalette={() => setPaletteOpen(true)}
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
      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        onRedeem={() => {
          setPaletteOpen(false)
          setRedeemOpen(true)
        }}
      />
      <OnboardingModal
        open={onboardingOpen}
        profileName={me.name}
        onClose={closeOnboarding}
      />
      <OfflineReportModal
        open={reportOpen}
        onClose={finishReport}
        report={reportQuery.data?.report}
        loading={
          reportRequested && !catchingUp && reportQuery.isLoading && !reportQuery.data
        }
        error={reportQuery.isError ? reportQuery.error : null}
        onRetry={() => void reportQuery.refetch()}
        onAck={ackReportIfNeeded}
        acking={acking}
      />
      {catchingUp && (
        <CatchupOverlay
          profileName={me.name}
          progress={status.catchup_progress}
        />
      )}
    </div>
  )
}
