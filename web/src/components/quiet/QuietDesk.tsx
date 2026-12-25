import { Suspense, useMemo, useRef, useState } from 'react'
import { EyeOff, Handshake, History, Inbox, Radio, ShieldCheck } from 'lucide-react'

import { isApiError } from '../../api/client'
import type { QuietDeal, QuietIndication, QuietLedgerEntry } from '../../api/types'
import { useContacts } from '../../hooks/queries'
import {
  useQuietCounterparties,
  useQuietDeals,
  useQuietExposure,
  useQuietHistory,
  useQuietIndications,
} from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatRateBps } from '../../lib/format'
import { lazyNamed } from '../../lib/lazyNamed'
import { Avatar } from '../ui/Avatar'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { PageTabs } from '../ui/Tabs'
import { SectionSkeleton } from '../layout/RouteSkeleton'
import type {
  QuietBuilderRequest,
  QuietBuilderSpec,
  QuietDealBuilderProps,
} from './QuietDealBuilder'
import { QuietExposureGauge } from './QuietExposureGauge'
import { QuietLockedState } from './QuietLockedState'

const QuietIndicationsPanel = lazyNamed<{
  indications: QuietIndication[]
  loading: boolean
  error: unknown
  onRetry: () => void
  refreshing?: boolean
  nowMs: number
  onOpen: (indication: QuietIndication) => void
}>(() => import('./QuietIndicationsPanel'), 'QuietIndicationsPanel')
const QuietDealBuilder = lazyNamed<QuietDealBuilderProps>(
  () => import('./QuietDealBuilder'),
  'QuietDealBuilder',
)
const QuietDealsPanel = lazyNamed<{
  profileId: string
  deals: QuietDeal[]
  loading: boolean
  error: unknown
  onRetry: () => void
  nowMs: number
  onCounter: (deal: QuietDeal) => void
}>(() => import('./QuietDealsPanel'), 'QuietDealsPanel')
const QuietHistoryPanel = lazyNamed<{
  entries: QuietLedgerEntry[]
  loading: boolean
  error: unknown
  onRetry: () => void
  refreshing?: boolean
}>(() => import('./QuietHistoryPanel'), 'QuietHistoryPanel')

type QuietTab = 'indications' | 'builder' | 'offers' | 'history'

export interface QuietDeskProps {
  profileId: string
}

