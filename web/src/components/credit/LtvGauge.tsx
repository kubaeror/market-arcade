import type { CreditRatesView } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  creditGaugeMarkers,
  formatLtvPercent,
  ltvGaugePercent,
  ltvTone,
} from '../../lib/credit'
import { formatRateBps } from '../../lib/format'

const TONE_TEXT: Record<'safe' | 'warn' | 'danger', string> = {
  safe: 'text-profit',
  warn: 'text-warn',
  danger: 'text-loss',
}

export function LtvGauge({
  ltvBps,
  rates,
  showMarkers = true,
}: {
  ltvBps: number | null | undefined
  rates: CreditRatesView
  showMarkers?: boolean
}) {
  const tone = ltvTone(ltvBps, rates)
  const current = ltvGaugePercent(ltvBps)
  const margin = ltvGaugePercent(rates.margin_call_ltv_bps)
  const liquidation = ltvGaugePercent(rates.liquidation_ltv_bps)
  const markers = creditGaugeMarkers(rates)

  return (
    <div
      className="space-y-2"
      role="meter"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-valuenow={Math.round(current)}
      aria-valuetext={`LTV ${formatLtvPercent(ltvBps)}`}
      aria-label="Loan-to-value gauge"
    >
      <div className="flex items-center justify-between gap-2">
        <span className="text-[10px] tracking-wide text-text3 uppercase">Loan-to-value</span>
        <span className={cn('num text-sm font-bold', TONE_TEXT[tone])}>
          {formatLtvPercent(ltvBps)}
        </span>
      </div>
      <div className="relative h-3.5 overflow-hidden rounded-full border border-line bg-white/6">
        <div
          className="absolute inset-y-0 left-0 bg-profit/35"
          style={{ width: `${Math.min(100, margin)}%` }}
        />
        <div
          className="absolute inset-y-0 bg-warn/40"
          style={{ left: `${Math.min(100, margin)}%`, width: `${Math.max(0, liquidation - margin)}%` }}
        />
        <div
          className="absolute inset-y-0 right-0 bg-loss/45"
          style={{ left: `${Math.min(100, liquidation)}%` }}
        />
        <div
          className={cn(
            'absolute inset-y-0 left-0 rounded-full transition-[width] duration-300',
            tone === 'safe' ? 'bg-profit/70' : tone === 'warn' ? 'bg-warn/80' : 'bg-loss/85',
          )}
          style={{ width: `${current}%` }}
        />
        {[rates.effective_max_ltv_bps, rates.margin_call_ltv_bps, rates.liquidation_ltv_bps].map(
          (threshold, index) => {
            const left = ltvGaugePercent(threshold)
            if (left <= 0 || left >= 100) {
              return null
            }
            return (
              <span
                key={index}
                aria-hidden
                className="absolute inset-y-0 w-px bg-black/60"
                style={{ left: `${left}%` }}
              />
            )
          },
        )}
        <span
          aria-hidden
          className="absolute top-1/2 size-2 -translate-x-1/2 -translate-y-1/2 rounded-full bg-text shadow"
          style={{ left: `${Math.min(100, Math.max(0, current))}%` }}
        />
      </div>
      <div className="flex items-center justify-between gap-2 text-[10px] text-text3">
        <span>0%</span>
        <span className="num">
          Max LTV {formatLtvPercent(rates.effective_max_ltv_bps)} · Grace{' '}
          {Math.round(rates.grace_period_ms / 3_600_000)}h
        </span>
        <span>100%</span>
      </div>
      {showMarkers && (
        <ul className="flex flex-wrap gap-x-4 gap-y-1 text-[10px] text-text3">
          {markers.map((marker) => (
            <li key={marker.id} className="inline-flex items-center gap-1.5">
              <span
                className={cn(
                  'size-1.5 rounded-full',
                  marker.tone === 'safe'
                    ? 'bg-profit'
                    : marker.tone === 'warn'
                      ? 'bg-warn'
                      : 'bg-loss',
                )}
                aria-hidden
              />
              {marker.label}
            </li>
          ))}
          <li className="num">Rate {formatRateBps(rates.effective_daily_rate_bps)} / day</li>
        </ul>
      )}
    </div>
  )
}
