import { Suspense, useCallback, useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { ArrowLeftRight, Gavel, History, Inbox, ShieldAlert, Target, Vault } from 'lucide-react'

import { isApiError } from '../../api/client'
import type { ExchangeOffer } from '../../api/types'
import type { HistoryPanelProps } from '../../components/exchange/HistoryPanel'
import type { OfferInboxProps } from '../../components/exchange/OfferInbox'
import type { ExchangeDraft, TradeBuilderProps } from '../../components/exchange/TradeBuilder'
import type { LotHouseProps } from '../../components/lots/LotHouse'
import type { QuietDeskProps } from '../../components/quiet/QuietDesk'
import { useMe } from '../../hooks/queries'
import { useExchangeOffers } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { isIncomingOffer, isOfferOpen } from '../../lib/exchange'
import { formatUsd } from '../../lib/format'
import { lazyNamed } from '../../lib/lazyNamed'
import { Badge } from '../../components/ui/Badge'
import { Tabs } from '../../components/ui/Tabs'
import { FullScreenLoader } from '../../components/layout/AppShell'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'
import { CampaignBoomBadges } from '../../components/storefront/CampaignBoomBadges'

const TradeBuilder = lazyNamed<TradeBuilderProps>(
  () => import('../../components/exchange/TradeBuilder'),
  'TradeBuilder',
)
const OfferInbox = lazyNamed<OfferInboxProps>(
  () => import('../../components/exchange/OfferInbox'),
  'OfferInbox',
)
const WantedBoard = lazyNamed<Record<string, never>>(
  () => import('../../components/exchange/WantedBoard'),
  'WantedBoard',
)
const QuietDesk = lazyNamed<QuietDeskProps>(
  () => import('../../components/quiet/QuietDesk'),
  'QuietDesk',
)
const LotHouse = lazyNamed<LotHouseProps>(
  () => import('../../components/lots/LotHouse'),
  'LotHouse',
)
const HistoryPanel = lazyNamed<HistoryPanelProps>(
  () => import('../../components/exchange/HistoryPanel'),
  'HistoryPanel',
)

type ExchangeTab = 'trade' | 'offers' | 'wanted' | 'quiet' | 'lots' | 'history'

const TAB_IDS: ExchangeTab[] = ['trade', 'offers', 'wanted', 'quiet', 'lots', 'history']

function parseTab(raw: string | null): ExchangeTab {
  return TAB_IDS.includes(raw as ExchangeTab) ? (raw as ExchangeTab) : 'trade'
}

function parseLotTab(raw: string | null): 'bundle' | 'auctions' | 'liquidation' | 'history' {
  return raw === 'auctions' || raw === 'liquidation' || raw === 'history' ? raw : 'bundle'
}

export function ExchangePage() {
  const [searchParams, setSearchParams] = useSearchParams()
  const tab = parseTab(searchParams.get('tab'))
  const meQuery = useMe()
  const [draft, setDraft] = useState<ExchangeDraft | null>(null)
  const [inboxStart, setInboxStart] = useState<'incoming' | 'outgoing' | 'closed'>('incoming')
  const offersQuery = useExchangeOffers('all')
  const profileId = meQuery.data?.id ?? ''

  const setTab = (next: ExchangeTab) => {
    setSearchParams(next === 'trade' ? {} : { tab: next }, { replace: true })
  }

  const openCounter = (offer: ExchangeOffer) => {
    setDraft({ offer, counterId: offer.id })
    setTab('trade')
  }
  const consumeDraft = useCallback(() => setDraft(null), [])

  const pendingIncoming = useMemo(() => {
    if (!profileId) {
      return 0
    }
    return (offersQuery.data?.items ?? []).filter(
      (offer) =>
        isOfferOpen(offer) &&
        isIncomingOffer(offer, profileId) &&
        (offer.status === 'pending' || offer.status === 'countered'),
    ).length
  }, [offersQuery.data?.items, profileId])

  if (meQuery.isLoading && !meQuery.data) {
    return <FullScreenLoader label="Loading your Exchange balances…" />
  }
  if (meQuery.isError && !meQuery.data) {
    return (
      <div className="mx-auto max-w-2xl px-4 py-10">
        <div className="card-surface p-6 text-center text-xs text-loss">
          {isApiError(meQuery.error) ? meQuery.error.message : 'Could not load your profile.'}
        </div>
      </div>
    )
  }
  const me = meQuery.data
  if (!me) {
    return <FullScreenLoader label="Loading your Exchange balances…" />
  }

  const tabs = [
    { id: 'trade' as const, label: 'Trade builder' },
    { id: 'offers' as const, label: 'Offers inbox', count: pendingIncoming },
    { id: 'wanted' as const, label: 'Wanted board' },
    { id: 'quiet' as const, label: 'Quiet desk' },
    { id: 'lots' as const, label: 'Lot house' },
    { id: 'history' as const, label: 'History' },
  ]

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(75% 120% at 8% 0%, rgba(183,167,255,0.16), transparent 58%), radial-gradient(70% 110% at 92% 0%, rgba(128,108,245,0.14), transparent 60%), linear-gradient(125deg, #221f2c 0%, #16141d 60%, #221f2c 100%)',
          }}
        />
        <div className="relative flex flex-col gap-4 p-4 lg:flex-row lg:items-center lg:justify-between lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-lavender-dim/35 bg-lavender-dim/10 text-lavender-dim shadow-[0_0_28px_-10px_rgba(183,167,255,0.8)]">
              <ArrowLeftRight className="size-5.5" aria-hidden />
            </span>
            <div>
              <div className="flex flex-wrap items-center gap-2">
                <p className="micro-label text-lavender-dim/80">Secondary venues</p>
                <Badge tone="lavender">Vault Balance settles trades</Badge>
              </div>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                Exchange <span className="text-text3">·</span> Wanted Board{' '}
                <span className="text-text3">·</span> Quiet Desk{' '}
                <span className="text-text3">·</span> Lot House
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Trade inventory against partners, firms and local profiles with live partner valuation, escrowed
                Wanted ads, Cipher’s private Quiet Desk, and escrowed Lot House bundles, auctions and liquidations.
              </p>
              <CampaignBoomBadges className="mt-2.5" />
            </div>
          </div>
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:shrink-0">
            <div className="rounded-xl border border-line bg-bg/55 px-3 py-2">
              <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
                <Vault className="size-3 text-lavender" aria-hidden /> Vault Balance
              </p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender">{formatUsd(me.balances.vault_cents)}</p>
            </div>
            <div className="rounded-xl border border-line bg-bg/55 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Escrow held</p>
              <p className="num mt-0.5 text-sm font-semibold text-text2">{formatUsd(me.escrow.vault_cents)}</p>
            </div>
            <div className="col-span-2 rounded-xl border border-line bg-bg/55 px-3 py-2 sm:col-span-1">
              <p className="text-micro tracking-wide text-text3 uppercase">Inventory FVM</p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{formatUsd(me.inventory_fvm_cents)}</p>
            </div>
          </div>
        </div>
      </section>

      <div className="flex flex-col gap-3 rounded-panel border border-line bg-surface/70 px-3 pt-1 lg:flex-row lg:items-center lg:justify-between">
        <Tabs
          items={tabs}
          value={tab}
          onChange={setTab}
          variant="underline"
          ariaLabel="Exchange sections"
          className="min-w-0 flex-1"
        />
        <div className="hidden shrink-0 items-center gap-1.5 pb-2 text-[10px] text-text3 lg:flex">
          {tab === 'trade' && (
            <>
              <ArrowLeftRight className="size-3" aria-hidden /> Partner inventory · commission · balance after
            </>
          )}
          {tab === 'offers' && (
            <>
              <Inbox className="size-3" aria-hidden /> Accept · decline · counter
            </>
          )}
          {tab === 'wanted' && (
            <>
              <Target className="size-3" aria-hidden /> Escrowed buy orders
            </>
          )}
          {tab === 'quiet' && (
            <>
              <ShieldAlert className="size-3" aria-hidden /> Cipher-gated private deals
            </>
          )}
          {tab === 'lots' && (
            <>
              <Gavel className="size-3" aria-hidden /> Bundles · auctions · liquidation
            </>
          )}
          {tab === 'history' && (
            <>
              <History className="size-3" aria-hidden /> Closed offers & fills
            </>
          )}
        </div>
      </div>

      <div
        role="tabpanel"
        aria-label={`${tab} panel`}
        className={cn('animate-fade-in', tab === 'trade' && 'min-h-[420px]')}
      >
        <Suspense fallback={<SectionSkeleton label={`Loading ${tab} section…`} />}>
          {tab === 'trade' && (
            <TradeBuilder
              profileId={profileId}
              vaultBalanceCents={me.balances.vault_cents}
              draft={draft}
              initialPartnerId={searchParams.get('partner') ?? undefined}
              onDraftConsumed={consumeDraft}
              onCreated={(offer) => {
                const open = offer.status === 'pending' || offer.status === 'countered'
                setInboxStart(open ? 'outgoing' : 'closed')
                setTab('offers')
              }}
            />
          )}
          {tab === 'offers' && (
            <OfferInbox profileId={profileId} onCounter={openCounter} initialBox={inboxStart} />
          )}
          {tab === 'wanted' && <WantedBoard />}
          {tab === 'quiet' && <QuietDesk profileId={profileId} />}
          {tab === 'lots' && (
            <LotHouse
              profileId={profileId}
              vaultBalanceCents={me.balances.vault_cents}
              initialTab={parseLotTab(searchParams.get('lot'))}
            />
          )}
          {tab === 'history' && <HistoryPanel profileId={profileId} onOpenTab={setTab} />}
        </Suspense>
      </div>
    </div>
  )
}
