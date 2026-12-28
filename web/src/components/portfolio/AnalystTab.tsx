import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { BarChart3, Building2, FileText, Gauge, RefreshCw } from 'lucide-react'

import {
  useAnalystTrackRecords,
  useConsensusAll,
  useFirmReports,
  useSentiment,
} from '../../hooks/newsQueries'
import { useInventory, useWatchlist } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  formatDateTime,
  formatPercentBps,
  formatSignedUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { ConsensusRow, SentimentRow } from './AnalystConsensusRow'
import { AnalystTrackRecordsPanel } from './AnalystTrackRecordsPanel'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { SearchInput } from '../ui/SearchInput'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TH, THead, TR } from '../ui/Table'

export function AnalystTab() {
  const consensusQuery = useConsensusAll(true)
  const sentimentQuery = useSentiment()
  const trackRecordsQuery = useAnalystTrackRecords()
  const inventoryQuery = useInventory(true)
  const watchlistQuery = useWatchlist(true)
  const firmReports = useFirmReports(4)
  const [showAll, setShowAll] = useState(false)
  const [search, setSearch] = useState('')

  const heldSkus = useMemo(
    () => new Set((inventoryQuery.data?.items ?? []).map((item) => item.sku)),
    [inventoryQuery.data?.items],
  )
  const watchedSkus = useMemo(
    () => new Set(watchlistQuery.data?.items ?? []),
    [watchlistQuery.data?.items],
  )
  const focusSkus = useMemo(() => {
    const set = new Set<string>()
    heldSkus.forEach((sku) => set.add(sku))
    watchedSkus.forEach((sku) => set.add(sku))
    return set
  }, [heldSkus, watchedSkus])

  const consensusItems = useMemo(
    () => consensusQuery.data?.items ?? [],
    [consensusQuery.data?.items],
  )
  const rows = useMemo(() => {
    const needle = search.trim().toLowerCase()
    const filtered = consensusItems.filter((row) => {
      if (!showAll && focusSkus.size > 0 && !focusSkus.has(row.sku)) {
        return false
      }
      if (needle && !row.sku.toLowerCase().includes(needle)) {
        return false
      }
      return true
    })
    filtered.sort((a, b) => {
      const fa = focusSkus.has(a.sku) ? 0 : 1
      const fb = focusSkus.has(b.sku) ? 0 : 1
      if (fa !== fb) return fa - fb
      return Math.abs(b.expected_change_bps) - Math.abs(a.expected_change_bps) || a.sku.localeCompare(b.sku)
    })
    return filtered
  }, [consensusItems, focusSkus, search, showAll])

  const visibleRows = rows.slice(0, 50)
  const lookupSkus = useMemo(() => visibleRows.slice(0, 24).map((row) => row.sku), [visibleRows])
  const lookup = useSkuLookup(lookupSkus)
  const sentiment = sentimentQuery.data

  return (
    <div className="space-y-4">
      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_minmax(0,360px)] xl:items-start">
        <div className="space-y-4">
          <Panel
            title="Analyst consensus"
            subtitle={
              focusSkus.size > 0
                ? `${focusSkus.size} watched/held SKU${focusSkus.size === 1 ? '' : 's'} · median 7-day targets from delayed bot analyst models`
                : 'Median 7-day targets, ranges, bullish share and confidence from bot analyst models'
            }
            icon={<BarChart3 className="size-4" aria-hidden />}
            tone="lavender-dim"
            action={
              <label className="flex items-center gap-1.5 text-[11px] text-text2">
                <input
                  type="checkbox"
                  checked={showAll || focusSkus.size === 0}
                  disabled={focusSkus.size === 0}
                  onChange={(event) => setShowAll(event.target.checked)}
                  className="size-3.5 accent-lavender-dim"
                />
                Show all SKUs
              </label>
            }
          >
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <SearchInput
                value={search}
                onChange={setSearch}
                placeholder="Filter by SKU…"
                inputSize="sm"
                containerClassName="w-full sm:max-w-xs"
              />
              <span className="text-[11px] text-text3">
                {rows.length} matching · showing {visibleRows.length}
                {focusSkus.size > 0 && !showAll ? ' focus rows' : ''}
              </span>
            </div>
            {consensusQuery.isLoading && !consensusQuery.data ? (
              <SkeletonRows rows={8} label="Loading analyst desk…" />
            ) : consensusQuery.isError && !consensusQuery.data ? (
              <ErrorState
                error={consensusQuery.error}
                title="Consensus unavailable"
                onRetry={() => void consensusQuery.refetch()}
                compact
              />
            ) : rows.length === 0 ? (
              <EmptyState
                icon={<BarChart3 className="size-5" />}
                title={
                  focusSkus.size > 0 && !showAll
                    ? 'No consensus for watched or held SKUs yet'
                    : 'No consensus rows match'
                }
                description={
                  focusSkus.size > 0 && !showAll
                    ? 'Analyst models publish at day boundaries. Tick “Show all SKUs” or watch an item to focus it here.'
                    : 'Try clearing the SKU search or check back after the next day boundary.'
                }
                action={
                  focusSkus.size > 0 && !showAll ? (
                    <Button variant="secondary" size="sm" onClick={() => setShowAll(true)}>
                      Show all SKUs
                    </Button>
                  ) : undefined
                }
              />
            ) : (
              <Table>
                <THead>
                  <TR>
                    <TH>Item</TH>
                    <TH className="text-right">Current</TH>
                    <TH className="text-right">Median target</TH>
                    <TH className="text-right">Range low–high</TH>
                    <TH className="text-right">Expected</TH>
                    <TH className="text-right">Bullish</TH>
                    <TH className="text-right">Confidence</TH>
                    <TH>Demand</TH>
                  </TR>
                </THead>
                <TBody>
                  {visibleRows.map((row) => (
                    <ConsensusRow
                      key={row.sku}
                      row={row}
                      detail={lookup.get(row.sku)}
                      isFocus={focusSkus.has(row.sku)}
                    />
                  ))}
                </TBody>
              </Table>
            )}
            <p className="mt-2 text-[10px] leading-relaxed text-text3">
              Consensus is deterministic and derived from public reference prices, daily candle closes,
              Vault meta availability and analyst personas with bounded noise and lag. It is not a
              guarantee and analyst models can be wrong. Consensus changes emit attention signals to
              the MIB.
            </p>
          </Panel>

          {trackRecordsQuery.data && (
            <AnalystTrackRecordsPanel
              enabled={trackRecordsQuery.data.enabled}
              records={trackRecordsQuery.data.records}
              metrics={trackRecordsQuery.data.metrics}
              rumorCycles={trackRecordsQuery.data.rumor_cycles}
            />
          )}

          <Panel
            title="Firm Reports archive"
            subtitle="Weekly self-published notes from bot firms via The Vault Gazette"
            icon={<Building2 className="size-4" aria-hidden />}
            action={
              <Button
                variant="ghost"
                size="sm"
                onClick={firmReports.refetch}
                loading={firmReports.loading}
                leftIcon={<RefreshCw className="size-3.5" />}
              >
                Refresh
              </Button>
            }
          >
            {firmReports.loading && firmReports.reports.length === 0 ? (
              <SkeletonRows rows={5} label="Loading consensus…" />
            ) : firmReports.error && firmReports.reports.length === 0 ? (
              <ErrorState
                error={firmReports.error}
                title="Firm reports unavailable"
                onRetry={firmReports.refetch}
                compact
              />
            ) : firmReports.reports.length === 0 ? (
              <EmptyState
                icon={<FileText className="size-5" />}
                title="No firm reports archived yet"
                description="Bot firms file weekly reports with net-worth change, realized/unrealized P&L, top positions and outlook. They appear here once The Vault Gazette publishes its first issues."
              />
            ) : (
              <ul className="space-y-2.5">
                {firmReports.reports.slice(0, 8).map((report) => (
                  <li
                    key={`${report.issue_number}-${report.firm_id}-${report.title}`}
                    className="rounded-card border border-line bg-bg/35 p-3.5 text-xs"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-display text-sm font-semibold text-text">
                          {report.firm_name}
                        </span>
                        <Badge tone="lavender">Gazette #{report.issue_number}</Badge>
                        <span className="num text-[10px] text-text3">
                          {formatWorldTime(report.published_at_ms)}
                        </span>
                      </div>
                      <div className="num flex flex-wrap items-center gap-2 text-[10px]">
                        <span className={report.net_worth_change_cents >= 0 ? 'text-profit' : 'text-loss'}>
                          NW {formatSignedUsd(report.net_worth_change_cents)}
                        </span>
                        <span>Realized {formatSignedUsd(report.realized_pnl_cents)}</span>
                        <span>Unrealized {formatSignedUsd(report.unrealized_pnl_cents)}</span>
                      </div>
                    </div>
                    <p className="mt-1 font-medium text-text2">{report.title}</p>
                    <p className="mt-1 text-[11px] leading-relaxed text-text2">{report.body}</p>
                    {report.outlook && (
                      <p className="mt-1 text-[11px] text-text3">
                        <span className="font-medium text-text2">Outlook:</span> {report.outlook}
                      </p>
                    )}
                    {report.top_positions.length > 0 && (
                      <div className="mt-1.5 flex flex-wrap gap-1.5">
                        {report.top_positions.slice(0, 6).map((sku) => (
                          <Link
                            key={sku}
                            to={`/market/${encodeURIComponent(sku)}`}
                            className="rounded-full border border-line bg-surface px-2 py-0.5 text-[10px] text-lavender-dim hover:border-lavender-dim/40"
                            title={sku}
                          >
                            {itemDisplayName({ name: lookup.get(sku)?.name, sku })}
                          </Link>
                        ))}
                      </div>
                    )}
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>

        <div className="space-y-4 xl:sticky xl:top-[var(--shell-sticky-top)]">
          <Panel
            title="Sentiment Poll"
            subtitle="Daily bot sentiment split"
            icon={<Gauge className="size-4" aria-hidden />}
            tone="lavender"
          >
            {sentimentQuery.isLoading && !sentiment ? (
              <SkeletonRows rows={4} label="Loading analyst signals…" />
            ) : sentimentQuery.isError && !sentiment ? (
              <ErrorState
                error={sentimentQuery.error}
                title="Sentiment unavailable"
                onRetry={() => void sentimentQuery.refetch()}
                compact
              />
            ) : sentiment ? (
              <div className="space-y-3">
                <div className="flex flex-wrap items-center justify-between gap-2 text-[11px] text-text3">
                  <span className="num">
                    Day {sentiment.day} · {sentiment.sample_size} sampled firms
                  </span>
                  <span className="num">Updated {formatDateTime(sentiment.updated_at_ms)}</span>
                </div>
                <div className="space-y-2">
                  <SentimentRow label="Bullish" bps={sentiment.bullish_bps} tone="profit" />
                  <SentimentRow label="Bearish" bps={sentiment.bearish_bps} tone="loss" />
                  <SentimentRow label="Neutral" bps={sentiment.neutral_bps} tone="lavender-dim" />
                </div>
                <div className="grid grid-cols-3 gap-2 pt-1 text-center">
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-micro tracking-wide text-text3 uppercase">Spread</p>
                    <p className="num mt-0.5 text-xs font-semibold text-text">
                      {formatPercentBps(sentiment.bullish_bps - sentiment.bearish_bps)}
                    </p>
                  </div>
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-micro tracking-wide text-text3 uppercase">Bull share</p>
                    <p className="num mt-0.5 text-xs font-semibold text-profit">
                      {formatPercentBps(sentiment.bullish_bps, { signed: false, decimals: 1 })}
                    </p>
                  </div>
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-micro tracking-wide text-text3 uppercase">Analysts</p>
                    <p className="num mt-0.5 text-xs font-semibold text-text">
                      {(sentiment.analysts ?? []).length}
                    </p>
                  </div>
                </div>
                {(sentiment.analysts ?? []).length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {sentiment.analysts.map((analyst) => (
                      <Badge key={analyst.id} tone="neutral" className="text-micro">
                        {analyst.name}
                        {analyst.style ? ` · ${humanizeKey(analyst.style)}` : ''}
                      </Badge>
                    ))}
                  </div>
                )}
                <p className="text-[10px] leading-relaxed text-text3">
                  The Sentiment Poll measures bots’ directional bias, not a price target. Use it
                  alongside consensus ranges and your own thesis.
                </p>
              </div>
            ) : null}
          </Panel>

          <Panel
            title="How to read the desk"
            subtitle="Quick reference"
            icon={<FileText className="size-4" aria-hidden />}
          >
            <ul className="space-y-2 text-[11px] leading-relaxed text-text2">
              <li>
                <span className="font-medium text-text">Median target</span> — middle 7-day target across
                active analyst personas; the low–high range shows dispersion.
              </li>
              <li>
                <span className="font-medium text-text">Bullish %</span> — share of analysts with a target
                above the current price; bearish and neutral make up the rest.
              </li>
              <li>
                <span className="font-medium text-text">Confidence</span> — 10–95% score derived from
                liquidity confidence less target dispersion.
              </li>
              <li>
                <span className="font-medium text-text">Demand</span> — live Vault meta demand label
                (Heating / Steady / Cooling) shown when SKU detail data is loaded.
              </li>
            </ul>
          </Panel>
        </div>
      </div>
    </div>
  )
}
