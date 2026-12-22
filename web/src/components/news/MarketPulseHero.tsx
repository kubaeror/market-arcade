import type { ReactNode } from 'react'
import { Activity, BarChart3, Gauge, Globe2, TrendingUp } from 'lucide-react'

import type { RegimeResponse, WorldStatusResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatIndexMicros,
  formatPercentBps,
  formatRateBps,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { LineChart } from '../ui/LineChart'
import { ProgressBar } from '../ui/ProgressBar'
import { ChangeBadge } from '../ui/Usd'

const REGIME_COPY: Record<string, string> = {
  calm: 'Orderly conditions: spreads are steady and the index is drifting with reference values.',
  bull: 'Buyers are in control: breadth is positive and momentum is feeding on itself.',
  euphoria: 'Speculative heat is elevated — big prints and chasing bids are moving the tape.',
  fear: 'Risk appetite is fading: defensive bids and wider spreads dominate the book.',
  crash: 'Forced selling and thin liquidity are dragging marks lower across the catalog.',
  recovery: 'Battered names are stabilizing as bargain hunters step back into the market.',
}

const REGIME_TONE: Record<string, string> = {
  calm: 'border-profit/30 bg-profit/10 text-profit',
  bull: 'border-profit/30 bg-profit/10 text-profit',
  euphoria: 'border-lavender/30 bg-lavender/10 text-lavender',
  fear: 'border-warn/30 bg-warn/10 text-warn',
  crash: 'border-loss/30 bg-loss/10 text-loss',
  recovery: 'border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim',
}

export function MarketPulseHero({
  status,
  regime,
}: {
  status: WorldStatusResponse | undefined
  regime: RegimeResponse | undefined
}) {
  const index = status?.index_summary
  const regimeLabel = status?.regime || index?.regime || 'calm'
  const history = (regime?.index_history ?? []).map((point) => ({
    t: point.at_ms,
    v: point.index_value_micros,
  }))
  const probabilities = Object.entries(status?.regime_probabilities_bps ?? {})
    .map(([key, value]) => ({ key, value }))
    .sort((a, b) => b.value - a.value)
  const change24 = index?.change_24h_bps ?? 0
  const chartColor = change24 >= 0 ? 'profit' : 'loss'

  return (
    <section className="relative overflow-hidden rounded-panel border border-line bg-surface shadow-card">
      <div
        aria-hidden
        className="pointer-events-none absolute inset-0"
        style={{
          background:
            'radial-gradient(60% 120% at 2% 0%, rgba(183,167,255,0.15), transparent 58%), radial-gradient(55% 110% at 98% 0%, rgba(183,167,255,0.1), transparent 62%), linear-gradient(125deg, #221f2c 0%, #16141d 62%, #221f2c 100%)',
        }}
      />
      <div className="relative grid gap-5 p-4 xl:grid-cols-[minmax(0,0.95fr)_minmax(0,1.05fr)] xl:items-center lg:p-5">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-lavender-dim/30 bg-lavender-dim/10 text-lavender-dim">
              <Activity className="size-4" aria-hidden />
            </span>
            <p className="micro-label text-lavender-dim/80">Market Pulse · V730 Index</p>
            <span
              className={cn(
                'rounded-full border px-2 py-0.5 text-[10px] font-semibold tracking-wide uppercase',
                REGIME_TONE[regimeLabel] ?? 'border-line bg-white/5 text-text2',
              )}
            >
              {humanizeKey(regimeLabel)} regime
            </span>
          </div>
          <div className="mt-3 flex flex-wrap items-end gap-x-4 gap-y-1.5">
            <p className="num font-display text-4xl leading-none font-bold tracking-tight text-text">
              {index ? formatIndexMicros(index.index_value_micros) : '—'}
            </p>
            <div className="flex flex-wrap items-center gap-2 pb-0.5 text-xs">
              <span className="inline-flex items-center gap-1 text-text3">
                24h <ChangeBadge bps={index?.change_24h_bps} />
              </span>
              <span className="inline-flex items-center gap-1 text-text3">
                7D <ChangeBadge bps={index?.change_7d_bps} />
              </span>
            </div>
          </div>
          <p className="mt-2 max-w-xl text-xs leading-relaxed text-text2">
            {REGIME_COPY[regimeLabel] ?? 'Simulated cap-weighted catalog index tracking fair value marks.'}
          </p>
          <div className="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-3">
            <PulseStat
              icon={<BarChart3 className="size-3.5" aria-hidden />}
              label="Breadth"
              value={index ? formatRateBps(index.breadth_bps, 1) : '—'}
            />
            <PulseStat
              icon={<TrendingUp className="size-3.5" aria-hidden />}
              label="Volume (window)"
              value={index ? formatUsd(index.volume_gross_cents) : '—'}
            />
            <PulseStat
              icon={<Globe2 className="size-3.5" aria-hidden />}
              label="World time"
              value={status ? formatWorldTime(status.world_time_ms) : '—'}
            />
          </div>
          {probabilities.length > 0 && (
            <div className="mt-3 grid gap-1.5 sm:grid-cols-2">
              {probabilities.slice(0, 6).map((entry) => (
                <div key={entry.key} className="flex items-center gap-2 text-[10px]">
                  <span className="w-16 shrink-0 text-text3 capitalize">{humanizeKey(entry.key)}</span>
                  <ProgressBar
                    value={entry.value}
                    max={10_000}
                    tone={entry.key === regimeLabel ? 'lavender-dim' : 'lavender'}
                    size="xs"
                    className="flex-1"
                  />
                  <span className="num w-9 shrink-0 text-right text-text2">
                    {formatPercentBps(entry.value, { signed: false, decimals: 0 })}
                  </span>
                </div>
              ))}
            </div>
          )}
        </div>

        <div className="rounded-card border border-line bg-bg/40 p-3">
          <div className="mb-2 flex items-center justify-between gap-2 text-[11px] text-text3">
            <span className="inline-flex items-center gap-1.5 font-display font-semibold text-text2">
              <Gauge className="size-3.5 text-lavender-dim" aria-hidden /> V730 index history
            </span>
            <Badge tone="neutral" mono>
              {history.length} pts
            </Badge>
          </div>
          <LineChart
            data={history}
            height={220}
            color={chartColor}
            formatValue={(value) => formatIndexMicros(value)}
            formatTime={(value) => formatWorldTime(value)}
            ariaLabel={`V730 index history with ${history.length} points`}
            emptyLabel="Index history builds as world ticks are simulated — the chart appears after the next day boundary."
          />
        </div>
      </div>
    </section>
  )
}

function PulseStat({
  icon,
  label,
  value,
}: {
  icon: ReactNode
  label: string
  value: string
}) {
  return (
    <div className="rounded-lg border border-line bg-bg/45 px-2.5 py-2">
      <p className="flex items-center gap-1 text-[9px] tracking-wide text-text3 uppercase">
        <span className="text-lavender-dim">{icon}</span> {label}
      </p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
