import type { OfflineReport } from '../../../api/types'
import { cn } from '../../../lib/cn'
import {
  formatDateTime,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { VENUE_LABEL, VENUE_TONE } from '../../../lib/news'
import { Badge } from '../../ui/Badge'
import { LineChart } from '../../ui/LineChart'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { resolveSkuName, type SkuNameSource } from '../../../lib/itemNames'

export function OfflineReportDetails({
  report,
  names,
}: {
  report: OfflineReport
  names?: SkuNameSource
}) {
  const fills = report.fills ?? []
  const indexHistory = (report.index_history ?? []).map((point) => ({
    t: point.at_ms,
    v: point.index_value_micros,
  }))
  const expiredOffers = report.expired_offers ?? []
  const expiredWanted = report.expired_wanted ?? []
  const endedLots = report.ended_lots ?? []
  const watchlistAlerts = report.watchlist_alerts ?? []
  const leaks = report.quiet_leaks ?? []
  const marginEvents = report.margin_events ?? []
  const liquidations = report.liquidation_events ?? []
  const armoryEvents = report.armory_events ?? []
  const promos = report.promos ?? []
  const autoFileEvents = report.locker_events ?? []
  const ledgerSummary = Object.entries(report.ledger_summary ?? {})
  const missedCount = expiredOffers.length + expiredWanted.length + endedLots.length

  return (
            <div className="space-y-4">
              {fills.length > 0 && (
                <section className="rounded-card border border-line bg-bg/40 p-3">
                  <p className="micro-label mb-2 text-text3">Fills during catch-up</p>
                  <Table>
                    <THead>
                      <TR>
                        <TH>Time</TH>
                        <TH>Venue</TH>
                        <TH>Item</TH>
                        <TH>Role</TH>
                        <TH className="text-right">Qty</TH>
                        <TH className="text-right">Price</TH>
                        <TH className="text-right">Value</TH>
                        <TH className="text-right">Fee</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {fills.map((fill, index) => (
                        <TR key={`${fill.tape_id}-${index}`} className={cn(fill.big_print && 'bg-lavender/[0.05]')}>
                          <TD className="num whitespace-nowrap text-[10px] text-text3">
                            {formatWorldTime(fill.at_ms)}
                          </TD>
                          <TD>
                            <Badge tone={VENUE_TONE[fill.venue] ?? 'neutral'} className="text-micro">
                              {VENUE_LABEL[fill.venue] ?? fill.venue.toUpperCase()}
                            </Badge>
                          </TD>
                          <TD
                            className="max-w-[160px] truncate text-[10px]"
                            title={`${resolveSkuName(fill.sku, names)} · ${fill.sku}`}
                          >
                            {resolveSkuName(fill.sku, names)}
                          </TD>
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
                    color="lavender"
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
                  <section className="rounded-card border border-purple/25 bg-purple/[0.04] p-3">
                    <p className="micro-label mb-2 text-lavender-dim">Watchlist alerts</p>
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
                          <Badge tone="warn" className="mr-1.5 text-micro">
                            {humanizeKey(leak.tier)}
                          </Badge>
                          {leak.headline}
                          <span className="num ml-1 text-[10px] text-text3">
                            {resolveSkuName(leak.sku, names)} · {formatWorldTime(leak.at_ms)}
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
  )
}
