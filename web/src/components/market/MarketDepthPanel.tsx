import { BookOpen, Layers } from 'lucide-react'

import type { MarketDepthBook, MarketDepthLevel, MarketDepthOffer, OrderSide } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'

export interface DepthSelection {
  /** Ticket side derived from the book side (ask -> buy, bid -> sell). */
  side: OrderSide
  priceCents: number
  qty: number
  quoteId: string | null
  ownerLabel: string
  level: number
}

type BookSide = 'bid' | 'ask'

function ticketSideFor(bookSide: BookSide): OrderSide {
  return bookSide === 'bid' ? 'sell' : 'buy'
}

function offerKey(offer: MarketDepthOffer, index: number): string {
  return offer.quote_id ?? offer.order_id ?? `${offer.owner_actor_id}:${offer.price_cents}:${index}`
}

function DepthOfferRow({
  offer,
  side,
  level,
  onSelectOffer,
}: {
  offer: MarketDepthOffer
  side: BookSide
  level: MarketDepthLevel
  onSelectOffer?: (selection: DepthSelection) => void
}) {
  const common = {
    side: ticketSideFor(side),
    priceCents: offer.price_cents,
    qty: offer.qty,
    quoteId: offer.quote_id ?? null,
    ownerLabel: offer.owner_label,
    level: level.level,
  }
  return (
    <li>
      <button
        type="button"
        disabled={!onSelectOffer || !offer.executable}
        onClick={() => onSelectOffer?.(common)}
        data-testid="depth-offer"
        data-owner={offer.owner_actor_id}
        data-quote-id={offer.quote_id ?? ''}
        aria-label={`Select ${side} offer from ${offer.owner_label}: ${formatUsd(offer.price_cents)} for ${formatQty(offer.qty)} units, source ${offer.source}`}
        className="flex w-full items-center justify-between gap-2 rounded px-1.5 py-0.5 text-left text-[10px] text-text2 transition-colors hover:bg-white/[0.04] disabled:cursor-default disabled:hover:bg-transparent"
      >
        <span className="min-w-0 truncate" title={offer.owner_label}>
          {offer.owner_label}
        </span>
        <span className="flex shrink-0 items-center gap-1">
          <span className="num text-text3">{offer.source}</span>
          <span className="num font-semibold text-text2">×{formatQty(offer.qty)}</span>
        </span>
      </button>
    </li>
  )
}

function DepthLevelRow({
  level,
  side,
  maxCumulative,
  onSelectOffer,
}: {
  level: MarketDepthLevel
  side: BookSide
  maxCumulative: number
  onSelectOffer?: (selection: DepthSelection) => void
}) {
  const pct = maxCumulative > 0 ? Math.min(100, (level.cumulative_qty / maxCumulative) * 100) : 0
  const topOffer = level.offers[0]
  // A level may aggregate several offers/orders: do not bind one top quote id
  // to the whole level quantity or execution would silently limit to that
  // offer. A null quote id lets the price-limited ticket walk the level depth.
  const selection: DepthSelection = {
    side: ticketSideFor(side),
    priceCents: level.price_cents,
    qty: level.qty,
    quoteId: null,
    ownerLabel: topOffer?.owner_label ?? 'Market book',
    level: level.level,
  }
  return (
    <li className="rounded-md border border-line/60 bg-bg/35">
      <div className="relative overflow-hidden rounded-md">
        <div
          aria-hidden
          className={cn(
            'absolute inset-y-0',
            side === 'bid' ? 'right-0 bg-profit/12' : 'left-0 bg-loss/12',
          )}
          style={{ width: `${pct}%` }}
        />
        <button
          type="button"
          disabled={!onSelectOffer || !level.offers.some((offer) => offer.executable)}
          onClick={() => onSelectOffer?.(selection)}
          data-testid={`depth-level-${side}-${level.level}`}
          aria-label={`Select ${side} level ${level.level}: ${formatUsd(level.price_cents)} for ${formatQty(level.qty)} units`}
          className="relative z-10 flex w-full items-center justify-between gap-2 px-2 py-1 text-left text-[11px] transition-colors hover:bg-white/[0.04] disabled:cursor-default disabled:hover:bg-transparent"
        >
          <span
            className={cn(
              'num font-semibold',
              side === 'bid' ? 'text-profit' : 'text-loss',
            )}
          >
            {formatUsd(level.price_cents)}
          </span>
          <span className="num text-text2">×{formatQty(level.qty)}</span>
          <span className="num w-12 text-right text-text3">
            Σ {formatQty(level.cumulative_qty)}
          </span>
        </button>
      </div>
      {level.offers.length > 0 && (
        <ul className="space-y-0.5 border-t border-line/50 px-1 py-0.5" aria-label={`${side} level ${level.level} offers`}>
          {level.offers.map((offer, index) => (
            <DepthOfferRow
              key={offerKey(offer, index)}
              offer={offer}
              side={side}
              level={level}
              onSelectOffer={onSelectOffer}
            />
          ))}
        </ul>
      )}
    </li>
  )
}

