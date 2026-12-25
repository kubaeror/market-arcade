import { formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { InlineError } from '../ui/States'

/** Step 3 review summary for listing a bundle lot. */
export function BundleLotReviewStep({
  title,
  description,
  positions,
  units,
  durationDays,
  priceCents,
  rows,
  estimatedCommission,
  submitError,
}: {
  title: string
  description: string
  positions: number
  units: number
  durationDays: string
  priceCents: number | null
  rows: Array<{ label: string; qty: number }>
  estimatedCommission: number | null
  submitError: unknown
}) {
  return (
    <div className="space-y-3">
      <div className="rounded-card border border-lavender/25 bg-lavender/5 p-4">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <p className="font-display text-sm font-semibold text-text">
              {title.trim() || 'Untitled bundle lot'}
            </p>
            <p className="mt-0.5 text-body-lg text-text3">
              {positions} position{positions === 1 ? '' : 's'} · {formatQty(units)} units ·{' '}
              {durationDays} day{durationDays === '1' ? '' : 's'}
            </p>
            {description.trim() && (
              <p className="mt-1 max-w-lg text-body-lg text-text2">{description.trim()}</p>
            )}
          </div>
          <Badge tone="lavender" className="num">
            {formatUsd(priceCents ?? 0)}
          </Badge>
        </div>
      </div>
      <ul className="max-h-[220px] divide-y divide-line/60 overflow-y-auto rounded-card border border-line bg-bg/40">
        {rows.map((row, index) => (
          <li key={`${row.label}:${index}`} className="flex items-center justify-between gap-2 px-3 py-2 text-body-lg">
            <span className="truncate text-text2">{row.label}</span>
            <span className="num shrink-0 text-text3">×{row.qty}</span>
          </li>
        ))}
      </ul>
      <div className="grid gap-2 text-xs sm:grid-cols-2">
        <div className="rounded-inner border border-line bg-bg/50 px-3 py-2">
          <p className="text-micro text-text3">Listing fee</p>
          <p className="num mt-0.5 font-semibold text-profit">$0.00</p>
        </div>
        <div className="rounded-inner border border-line bg-bg/50 px-3 py-2">
          <p className="text-micro text-text3">Estimated 3% commission on sale</p>
          <p className="num mt-0.5 font-semibold text-text">
            {estimatedCommission != null ? formatUsd(estimatedCommission) : '—'}
          </p>
        </div>
      </div>
      <p className="text-body-lg leading-relaxed text-text3">
        Listing escrows these items immediately. Buyers pay the whole lot price in Vault Balance; you receive
        the price minus the 3% commission. You can cancel anytime before a sale.
      </p>
      {submitError != null && <InlineError error={submitError} />}
    </div>
  )
}
