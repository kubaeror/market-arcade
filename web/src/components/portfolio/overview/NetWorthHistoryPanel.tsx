import { useMemo } from 'react'
import { LineChart as LineChartIcon } from 'lucide-react'

import { usePortfolioHistory } from '../../../hooks/portfolioQueries'
import { formatQty, formatSignedUsd, formatUsd, formatWorldTime } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { Panel } from '../../ui/Card'
import { LineChart } from '../../ui/LineChart'
import { SkeletonRows } from '../../ui/Skeleton'

/** Net-worth series from `GET /api/portfolio/history` (server-recorded daily samples). */
export function NetWorthHistoryPanel() {
  const historyQuery = usePortfolioHistory(true)
  const data = historyQuery.data
  const samples = useMemo(() => data?.items ?? [], [data?.items])
  const points = useMemo(
    () => samples.map((sample) => ({ t: sample.world_time_ms, v: sample.net_worth_cents })),
    [samples],
  )
  const first = samples[0]
  const latest = samples[samples.length - 1]
  const deltaCents = first && latest ? latest.net_worth_cents - first.net_worth_cents : 0
  const loading = historyQuery.isLoading && !data

  return (
    <Panel
      title="Net worth history"
      subtitle="Daily server snapshots recorded at profile creation and each game-day boundary"
      icon={<LineChartIcon className="size-4" aria-hidden />}
      tone="lavender-dim"
      action={
        samples.length > 0 ? (
          <Badge tone="neutral" mono>
            {formatQty(samples.length)} sample{samples.length === 1 ? '' : 's'}
          </Badge>
        ) : undefined
      }
    >
      {loading ? (
        <SkeletonRows rows={5} label="Loading net worth history…" />
      ) : historyQuery.isError && samples.length === 0 ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-card border border-warn/25 bg-warn/[0.04] px-3 py-2.5 text-[11px] text-text2">
          <span>
            Net-worth history could not be loaded. The current breakdown below is still live; try
            refreshing the series.
          </span>
          <Button variant="secondary" size="xs" onClick={() => void historyQuery.refetch()}>
            Retry history
          </Button>
        </div>
      ) : samples.length === 0 ? (
        <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
          No net-worth history samples yet. The server records one at profile creation and at each
          game-day boundary — the chart appears after your first recorded snapshot.
        </p>
      ) : (
        <div className="space-y-3" aria-busy={historyQuery.isFetching && Boolean(data) ? true : undefined}>
          {historyQuery.isFetching && data && (
            <p role="status" className="text-micro text-warn">
              Refreshing history — showing the last loaded samples…
            </p>
          )}
          <div className="grid gap-2 sm:grid-cols-3">
            <div className="rounded-card border border-line bg-bg/45 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Latest net worth</p>
              <p className="num mt-1 text-sm font-semibold text-text">
                {formatUsd(latest?.net_worth_cents ?? 0)}
              </p>
              <p className="num mt-0.5 text-[10px] text-text3">
                {latest ? formatWorldTime(latest.world_time_ms) : '—'}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/45 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Change since first sample</p>
              <p
                className={
                  deltaCents > 0
                    ? 'num mt-1 text-sm font-semibold text-profit'
                    : deltaCents < 0
                      ? 'num mt-1 text-sm font-semibold text-loss'
                      : 'num mt-1 text-sm font-semibold text-text'
                }
              >
                {formatSignedUsd(deltaCents)}
              </p>
              <p className="num mt-0.5 text-[10px] text-text3">
                {first && latest
                  ? `${formatWorldTime(first.world_time_ms)} → ${formatWorldTime(latest.world_time_ms)}`
                  : '—'}
              </p>
            </div>
            <div className="rounded-card border border-line bg-bg/45 px-3 py-2">
              <p className="text-micro tracking-wide text-text3 uppercase">Lifetime realized P&amp;L</p>
              <p
                className={
                  (data?.realized_profit_cents ?? 0) >= 0
                    ? 'num mt-1 text-sm font-semibold text-profit'
                    : 'num mt-1 text-sm font-semibold text-loss'
                }
              >
                {formatSignedUsd(data?.realized_profit_cents ?? 0)}
              </p>
              <p className="num mt-0.5 text-[10px] text-text3">
                Live inventory FVM {formatUsd(data?.inventory_value_cents ?? 0)}
              </p>
            </div>
          </div>
          <LineChart
            data={points}
            height={220}
            color="lavender"
            formatValue={(value) => formatUsd(value)}
            formatTime={(value) => formatWorldTime(value)}
            ariaLabel={`Net worth history with ${samples.length} daily sample${samples.length === 1 ? '' : 's'}`}
            emptyLabel="No net-worth history samples yet."
          />
          <p className="text-[10px] leading-relaxed text-text3">
            Server-side samples from <span className="num">/api/portfolio/history</span> (newest 90
            day boundaries). Values reflect live marks when recorded; no client-side projections are
            added.
          </p>
        </div>
      )}
    </Panel>
  )
}
