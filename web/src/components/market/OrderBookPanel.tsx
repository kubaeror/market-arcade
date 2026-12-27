import { BookOpen, EyeOff } from 'lucide-react'

import type { BookLevel } from '../../api/types'
import { useMarketBook } from '../../hooks/queries'
import { useIncrementalWindow } from '../../hooks/useIncrementalWindow'
import { cn } from '../../lib/cn'
import { orderStatusLabel, sideLabel } from '../../lib/enumLabels'
import { formatPercentBps, formatQty, formatUsd, pluralize } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { ListWindowControls } from '../ui/ListWindowControls'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { IndicativeBookPanel } from './IndicativeBookPanel'
import { MarketDepthPanel, type DepthSelection } from './MarketDepthPanel'

function DepthRow({
  level,
  side,
  maxCumulative,
}: {
  level: BookLevel
  side: 'bid' | 'ask'
  maxCumulative: number
}) {
  const pct = maxCumulative > 0 ? Math.min(100, (level.cumulative_qty / maxCumulative) * 100) : 0
  const own = level.own_qty > 0
  const marketMakerQty = level.market_maker_qty ?? 0
  return (
    <div className="relative flex items-center justify-between gap-2 overflow-hidden rounded px-2 py-[5px] text-[11px]">
      <div
        aria-hidden
        className={cn(
          'absolute inset-y-0 transition-[width]',
          side === 'bid' ? 'right-0 bg-profit/10' : 'left-0 bg-loss/10',
        )}
        style={{ width: `${pct}%` }}
      />
      <span
        className={cn(
          'num relative z-10 font-semibold',
          side === 'bid' ? 'text-profit' : 'text-loss',
        )}
      >
        {formatUsd(level.price_cents)}
      </span>
      <span className="num relative z-10 flex items-center gap-1 text-text2">
        {own && (
          <span
            className="size-1.5 rounded-full bg-lavender shadow-[0_0_6px_var(--color-purple)]"
            title={`Your quantity on this level: ${formatQty(level.own_qty)}`}
          />
        )}
        {marketMakerQty > 0 && (
          <span
            className="rounded border border-lavender-dim/40 bg-lavender-dim/10 px-1 text-micro font-semibold tracking-wide text-lavender-dim"
            title={`Backed Market Maker venue liquidity on this level: ${formatQty(marketMakerQty)} units (real escrowed orders)`}
          >
            MM
          </span>
        )}
        {formatQty(level.qty)}
      </span>
      <span className="num relative z-10 w-12 text-right text-text3">
        {formatQty(level.cumulative_qty)}
      </span>
    </div>
  )
}

