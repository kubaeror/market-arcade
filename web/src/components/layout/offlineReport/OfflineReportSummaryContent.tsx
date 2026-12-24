import { Link } from 'react-router-dom'
import { ArrowRight, Newspaper, TrendingDown, TrendingUp } from 'lucide-react'

import type { OfflineReport, OfflineReportSummary } from '../../../api/types'
import { cn } from '../../../lib/cn'
import { formatDuration, formatIndexMicros, formatQty, formatSignedUsd, formatUsd, formatWorldTime, pluralize } from '../../../lib/format'
import { Badge } from '../../ui/Badge'

export function OfflineReportSummaryContent({
  report,
  summary,
  showDetails,
  dismiss,
}: {
  report: OfflineReport | null | undefined
  summary?: OfflineReportSummary | null
  showDetails: boolean
  dismiss: () => void
}) {
  const netBefore = report?.net_worth_before_cents ?? summary?.net_worth_before_cents ?? null
  const netAfter = report?.net_worth_after_cents ?? summary?.net_worth_after_cents ?? null
  const delta = netBefore != null && netAfter != null ? netAfter - netBefore : null
  const realized = report?.realized_pnl_delta_cents ?? summary?.realized_pnl_delta_cents ?? null
  const unrealized = report?.unrealized_pnl_delta_cents ?? summary?.unrealized_pnl_delta_cents ?? null
  const elapsedReal = report?.elapsed_real_ms ?? summary?.elapsed_real_ms
  const elapsedGame = report?.elapsed_game_ms ?? summary?.elapsed_game_ms
  const ticks = report?.ticks ?? summary?.ticks
  const fills = report?.fills ?? []
  const headlines = report?.headlines ?? []
  const notifications = report?.notifications ?? []
  const leaks = report?.quiet_leaks ?? []
  const liquidations = report?.liquidation_events ?? []
  const watchlistAlerts = report?.watchlist_alerts ?? []
  const expiredOffers = report?.expired_offers ?? []
  const expiredWanted = report?.expired_wanted ?? []
  const endedLots = report?.ended_lots ?? []
  const autoFileEvents = report?.locker_events ?? []
  const marginEvents = report?.margin_events ?? []
  const promos = report?.promos ?? []
  const dailyRecaps = report?.daily_recaps ?? []
  const latestRecap = dailyRecaps.at(-1) ?? null
  const missedCount = expiredOffers.length + expiredWanted.length + endedLots.length
  const balancesBefore = report?.balances_before
  const balancesAfter = report?.balances_after ?? summary?.balances_after

  return (
    <>
          <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
            <Stat label="Real time away" value={elapsedReal != null ? formatDuration(elapsedReal) : '—'} />
            <Stat label="Game time" value={elapsedGame != null ? formatDuration(elapsedGame) : '—'} />
            <Stat label="Ticks replayed" value={ticks != null ? formatQty(ticks) : '—'} />
            <Stat
              label="Fills"
              value={report ? String(fills.length) : String(summary?.fills_count ?? 0)}
              tone={fills.length > 0 ? 'lavender-dim' : 'default'}
            />
          </div>

          <div className="grid gap-2.5 sm:grid-cols-3">
            <div className="rounded-card border border-line bg-raised/35 p-3">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Net worth</p>
              <div className="mt-1 flex items-baseline gap-2">
                <span className="num text-lg font-semibold text-text">
                  {netAfter != null ? formatUsd(netAfter) : '—'}
                </span>
                {delta != null && (
                  <span
                    className={cn(
                      'num text-xs font-medium',
                      delta >= 0 ? 'text-profit' : 'text-loss',
                    )}
                  >
                    {formatSignedUsd(delta)}
                  </span>
                )}
              </div>
              {netBefore != null && (
                <p className="num mt-0.5 text-[10px] text-text3">before {formatUsd(netBefore)}</p>
              )}
              {report && (
                <p className="num mt-1 text-[10px] text-text3">
                  external inflows {formatSignedUsd(report.external_inflow_delta_cents)} · fees paid{' '}
                  {formatUsd(report.fees_paid_cents)}
                </p>
              )}
            </div>
            <div className="rounded-card border border-line bg-raised/35 p-3">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Realized P/L</p>
              <p
                className={cn(
                  'num mt-1 text-lg font-semibold',
                  (realized ?? 0) >= 0 ? 'text-profit' : 'text-loss',
                )}
              >
                {realized != null ? formatSignedUsd(realized) : '—'}
              </p>
              <p className="mt-0.5 flex items-center gap-1 text-[10px] text-text3">
                {(realized ?? 0) >= 0 ? (
                  <TrendingUp className="size-3" aria-hidden />
                ) : (
                  <TrendingDown className="size-3" aria-hidden />
                )}
                closed positions during catch-up
              </p>
            </div>
            <div className="rounded-card border border-line bg-raised/35 p-3">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Unrealized P/L</p>
              <p
                className={cn(
                  'num mt-1 text-lg font-semibold',
                  (unrealized ?? 0) >= 0 ? 'text-profit' : 'text-loss',
                )}
              >
                {unrealized != null ? formatSignedUsd(unrealized) : '—'}
              </p>
              <p className="mt-0.5 text-[10px] text-text3">inventory &amp; open marks</p>
            </div>
          </div>

          {balancesAfter && (
            <div className="grid gap-2.5 sm:grid-cols-2">
              <div className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs">
                <p className="text-[10px] tracking-wide text-text3 uppercase">Balances before → after</p>
                <div className="mt-1 grid grid-cols-2 gap-2">
                  <div>
                    <p className="text-[10px] text-text3">Market</p>
                    <p className="num text-text2">
                      {balancesBefore ? formatUsd(balancesBefore.market_cents) : '—'} →{' '}
                      <span className="font-semibold text-lavender-dim">
                        {formatUsd(balancesAfter.market_cents)}
                      </span>
                    </p>
                  </div>
                  <div>
                    <p className="text-[10px] text-text3">Vault</p>
                    <p className="num text-text2">
                      {balancesBefore ? formatUsd(balancesBefore.vault_cents) : '—'} →{' '}
                      <span className="font-semibold text-lavender">
                        {formatUsd(balancesAfter.vault_cents)}
                      </span>
                    </p>
                  </div>
                </div>
              </div>
              {report && (
                <div className="rounded-card border border-line bg-bg/40 px-3 py-2.5 text-xs">
                  <p className="text-[10px] tracking-wide text-text3 uppercase">Portfolio marks</p>
                  <div className="mt-1 grid grid-cols-2 gap-x-3 gap-y-1 text-[11px] text-text2">
                    <span>
                      Inventory{' '}
                      <span className="num text-text">
                        {report.inventory_value_before_cents != null && report.inventory_value_after_cents != null
                          ? `${formatUsd(report.inventory_value_before_cents)} → ${formatUsd(report.inventory_value_after_cents)}`
                          : '—'}
                      </span>
                    </span>
                    <span>
                      Predictions{' '}
                      <span className="num text-text">
                        {report.prediction_value_before_cents != null && report.prediction_value_after_cents != null
                          ? `${formatUsd(report.prediction_value_before_cents)} → ${formatUsd(report.prediction_value_after_cents)}`
                          : '—'}
                      </span>
                    </span>
                    <span>
                      Debt{' '}
                      <span className="num text-loss">
                        {report.debt_before_cents != null && report.debt_after_cents != null
                          ? `${formatUsd(report.debt_before_cents)} → ${formatUsd(report.debt_after_cents)}`
                          : '—'}
                      </span>
                    </span>
                    <span>
                      Fees paid <span className="num text-text">{formatUsd(report.fees_paid_cents)}</span>
                    </span>
                  </div>
                </div>
              )}
            </div>
          )}

          <div className="flex flex-wrap gap-1.5">
            {(report?.gazette_issues ?? []).map((issue) => (
              <Link
                key={issue}
                to={`/news?tab=gazette&issue=${issue}`}
                onClick={dismiss}
                className="inline-flex items-center gap-1 rounded-full border border-lavender/30 bg-lavender/10 px-2 py-0.5 text-[10px] text-lavender hover:border-lavender/60"
              >
                New Gazette #{issue} <ArrowRight className="size-2.5" aria-hidden />
              </Link>
            ))}
            {leaks.length > 0 && <Badge tone="warn">{pluralize(leaks.length, 'Quiet Desk leak')}</Badge>}
            {liquidations.length > 0 && (
              <Badge tone="loss">{pluralize(liquidations.length, 'liquidation event')}</Badge>
            )}
            {marginEvents.length > 0 && (
              <Badge tone="loss">{pluralize(marginEvents.length, 'margin event')}</Badge>
            )}
            {report?.regime_changes.map((change, index) => (
              <Badge key={index} tone="info">
                Regime: {change}
              </Badge>
            ))}
            {watchlistAlerts.length > 0 && (
              <Badge tone="lavender-dim">{pluralize(watchlistAlerts.length, 'watchlist alert')}</Badge>
            )}
            {missedCount > 0 && <Badge tone="warn">{pluralize(missedCount, 'missed item')}</Badge>}
            {autoFileEvents.length > 0 && (
              <Badge tone="profit">{pluralize(autoFileEvents.length, 'auto-file move')}</Badge>
            )}
            {promos.length > 0 && <Badge tone="lavender">{pluralize(promos.length, 'promo change')}</Badge>}
          </div>

          {latestRecap && (
            <div
              className="rounded-card border border-lavender-dim/25 bg-lavender-dim/[0.05] p-3"
              data-testid="offline-recap-card"
            >
              <p className="micro-label mb-1.5 text-lavender-dim/80">
                Daily market recap · day {latestRecap.day_index}
              </p>
              <p className="text-xs font-medium text-text">{latestRecap.headline}</p>
              <p className="num mt-1 text-[10px] text-text3">
                V730 {formatIndexMicros(latestRecap.index_value_micros)} · 24h volume{' '}
                {formatUsd(latestRecap.volume_gross_cents)} · regime {latestRecap.regime}
                {latestRecap.active_events.length > 0
                  ? ` · events: ${latestRecap.active_events.join(', ')}`
                  : ''}
                {latestRecap.active_boom_kinds.length > 0
                  ? ` · booms: ${latestRecap.active_boom_kinds.join(', ')}`
                  : ''}
              </p>
            </div>
          )}

          {/* Always-visible highlights */}
          <div className="grid gap-3 lg:grid-cols-2">
            {headlines.length > 0 && (
              <div className="rounded-card border border-line bg-bg/40 p-3">
                <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                  <Newspaper className="size-3.5" aria-hidden /> Top headlines
                </p>
                <ul className="space-y-1.5 text-xs text-text2">
                  {headlines.slice(0, showDetails ? 20 : 5).map((headline, index) => (
                    <li key={headline.id ?? index} className="flex gap-2">
                      <span className="mt-1.5 size-1 shrink-0 rounded-full bg-lavender" aria-hidden />
                      <Link
                        to={`/news?article=${encodeURIComponent(headline.id)}`}
                        onClick={dismiss}
                        className="hover:text-lavender-dim"
                      >
                        {headline.headline}
                        <span className="num ml-1 text-[10px] text-text3">
                          {headline.world_time_ms ? formatWorldTime(headline.world_time_ms) : ''}
                        </span>
                      </Link>
                    </li>
                  ))}
                </ul>
              </div>
            )}

            {notifications.length > 0 && (
              <div className="rounded-card border border-line bg-bg/40 p-3">
                <p className="micro-label mb-2 text-text3">Profile notifications</p>
                <ul className="space-y-1 text-xs text-text2">
                  {notifications.slice(0, showDetails ? 20 : 5).map((item) => (
                    <li key={item.id}>
                      <span className="text-text">{item.title}</span>
                      {item.message ? ` — ${item.message}` : ''}
                      <span className="num ml-1 text-[10px] text-text3">
                        {item.world_time_ms ? formatWorldTime(item.world_time_ms) : ''}
                      </span>
                    </li>
                  ))}
                </ul>
              </div>
            )}
          </div>
    </>
  )
}

function Stat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'lavender-dim'
}) {
  return (
    <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-sm font-semibold', tone === 'lavender-dim' ? 'text-lavender-dim' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}
