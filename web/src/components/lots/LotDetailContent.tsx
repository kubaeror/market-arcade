import { AlertTriangle, Clock3, Gavel, History } from 'lucide-react'

import type { LotBid, LotView } from '../../api/types'
import type { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import {
  centsToInput,
  formatCountdown,
  formatQty,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import {
  auctionTimeState,
  lotDiscountBps,
  lotFvmTotalCents,
  lotKindLabel,
  lotStatusLabel,
  lotStatusTone,
} from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { LotContents, lotSellerLabel, lotSourceFirmLabel } from './LotParts'

function bidderLabel(bidderId: string, profileId: string): string {
  if (bidderId === profileId) {
    return 'You'
  }
  if (bidderId.startsWith('profile_')) {
    return `Profile ${bidderId.slice(8)}`
  }
  if (bidderId.startsWith('bot_')) {
    return humanizeKey(bidderId.slice(4))
  }
  return humanizeKey(bidderId)
}

export function LotDetailContent({
  lot,
  profileId,
  worldTimeMs,
  lookup,
  vaultBalanceCents,
  bidInput,
  setBidInput,
  bidCents,
  bidError,
  bidBelowMin,
  bidShortfall,
  minNext,
  busy,
  actionError,
  onBid,
}: {
  lot: LotView
  profileId: string
  worldTimeMs: number
  lookup: ReturnType<typeof useSkuLookup>
  vaultBalanceCents: number
  bidInput: string
  setBidInput: (value: string) => void
  bidCents: number | null
  bidError: string | null
  bidBelowMin: boolean
  bidShortfall: boolean
  minNext: number
  busy: boolean
  actionError: unknown
  onBid: () => void
}) {
  const own = lot.owner_profile_id === profileId
  const live = lot.status === 'live' && lot.end_at_ms > worldTimeMs
  const auctionLike = lot.kind !== 'bundle_buy_now'
  const fvmTotal = lotFvmTotalCents(lot.items)
  const price = lot.price_cents ?? lot.current_price_cents
  const discountBps = lot.kind === 'bundle_buy_now' ? lotDiscountBps(price, fvmTotal) : null
  const leading = lot.highest_bidder_id === profileId
  const myBids = lot.bids.filter((bid) => bid.bidder_id === profileId)
  const seller = lotSellerLabel(lot, profileId)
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
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone={lotStatusTone(lot.status)}>{lotStatusLabel(lot.status)}</Badge>
        <Badge tone="outline">{lotKindLabel(lot.kind)}</Badge>
        {own && <Badge tone="lavender">Your lot</Badge>}
        {leading && live && (
          <Badge tone="profit" dot>
            You are the highest bidder
          </Badge>
        )}
        {myBids.length > 0 && !leading && <Badge tone="neutral">{myBids.length} bid(s) from you</Badge>}
        {lot.watching && <Badge tone="lavender-dim">Watching</Badge>}
        {reserveLabel && <Badge tone={reserveLabel === 'No reserve' ? 'profit' : 'outline'}>{reserveLabel}</Badge>}
        {lot.kind === 'liquidation' && (
          <Badge tone="warn">Former firm: {sourceFirm}</Badge>
        )}
      </div>

      {lot.description && (
        <p className="rounded-xl border border-line bg-bg/40 px-3 py-2.5 text-xs leading-relaxed text-text2">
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

      <div className="flex flex-wrap gap-x-4 gap-y-1 text-[11px] text-text3">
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
        <p className="flex items-start gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2 text-[11px] leading-relaxed text-text3">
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

      <section className="space-y-2">
        <div className="flex items-center justify-between">
          <h3 className="font-display text-xs font-semibold text-text">
            Contents {lot.preview_locked ? '(locked)' : `· ${lot.item_count} position(s)`}
          </h3>
          {lot.preview_requires_trust != null && lot.preview_locked && (
            <Badge tone="warn">Requires Elias Ward Trust L{lot.preview_requires_trust}</Badge>
          )}
        </div>
        <LotContents
          items={lot.items}
          lookup={lookup}
          previewLocked={lot.preview_locked}
          previewRequiresTrust={lot.preview_requires_trust}
          defaultExpanded
        />
        {lot.preview_locked && lot.bid_requires_trust != null && (
          <p className="rounded-control border border-warn/25 bg-warn/6 px-3 py-2 text-[11px] text-warn">
            Bidding this liquidation lot requires Elias Ward Trust L{lot.bid_requires_trust}. Preview access and
            bid access unlock through his Network perks (Lot Previews L2, Liquidation Auctions L3).
          </p>
        )}
      </section>

      {auctionLike && (
        <section className="space-y-2">
          <h3 className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
            <History className="size-3.5 text-text3" aria-hidden /> Bid history
          </h3>
          {lot.bids.length === 0 ? (
            <p className="rounded-xl border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
              No bids yet. {live ? 'Place the first bid to lead the auction.' : ''}
            </p>
          ) : (
            <div className="overflow-hidden rounded-xl border border-line">
              <Table>
                <THead>
                  <TR>
                    <TH>Bidder</TH>
                    <TH className="text-right">Amount</TH>
                    <TH>Status</TH>
                    <TH>World time</TH>
                  </TR>
                </THead>
                <TBody>
                  {[...lot.bids].reverse().map((bid: LotBid) => (
                    <TR key={bid.id} className={bid.bidder_id === profileId ? 'bg-lavender-dim/5' : undefined}>
                      <TD className="text-text2">{bidderLabel(bid.bidder_id, profileId)}</TD>
                      <TD className="num text-right font-semibold text-text">{formatUsd(bid.amount_cents)}</TD>
                      <TD>
                        <Badge
                          tone={
                            bid.status === 'active' || bid.status === 'won'
                              ? 'profit'
                              : bid.status === 'outbid'
                                ? 'neutral'
                                : 'outline'
                          }
                        >
                          {bid.status}
                        </Badge>
                      </TD>
                      <TD className="whitespace-nowrap text-[11px] text-text3">{formatWorldTime(bid.at_ms)}</TD>
                    </TR>
                  ))}
                </TBody>
              </Table>
            </div>
          )}
        </section>
      )}

      {lot.settlement && (
        <section className="rounded-xl border border-profit/25 bg-profit/6 p-3 text-[11px]">
          <p className="font-display text-xs font-semibold text-profit">Settlement record</p>
          <div className="mt-1.5 grid gap-1 sm:grid-cols-3">
            <span className="text-text3">
              Hammer <span className="num text-text">{formatUsd(lot.settlement.hammer_cents)}</span>
            </span>
            <span className="text-text3">
              Commission <span className="num text-text2">{formatUsd(lot.settlement.commission_cents)}</span>
            </span>
            <span className="text-text3">
              Seller proceeds <span className="num text-text2">{formatUsd(lot.settlement.seller_proceeds_cents)}</span>
            </span>
            <span className="text-text3">
              Buyer <span className="text-text2">{bidderLabel(lot.settlement.buyer_id, profileId)}</span>
            </span>
            <span className="text-text3">
              Prints <span className="num text-text2">{lot.settlement.tape_ids.length}</span>
            </span>
            <span className="text-text3">
              Settled <span className="text-text2">{formatWorldTime(lot.settlement.at_ms)}</span>
            </span>
          </div>
        </section>
      )}

      {lot.status !== 'live' && (
        <div className="rounded-xl border border-line bg-bg/50 px-3 py-2.5 text-xs text-text2">
          This lot is <span className="font-semibold text-text">{lotStatusLabel(lot.status)}</span>
          {lot.reason ? ` — ${lot.reason}` : ''}.
          {lot.settlement && lot.owner_profile_id === profileId
            ? ` Seller proceeds ${formatUsd(lot.settlement.seller_proceeds_cents)} were credited to Vault Balance.`
            : ''}
        </div>
      )}

      {live && !own && auctionLike && (
        <section className="space-y-3 rounded-xl border border-lavender-dim/25 bg-lavender-dim/4 p-3">
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div className="min-w-[180px] flex-1 space-y-1">
              <label className="block">
                <span className="micro-label text-text3">Your bid (USD)</span>
                <div className="relative mt-1">
                  <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">
                    $
                  </span>
                  <input
                    value={bidInput}
                    onChange={(event) => setBidInput(event.target.value)}
                    inputMode="decimal"
                    className={cn(
                      'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                      (bidError || bidBelowMin || bidShortfall) && bidInput
                        ? 'border-loss/60'
                        : 'border-line focus:border-lavender-dim/50',
                    )}
                    aria-label="Bid amount in USD"
                  />
                </div>
              </label>
              <div className="flex flex-wrap items-center gap-2 text-[10px] text-text3">
                <button
                  type="button"
                  onClick={() => setBidInput(centsToInput(minNext))}
                  className="rounded border border-line px-1.5 py-0.5 hover:border-lavender-dim/40 hover:text-lavender-dim"
                >
                  Min {formatUsd(minNext)}
                </button>
                {[1, 2, 5].map((percent) => {
                  const current = bidCents ?? minNext
                  const bump = Math.max(minNext, current + Math.round((current * percent) / 100))
                  return (
                    <button
                      key={percent}
                      type="button"
                      onClick={() => setBidInput(centsToInput(bump))}
                      className="rounded border border-line px-1.5 py-0.5 hover:border-lavender-dim/40 hover:text-lavender-dim"
                    >
                      +{percent}%
                    </button>
                  )
                })}
              </div>
            </div>
            <Button
              variant="market"
              leftIcon={<Gavel className="size-4" />}
              disabled={busy || !bidCents || Boolean(bidError) || bidShortfall}
              onClick={onBid}
            >
              Place bid {bidCents != null ? formatUsd(bidCents) : ''}
            </Button>
          </div>
          {bidInput && bidError && <p className="text-[11px] text-loss">{bidError}</p>}
          {bidShortfall && (
            <p className="text-[11px] text-loss">
              Bid exceeds your Vault Balance of {formatUsd(vaultBalanceCents)}.
            </p>
          )}
          <div className="grid gap-1 text-[11px] text-text3 sm:grid-cols-2">
            <span>
              Escrow for this bid:{' '}
              <span className="num text-text">{formatUsd(bidCents ?? 0)}</span> from Vault Balance
            </span>
            <span>
              Vault Balance after escrow:{' '}
              <span className="num text-text">
                {formatUsd(vaultBalanceCents - (bidCents ?? 0))}
              </span>
            </span>
          </div>
          {lot.bid_count > 0 && !leading && (
            <p className="text-[10px] text-text3">
              Leading bid is {formatUsd(currentBid)} by {bidderLabel(lot.highest_bidder_id ?? 'unknown', profileId)}.
            </p>
          )}
          {leading && (
            <p className="text-[10px] text-profit">
              You currently lead at {formatUsd(currentBid)}. A new bid must be at least {formatUsd(minNext)}.
            </p>
          )}
        </section>
      )}

      {live && own && (
        <div className="flex items-start gap-2 rounded-xl border border-lavender/25 bg-lavender/6 px-3 py-2.5 text-[11px] leading-relaxed text-text2">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
          <span>
            You own this lot. Self-bidding and self-buying are blocked by the engine.
            {lot.kind !== 'bundle_buy_now' && lot.bid_count > 0
              ? ' Auctions with bids cannot be cancelled.'
              : ' You can cancel it from the footer to return escrowed items.'}
          </span>
        </div>
      )}

      {actionError != null && <InlineError error={actionError} />}
    </div>
  )
}

function Stat({
  label,
  value,
  sub,
  tone = 'default',
}: {
  label: string
  value: string
  sub?: string
  tone?: 'default' | 'lavender' | 'warn'
}) {
  return (
    <div className="rounded-xl border border-line bg-bg/50 px-3 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 text-sm font-semibold',
          tone === 'lavender' ? 'text-lavender' : tone === 'warn' ? 'text-warn' : 'text-text',
        )}
      >
        {value}
      </p>
      {sub && <p className="mt-0.5 text-[10px] text-text3">{sub}</p>}
    </div>
  )
}
