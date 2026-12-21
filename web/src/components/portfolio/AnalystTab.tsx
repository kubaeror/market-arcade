import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { BarChart3, Building2, FileText, Gauge, RefreshCw } from 'lucide-react'

import type { ConsensusSnapshot, MarketItemDetail } from '../../api/types'
import {
  useConsensusAll,
  useFirmReports,
  useSentiment,
} from '../../hooks/newsQueries'
import { useInventory, useWatchlist } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import {
  formatDateTime,
  formatPercentBps,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { ProgressBar } from '../ui/ProgressBar'
import { SearchInput } from '../ui/SearchInput'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { ChangeBadge } from '../ui/Usd'

export function AnalystTab() {
  const consensusQuery = useConsensusAll(true)
  const sentimentQuery = useSentiment()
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
            tone="cyan"
            action={
              <label className="flex items-center gap-1.5 text-[11px] text-text2">
                <input
                  type="checkbox"
                  checked={showAll || focusSkus.size === 0}
                  disabled={focusSkus.size === 0}
                  onChange={(event) => setShowAll(event.target.checked)}
                  className="size-3.5 accent-cyan"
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
              <SkeletonRows rows={8} />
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
              <SkeletonRows rows={5} />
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
                        <Badge tone="gold">Gazette #{report.issue_number}</Badge>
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
                            className="rounded-full border border-line bg-surface px-2 py-0.5 text-[10px] text-cyan hover:border-cyan/40"
                          >
                            {sku}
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

        <div className="space-y-4 xl:sticky xl:top-24">
          <Panel
            title="Sentiment Poll"
            subtitle="Daily bot sentiment split"
            icon={<Gauge className="size-4" aria-hidden />}
            tone="gold"
          >
            {sentimentQuery.isLoading && !sentiment ? (
              <SkeletonRows rows={4} />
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
                  <SentimentRow label="Neutral" bps={sentiment.neutral_bps} tone="cyan" />
                </div>
                <div className="grid grid-cols-3 gap-2 pt-1 text-center">
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-[9px] tracking-wide text-text3 uppercase">Spread</p>
                    <p className="num mt-0.5 text-xs font-semibold text-text">
                      {formatPercentBps(sentiment.bullish_bps - sentiment.bearish_bps)}
                    </p>
                  </div>
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-[9px] tracking-wide text-text3 uppercase">Bull share</p>
                    <p className="num mt-0.5 text-xs font-semibold text-profit">
                      {(sentiment.bullish_bps / 100).toFixed(1)}%
                    </p>
                  </div>
                  <div className="rounded-lg border border-line bg-bg/40 px-2 py-1.5">
                    <p className="text-[9px] tracking-wide text-text3 uppercase">Analysts</p>
                    <p className="num mt-0.5 text-xs font-semibold text-text">
                      {(sentiment.analysts ?? []).length}
                    </p>
                  </div>
                </div>
                {(sentiment.analysts ?? []).length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
                    {sentiment.analysts.map((analyst) => (
                      <Badge key={analyst.id} tone="neutral" className="text-[9px]">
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

function ConsensusRow({
  row,
  detail,
  isFocus,
}: {
  row: ConsensusSnapshot
  detail: MarketItemDetail | undefined
  isFocus: boolean
}) {
  const demand = detail?.demand
  return (
    <TR className={cn(isFocus && 'bg-cyan/[0.04]')}>
      <TD>
        <Link
          to={`/market/${encodeURIComponent(row.sku)}`}
          className="block max-w-[210px] truncate text-xs font-medium text-text hover:text-cyan"
          title={row.sku}
        >
          {detail?.name ?? row.sku}
        </Link>
        <div className="mt-0.5 flex flex-wrap items-center gap-1 text-[9px] text-text3">
          <span className="num">{row.sku}</span>
          {isFocus && (
            <Badge tone="cyan" className="px-1 py-0 text-[8px]">
              focus
            </Badge>
          )}
          {row.analyst_count > 0 && <span>· {row.analyst_count} analysts</span>}
        </div>
      </TD>
      <TD className="num text-right">{formatUsd(row.current_price_cents)}</TD>
      <TD className="num text-right font-semibold text-text">
        {formatUsd(row.median_target_cents)}
      </TD>
      <TD className="num text-right text-[11px] text-text2">
        {formatUsd(row.low_target_cents)} – {formatUsd(row.high_target_cents)}
      </TD>
      <TD className="text-right">
        <ChangeBadge bps={row.expected_change_bps} />
      </TD>
      <TD className="text-right">
        <span className="num text-[11px] text-profit">{(row.bullish_bps / 100).toFixed(0)}%</span>
        <span className="num ml-1 text-[10px] text-text3">
          / {(row.bearish_bps / 100).toFixed(0)}%
        </span>
      </TD>
      <TD className="text-right">
        <div className="ml-auto flex w-20 flex-col items-end gap-0.5">
          <span className="num text-[11px] text-text2">
            {(row.confidence_bps / 100).toFixed(0)}%
          </span>
          <ProgressBar
            value={row.confidence_bps}
            max={10_000}
            tone="cyan"
            size="xs"
            className="w-full"
          />
        </div>
      </TD>
      <TD>
        {demand ? (
          <Badge
            tone={
              demand.label === 'heating'
                ? 'warn'
                : demand.label === 'cooling'
                  ? 'info'
                  : 'neutral'
            }
          >
            {humanizeKey(demand.label)}
          </Badge>
        ) : (
          <span className="text-[10px] text-text3">—</span>
        )}
      </TD>
    </TR>
  )
}

function SentimentRow({
  label,
  bps,
  tone,
}: {
  label: string
  bps: number
  tone: 'profit' | 'loss' | 'cyan'
}) {
  return (
    <div className="space-y-1">
      <div className="flex items-center justify-between text-[11px]">
        <span className="text-text2">{label}</span>
        <span className="num text-text3">{formatPercentBps(bps, { signed: false, decimals: 1 })}</span>
      </div>
      <ProgressBar value={bps} max={10_000} tone={tone} size="sm" />
    </div>
  )
}
