import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { Building2, Clock3, Gavel, History, Lock, RefreshCw, ShieldAlert } from 'lucide-react'

import type { LotView } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useLots } from '../../hooks/venueQueries'
import { lotTitle, shortRef } from '../../lib/actorLabels'
import { formatCountdown, formatQty, formatUsd } from '../../lib/format'
import { auctionTimeState, lotStatusLabel, lotStatusTone, lotSellerLabel, lotSourceFirmLabel } from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { buttonClasses } from '../ui/buttonClasses'
import { Card } from '../ui/Card'
import { SkeletonCard } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Tabs } from '../ui/Tabs'
import { LotContents } from './LotParts'

export function LiquidationTab({
  profileId,
  onOpenLot,
}: {
  profileId: string
  onOpenLot: (lotId: string) => void
}) {
  const worldTimeMs = useWorldNow()
  const directory = useActorDirectory(profileId)
  const [view, setView] = useState<'live' | 'history'>('live')
  const lotsQuery = useLots({ kind: 'liquidation' })
  const lots = useMemo(() => lotsQuery.data?.items ?? [], [lotsQuery.data?.items])
  const skus = useMemo(() => lots.flatMap((lot) => lot.items.map((item) => item.sku)), [lots])
  const lookup = useSkuLookup(skus)

  const live = useMemo(
    () => lots.filter((lot) => lot.status === 'live').sort((a, b) => a.end_at_ms - b.end_at_ms),
    [lots],
  )
  const closed = useMemo(
    () => lots.filter((lot) => lot.status !== 'live').sort((a, b) => (b.closed_at_ms ?? b.end_at_ms) - (a.closed_at_ms ?? a.end_at_ms)),
    [lots],
  )
  const visible = view === 'live' ? live : closed

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-warn/30 bg-warn/10 text-warn">
            <Building2 className="size-5" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-base font-semibold text-text">Liquidation Lots</h2>
            <p className="mt-0.5 max-w-2xl text-xs leading-relaxed text-text2">
              Forced sales from failed firms, curated by Elias Ward. Contents and bidding unlock with Elias trust:
              Lot Previews at L2 for small lots, full Liquidation Auctions access at L3. Settled in Vault Balance;
              sales print on the Global Tape.
            </p>
          </div>
        </div>
        <div className="flex items-center gap-2">
          <Link to="/network" className={buttonClasses('secondary', 'sm')}>
            Elias Ward perks
          </Link>
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<RefreshCw className="size-3.5" />}
            onClick={() => void lotsQuery.refetch()}
            loading={lotsQuery.isFetching}
            aria-label="Refresh liquidation lots"
          />
        </div>
      </div>

      <Tabs
        items={[
          { id: 'live' as const, label: 'Live liquidation', count: live.length },
          { id: 'history' as const, label: 'History', count: closed.length },
        ]}
        value={view}
        onChange={setView}
        variant="pills"
        ariaLabel="Liquidation views"
      />

      {lotsQuery.isLoading ? (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 3 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      ) : lotsQuery.isError ? (
        <ErrorState error={lotsQuery.error} onRetry={() => void lotsQuery.refetch()} />
      ) : visible.length === 0 ? (
        <EmptyState
          icon={view === 'live' ? <ShieldAlert className="size-5" /> : <History className="size-5" />}
          title={view === 'live' ? 'No liquidation lots are live right now' : 'No liquidation history yet'}
          description={
            view === 'live'
              ? 'Liquidation lots appear when a firm fails and its remaining inventory is packaged for forced sale. Check back after the next world tick, or watch the newsroom for Bankruptcy Wave events.'
              : 'Settled, unsold and cancelled liquidation lots are recorded here with their hammer prices and outcomes.'
          }
          action={
            view === 'live' ? (
              <Link to="/network" className={buttonClasses('secondary', 'sm')}>
                View Elias Ward’s trust perks
              </Link>
            ) : undefined
          }
        />
      ) : view === 'live' ? (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {visible.map((lot) => (
            <LiquidationCard
              key={lot.id}
              lot={lot}
              profileId={profileId}
              lookup={lookup}
              nowMs={worldTimeMs}
              onOpen={() => onOpenLot(lot.id)}
            />
          ))}
        </div>
      ) : (
        <div className="panel-surface overflow-hidden">
          <ul className="divide-y divide-line/70">
            {visible.map((lot) => {
              const firm = lotSourceFirmLabel(lot.source, lotSellerLabel(lot, profileId, { names: directory.names }))
              return (
                <li key={lot.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="truncate font-display text-xs font-semibold text-text">
                        {lotTitle(lot)}
                      </p>
                      <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
                      <Badge tone="outline">{firm}</Badge>
                    </div>
                    <p className="mt-0.5 text-[10px] text-text3">
                      <span className="num" title={lot.id}>
                        {shortRef(lot.id)}
                      </span>{' '}
                      · {lot.item_count} positions · {formatQty(lot.unit_count)} units ·{' '}
                      {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'}
                      {lot.settlement
                        ? ` · Hammer ${formatUsd(lot.settlement.hammer_cents)}`
                        : lot.reason
                          ? ` · ${lot.reason}`
                          : ''}
                    </p>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="num text-xs text-text2">
                      {lot.settlement ? formatUsd(lot.settlement.hammer_cents) : formatUsd(lot.start_price_cents)}
                    </span>
                    <Button variant="secondary" size="sm" onClick={() => onOpenLot(lot.id)}>
                      View record
                    </Button>
                  </div>
                </li>
              )
            })}
          </ul>
        </div>
      )}
    </div>
  )
}

