import { useMemo } from 'react'
import { Link } from 'react-router-dom'
import { BarChart3, Building2, CalendarClock, Eye, Flame, TrendingUp } from 'lucide-react'

import type { GazetteIssue } from '../../../api/types'
import {
  formatPercentBps,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { EmptyNote, SectionTitle } from './gazetteParts'
import { useSkuLookup } from '../../../hooks/useSkuLookup'
import { itemDisplayName } from '../../../lib/skuDisplay'

export function GazetteAnalystSections({ issue }: { issue: GazetteIssue }) {
  const skus = useMemo(
    () => [
      ...new Set([
        ...issue.analyst_desk.bullish_symbols,
        ...issue.analyst_desk.bearish_symbols,
        ...issue.firm_reports.flatMap((report) => report.top_positions),
        ...issue.quiet_leaks.map((leak) => leak.sku),
      ]),
    ],
    [issue],
  )
  const lookup = useSkuLookup(skus)
  return (
    <>
        <section className="panel-surface p-4">
          <SectionTitle
            icon={<BarChart3 className="size-3.5" aria-hidden />}
            title="Analyst Desk"
            subtitle={`${issue.analyst_desk.sample_size} analyst views · median change ${formatPercentBps(issue.analyst_desk.median_change_bps)}`}
          />
          <p className="text-[11px] leading-relaxed text-text2">
            {issue.analyst_desk.summary || 'Analysts saw no decisive skew across tracked names this week.'}
          </p>
          <div className="mt-2 space-y-1.5 text-[11px]">
            <div>
              <p className="mb-1 flex items-center gap-1 text-[10px] text-profit uppercase">
                <TrendingUp className="size-3" aria-hidden /> Bullish symbols
              </p>
              <div className="flex flex-wrap gap-1.5">
                {issue.analyst_desk.bullish_symbols.length === 0 ? (
                  <span className="text-text3">None</span>
                ) : (
                  issue.analyst_desk.bullish_symbols.map((symbol) => (
                    <Link
                      key={symbol}
                      to={`/market/${encodeURIComponent(symbol)}`}
                      className="rounded-full border border-profit/25 bg-profit/[0.06] px-2 py-0.5 text-[10px] text-profit hover:border-profit/50"
                      title={`${itemDisplayName({ name: lookup.get(symbol)?.name, sku: symbol })} · ${symbol}`}
                    >
                      {itemDisplayName({ name: lookup.get(symbol)?.name, sku: symbol })}
                    </Link>
                  ))
                )}
              </div>
            </div>
            <div>
              <p className="mb-1 flex items-center gap-1 text-[10px] text-loss uppercase">
                <TrendingUp className="size-3 rotate-180" aria-hidden /> Bearish symbols
              </p>
              <div className="flex flex-wrap gap-1.5">
                {issue.analyst_desk.bearish_symbols.length === 0 ? (
                  <span className="text-text3">None</span>
                ) : (
                  issue.analyst_desk.bearish_symbols.map((symbol) => (
                    <Link
                      key={symbol}
                      to={`/market/${encodeURIComponent(symbol)}`}
                      className="rounded-full border border-loss/25 bg-loss/[0.06] px-2 py-0.5 text-[10px] text-loss hover:border-loss/50"
                      title={`${itemDisplayName({ name: lookup.get(symbol)?.name, sku: symbol })} · ${symbol}`}
                    >
                      {itemDisplayName({ name: lookup.get(symbol)?.name, sku: symbol })}
                    </Link>
                  ))
                )}
              </div>
            </div>
          </div>
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Eye className="size-3.5" aria-hidden />}
            title="Rival Watch"
            subtitle="Public duels, shared SKUs and challenge records"
          />
          {issue.rival_watch.length === 0 ? (
            <EmptyNote text="No rival duels had public results this week." />
          ) : (
            <Table>
              <THead>
                <TR>
                  <TH>Rival</TH>
                  <TH>Rivalry</TH>
                  <TH className="text-right">Shared SKUs</TH>
                  <TH className="text-right">Challenges</TH>
                  <TH className="text-right">Won</TH>
                </TR>
              </THead>
              <TBody>
                {issue.rival_watch.map((row) => (
                  <TR key={`${row.profile_id}-${row.rival_id}`}>
                    <TD className="text-[11px] font-medium text-text">{row.rival_name}</TD>
                    <TD>
                      <Badge tone="lavender-dim">{row.rivalry_label}</Badge>
                    </TD>
                    <TD className="num text-right">{row.shared_skus}</TD>
                    <TD className="num text-right">{row.challenges_played}</TD>
                    <TD className="num text-right text-profit">{row.challenges_won}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Building2 className="size-3.5" aria-hidden />}
            title="Firm Reports"
            subtitle="Weekly notes filed by bot firms"
          />
          {issue.firm_reports.length === 0 ? (
            <EmptyNote text="No firm reports were filed this week." />
          ) : (
            <ul className="space-y-2">
              {issue.firm_reports.map((report) => (
                <li key={report.firm_id} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-display font-semibold text-text">{report.firm_name}</p>
                    <span className="num text-[10px] text-text3">
                      NW {formatSignedUsd(report.net_worth_change_cents)} · realized{' '}
                      {formatSignedUsd(report.realized_pnl_cents)} · unrealized{' '}
                      {formatSignedUsd(report.unrealized_pnl_cents)}
                    </span>
                  </div>
                  <p className="mt-0.5 text-[11px] font-medium text-text2">{report.title}</p>
                  <p className="mt-1 text-[11px] leading-relaxed text-text2">{report.body}</p>
                  {report.top_positions.length > 0 && (
                    <div className="mt-1.5 flex flex-wrap gap-1.5">
                      {report.top_positions.slice(0, 5).map((sku) => (
                        <Badge key={sku} tone="outline" title={`${itemDisplayName({ name: lookup.get(sku)?.name, sku })} · ${sku}`}>
                          {itemDisplayName({ name: lookup.get(sku)?.name, sku })}
                        </Badge>
                      ))}
                    </div>
                  )}
                  {report.outlook && (
                    <p className="mt-1 text-[11px] text-text3">
                      <span className="font-medium text-text2">Outlook:</span> {report.outlook}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>

        {issue.quiet_leaks.length > 0 && (
          <section className="panel-surface p-4">
            <SectionTitle
              icon={<Flame className="size-3.5" aria-hidden />}
              title="Quiet Desk leaks"
              subtitle="Only publicly leaked items — private Quiet Ledger is never shown"
            />
            <ul className="space-y-2">
              {issue.quiet_leaks.map((leak, index) => (
                <li
                  key={`${leak.sku}-${leak.at_ms}-${index}`}
                  className="rounded-card border border-warn/20 bg-warn/[0.04] px-3 py-2 text-xs"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <Badge tone="warn">{humanizeKey(leak.tier)}</Badge>
                      <span className="num text-[10px] text-text3">
                        {leak.qty} × {itemDisplayName({ name: lookup.get(leak.sku)?.name, sku: leak.sku })} · {formatUsd(leak.value_cents)}
                      </span>
                    </div>
                    <span className="num text-[10px] text-text3">{formatWorldTime(leak.at_ms)}</span>
                  </div>
                  <p className="mt-1 text-[11px] text-text2">{leak.headline}</p>
                </li>
              ))}
            </ul>
          </section>
        )}

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<CalendarClock className="size-3.5" aria-hidden />}
            title="Upcoming"
            subtitle="What to watch next week"
          />
          {issue.upcoming.length === 0 ? (
            <EmptyNote text="No calendar entries were scheduled at publication." />
          ) : (
            <ul className="space-y-1.5">
              {issue.upcoming.slice(0, 8).map((event) => (
                <li
                  key={event.template_id}
                  className="flex items-center justify-between gap-2 rounded-lg border border-line bg-bg/40 px-2.5 py-1.5 text-[11px]"
                >
                  <span className="min-w-0">
                    <span className="block truncate font-medium text-text">{event.name}</span>
                    <span className="text-[10px] text-text3">{event.description}</span>
                  </span>
                  <span className="num shrink-0 text-[10px] text-text3">
                    {event.starts_at_ms > 0 ? formatWorldTime(event.starts_at_ms) : humanizeKey(event.kind)}
                  </span>
                </li>
              ))}
            </ul>
          )}
        </section>
    </>
  )
}
