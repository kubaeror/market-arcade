import { formatSignedUsd, formatUsd } from '../../lib/format'
import {
  predictionBuyPayoff,
} from '../../lib/predictions'
import type { PredictionSide, PredictionTradePreview } from '../../api/types'

export function Row({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <dt className="text-text3">{label}</dt>
      <dd className="num font-medium text-text">{value}</dd>
    </div>
  )
}

export function BuyScenarios({
  preview,
  side,
}: {
  preview: PredictionTradePreview
  side: PredictionSide
}) {
  const payoff = predictionBuyPayoff(preview)
  return (
    <div className="mt-2 grid gap-1.5 sm:grid-cols-2">
      <div className="rounded-lg border border-profit/25 bg-profit/8 px-2.5 py-2 text-[11px]">
        <p className="font-semibold text-profit">If {side.toUpperCase()} wins</p>
        <p className="num mt-0.5 text-text">
          Payout {formatUsd(payoff.maxPayoutCents)} · profit {formatSignedUsd(payoff.profitIfWinCents)}
        </p>
      </div>
      <div className="rounded-lg border border-loss/25 bg-loss/8 px-2.5 py-2 text-[11px]">
        <p className="font-semibold text-loss">If {side.toUpperCase()} loses</p>
        <p className="num mt-0.5 text-text">
          Amount at risk {formatSignedUsd(payoff.lossIfLoseCents)}
        </p>
      </div>
    </div>
  )
}
