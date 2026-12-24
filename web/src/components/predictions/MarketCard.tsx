import { Link } from 'react-router-dom'
import { ArrowRight, Clock3, Droplets, TrendingUp } from 'lucide-react'

import type { PredictionMarketItem, PredictionPositionRaw } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import {
  formatPredictionCents,
  formatPredictionPercent,
  formatSharesMicro,
  positionSharesForSide,
  predictionStatusLabel,
  predictionStatusTone,
} from '../../lib/predictions'
import { Badge } from '../ui/Badge'
import { Countdown } from '../ui/Countdown'

export function PredictionPriceSplit({
  yesCents,
  noCents,
  compact = false,
}: {
  yesCents: number
  noCents: number
  compact?: boolean
}) {
  const total = Math.max(1, yesCents + noCents)
  const yesWidth = Math.round((yesCents / total) * 100)
  return (
    <div className="space-y-1.5">
      <div className="flex items-baseline justify-between gap-2">
        <div>
          <span className="text-[10px] font-semibold tracking-wide text-profit uppercase">YES</span>
          <p className={cn('num font-bold text-profit', compact ? 'text-lg' : 'text-xl')}>
            {formatPredictionPercent(yesCents)}
          </p>
        </div>
        <div className="text-right">
          <span className="text-[10px] font-semibold tracking-wide text-loss uppercase">NO</span>
          <p className={cn('num font-bold text-loss', compact ? 'text-lg' : 'text-xl')}>
            {formatPredictionPercent(noCents)}
          </p>
        </div>
      </div>
      <div
        className="flex h-1.5 overflow-hidden rounded-full bg-white/8"
        role="img"
        aria-label={`YES ${yesCents} percent, NO ${noCents} percent`}
      >
        <div className="bg-profit" style={{ width: `${yesWidth}%` }} />
        <div className="flex-1 bg-loss" />
      </div>
    </div>
  )
}

export function MarketCard({
  item,
  worldNow,
}: {
  item: PredictionMarketItem
  worldNow: number
}) {
  const market = item.market
  const closed = item.status !== 'open' || item.close_at_ms <= worldNow
  const myYes = positionSharesForSide(item.my_position as PredictionPositionRaw | null, 'yes')
  const myNo = positionSharesForSide(item.my_position as PredictionPositionRaw | null, 'no')
  return (
    <article className="group card-surface flex flex-col overflow-hidden transition-all hover:-translate-y-0.5 hover:border-line-strong hover:shadow-pop">
      <div className="flex items-center justify-between gap-2 border-b border-line/70 px-4 py-2.5">
        <div className="flex min-w-0 items-center gap-1.5">
          <Badge tone="lavender" className="capitalize">
            {humanizeKey(item.category || 'event')}
          </Badge>
          <Badge tone={predictionStatusTone(item.status)} dot>
            {predictionStatusLabel(item.status)}
          </Badge>
        </div>
        <span className="num shrink-0 text-[10px] text-text3">#{item.market_id.replace(/^pm_?/, '')}</span>
      </div>
      <div className="flex flex-1 flex-col gap-3 p-4">
        <h3 className="font-display text-sm leading-snug font-semibold text-text">
          {item.question}
        </h3>
        <PredictionPriceSplit yesCents={item.price_yes_cents} noCents={item.price_no_cents} />
        <p className="text-[11px] text-text3">
          YES trades at {formatPredictionCents(item.price_yes_cents)} / share · NO at{' '}
          {formatPredictionCents(item.price_no_cents)}
        </p>
        <div className="grid grid-cols-2 gap-2 text-[11px]">
          <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-2">
            <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
              <TrendingUp className="size-3" aria-hidden /> Volume
            </p>
            <p className="num mt-0.5 font-semibold text-text">
              {formatUsd(item.total_volume_cents)}
            </p>
          </div>
          <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-2">
            <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
              <Droplets className="size-3" aria-hidden /> Liquidity
            </p>
            <p className="num mt-0.5 font-semibold text-text">
              {formatUsd(market.pool_cash_cents)}
            </p>
          </div>
        </div>
        {(myYes > 0 || myNo > 0) && (
          <div className="flex flex-wrap gap-1.5 text-[10px]">
            {myYes > 0 && (
              <Badge tone="profit" mono>
                YES {formatSharesMicro(myYes)} shares
              </Badge>
            )}
            {myNo > 0 && (
              <Badge tone="loss" mono>
                NO {formatSharesMicro(myNo)} shares
              </Badge>
            )}
            {item.my_position_value_cents != null && (
              <span className="num text-text3">
                value {formatUsd(item.my_position_value_cents)}
              </span>
            )}
          </div>
        )}
        <div className="mt-auto flex flex-wrap items-center justify-between gap-2 border-t border-line/70 pt-3 text-[11px] text-text3">
          <span className="inline-flex items-center gap-1.5">
            <Clock3 className="size-3.5" aria-hidden />
            {closed
              ? item.status === 'open'
                ? `Closes ${formatWorldTime(item.close_at_ms)}`
                : `Resolves ${formatWorldTime(item.resolve_at_ms)}`
              : 'Closes in'}
            {!closed && (
              <Countdown
                targetMs={item.close_at_ms}
                nowMs={worldNow}
                className="font-semibold text-text"
              />
            )}
          </span>
          <Link
            to={`/predictions/${encodeURIComponent(item.market_id)}`}
            className="inline-flex items-center gap-1 font-display font-semibold text-lavender-dim transition-colors hover:text-text"
          >
            Trade market <ArrowRight className="size-3.5" aria-hidden />
          </Link>
        </div>
        <p className="num text-[10px] text-text3">
          Resolves {formatWorldTime(item.resolve_at_ms)} · {formatQty(market.trade_count)} trades
        </p>
      </div>
    </article>
  )
}
