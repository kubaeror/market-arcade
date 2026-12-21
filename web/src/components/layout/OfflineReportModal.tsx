import { useEffect, useState } from 'react'
import { Link } from 'react-router-dom'
import {
  ArrowRight,
  ChevronDown,
  ChevronUp,
  Newspaper,
  Radio,
  TrendingDown,
  TrendingUp,
  Wallet,
} from 'lucide-react'

import type { OfflineReport, OfflineReportSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import {
  formatDateTime,
  formatDuration,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ErrorState } from '../ui/States'
import { SkeletonRows } from '../ui/Skeleton'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { LineChart } from '../ui/LineChart'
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
  const [showDetails, setShowDetails] = useState(false)

  useEffect(() => {
    if (open) {
      setShowDetails(false)
    }
  }, [open])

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
  const armoryEvents = report?.armory_events ?? []
  const promos = report?.promos ?? []
  const ledgerSummary = Object.entries(report?.ledger_summary ?? {})
  const indexHistory = (report?.index_history ?? []).map((point) => ({
    t: point.at_ms,
    v: point.index_value_micros,
  }))
  const missedCount = expiredOffers.length + expiredWanted.length + endedLots.length
  const balancesBefore = report?.balances_before
  const balancesAfter = report?.balances_after ?? summary?.balances_after

  const dismiss = () => {
    if (report && !report.acknowledged) {
      onAck()
    }
    onClose()
  }

  const footer = (
    <div className="flex w-full flex-wrap items-center justify-between gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Link
          to="/news?tab=tape"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
        >
          <Radio className="size-3.5" aria-hidden /> Go to Tape
        </Link>
        <Link
          to="/news"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
        >
          <Newspaper className="size-3.5" aria-hidden /> Newsroom
        </Link>
        <Link
          to="/market"
          onClick={dismiss}
          className="inline-flex items-center gap-1 text-[11px] text-cyan hover:underline"
          title="Open Market to review your watchlist"
        >
          <Wallet className="size-3.5" aria-hidden /> Watchlist / Market
        </Link>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Button variant="ghost" size="sm" onClick={dismiss} disabled={acking}>
          Close
        </Button>
        <Button
          variant="secondary"
          size="sm"
          onClick={() => setShowDetails((value) => !value)}
          rightIcon={
            showDetails ? (
              <ChevronUp className="size-4" aria-hidden />
            ) : (
              <ChevronDown className="size-4" aria-hidden />
            )
          }
        >
          {showDetails ? 'Hide details' : 'View details'}
        </Button>
      </div>
    </div>
  )

  return (
    <Modal
      open={open}
      onClose={dismiss}
      title={
        <span className="flex flex-wrap items-center gap-2">
          While you were away
          {report && (
            <Badge tone={report.acknowledged ? 'neutral' : 'gold'}>
              {report.acknowledged ? 'Acknowledged' : 'Offline Report'}
            </Badge>
          )}
        </span>
      }
      description="Offline catch-up ran at x1. Here is what changed in the world and around your profile."
      size="xl"
      footer={footer}
    >
      {loading ? (
        <SkeletonRows rows={8} />
      ) : error ? (
        <ErrorState error={error} title="Offline report unavailable" onRetry={onRetry} compact />
      ) : !report && !summary ? (
        <p className="rounded-card border border-dashed border-line px-4 py-8 text-center text-xs text-text3">
          You were away too briefly to cross a game tick — no Offline Report was recorded. You can
          reopen the latest report any time from the profile menu.
        </p>
      ) : (
        <div className="space-y-4">
          <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
            <Stat label="Real time away" value={elapsedReal != null ? formatDuration(elapsedReal) : '—'} />
            <Stat label="Game time" value={elapsedGame != null ? formatDuration(elapsedGame) : '—'} />
            <Stat label="Ticks replayed" value={ticks != null ? formatQty(ticks) : '—'} />
            <Stat
              label="Fills"
              value={report ? String(fills.length) : String(summary?.fills_count ?? 0)}
              tone={fills.length > 0 ? 'cyan' : 'default'}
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
                      <span className="font-semibold text-cyan">
                        {formatUsd(balancesAfter.market_cents)}
                      </span>
                    </p>
                  </div>
                  <div>
                    <p className="text-[10px] text-text3">Vault</p>
                    <p className="num text-text2">
                      {balancesBefore ? formatUsd(balancesBefore.vault_cents) : '—'} →{' '}
                      <span className="font-semibold text-gold">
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
                className="inline-flex items-center gap-1 rounded-full border border-gold/30 bg-gold/10 px-2 py-0.5 text-[10px] text-gold hover:border-gold/60"
              >
                New Gazette #{issue} <ArrowRight className="size-2.5" aria-hidden />
              </Link>
            ))}
            {leaks.length > 0 && <Badge tone="warn">{leaks.length} Quiet Desk leak(s)</Badge>}
            {liquidations.length > 0 && (
              <Badge tone="loss">{liquidations.length} liquidation event(s)</Badge>
            )}
            {marginEvents.length > 0 && (
              <Badge tone="loss">{marginEvents.length} margin event(s)</Badge>
            )}
            {report?.regime_changes.map((change, index) => (
              <Badge key={index} tone="info">
                Regime: {change}
              </Badge>
            ))}
            {watchlistAlerts.length > 0 && (
              <Badge tone="cyan">{watchlistAlerts.length} watchlist alert(s)</Badge>
            )}
            {missedCount > 0 && <Badge tone="warn">{missedCount} missed item(s)</Badge>}
            {autoFileEvents.length > 0 && (
              <Badge tone="profit">{autoFileEvents.length} auto-file move(s)</Badge>
            )}
            {promos.length > 0 && <Badge tone="gold">{promos.length} promo change(s)</Badge>}
          </div>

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
                      <span className="mt-1.5 size-1 shrink-0 rounded-full bg-gold" aria-hidden />
                      <Link
                        to={`/news?article=${encodeURIComponent(headline.id)}`}
                        onClick={dismiss}
                        className="hover:text-cyan"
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

          {showDetails && report && (
            <div className="space-y-4">
              {fills.length > 0 && (
                <section className="rounded-card border border-line bg-bg/40 p-3">
                  <p className="micro-label mb-2 text-text3">Fills during catch-up</p>
                  <Table>
                    <THead>
                      <TR>
                        <TH>Time</TH>
                        <TH>Venue</TH>
                        <TH>SKU</TH>
                        <TH>Role</TH>
                        <TH className="text-right">Qty</TH>
                        <TH className="text-right">Price</TH>
                        <TH className="text-right">Value</TH>
                        <TH className="text-right">Fee</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {fills.map((fill, index) => (
                        <TR key={`${fill.tape_id}-${index}`} className={cn(fill.big_print && 'bg-gold/[0.05]')}>
                          <TD className="num whitespace-nowrap text-[10px] text-text3">
                            {formatWorldTime(fill.at_ms)}
                          </TD>
                          <TD>
                            <Badge tone={VENUE_TONE[fill.venue] ?? 'neutral'} className="text-[9px]">
                              {VENUE_LABEL[fill.venue] ?? fill.venue.toUpperCase()}
                            </Badge>
                          </TD>
                          <TD className="num max-w-[160px] truncate text-[10px]">{fill.sku}</TD>
                          <TD className="text-[10px] capitalize">
                            {fill.role}
                            {fill.side ? ` · ${fill.side}` : ''}
                          </TD>
                          <TD className="num text-right">{formatQty(fill.qty)}</TD>
                          <TD className="num text-right">{formatUsd(fill.unit_price_cents)}</TD>
                          <TD className="num text-right">{formatUsd(fill.gross_cents)}</TD>
                          <TD className="num text-right text-text3">{formatUsd(fill.fee_cents)}</TD>
                        </TR>
                      ))}
                    </TBody>
                  </Table>
                </section>
              )}

              {indexHistory.length > 1 && (
                <section className="rounded-card border border-line bg-bg/40 p-3">
                  <p className="micro-label mb-2 text-text3">V730 index during catch-up</p>
                  <LineChart
                    data={indexHistory}
                    height={160}
                    color="cyan"
                    formatValue={(value) => (value / 1_000_000).toFixed(2)}
                    formatTime={(value) => formatWorldTime(value)}
                    ariaLabel="V730 index history during offline catch-up"
                  />
                </section>
              )}

              <div className="grid gap-3 lg:grid-cols-2">
                {missedCount > 0 && (
                  <section className="rounded-card border border-warn/25 bg-warn/[0.04] p-3">
                    <p className="micro-label mb-2 text-warn">Missed items &amp; expiries</p>
                    <ul className="space-y-1 text-[11px] text-text2">
                      {expiredOffers.map((item, index) => (
                        <li key={`offer-${index}`}>Expired exchange offer: {item}</li>
                      ))}
                      {expiredWanted.map((item, index) => (
                        <li key={`wanted-${index}`}>Expired wanted ad: {item}</li>
                      ))}
                      {endedLots.map((item, index) => (
                        <li key={`lot-${index}`}>Ended lot: {item}</li>
                      ))}
                    </ul>
                  </section>
                )}

                {watchlistAlerts.length > 0 && (
                  <section className="rounded-card border border-cyan/25 bg-cyan/[0.04] p-3">
                    <p className="micro-label mb-2 text-cyan">Watchlist alerts</p>
                    <ul className="space-y-1.5 text-[11px] text-text2">
                      {watchlistAlerts.map((alert) => (
                        <li key={alert.id}>
                          <span className="font-medium text-text">{alert.title}</span> — {alert.message}
                          <span className="num ml-1 text-[10px] text-text3">
                            {formatDateTime(alert.at_ms)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </section>
                )}

                {leaks.length > 0 && (
                  <section className="rounded-card border border-warn/25 bg-warn/[0.04] p-3">
                    <p className="micro-label mb-2 text-warn">Quiet Desk leaks (public only)</p>
                    <ul className="space-y-1.5 text-[11px] text-text2">
                      {leaks.map((leak) => (
                        <li key={leak.id}>
                          <Badge tone="warn" className="mr-1.5 text-[9px]">
                            {humanizeKey(leak.tier)}
                          </Badge>
                          {leak.headline}
                          <span className="num ml-1 text-[10px] text-text3">
                            {leak.sku} · {formatWorldTime(leak.at_ms)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </section>
                )}

                {(marginEvents.length > 0 || liquidations.length > 0) && (
                  <section className="rounded-card border border-loss/25 bg-loss/[0.04] p-3">
                    <p className="micro-label mb-2 text-loss">Credit margin &amp; liquidation events</p>
                    <ul className="space-y-1 text-[11px] text-text2">
                      {marginEvents.map((event, index) => (
                        <li key={`margin-${index}`}>{event}</li>
                      ))}
                      {liquidations.map((event, index) => (
                        <li key={`liq-${index}`}>{event}</li>
                      ))}
                    </ul>
                  </section>
                )}

                {(armoryEvents.length > 0 || promos.length > 0) && (
                  <section className="rounded-card border border-line bg-bg/40 p-3">
                    <p className="micro-label mb-2 text-text3">Armory &amp; promos</p>
                    <ul className="space-y-1 text-[11px] text-text2">
                      {armoryEvents.map((event, index) => (
                        <li key={`armory-${index}`}>{event}</li>
                      ))}
                      {promos.map((promo, index) => (
                        <li key={`promo-${index}`}>{promo}</li>
                      ))}
                    </ul>
                  </section>
                )}

                {autoFileEvents.length > 0 && (
                  <section className="rounded-card border border-profit/25 bg-profit/[0.04] p-3">
                    <p className="micro-label mb-2 text-profit">Auto-file &amp; locker moves</p>
                    <ul className="space-y-1 text-[11px] text-text2">
                      {autoFileEvents.map((event, index) => (
                        <li key={`locker-${index}`}>{event}</li>
                      ))}
                    </ul>
                  </section>
                )}

                {ledgerSummary.length > 0 && (
                  <section className="rounded-card border border-line bg-bg/40 p-3">
                    <p className="micro-label mb-2 text-text3">Ledger summary</p>
                    <ul className="space-y-1 text-[11px] text-text2">
                      {ledgerSummary.map(([kind, entry]) => (
                        <li key={kind} className="flex items-center justify-between gap-2">
                          <span>{humanizeKey(kind)}</span>
                          <span className="num text-text3">
                            {entry.count}× · {formatSignedUsd(entry.net_cents)}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </section>
                )}
              </div>
            </div>
          )}

          {!showDetails && report && (
            <button
              type="button"
              onClick={() => setShowDetails(true)}
              className={cn(
                'flex w-full items-center justify-center gap-1.5 rounded-control border border-line bg-bg/40 py-2 text-[11px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-text',
              )}
            >
              Show fills, missed items, leaks, events and auto-file moves
              <ChevronDown className="size-3.5" aria-hidden />
            </button>
          )}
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
