import { BookOpen, Info } from 'lucide-react'

import type { IndicativeBook, IndicativeConfidence, IndicativeLevel } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { Badge, type BadgeTone } from '../ui/Badge'
import { Tooltip } from '../ui/Tooltip'

const CONFIDENCE_BADGE: Record<IndicativeConfidence, { label: string; tone: BadgeTone; hint: string }> = {
  live: {
    label: 'Live ref',
    tone: 'mint',
    hint: 'Effective FVM reference comes from a live PriceBook median; no confidence penalty is applied.',
  },
  heuristic: {
    label: 'Heuristic ref',
    tone: 'lavender-dim',
    hint: 'No live PriceBook median is mapped for this SKU; the catalog heuristic reference is used.',
  },
  stale: {
    label: 'Stale ref',
    tone: 'warn',
    hint: 'The applied PriceBook artifact is older than 7 days; a staleness penalty widens the spread.',
  },
}

function IndicativeLevelRow({ level }: { level: IndicativeLevel }) {
  const bid = level.side === 'bid'
  return (
    <div className="flex items-center justify-between gap-2 rounded px-1.5 py-1 text-[11px]">
      <span className="flex items-center gap-1.5 text-text3">
        <span className="num w-4 text-right">{level.level}</span>
        <span
          className={cn(
            'num font-semibold',
            bid ? 'text-profit' : 'text-loss',
          )}
        >
          {formatUsd(level.price_cents)}
        </span>
      </span>
      <span className="num text-text2">×{formatQty(level.qty)}</span>
    </div>
  )
}

function IndicativeBookSide({
  side,
  levels,
}: {
  side: 'bid' | 'ask'
  levels: IndicativeLevel[]
}) {
  return (
    <div className="min-w-0 rounded-lg border border-line bg-bg/35 p-1.5">
      <div className="mb-1 flex items-center justify-between px-1.5 text-[10px] tracking-wide text-text3 uppercase">
        <span className={side === 'bid' ? 'text-profit' : 'text-loss'}>
          {side === 'bid' ? 'Indicative bids' : 'Indicative asks'}
        </span>
        <span>Lvl · Price · Qty</span>
      </div>
      {levels.length === 0 ? (
        <p className="px-1.5 py-2 text-[11px] text-text3">No synthetic levels</p>
      ) : (
        <div className="space-y-0.5">
          {levels.map((level) => (
            <IndicativeLevelRow key={`${level.side}-${level.level}`} level={level} />
          ))}
        </div>
      )}
    </div>
  )
}

/**
 * Compact display of deterministic indicative Market Maker depth. These
 * levels are synthetic and never executable: the component intentionally
 * renders no order actions, buttons or links.
 */
export function IndicativeBookPanel({
  book,
  className,
  hasBackedQuotes = false,
}: {
  book?: IndicativeBook | null
  className?: string
  hasBackedQuotes?: boolean
}) {
  if (!book) {
    return null
  }
  const bids = book.levels.filter((level) => level.side === 'bid')
  const asks = book.levels.filter((level) => level.side === 'ask')
  const confidence = CONFIDENCE_BADGE[book.confidence] ?? CONFIDENCE_BADGE.heuristic

  return (
    <section
      aria-label="Indicative Market Maker depth (display only — not executable)"
      data-testid="indicative-book-panel"
      className={cn(
        'rounded-xl border border-lavender-dim/25 bg-lavender-dim/[0.045] p-3',
        className,
      )}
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
              Indicative Market Maker depth (display only — not executable)
            </h3>
            <p className="mt-0.5 text-[10px] leading-snug text-text3">
              Synthetic quote ladder derived from the effective FVM anchor, supply tier, confidence and volatility.
            </p>
          </div>
        </div>
        <div className="flex items-center gap-1.5">
          <Tooltip content="Indicative depth is display-only synthetic liquidity. It cannot be ordered, matched or escrowed; no balances or inventory change.">
            <span
              tabIndex={0}
              aria-label="About indicative Market Maker depth"
              className="flex size-5 cursor-help items-center justify-center rounded-full border border-line text-text3 outline-none focus-visible:ring-2 focus-visible:ring-lavender/50"
            >
              <Info className="size-3" aria-hidden />
            </span>
          </Tooltip>
          <Badge tone="outline" dot>
            Display only
          </Badge>
        </div>
      </header>

      <div className="mt-2.5 grid grid-cols-3 gap-2 rounded-lg border border-line bg-bg/45 px-2.5 py-1.5 text-center text-[11px]">
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Indicative mid</p>
          <p className="num mt-0.5 font-semibold text-text">{formatUsd(book.mid_cents)}</p>
        </div>
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Spread</p>
          <p className="num mt-0.5 font-semibold text-text">
            {formatPercentBps(book.spread_bps, { signed: false, decimals: 2 })}
          </p>
        </div>
        <div>
          <p className="text-[10px] tracking-wide text-text3 uppercase">Confidence</p>
          <div className="mt-0.5 flex justify-center">
            <Tooltip content={confidence.hint}>
              <Badge tone={confidence.tone}>{confidence.label}</Badge>
            </Tooltip>
          </div>
        </div>
      </div>

      <div className="mt-2 flex flex-wrap items-center gap-1.5">
        <Badge tone="lavender-dim">{book.liquidity_tier} liquidity</Badge>
        {book.supply_tier && <Badge tone="neutral">{book.supply_tier} supply</Badge>}
        <Badge tone="neutral" mono>
          {book.source}
        </Badge>
      </div>

      <div className="mt-2.5 grid grid-cols-2 gap-2">
        <IndicativeBookSide side="bid" levels={bids} />
        <IndicativeBookSide side="ask" levels={asks} />
      </div>

      {hasBackedQuotes && (
        <p
          data-testid="indicative-backed-note"
          className="mt-2 rounded-lg border border-lavender-dim/25 bg-lavender-dim/[0.05] px-2.5 py-1.5 text-[10px] leading-relaxed text-text2"
        >
          Backed executable MM orders are resting in the real order book and can be traded through
          normal matching; the indicative ladder above remains display-only.
        </p>
      )}

      <p className="mt-2 border-t border-line/70 pt-2 text-[10px] leading-relaxed text-text3">
        Display only — not executable. These synthetic levels are not resting orders and cannot be
        traded, matched or escrowed.
      </p>
    </section>
  )
}