function LiquidationCard({
  lot,
  profileId,
  lookup,
  nowMs,
  onOpen,
}: {
  lot: LotView
  profileId: string
  lookup: ReturnType<typeof useSkuLookup>
  nowMs: number
  onOpen: () => void
}) {
  const directory = useActorDirectory(profileId)
  const firm = lotSourceFirmLabel(lot.source, lotSellerLabel(lot, profileId, { names: directory.names }))
  const timeState = auctionTimeState(lot.end_at_ms, nowMs)
  const current = lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents)
  const leading = lot.highest_bidder_id === profileId
  return (
    <Card className="flex flex-col gap-3" data-testid="liquidation-card">
      <header className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone="warn" className="gap-1">
              <Building2 className="size-3" aria-hidden /> Former firm
            </Badge>
            <Badge tone="outline" className="max-w-[180px] truncate">
              {firm}
            </Badge>
            {leading && <Badge tone="profit">You lead</Badge>}
          </div>
          <h3 className="mt-1.5 line-clamp-2 font-display text-sm leading-snug font-semibold text-text">
            {lotTitle(lot)}
          </h3>
          <p className="mt-0.5 text-[10px] text-text3">
            <span className="num" title={lot.id}>
              {shortRef(lot.id)}
            </span>{' '}
            · {lot.item_count} positions · {formatQty(lot.unit_count)} units
          </p>
        </div>
        <div className="shrink-0 text-right">
          <p className="text-[9px] tracking-wide text-text3 uppercase">
            {lot.bid_count > 0 ? 'Current bid' : 'Starting at'}
          </p>
          <p className="num font-display text-base font-bold text-lavender">{formatUsd(current)}</p>
        </div>
      </header>

      {lot.description && (
        <p className="line-clamp-2 text-[11px] leading-relaxed text-text2">{lot.description}</p>
      )}

      {lot.preview_locked ? (
        <div className="space-y-2">
          <LotContents
            items={lot.items}
            lookup={lookup}
            previewLocked
            previewRequiresTrust={lot.preview_requires_trust}
          />
          <div className="flex items-center justify-between gap-2 rounded-lg border border-warn/25 bg-warn/6 px-2.5 py-2 text-[10px] text-warn">
            <span className="flex items-center gap-1">
              <Lock className="size-3" aria-hidden /> Upgrade with Elias Ward to inspect contents
            </span>
            <Link to="/network" className="font-semibold underline">
              Network
            </Link>
          </div>
        </div>
      ) : (
        <LotContents items={lot.items} lookup={lookup} collapsedCount={3} />
      )}

      <div className="flex flex-wrap gap-1">
        {lot.reserve_price_cents == null ? (
          <Badge tone={lot.preview_locked ? 'outline' : 'profit'}>
            {lot.preview_locked ? 'Reserve hidden' : 'No reserve'}
          </Badge>
        ) : (
          <Badge tone="outline">Reserve {formatUsd(lot.reserve_price_cents)}</Badge>
        )}
        {lot.buy_now_cents != null && <Badge tone="lavender">Buy now {formatUsd(lot.buy_now_cents)}</Badge>}
        {lot.bid_requires_trust != null && lot.bid_requires_trust >= 3 && (
          <Badge tone="warn" className="gap-1">
            <Lock className="size-2.5" aria-hidden /> Bid needs Elias L{lot.bid_requires_trust}
          </Badge>
        )}
        {lot.extensions > 0 && <Badge tone="warn">Extended {lot.extensions}/6</Badge>}
      </div>

      <div className="grid grid-cols-2 gap-2 text-[11px]">
        <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
          <p className="flex items-center gap-1 text-[9px] tracking-wide text-text3 uppercase">
            <Clock3 className="size-2.5" aria-hidden />{' '}
            {lot.status === 'live' && !timeState.ended ? 'Ends in' : 'Status'}
          </p>
          <p className={timeState.endingSoon ? 'num mt-0.5 text-sm font-semibold text-warn' : 'num mt-0.5 text-sm font-semibold text-text'}>
            {lot.status === 'live' && !timeState.ended ? timeState.label : lotStatusLabel(lot.status)}
          </p>
          <p className="text-[10px] text-text3">
            {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'} · {lot.watcher_count} watching
          </p>
        </div>
        <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">Min next bid</p>
          <p className="num mt-0.5 text-sm font-semibold text-text">
            {formatUsd(lot.min_next_bid_cents ?? lot.start_price_cents)}
          </p>
          <p className="text-[10px] text-text3">
            {lot.status === 'live' ? formatCountdown(Math.max(0, lot.end_at_ms - nowMs)) : lotStatusLabel(lot.status)}
          </p>
        </div>
      </div>

      <footer className="mt-auto flex items-center justify-end gap-2 border-t border-line pt-3">
        <Button variant="secondary" size="sm" onClick={onOpen}>
          Details
        </Button>
        <Button variant="market" size="sm" leftIcon={<Gavel className="size-3.5" />} onClick={onOpen}>
          {lot.buy_now_cents != null ? 'Bid / Buy now' : 'Place bid'}
        </Button>
      </footer>
    </Card>
  )
}
