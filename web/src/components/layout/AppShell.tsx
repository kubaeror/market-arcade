import { useEffect, useMemo, useState } from 'react'
import { Navigate, useLocation, useNavigate } from 'react-router-dom'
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
import { BasketProvider } from '../../context/BasketContext'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { readJson, readString, removeString, writeJson, writeString } from '../../lib/storage'
import { ErrorState } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ShellContent } from './ShellContent'

export function FullScreenLoader({ label }: { label: string }) {
  return (
    <div className="flex min-h-screen flex-col items-center justify-center gap-4 bg-canvas p-6">
      <div className="relative flex size-16 items-center justify-center rounded-2xl border border-purple/35 bg-surface shadow-[0_0_50px_-18px_rgba(128,108,245,0.8)]">
        <img src="/vault-mark.svg" alt="" className="size-11" />
        <span className="absolute inset-0 animate-ping rounded-2xl border border-purple/25" aria-hidden />
      </div>
      <div className="text-center">
        <p className="font-display text-lg font-extrabold tracking-tight">
          VAULT<span className="text-lavender-dim">730</span>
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
  useHeartbeat(Boolean(me && activeSession), bootstrap.data?.clock.heartbeat_seconds ?? 10)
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
  const [instantSellOpen, setInstantSellOpen] = useState(false)
  const [onboardingOpen, setOnboardingOpen] = useState(false)
  const [onboardingCheckedId, setOnboardingCheckedId] = useState<string | null>(null)
  const [tourOpen, setTourOpen] = useState(false)

  // Storefront cart/redeem/onboarding shortcuts can be triggered from pages.
  useEffect(() => {
    const onOpenCart = () => setVaultCartOpen(true)
    const onOpenRedeem = () => setRedeemOpen(true)
    const onOpenOnboarding = () => setOnboardingOpen(true)
    const onOpenTour = () => setTourOpen(true)
    const onOpenInstantSell = () => setInstantSellOpen(true)
    window.addEventListener('vault:open-cart', onOpenCart)
    window.addEventListener('vault:open-redeem', onOpenRedeem)
    window.addEventListener('vault:open-onboarding', onOpenOnboarding)
    window.addEventListener('vault:open-tour', onOpenTour)
    window.addEventListener('vault:open-instant-sell', onOpenInstantSell)
    return () => {
      window.removeEventListener('vault:open-cart', onOpenCart)
      window.removeEventListener('vault:open-redeem', onOpenRedeem)
      window.removeEventListener('vault:open-onboarding', onOpenOnboarding)
      window.removeEventListener('vault:open-tour', onOpenTour)
      window.removeEventListener('vault:open-instant-sell', onOpenInstantSell)
    }
  }, [])

  // Notification read state is persisted server-side; localStorage is only an
  // offline/error fallback keyed per profile.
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

  const persistReadState = (profileId: string, ids: number[]) => {
    setReadState({ profileId, ids })
  }
  const persistLocalFallback = (profileId: string, ids: number[]) => {
    writeJson(`vault_notif_read_${profileId}`, ids)
  }
  const refreshNotifications = () => {
    void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  }
  const markRead = (id: number) => {
    if (!me) {
      return
    }
    const base = readState.profileId === me.id ? readIds : readJson<number[]>(`vault_notif_read_${me.id}`, [])
    const next = [...new Set([...base, id])]
    persistReadState(me.id, next)
    worldApi
      .markNotificationRead(id)
      .then(refreshNotifications)
      .catch(() => persistLocalFallback(me.id, next))
  }
  const markAllRead = (ids: number[]) => {
    if (!me) {
      return
    }
    const base =
      readState.profileId === me.id ? readIds : readJson<number[]>(`vault_notif_read_${me.id}`, [])
    const next = [...new Set([...base, ...ids])]
    persistReadState(me.id, next)
    worldApi
      .markNotificationsRead({ all: true })
      .then(refreshNotifications)
      .catch(() => persistLocalFallback(me.id, next))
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
  const closeTour = () => {
    if (me) {
      writeString(`vault_tour_done_${me.id}`, '1', 'local')
    }
    setTourOpen(false)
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
    if (
      reportRequested &&
      !catchingUp &&
      !onboardingOpen &&
      (reportQuery.isSuccess || reportQuery.isError)
    ) {
      setReportOpen(true)
    }
  }, [
    reportRequested,
    catchingUp,
    onboardingOpen,
    reportQuery.isSuccess,
    reportQuery.isError,
  ])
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
      : location.pathname.startsWith('/trade')
        ? 'trade'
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
          tourOpen={tourOpen}
          closeTour={closeTour}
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
          instantSellOpen={instantSellOpen}
          setInstantSellOpen={setInstantSellOpen}
        />
      </BasketProvider>
    </VaultCartProvider>
  )
}
