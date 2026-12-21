import { Link } from 'react-router-dom'
import { ArrowRight, Newspaper, Radio, TrendingDown, TrendingUp } from 'lucide-react'

import type { OfflineReport, OfflineReportSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDuration, formatSignedUsd, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ErrorState } from '../ui/States'
import { SkeletonRows } from '../ui/Skeleton'
import { Modal } from '../ui/Modal'

export function OfflineReportModal({
  open,
  onClose,
  report,
  summary,
  loading,
  error,
  onRetry,
  onAck,
  acking,
}: {
  open: boolean
  onClose: () => void
  report: OfflineReport | null | undefined
  summary?: OfflineReportSummary | null
  loading: boolean
  error: unknown
  onRetry: () => void
  onAck: () => void
  acking: boolean
}) {
  const netBefore = report?.net_worth_before_cents ?? summary?.net_worth_before_cents ?? null
  const netAfter = report?.net_worth_after_cents ?? summary?.net_worth_after_cents ?? null
  const delta = netBefore != null && netAfter != null ? netAfter - netBefore : null
  const realized = report?.realized_pnl_delta_cents ?? summary?.realized_pnl_delta_cents ?? null
  const unrealized = report?.unrealized_pnl_delta_cents ?? summary?.unrealized_pnl_delta_cents ?? null
  const elapsedReal = report?.elapsed_real_ms ?? summary?.elapsed_real_ms
  const elapsedGame = report?.elapsed_game_ms ?? summary?.elapsed_game_ms
  const ticks = report?.ticks ?? summary?.ticks
  const fills = report?.fills.length ?? summary?.fills_count
  const headlines = report?.headlines ?? []
  const notifications = report?.notifications ?? []
  const leaks = report?.quiet_leaks.length ?? summary?.quiet_leak_count
  const liquidations = report?.liquidation_events.length ?? summary?.liquidation_count

  const closeAndAck = () => {
    onAck()
    onClose()
  }

  return (
    <Modal
      open={open}
      onClose={closeAndAck}
      title="While you were away"
      description="Offline catch-up ran at x1. Here is what changed in the world and around your profile."
      size="lg"
      footer={
        <>
          <Button variant="ghost" onClick={closeAndAck} disabled={acking}>
            Close
          </Button>
          <Button
            variant="secondary"
            onClick={onClose}
            rightIcon={<ArrowRight className="size-4" />}
            disabled={acking}
          >
            View details
          </Button>
        </>
      }
    >
      {loading ? (
        <SkeletonRows rows={6} />
      ) : error ? (
        <ErrorState error={error} title="Offline report unavailable" onRetry={onRetry} compact />
      ) : !report && !summary ? (
        <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
          You were away too briefly to cross a game tick — no Offline Report was recorded.
        </p>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
            <Stat label="Real time away" value={elapsedReal != null ? formatDuration(elapsedReal) : '—'} />
            <Stat label="Game time" value={elapsedGame != null ? formatDuration(elapsedGame) : '—'} />
            <Stat label="Ticks replayed" value={ticks != null ? String(ticks) : '—'} />
            <Stat
              label="Fills"
              value={fills != null ? String(fills) : '—'}
              tone={fills && fills > 0 ? 'cyan' : 'default'}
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

          <div className="flex flex-wrap gap-1.5">
            {report?.gazette_issues && report.gazette_issues.length > 0 && (
              <Badge tone="gold">New Gazette: #{report.gazette_issues.join(', #')}</Badge>
            )}
            {(leaks ?? 0) > 0 && <Badge tone="warn">{leaks} Quiet Desk leak(s)</Badge>}
            {(liquidations ?? 0) > 0 && <Badge tone="loss">{liquidations} liquidation event(s)</Badge>}
            {report?.regime_changes?.map((change, index) => (
              <Badge key={index} tone="info">
                Regime: {change}
              </Badge>
            ))}
            {(summary?.watchlist_alert_count ?? report?.watchlist_alerts.length ?? 0) > 0 && (
              <Badge tone="cyan">
                {summary?.watchlist_alert_count ?? report?.watchlist_alerts.length} watchlist alert(s)
              </Badge>
            )}
          </div>

          {headlines.length > 0 && (
            <div className="rounded-card border border-line bg-bg/40 p-3">
              <p className="micro-label mb-2 flex items-center gap-1.5 text-text3">
                <Newspaper className="size-3.5" aria-hidden /> Top headlines
              </p>
              <ul className="space-y-1.5 text-xs text-text2">
                {headlines.slice(0, 6).map((headline, index) => (
                  <li key={headline.id ?? index} className="flex gap-2">
                    <span className="mt-1.5 size-1 shrink-0 rounded-full bg-gold" aria-hidden />
                    <span>{headline.headline ?? headline.title ?? String(headline)}</span>
                  </li>
                ))}
              </ul>
              <Link
                to="/news"
                onClick={closeAndAck}
                className="mt-2 inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
              >
                Go to newsroom <ArrowRight className="size-3" aria-hidden />
              </Link>
            </div>
          )}

          {notifications.length > 0 && (
            <div className="rounded-card border border-line bg-bg/40 p-3">
              <p className="micro-label mb-2 text-text3">Profile notifications</p>
              <ul className="space-y-1 text-xs text-text2">
                {notifications.slice(0, 4).map((item, index) => (
                  <li key={index}>
                    <span className="text-text">{item.title}</span>
                    {item.message ? ` — ${item.message}` : ''}
                  </li>
                ))}
              </ul>
            </div>
          )}

          <div className="flex flex-wrap items-center gap-3 text-xs">
            <Link
              to="/tape"
              onClick={closeAndAck}
              className="inline-flex items-center gap-1 text-cyan hover:underline"
            >
              <Radio className="size-3.5" aria-hidden /> Go to Tape
            </Link>
            <Link
              to="/news"
              onClick={closeAndAck}
              className="inline-flex items-center gap-1 text-cyan hover:underline"
            >
              <Newspaper className="size-3.5" aria-hidden /> Go to newsroom
            </Link>
          </div>
        </div>
      )}
    </Modal>
  )
}

function Stat({
  label,
  value,
  tone = 'default',
}: {
  label: string
  value: string
  tone?: 'default' | 'cyan'
}) {
  return (
    <div className="rounded-card border border-line bg-raised/35 px-3 py-2">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('num mt-0.5 text-sm font-semibold', tone === 'cyan' ? 'text-cyan' : 'text-text')}>
        {value}
      </p>
    </div>
  )
}
