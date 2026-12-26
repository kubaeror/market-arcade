import { Clock3, Eye, EyeOff, Gavel } from 'lucide-react'

import type { LotView, MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { lotTitle, shortRef } from '../../lib/actorLabels'
import { formatQty, formatUsd } from '../../lib/format'
import { auctionTimeState, lotSellerLabel, lotStatusLabel, minNextBidCents } from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { AuctionHighlights } from './AuctionHighlights'

export function AuctionCard({
  lot,
  profileId,
  worldTimeMs,
  lookup,
  myBid,
  watchPending,
  onWatch,
  onOpenLot,
}: {
  lot: LotView
  profileId: string
  worldTimeMs: number
  lookup: Map<string, MarketItemSummary>
  myBid: { amount: number; status: string } | undefined
  watchPending: boolean
  onWatch: () => void
  onOpenLot: (lotId: string) => void
}) {
  const timeState = auctionTimeState(lot.end_at_ms, worldTimeMs)
  const directory = useActorDirectory(profileId)
  const currentBid =
    lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents)
  const leading = lot.highest_bidder_id === profileId
  const own = lot.owner_profile_id === profileId
  return (
  <Card key={lot.id} className="flex flex-col gap-3" data-testid="auction-card">
    <header className="flex items-start justify-between gap-2">
      <div className="min-w-0">
        <h3 className="line-clamp-2 font-display text-sm leading-snug font-semibold text-text">
          {lotTitle(lot, { lookup })}
        </h3>
        <p className="mt-0.5 text-micro text-text3">
          <span className="num" title={lot.id}>
            {shortRef(lot.id)}
          </span>{' '}
          · Seller {lotSellerLabel(lot, profileId, { names: directory.names })}
        </p>
      </div>
      <div className="flex shrink-0 items-center gap-1">
        {own && <Badge tone="lavender">Your lot</Badge>}
        <Button
          variant={lot.watching ? 'secondary' : 'ghost'}
          size="xs"
          aria-label={lot.watching ? 'Stop watching lot' : 'Watch lot'}
          title={lot.watching ? 'Watching' : 'Watch lot'}
          disabled={watchPending}
          onClick={onWatch}
          leftIcon={lot.watching ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
        >
          {lot.watcher_count > 0 ? lot.watcher_count : undefined}
        </Button>
      </div>
    </header>

    <AuctionHighlights items={lot} lookup={lookup} />

    {lot.description && (
      <p className="line-clamp-2 text-body-lg leading-relaxed text-text2">{lot.description}</p>
    )}

    <div className="flex flex-wrap gap-1">
      {lot.reserve_price_cents == null ? (
        <Badge tone="profit">No reserve</Badge>
      ) : (
        <Badge tone="outline">Reserve {formatUsd(lot.reserve_price_cents)}</Badge>
      )}
      {lot.buy_now_cents != null ? (
        <Badge tone="lavender">Buy now {formatUsd(lot.buy_now_cents)}</Badge>
      ) : (
        <Badge tone="outline">No buy now</Badge>
      )}
      {lot.extensions > 0 && <Badge tone="warn">Extended {lot.extensions}/6</Badge>}
      {leading && <Badge tone="profit">You lead</Badge>}
      {!leading && myBid && <Badge tone="neutral">Your bid {formatUsd(myBid.amount)}</Badge>}
    </div>

    <div className="grid grid-cols-2 gap-2 text-body-lg">
      <div className="rounded-inner border border-line bg-bg/50 px-2.5 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">
          {lot.bid_count > 0 ? 'Current bid' : 'Start price'}
        </p>
        <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{formatUsd(currentBid)}</p>
        <p className="num mt-0.5 text-micro text-text3">
          min bid {formatUsd(minNextBidCents(lot))}
        </p>
      </div>
      <div className="rounded-inner border border-line bg-bg/50 px-2.5 py-2">
        <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
          <Clock3 className="size-2.5" aria-hidden />{' '}
          {lot.status === 'live' && !timeState.ended ? 'Ends in' : 'Status'}
        </p>
        <p
          className={cn(
            'num mt-0.5 text-sm font-semibold',
            timeState.endingSoon ? 'text-warn' : 'text-text',
          )}
        >
          {lot.status === 'live' && !timeState.ended ? timeState.label : lotStatusLabel(lot.status)}
        </p>
        <p className="text-micro text-text3">
          {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'} · {lot.watcher_count} watching
        </p>
      </div>
    </div>

    <footer className="mt-auto flex items-center justify-between gap-2 border-t border-line pt-3">
      <span className="num text-micro text-text3">
        {lot.item_count} pos · {formatQty(lot.unit_count)}u
      </span>
      <div className="flex items-center gap-2">
        <Button variant="secondary" size="sm" onClick={() => onOpenLot(lot.id)}>
          Details
        </Button>
        <Button
          variant="market"
          size="sm"
          leftIcon={<Gavel className="size-3.5" />}
          onClick={() => onOpenLot(lot.id)}
        >
          {own ? 'View lot' : lot.buy_now_cents != null ? 'Bid / Buy now' : 'Place bid'}
        </Button>
      </div>
    </footer>
  </Card>
  )
}
