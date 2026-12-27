import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Eye, EyeOff, Gavel, History, Layers, RefreshCw } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { LotView } from '../../api/types'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useMyLots } from '../../hooks/venueQueries'
import { lotTitle, shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { formatCountdown, formatUsd, formatWorldTime } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { lotBidStatusLabel, lotKindLabel, lotStatusLabel, lotStatusTone } from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { Tabs } from '../ui/Tabs'
import { useToast } from '../ui/ToastContext'

type MyTab = 'lots' | 'bids' | 'watching'

function lotPrice(lot: LotView): string {
  if (lot.kind === 'bundle_buy_now') {
    return formatUsd(lot.price_cents ?? lot.current_price_cents)
  }
  return formatUsd(lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents))
}

export function MyLotsPanel({
  profileId,
  onOpenLot,
}: {
  profileId: string
  onOpenLot: (lotId: string) => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const [tab, setTab] = useState<MyTab>('lots')
  const myQuery = useMyLots()
  const data = myQuery.data
  const lotSkus = useMemo(
    () => [
      ...(data?.lots ?? []).flatMap((lot) => (lot.items ?? []).map((item) => item.sku)),
      ...(data?.watching ?? []).flatMap((lot) => (lot.items ?? []).map((item) => item.sku)),
    ],
    [data?.lots, data?.watching],
  )
  const lotNames = useCatalogNames(lotSkus)

  const unwatchMutation = useMutation({
    mutationFn: async (lot: LotView) => lotsApi.watch(lot.id, false),
    onSuccess: () => {
      invalidateVenues(queryClient)
      toast.info('Lot removed from your watchlist.', 'Watchlist')
    },
    onError: (error) => toast.error(errorMessage(error), 'Could not unwatch lot'),
  })

  if (myQuery.isLoading) {
    return <SkeletonRows rows={5} label="Loading your lots…" />
  }
  if (myQuery.isError) {
    return <ErrorState error={myQuery.error} onRetry={() => void myQuery.refetch()} />
  }

  const lots = data?.lots ?? []
  const bids = data?.bids ?? []
  const watching = data?.watching ?? []
  const tabs = [
    { id: 'lots' as const, label: 'My lots', count: lots.length },
    { id: 'bids' as const, label: 'My bids', count: bids.length },
    { id: 'watching' as const, label: 'Watching', count: watching.length },
  ]

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-2 font-display text-base font-semibold text-text">
            <History className="size-4 text-lavender-dim" aria-hidden /> Lot House history
          </h2>
          <p className="mt-0.5 text-xs text-text2">
            Your listed lots, bid history and watched auctions and bundles. Settled lots show hammer prices, fees
            and outcomes.
          </p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void myQuery.refetch()}
          loading={myQuery.isFetching}
        >
          Refresh
        </Button>
      </div>

      <Tabs items={tabs} value={tab} onChange={setTab} variant="pills" ariaLabel="My lot house views" />

      {tab === 'lots' &&
        (lots.length === 0 ? (
          <EmptyState
            icon={<Layers className="size-5" />}
            title="You have not listed any lots yet"
            description="List a Bundle Lot in the Bundle Lots tab, or consign a Collector Auction once Iris or Mira trust unlocks."
          />
        ) : (
          <div className="grid gap-3 md:grid-cols-2">
            {lots.map((lot) => (
              <MyLotCard key={lot.id} lot={lot} names={lotNames} profileId={profileId} nowMs={worldTimeMs} onOpen={() => onOpenLot(lot.id)} />
            ))}
          </div>
        ))}

      {tab === 'bids' &&
        (bids.length === 0 ? (
          <EmptyState
            icon={<Gavel className="size-5" />}
            title="No bids placed yet"
            description="Bids on Collector Auctions and Liquidation lots appear here with their escrow status and whether you were outbid or won."
          />
        ) : (
          <div className="panel-surface overflow-hidden">
            <Table>
              <THead>
                <TR>
                  <TH>Lot</TH>
                  <TH>Kind</TH>
                  <TH className="text-right">Your bid</TH>
                  <TH>Bid status</TH>
                  <TH>Lot status</TH>
                  <TH className="text-right">Current</TH>
                  <TH>Time</TH>
                  <TH className="text-right" />
                </TR>
              </THead>
              <TBody>
                {bids.map((bid) => (
                  <TR key={bid.bid_id}>
                    <TD className="max-w-[220px]">
                      <p className="truncate text-xs font-semibold text-text">{bid.title || `Lot ${shortRef(bid.lot_id)}`}</p>
                      <p className="num text-micro text-text3" title={bid.lot_id}>
                        {shortRef(bid.lot_id)}
                      </p>
                    </TD>
                    <TD className="text-body-lg text-text3">{lotKindLabel(bid.kind)}</TD>
                    <TD className="num text-right text-text">{formatUsd(bid.amount_cents)}</TD>
                    <TD>
                      <Badge
                        tone={
                          bid.status === 'active'
                            ? 'info'
                            : bid.status === 'won'
                              ? 'profit'
                              : bid.status === 'outbid'
                                ? 'loss'
                                : 'outline'
                        }
                      >
                        {lotBidStatusLabel(bid.status)}
                      </Badge>
                    </TD>
                    <TD>
                      <Badge tone={lotStatusTone(bid.lot_status)}>{lotStatusLabel(bid.lot_status)}</Badge>
                    </TD>
                    <TD className="num text-right text-text2">{formatUsd(bid.current_price_cents)}</TD>
                    <TD className="whitespace-nowrap text-body-lg text-text3">
                      {bid.lot_status === 'live' ? (
                        <span className="inline-flex items-center gap-1">
                          ends {formatCountdown(Math.max(0, bid.end_at_ms - worldTimeMs))}
                        </span>
                      ) : (
                        formatWorldTime(bid.at_ms)
                      )}
                    </TD>
                    <TD className="text-right">
                      <Button variant="secondary" size="xs" onClick={() => onOpenLot(bid.lot_id)}>
                        View
                      </Button>
                    </TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          </div>
        ))}

      {tab === 'watching' &&
        (watching.length === 0 ? (
          <EmptyState
            icon={<Eye className="size-5" />}
            title="You are not watching any lots"
            description="Use the watch toggle on live Collector Auctions, Bundle Lots or Liquidation lots to follow their prices and countdowns here."
          />
        ) : (
          <div className="grid gap-3 md:grid-cols-2">
            {watching.map((lot) => (
              <div key={lot.id} className="card-surface flex flex-col gap-2 p-3">
                <div className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="truncate font-display text-xs font-semibold text-text">
                        {lotTitle(lot, lotNames)}
                      </p>
                      <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
                      <Badge tone="outline">{lotKindLabel(lot.kind)}</Badge>
                    </div>
                    <p className="mt-0.5 text-micro text-text3">
                      <span title={lot.id}>{shortRef(lot.id)}</span> · {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'} · {lot.watcher_count} watching
                    </p>
                  </div>
                  <p className="num shrink-0 text-sm font-semibold text-text">{lotPrice(lot)}</p>
                </div>
                <div className="flex items-center justify-between gap-2 border-t border-line pt-2">
                  <span className="text-body-lg text-text3">
                    {lot.status === 'live' && lot.end_at_ms > worldTimeMs ? (
                      <>Ends in {formatCountdown(Math.max(0, lot.end_at_ms - worldTimeMs))}</>
                    ) : lot.status === 'live' ? (
                      'Ended'
                    ) : (
                      lotStatusLabel(lot.status)
                    )}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <Button
                      variant="ghost"
                      size="xs"
                      leftIcon={<EyeOff className="size-3" />}
                      disabled={unwatchMutation.isPending && unwatchMutation.variables?.id === lot.id}
                      onClick={() => unwatchMutation.mutate(lot)}
                    >
                      Unwatch
                    </Button>
                    <Button variant="secondary" size="xs" onClick={() => onOpenLot(lot.id)}>
                      View
                    </Button>
                  </div>
                </div>
              </div>
            ))}
          </div>
        ))}
    </div>
  )
}

function MyLotCard({
  lot,
  names,
  profileId,
  nowMs,
  onOpen,
}: {
  lot: LotView
  names: ReadonlyMap<string, string>
  profileId: string
  nowMs: number
  onOpen: () => void
}) {
  const open = lot.status === 'live'
  return (
    <div className={cn('card-surface space-y-2 p-3', open && 'border-lavender-dim/20')}>
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <p className="truncate font-display text-xs font-semibold text-text">{lotTitle(lot, names)}</p>
            <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
            <Badge tone="outline">{lotKindLabel(lot.kind)}</Badge>
          </div>
          <p className="mt-0.5 text-micro text-text3">
            <span title={lot.id}>{shortRef(lot.id)}</span> · {lot.item_count} positions ·{' '}
            {lot.unit_count} units · {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'}
          </p>
        </div>
        <div className="shrink-0 text-right">
          <p className="num text-sm font-semibold text-lavender">{lotPrice(lot)}</p>
          <p className="text-micro tracking-wide text-text3 uppercase">
            {lot.kind === 'bundle_buy_now' ? 'Lot price' : lot.bid_count > 0 ? 'Current bid' : 'Start'}
          </p>
        </div>
      </div>
      {lot.settlement && (
        <div className="flex flex-wrap gap-x-3 gap-y-0.5 rounded-inner border border-profit/25 bg-profit/6 px-2.5 py-1.5 text-micro text-text2">
          <span>Hammer {formatUsd(lot.settlement.hammer_cents)}</span>
          <span>Commission {formatUsd(lot.settlement.commission_cents)}</span>
          <span>Net {formatUsd(lot.settlement.seller_proceeds_cents)}</span>
          <span>Listed fee {formatUsd(lot.settlement.listing_fee_cents)}</span>
        </div>
      )}
      {lot.reason && lot.status !== 'settled' && (
        <p className="text-micro text-text3">{lot.reason}</p>
      )}
      <div className="flex items-center justify-between gap-2 border-t border-line pt-2">
        <span className="text-body-lg text-text3">
          {open && lot.end_at_ms > nowMs ? (
            <>Ends in {formatCountdown(Math.max(0, lot.end_at_ms - nowMs))}</>
          ) : lot.closed_at_ms ? (
            `Closed ${formatWorldTime(lot.closed_at_ms)}`
          ) : lot.status === 'live' ? (
            'Ended'
          ) : (
            lotStatusLabel(lot.status)
          )}
        </span>
        <div className="flex items-center gap-1.5">
          {lot.owner_profile_id === profileId && open && (
            <Badge tone="lavender">{lot.bid_count > 0 ? 'Bids live' : 'Live'}</Badge>
          )}
          <Button variant="secondary" size="xs" onClick={onOpen}>
            Manage / view
          </Button>
        </div>
      </div>
    </div>
  )
}