export function QuietDesk({ profileId }: QuietDeskProps) {
  const contactsQuery = useContacts()
  const exposureQuery = useQuietExposure(true)
  const worldTimeMs = useWorldNow()
  const [tab, setTab] = useState<QuietTab>('indications')
  const requestKey = useRef(1)
  const [builderRequest, setBuilderRequest] = useState<QuietBuilderRequest>({
    key: 0,
    mode: 'general',
  })

  const error = exposureQuery.error
  const lockedError =
    isApiError(error) && ['contact_locked', 'trust_too_low'].includes(error.code) ? error : null
  const unlocked = exposureQuery.isSuccess

  const indicationsQuery = useQuietIndications(unlocked)
  const counterpartiesQuery = useQuietCounterparties(unlocked)
  const dealsQuery = useQuietDeals(undefined, unlocked)
  const historyQuery = useQuietHistory(unlocked)

  const cipher = useMemo(
    () => (contactsQuery.data?.items ?? []).find((contact) => contact.id === 'cipher_nowak'),
    [contactsQuery.data?.items],
  )
  const quietPerks = useMemo(
    () =>
      (cipher?.perks ?? [])
        .filter((perk) => perk.id === 'quiet_desk' || perk.feature_tags.includes('quiet_desk'))
        .sort((a, b) => a.level - b.level),
    [cipher],
  )
  const activeCutPerk = useMemo(
    () => [...quietPerks].reverse().find((perk) => perk.unlocked && perk.params.cut_bps != null),
    [quietPerks],
  )
  const cutBps = activeCutPerk?.params.cut_bps ?? 400

  const openBuilder = (request: QuietBuilderSpec) => {
    setBuilderRequest({ ...request, key: requestKey.current++ } as QuietBuilderRequest)
    setTab('builder')
  }

  const handleIndication = (indication: QuietIndication) => {
    openBuilder({ mode: 'indication', indication })
  }

  const handleCounterDeal = (deal: QuietDeal) => {
    openBuilder({ mode: 'counter', deal })
  }

  const handleDone = () => {
    setTab('offers')
    setBuilderRequest({ key: requestKey.current++, mode: 'general' })
  }

  if (lockedError) {
    return <QuietLockedState error={lockedError} cipher={cipher} />
  }
  if (exposureQuery.isError) {
    return <ErrorState error={exposureQuery.error} onRetry={() => void exposureQuery.refetch()} />
  }
  if (exposureQuery.isLoading || !exposureQuery.data) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={4} label="Checking Cipher’s clearance and Quiet Desk exposure…" />
      </div>
    )
  }

  const exposure = exposureQuery.data
  const indications = indicationsQuery.data?.items ?? []
  const counterparts = counterpartiesQuery.data?.items ?? []
  const deals = dealsQuery.data?.items ?? []
  const history = historyQuery.data?.items ?? []
  const openDeals = deals.filter((deal) => ['pending_partner', 'countered', 'pending_profile'].includes(deal.status)).length

  const tabs = [
    { id: 'indications' as const, label: 'Quiet bids & asks', count: indications.length },
    { id: 'builder' as const, label: 'Quiet deal builder' },
    { id: 'offers' as const, label: 'Offers & counteroffers', count: openDeals },
    { id: 'history' as const, label: 'My quiet history', count: history.length },
  ]

  return (
    <div className="space-y-4">
      <div className="grid gap-4 xl:grid-cols-[minmax(0,360px)_minmax(0,1fr)]">
        <Panel tone="lavender" className="relative overflow-hidden">
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0 opacity-70"
            style={{
              background:
                'radial-gradient(120% 100% at 0% 0%, rgba(128,108,245,0.14), transparent 60%), radial-gradient(90% 90% at 100% 100%, rgba(183,167,255,0.08), transparent 65%)',
            }}
          />
          <div className="relative space-y-3">
            <div className="flex items-start gap-3">
              {cipher ? (
                <Avatar
                  initials={cipher.avatar.initials}
                  color={cipher.avatar.color}
                  accent={cipher.avatar.accent}
                  size="lg"
                  label={cipher.name}
                />
              ) : (
                <Avatar initials="CN" color="#3a2c55" accent="#c084fc" size="lg" />
              )}
              <div className="min-w-0">
                <p className="micro-label text-lavender/80">Cipher’s Quiet Desk</p>
                <h2 className="mt-0.5 font-display text-lg leading-tight font-bold tracking-tight text-text">
                  {cipher?.name ?? 'Tomasz “Cipher” Nowak'}
                </h2>
                <p className="mt-0.5 text-body-lg text-text2">{cipher?.role ?? 'Private broker; owns the Quiet Desk'}</p>
                <div className="mt-2 flex flex-wrap gap-1.5">
                  <Badge tone="lavender">Cipher trust L{cipher?.level ?? 1}</Badge>
                  <Badge tone="info">Your cut {formatRateBps(cutBps, 1)}</Badge>
                  {exposure.penalty_bps > 0 && (
                    <Badge tone="warn">Penalty +{formatRateBps(exposure.penalty_bps, 1)}</Badge>
                  )}
                </div>
              </div>
            </div>
            <div className="grid grid-cols-3 gap-2 text-center">
              <div className="rounded-card border border-line bg-bg/50 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Trust level</p>
                <p className="num mt-0.5 text-sm font-semibold text-text">L{cipher?.level ?? 1}</p>
              </div>
              <div className="rounded-card border border-line bg-bg/50 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Broker cut</p>
                <p className="num mt-0.5 text-sm font-semibold text-lavender">{formatRateBps(cutBps, 1)}</p>
              </div>
              <div className="rounded-card border border-line bg-bg/50 px-2 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Leaks</p>
                <p className="num mt-0.5 text-sm font-semibold text-text">{exposure.leak_count}</p>
              </div>
            </div>
            <p className="text-micro leading-relaxed text-text3">
              Cut is charged on both sides’ FVM and falls with Cipher trust: 4.0% → 3.5% → 3.0% → 2.5% → 2.0%.
            </p>
          </div>
        </Panel>

        <Panel
          title="Exposure & leak risk"
          subtitle="Quiet trades stay off the public tape — leaks are the only way they surface"
          icon={<ShieldCheck className="size-4" />}
          tone="lavender-dim"
        >
          <QuietExposureGauge exposure={exposure} />
        </Panel>
      </div>

      <div className="flex flex-col gap-2 rounded-card border border-line bg-surface/60 px-4 py-3 lg:flex-row lg:items-center lg:justify-between">
        <p className="flex items-start gap-2 text-body-lg leading-relaxed text-text2">
          <EyeOff className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
          <span>
            <span className="font-semibold text-text">No public print, no leak unless Cipher’s books slip.</span>{' '}
            Quiet settlements never appear on the Global Tape, Steam Price, FVM, candles, public SSE or other
            profiles’ views. Accepted deals cost Cipher’s cut from Vault Balance, raise Exposure and carry a
            deterministic leak chance (Rumor → Whale Watch → Exposé). High Exposure triggers cooling-off.
          </span>
        </p>
        <Badge tone="lavender" className="w-fit shrink-0 gap-1">
          <EyeOff className="size-3" aria-hidden /> Private to your profile
        </Badge>
      </div>

      <PageTabs
        items={tabs}
        value={tab}
        onChange={setTab}
        variant="underline"
        ariaLabel="Quiet Desk sections"
      />

      <Suspense fallback={<SectionSkeleton label="Loading Quiet Desk section…" />}>
        {tab === 'indications' && (
          <QuietIndicationsPanel
            indications={indications}
            loading={indicationsQuery.isLoading}
            error={indicationsQuery.error}
            onRetry={() => void indicationsQuery.refetch()}
            refreshing={indicationsQuery.isFetching}
            nowMs={worldTimeMs}
            onOpen={handleIndication}
          />
        )}
        {tab === 'builder' && (
          <QuietDealBuilder
            key={builderRequest.key}
            request={builderRequest}
            counterparties={counterparts}
            counterpartiesLoading={counterpartiesQuery.isLoading}
            coolingOff={exposure.cooling_off}
            worldTimeMs={worldTimeMs}
            onDone={handleDone}
          />
        )}
        {tab === 'offers' && (
          <QuietDealsPanel
            profileId={profileId}
            deals={deals}
            loading={dealsQuery.isLoading}
            error={dealsQuery.error}
            onRetry={() => void dealsQuery.refetch()}
            nowMs={worldTimeMs}
            onCounter={handleCounterDeal}
          />
        )}
        {tab === 'history' && (
          <QuietHistoryPanel
            entries={history}
            loading={historyQuery.isLoading}
            error={historyQuery.error}
            onRetry={() => void historyQuery.refetch()}
            refreshing={historyQuery.isFetching}
          />
        )}
      </Suspense>

      <div className="flex flex-wrap gap-2 text-micro text-text3">
        <span className="inline-flex items-center gap-1">
          <Radio className="size-3" aria-hidden /> {indications.length} live indications
        </span>
        <span className="inline-flex items-center gap-1">
          <Handshake className="size-3" aria-hidden /> {counterparts.length} private books
        </span>
        <span className="inline-flex items-center gap-1">
          <Inbox className="size-3" aria-hidden /> {openDeals} open offers
        </span>
        <span className="inline-flex items-center gap-1">
          <History className="size-3" aria-hidden /> {history.length} private settlements
        </span>
      </div>
    </div>
  )
}