function DepthSide({
  side,
  levels,
  maxCumulative,
  onSelectOffer,
}: {
  side: BookSide
  levels: MarketDepthLevel[]
  maxCumulative: number
  onSelectOffer?: (selection: DepthSelection) => void
}) {
  return (
    <div className="min-w-0 rounded-lg border border-line bg-bg/40 p-1.5">
      <div className="mb-1 flex items-center justify-between px-1 text-[10px] tracking-wide text-text3 uppercase">
        <span className={side === 'bid' ? 'text-profit' : 'text-loss'}>
          {side === 'bid' ? 'Bids' : 'Asks'}
        </span>
        <span>Price · Qty · Depth</span>
      </div>
      {levels.length === 0 ? (
        <p className="px-1.5 py-3 text-[11px] text-text3" data-testid={`depth-empty-${side}`}>
          No executable {side === 'bid' ? 'bids' : 'asks'}
        </p>
      ) : (
        <ul className="space-y-0.5">
          {levels.map((level) => (
            <DepthLevelRow
              key={`${side}-${level.level}-${level.price_cents}`}
              level={level}
              side={side}
              maxCumulative={maxCumulative}
              onSelectOffer={onSelectOffer}
            />
          ))}
        </ul>
      )}
    </div>
  )
}

/**
 * Interactive account-owned Market depth: server-authoritative levels and
 * concrete offers with public owner labels, source tags, quote ids and
 * generation/expiry metadata. Clicking a level/offer prefills the order ticket.
 */
export function MarketDepthPanel({
  book,
  onSelectOffer,
  className,
}: {
  book: MarketDepthBook
  onSelectOffer?: (selection: DepthSelection) => void
  className?: string
}) {
  const maxCumulative = Math.max(
    1,
    ...book.bids.map((level) => level.cumulative_qty),
    ...book.asks.map((level) => level.cumulative_qty),
  )
  return (
    <section
      aria-label="Executable account-owned Market depth"
      data-testid="market-depth-panel"
      className={cn('rounded-xl border border-lavender-dim/25 bg-lavender-dim/[0.04] p-3', className)}
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex min-w-0 items-start gap-2">
          <span
            className="mt-0.5 flex size-6 shrink-0 items-center justify-center rounded-md border border-lavender-dim/25 bg-bg/40 text-lavender-dim"
            aria-hidden
          >
            <BookOpen className="size-3.5" />
          </span>
          <div className="min-w-0">
            <h3 className="text-[12px] leading-snug font-semibold text-text">
              Executable market depth
            </h3>
            <p className="mt-0.5 text-[10px] leading-snug text-text3">
              Account-owned quotes and resting orders · click a level or offer to prefill the ticket
            </p>
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          <Badge tone="info" dot>
            <Layers className="size-3" aria-hidden /> Account-backed
          </Badge>
          <Badge tone="outline" mono>
            {book.source}
          </Badge>
        </div>
      </header>

      <div className="mt-2 grid grid-cols-3 gap-2 rounded-lg border border-line bg-bg/45 px-2.5 py-1.5 text-center text-[11px]">
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Mid</p>
          <p className="num mt-0.5 font-semibold text-text">
            {book.mid_cents != null ? formatUsd(book.mid_cents) : '—'}
          </p>
        </div>
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Generation</p>
          <p className="num mt-0.5 font-semibold text-text">#{book.generation}</p>
        </div>
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Revision</p>
          <p className="num mt-0.5 font-semibold text-text">rev {book.revision}</p>
        </div>
      </div>

      <div className="mt-2.5 grid grid-cols-1 gap-2 sm:grid-cols-2">
        <DepthSide
          side="bid"
          levels={book.bids}
          maxCumulative={maxCumulative}
          onSelectOffer={onSelectOffer}
        />
        <DepthSide
          side="ask"
          levels={book.asks}
          maxCumulative={maxCumulative}
          onSelectOffer={onSelectOffer}
        />
      </div>
    </section>
  )
}
