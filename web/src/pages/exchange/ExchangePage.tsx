import { Suspense, useCallback, useMemo, useState } from 'react'
import { useSearchParams } from 'react-router-dom'
import { ArrowLeftRight, Gavel, History, Inbox, ShieldAlert, Target, Vault } from 'lucide-react'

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
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { SectionSkeleton } from '../../components/layout/RouteSkeleton'
import { Badge } from '../../components/ui/Badge'
import { PageTabs } from '../../components/ui/Tabs'
import { EmptyState, ErrorState, PageLoadingState } from '../../components/ui/States'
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
    setSearchParams(
      (prev) => {
        const params = new URLSearchParams(prev)
        if (next === 'trade') {
          params.delete('tab')
        } else {
          params.set('tab', next)
        }
        return params
      },
      { replace: true },
    )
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
    return (
      <PageShell width="wide">
        <PageHeader
          icon={<ArrowLeftRight className="size-5" aria-hidden />}
          eyebrow="Secondary venues"
          title="Exchange"
          subtitle="Trade inventory against partners, firms and local profiles, escrow Wanted ads and settle through the Quiet Desk and Lot House."
        />
        <PageLoadingState label="Loading your Exchange balances…" count={6} />
      </PageShell>
    )
  }
  if (meQuery.isError && !meQuery.data) {
    return (
      <PageShell width="wide">
        <ErrorState
          error={meQuery.error}
          title="Could not load your Exchange balances"
          onRetry={() => void meQuery.refetch()}
        />
      </PageShell>
    )
  }
  const me = meQuery.data
  if (!me) {
    return (
      <PageShell width="wide">
        <EmptyState
          title="Exchange unavailable"
          description="Your profile balances could not be loaded. Reload or pick another profile to continue."
          icon={<ArrowLeftRight className="size-5" />}
        />
      </PageShell>
    )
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
    <PageShell width="wide">
      <PageHeader
        icon={<ArrowLeftRight className="size-5" aria-hidden />}
        eyebrow="Secondary venues"
        title="Exchange"
        badges={
          <>
            <Badge tone="lavender">Vault Balance settles trades</Badge>
            <CampaignBoomBadges />
          </>
        }
        subtitle="Trade inventory against partners, firms and local profiles with live partner valuation, escrowed Wanted ads, Cipher’s private Quiet Desk, and escrowed Lot House bundles, auctions and liquidations."
        actions={
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:shrink-0">
            <div className="rounded-control border border-line bg-bg/55 px-3 py-2">
              <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
                <Vault className="size-3 text-lavender" aria-hidden /> Vault Balance
              </p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender">{formatUsd(me.balances.vault_cents)}</p>
            </div>
            <div className="rounded-control border border-line bg-bg/55 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Escrow held</p>
              <p className="num mt-0.5 text-sm font-semibold text-text2">{formatUsd(me.escrow.vault_cents)}</p>
            </div>
            <div className="col-span-2 rounded-control border border-line bg-bg/55 px-3 py-2 sm:col-span-1">
              <p className="text-micro tracking-wide text-text3 uppercase">Inventory FVM</p>
              <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{formatUsd(me.inventory_fvm_cents)}</p>
            </div>
          </div>
        }
      />

      <div className="flex flex-col gap-2 lg:flex-row lg:items-center lg:justify-between">
        <PageTabs
          items={tabs}
          value={tab}
          onChange={setTab}
          variant="underline"
          ariaLabel="Exchange sections"
          className="min-w-0 flex-1"
        />
        <div className="hidden shrink-0 items-center gap-1.5 pb-2 text-micro text-text3 lg:flex">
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
              <History className="size-3" aria-hidden /> Closed offers &amp; fills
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
    </PageShell>
  )
}