export function OrderBookPanel({
  sku,
  onSelectOffer,
}: {
  sku: string
  onSelectOffer?: (selection: DepthSelection) => void
}) {
  const query = useMarketBook(sku)
  const book = query.data
  const allBids = book?.bids ?? []
  const allAsks = book?.asks ?? []
  const totalLevels = Math.max(allBids.length, allAsks.length)
  const window = useIncrementalWindow({
    total: totalLevels,
    step: 12,
    initial: 12,
    resetKey: sku,
  })
  const bids = allBids.slice(0, window.visibleCount)
  const asks = allAsks.slice(0, window.visibleCount)
  const maxCum = Math.max(
    1,
    ...bids.map((level) => level.cumulative_qty),
    ...asks.map((level) => level.cumulative_qty),
  )
  const hasMarketMakerQuotes = [...bids, ...asks].some(
    (level) => (level.market_maker_qty ?? 0) > 0,
  )
  const fullExecutableBook = book?.executable_book ?? null
  const executableBook =
    fullExecutableBook && totalLevels > window.visibleCount
      ? {
          ...fullExecutableBook,
          bids: fullExecutableBook.bids.slice(0, window.visibleCount),
          asks: fullExecutableBook.asks.slice(0, window.visibleCount),
        }
      : fullExecutableBook
  const hasExecutableDepth =
    executableBook != null &&
    (executableBook.executable ||
      executableBook.bids.length > 0 ||
      executableBook.asks.length > 0)
  const stale = query.isFetching === true && Boolean(book)

  return (
    <Panel
      title="Order book"
      subtitle="Aggregated top levels · public iceberg tips only"
      icon={<BookOpen className="size-4" />}
      tone="lavender-dim"
      bodyClassName="p-3"
      action={
        book ? (
          <div className="flex items-center gap-1.5">
            {hasMarketMakerQuotes && (
              <Badge
                tone="info"
                title="Backed Market Maker orders are real escrowed limit orders executable through normal matching"
              >
                MM quotes
              </Badge>
            )}
            {book.own_orders.length > 0 ? (
              <Badge tone="lavender">{pluralize(book.own_orders.length, 'own order')}</Badge>
            ) : (
              <span className="hidden items-center gap-1 text-[10px] text-text3 sm:inline-flex">
                <EyeOff className="size-3" aria-hidden /> hidden reserves excluded
              </span>
            )}
          </div>
        ) : undefined
      }
    >
      {query.isLoading ? (
        <SkeletonRows rows={8} label="Loading order book…" />
      ) : query.isError ? (
        <ErrorState error={query.error} onRetry={() => void query.refetch()} compact />
      ) : !book ? null : (
        <div className="space-y-3" aria-busy={stale || undefined}>
          {hasExecutableDepth && executableBook ? (
            <MarketDepthPanel book={executableBook} onSelectOffer={onSelectOffer} />
          ) : book.indicative_book ? (
            <IndicativeBookPanel
              book={book.indicative_book}
              hasBackedQuotes={hasMarketMakerQuotes}
            />
          ) : null}
          <div className="grid grid-cols-3 gap-2 rounded-lg border border-line bg-bg/50 px-3 py-2 text-center text-[11px]">
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Mid</p>
              <p className="num mt-0.5 font-semibold text-text">
                {book.mid_cents != null ? formatUsd(book.mid_cents) : '—'}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Spread</p>
              <p className="num mt-0.5 font-semibold text-text">
                {book.spread_bps != null
                  ? formatPercentBps(book.spread_bps, { signed: false, decimals: 2 })
                  : '—'}
              </p>
            </div>
            <div>
              <p className="text-[10px] tracking-wide text-text3 uppercase">Last</p>
              <p className="num mt-0.5 font-semibold text-text">
                {book.last_price_cents != null ? formatUsd(book.last_price_cents) : '—'}
              </p>
            </div>
          </div>

          {!hasExecutableDepth && bids.length === 0 && asks.length === 0 ? (
            <EmptyState
              className="py-8"
              title="Book is empty"
              description="No resting bids or asks. Place a limit order to open the spread — reference and FVM still quote from catalog seeds."
            />
          ) : !hasExecutableDepth ? (
            <div className="grid gap-3 md:grid-cols-2">
              <div>
                <div className="mb-1 flex items-center justify-between px-2 text-[10px] tracking-wide text-text3 uppercase">
                  <span className="text-profit">Bids</span>
                  <span>Qty · Cum</span>
                </div>
                <div className="space-y-0.5 rounded-lg border border-line bg-bg/35 p-1">
                  {bids.length === 0 ? (
                    <p className="px-2 py-4 text-center text-[11px] text-text3">No bids</p>
                  ) : (
                    bids.map((level) => (
                      <DepthRow
                        key={level.price_cents}
                        level={level}
                        side="bid"
                        maxCumulative={maxCum}
                      />
                    ))
                  )}
                </div>
              </div>
              <div>
                <div className="mb-1 flex items-center justify-between px-2 text-[10px] tracking-wide text-text3 uppercase">
                  <span className="text-loss">Asks</span>
                  <span>Qty · Cum</span>
                </div>
                <div className="space-y-0.5 rounded-lg border border-line bg-bg/35 p-1">
                  {asks.length === 0 ? (
                    <p className="px-2 py-4 text-center text-[11px] text-text3">No asks</p>
                  ) : (
                    asks.map((level) => (
                      <DepthRow
                        key={level.price_cents}
                        level={level}
                        side="ask"
                        maxCumulative={maxCum}
                      />
                    ))
                  )}
                </div>
              </div>
            </div>
          ) : null}

          {book.own_orders.length > 0 && (
            <div className="rounded-lg border border-lavender/25 bg-lavender/[0.04] p-2.5">
              <p className="micro-label mb-1.5 flex items-center gap-1.5 text-lavender">
                <span className="size-1.5 rounded-full bg-lavender" aria-hidden /> Your resting orders
              </p>
              <div className="flex flex-wrap gap-1.5">
                {book.own_orders.map((order) => (
                  <span
                    key={order.id}
                    className="num rounded-md border border-lavender/25 bg-black/20 px-2 py-1 text-[10px] text-text2"
                  >
                    {sideLabel(order.side)} {formatQty(order.remaining_qty)} @{' '}
                    {order.price_cents != null ? formatUsd(order.price_cents) : 'MKT'}
                    <span className="ml-1 text-lavender">{orderStatusLabel(order.status)}</span>
                  </span>
                ))}
              </div>
            </div>
          )}

          {totalLevels > 12 && (
            <ListWindowControls
              visible={Math.min(window.visibleCount, totalLevels)}
              total={totalLevels}
              step={12}
              hasMore={window.hasMore}
              onShowMore={window.showMore}
              stale={stale}
              staleLabel="Refreshing order book — showing the last loaded levels…"
              loadMoreLabel="Show more book levels"
              itemLabel="levels"
              ariaLabel="Order book level pagination"
            />
          )}
          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line pt-2 text-[10px] text-text3">
            <span className="num">
              Reference <span className="text-lavender-dim">{formatUsd(book.reference_price_cents)}</span>
            </span>
            <span className="num">
              FVM <span className="text-lavender-dim">{formatUsd(book.fvm_cents)}</span>
            </span>
            <span className="num">rev {book.revision}</span>
          </div>
        </div>
      )}
    </Panel>
  )
}
