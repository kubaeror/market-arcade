import type { PredictionStatus } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatPredictionCents,
  formatPredictionPercent,
  predictionOutcomeLabel,
  predictionStatusLabel,
  predictionStatusTone,
} from '../../lib/predictions'
import { Badge } from '../ui/Badge'
import { PredictionPriceSplit } from './MarketCard'

export function MarketCardPriceSummary({
  yesCents,
  noCents,
  status,
  outcome,
  resolutionDetail,
}: {
  yesCents: number
  noCents: number
  status: PredictionStatus
  outcome: boolean | null
  resolutionDetail?: string
}) {
  return (
    <div className="rounded-card border border-line bg-bg/50 p-4">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[10px] tracking-wide text-text3 uppercase">Current prices</span>
        <Badge tone={predictionStatusTone(status)} dot>
          {predictionStatusLabel(status)}
        </Badge>
      </div>
      <div className="mt-3">
        <PredictionPriceSplit yesCents={yesCents} noCents={noCents} />
      </div>
      <div className="mt-3 grid grid-cols-2 gap-2 text-[11px]">
        <div className="rounded-lg border border-profit/20 bg-profit/[0.05] px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">YES share</p>
          <p className="num mt-0.5 font-semibold text-profit">
            {formatPredictionCents(yesCents)} · {formatPredictionPercent(yesCents)}
          </p>
          <p className="mt-0.5 text-[10px] text-text3">pays 100¢ if YES</p>
        </div>
        <div className="rounded-lg border border-loss/20 bg-loss/[0.05] px-2.5 py-2">
          <p className="text-[9px] tracking-wide text-text3 uppercase">NO share</p>
          <p className="num mt-0.5 font-semibold text-loss">
            {formatPredictionCents(noCents)} · {formatPredictionPercent(noCents)}
          </p>
          <p className="mt-0.5 text-[10px] text-text3">pays 100¢ if NO</p>
        </div>
      </div>
      <p
        className={cn(
          'mt-3 text-[11px] leading-relaxed',
          status === 'void' ? 'text-warn' : 'text-text3',
        )}
      >
        {status === 'resolved' || status === 'void'
          ? `${predictionOutcomeLabel(status, outcome)}${resolutionDetail ? ` — ${resolutionDetail}` : ''}`
          : 'Prices are implied probabilities between 1¢ and 99¢. Each winning share settles at 100¢; losing shares settle at 0¢.'}
      </p>
    </div>
  )
}
