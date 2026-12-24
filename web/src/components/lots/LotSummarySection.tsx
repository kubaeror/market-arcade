import { Clock3 } from 'lucide-react'

import type { LotView } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import {
  formatCountdown,
  formatQty,
  formatUsd,
  formatWorldTime,
} from '../../lib/format'
import {
  auctionTimeState,
  lotDiscountBps,
  lotFvmTotalCents,
  lotKindLabel,
  lotSellerLabel,
  lotSourceFirmLabel,
  lotStatusLabel,
  lotStatusTone,
} from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Stat } from './LotStat'

export function LotSummarySection({
  lot,
  profileId,
  worldTimeMs,
  minNext,
}: {
  lot: LotView
  profileId: string
  worldTimeMs: number
  minNext: number
}) {
  const directory = useActorDirectory(profileId)
  const own = lot.owner_profile_id === profileId
  const live = lot.status === 'live' && lot.end_at_ms > worldTimeMs
  const auctionLike = lot.kind !== 'bundle_buy_now'
  const fvmTotal = lotFvmTotalCents(lot.items)
  const price = lot.price_cents ?? lot.current_price_cents
  const discountBps = lot.kind === 'bundle_buy_now' ? lotDiscountBps(price, fvmTotal) : null
  const leading = lot.highest_bidder_id === profileId
  const myBids = lot.bids.filter((bid) => bid.bidder_id === profileId)
  const seller = lotSellerLabel(lot, profileId, { names: directory.names })
  const sourceFirm = lotSourceFirmLabel(lot.source, seller)
  const timeState = auctionTimeState(lot.end_at_ms, worldTimeMs)
  const currentBid =
    lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents)
  const reserveLabel =
    lot.kind === 'bundle_buy_now'
      ? null
      : lot.reserve_price_cents != null
        ? `Reserve ${formatUsd(lot.reserve_price_cents)}`
        : lot.preview_locked
          ? 'Reserve hidden'
          : 'No reserve'
  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
        <Badge tone="outline">{lotKindLabel(lot.kind)}</Badge>
        {own && <Badge tone="lavender">Your lot</Badge>}
        {leading && live && (
          <Badge tone="profit" dot>
            You are the highest bidder
          </Badge>
        )}
        {myBids.length > 0 && !leading && <Badge tone="neutral">{myBids.length} {myBids.length === 1 ? 'bid' : 'bids'} from you</Badge>}
        {lot.watching && <Badge tone="lavender-dim">Watching</Badge>}
        {reserveLabel && <Badge tone={reserveLabel === 'No reserve' ? 'profit' : 'outline'}>{reserveLabel}</Badge>}
        {lot.kind === 'liquidation' && (
          <Badge tone="warn">Former firm: {sourceFirm}</Badge>
        )}
      </div>

      {lot.description && (
        <p className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs leading-relaxed text-text2">
          {lot.description}
        </p>
      )}

      <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-4">
        <Stat
          label={
            lot.kind === 'bundle_buy_now'
              ? 'Whole-lot price'
              : lot.bid_count > 0
                ? 'Current bid'
                : 'Starting price'
          }
          value={formatUsd(lot.kind === 'bundle_buy_now' ? price : currentBid)}
          tone="lavender"
          sub={
            discountBps != null
              ? `${discountBps >= 0 ? '−' : '+'}${Math.abs(Math.round(discountBps / 100))}% vs FVM ${formatUsd(fvmTotal)}`
              : undefined
          }
        />
        <Stat
          label={auctionLike ? 'Min next bid' : 'FVM total'}
          value={auctionLike ? formatUsd(minNext) : formatUsd(fvmTotal)}
          sub={auctionLike ? `Increment ${formatUsd(lot.min_increment_cents)}` : `${lot.item_count} positions`}
        />
        <Stat
          label="Time"
          value={
            lot.status !== 'live'
              ? lotStatusLabel(lot.status)
              : timeState.ended
                ? 'Awaiting settlement'
                : formatCountdown(Math.max(0, lot.end_at_ms - worldTimeMs))
          }
          sub={lot.kind === 'bundle_buy_now' ? 'Buy-now expiry' : 'World time countdown'}
          tone={timeState.endingSoon && live ? 'warn' : 'default'}
        />
        <Stat
          label="Activity"
          value={`${lot.bid_count} bid${lot.bid_count === 1 ? '' : 's'}`}
          sub={`${lot.watcher_count} watching · ${lot.item_count} positions · ${formatQty(lot.unit_count)} units`}
        />
      </div>

      <div className="flex flex-wrap gap-x-4 gap-y-1 text-body-lg text-text3">
        <span>
          Seller <span className="text-text2">{seller}</span>
        </span>
        <span>
          Source <span className="text-text2">{lot.source ? sourceFirm : 'Lot House'}</span>
        </span>
        <span>
          Listed <span className="text-text2">{formatWorldTime(lot.created_at_ms)}</span>
        </span>
        <span>
          Ends <span className="text-text2">{formatWorldTime(lot.end_at_ms)}</span>
        </span>
        {lot.buy_now_cents != null && (
          <span>
            Buy now <span className="num text-lavender">{formatUsd(lot.buy_now_cents)}</span>
          </span>
        )}
        {lot.extensions > 0 && (
          <span className="text-warn">Anti-snipe extensions: {lot.extensions}/6</span>
        )}
      </div>

      {auctionLike && live && (
        <p className="flex items-start gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-body-lg leading-relaxed text-text3">
          <Clock3 className="mt-0.5 size-3.5 shrink-0 text-lavender-dim" aria-hidden />
          <span>
            <span className="font-semibold text-text2">Anti-snipe:</span> a bid in the final 5 game minutes extends
            the end time by 5 minutes, up to 6 extensions. {lot.reserve_price_cents == null && !lot.preview_locked
              ? 'No reserve — the highest bid wins.'
              : ''}{' '}
            Outbid bidders are refunded automatically; a winning bid settles when the timer ends. If you are outbid
            your escrow returns immediately.
          </span>
        </p>
      )}


    </>
  )
}
