import { useId, useState, type ReactNode } from 'react'
import {
  AlertTriangle,
  ChevronDown,
  ChevronUp,
  Clock,
  Database,
  Info,
  Loader2,
  RefreshCw,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import type { MarketDataStatusResponse } from '../../api/types'
import { useMarketDataStatus } from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { formatDuration, formatQty } from '../../lib/format'
import {
  formatAgeSeconds,
  formatFetchedTimestamp,
  hasAppliedPriceBook,
  presentReferenceStatus,
} from '../../lib/pricebookStatus'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'

const EXPLAINER_SHORT = (
  <>
    <strong>Reference data: live Skinport median</strong> for SKUs mapped to live PriceBook rows;
    other SKUs use the catalog <strong>heuristic fallback</strong>.{' '}
    <span className="num">suggested_price</span> is never used as a live reference. This panel is
    status context only — the market items API does not return a per-SKU reference source.
  </>
)

const EXPLAINER_FULL = (
  <p className="rounded-lg border border-line/70 bg-bg/30 px-2.5 py-2 text-[10px] leading-relaxed text-text2">
    <strong className="text-text">Reference data: live Skinport median</strong> is applied to SKUs
    backed by live PriceBook listings (
    <span className="num">confidence_counts.pricebook_live_median</span>); remaining SKUs use the
    catalog <strong className="text-text">heuristic fallback</strong> (
    <span className="num">confidence_counts.catalog_heuristic_fallback</span>).{' '}
    <span className="num">suggested_price</span> is a non-live reference and is never used as a live
    price or quote. Age and staleness use deterministic world game time (not wall-clock idle
    time), matching the indicative Market Maker confidence verdict. Below Steam / discount badges
    remain server-computed from reference prices; this status is reference-data context only and
    does not attribute a per-SKU source to each card.
  </p>
)

function sectionClasses(className?: string) {
  return cn(
    'rounded-card border border-line bg-surface/60 px-3 py-2 text-[11px] shadow-card',
    className,
  )
}

function ShellIcon({
  tone = 'default',
  children,
}: {
  tone?: 'default' | 'warn'
  children: ReactNode
}) {
  return (
    <span
      className={cn(
        'flex size-7 shrink-0 items-center justify-center rounded-lg border',
        tone === 'warn'
          ? 'border-warn/30 bg-warn/10 text-warn'
          : 'border-line bg-bg/40 text-lavender-dim',
      )}
      aria-hidden
    >
      {children}
    </span>
  )
}

function CountCell({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0 rounded-lg border border-line/70 bg-bg/35 px-2 py-1.5">
      <dt className="truncate text-[10px] text-text3">{label}</dt>
      <dd className="num mt-0.5 font-semibold text-text">{value}</dd>
    </div>
  )
}

function DetailRow({ label, value }: { label: string; value: ReactNode }) {
  return (
    <div className="flex items-baseline justify-between gap-2">
      <dt className="shrink-0 text-text3">{label}</dt>
      <dd className="min-w-0 truncate text-right text-text2">{value}</dd>
    </div>
  )
}

function StatusContent({ data }: { data: MarketDataStatusResponse }) {
  const [expanded, setExpanded] = useState(false)
  const detailsId = useId()
  const status = presentReferenceStatus(data)
  const applied = hasAppliedPriceBook(data)
  const coverage = data.coverage
  const source = data.source
  const fetchedAt = data.fetched_at ?? data.applied_fetched_at
  const ageText = formatAgeSeconds(data.age_seconds)
  const fetchedFull = formatFetchedTimestamp(fetchedAt)
  const version = data.applied_version ?? data.loaded_version
  const schemaVersion = data.applied_schema_version

  const totalEntries = coverage?.total_entries ?? data.entry_counts.total
  const liveListings = coverage?.live_listing ?? data.entry_counts.live_listing
  const suggestedOnly = coverage?.suggested_only ?? data.entry_counts.suggested_only
  const unavailable = coverage?.unavailable ?? data.entry_counts.unavailable
  const illiquid = coverage?.illiquid_entries ?? data.entry_counts.illiquid
  const withHistory = coverage?.with_history ?? data.entry_counts.with_history
  const showCoverage = coverage != null || totalEntries > 0

  const coverageMetrics = [
    { key: 'total', compact: 'entries', label: 'Total entries', value: totalEntries },
    { key: 'live', compact: 'live listings', label: 'Live listings', value: liveListings },
    { key: 'suggested', compact: 'suggested-only', label: 'Suggested-only', value: suggestedOnly },
    { key: 'unavailable', compact: 'unavailable', label: 'Unavailable', value: unavailable },
    { key: 'illiquid', compact: 'illiquid', label: 'Illiquid', value: illiquid },
    { key: 'history', compact: 'with history', label: 'With history', value: withHistory },
  ]

  const showMapping =
    applied ||
    data.entry_counts.catalog_skus > 0 ||
    data.entry_counts.mapped_skus > 0 ||
    data.confidence_counts.pricebook_live_median > 0 ||
    data.confidence_counts.catalog_heuristic_fallback > 0
  const fallbackReasons = [
    { label: 'Missing market hash name', value: data.fallback_counts.missing_market_hash_name },
    { label: 'Missing entry', value: data.fallback_counts.missing_entry },
    { label: 'Suggested-only', value: data.fallback_counts.suggested_only },
    { label: 'Unavailable', value: data.fallback_counts.unavailable },
    { label: 'Invalid reference', value: data.fallback_counts.invalid_reference },
  ].filter((reason) => reason.value > 0)
  const showFallback = applied || data.fallback_counts.total > 0

  const staleAge = formatDuration(data.stale_after_seconds * 1000)

  return (
    <section
      aria-label="Reference data status"
      data-testid="pricebook-status"
      className={sectionClasses()}
    >
      <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
        <ShellIcon>
          <Database className="size-3.5" />
        </ShellIcon>

        <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-1">
          <span className="micro-label text-text3">Reference data</span>
          <Badge tone={status.tone} dot={status.tone !== 'neutral'} data-testid="pricebook-status-badge">
            {status.label}
          </Badge>
          {data.stale && (
            <Badge tone="warn" dot data-testid="pricebook-stale-badge">
              Stale reference
            </Badge>
          )}
          {schemaVersion != null && (
            <span className="num rounded-md border border-line bg-bg/40 px-1.5 py-0.5 text-[10px] text-text2">
              schema v{schemaVersion}
            </span>
          )}
          {version && (
            <span className="num rounded-md border border-line bg-bg/40 px-1.5 py-0.5 text-[10px] text-text2">
              v{version}
            </span>
          )}
          {source?.name && (
            <span className="truncate text-[11px] font-medium text-text2">{source.name}</span>
          )}
          {fetchedFull && fetchedAt && (
            <Tooltip
              content={
                <span>
                  <strong>Fetched</strong> {fetchedFull}
                  <br />
                  <span className="num">{fetchedAt}</span>
                  {data.age_seconds != null && (
                    <>
                      <br />
                      <span className="num">Game-time age {formatQty(data.age_seconds)}s</span>
                    </>
                  )}
                </span>
              }
            >
              <time
                dateTime={fetchedAt}
                tabIndex={0}
                data-testid="pricebook-fetched-age"
                className="inline-flex items-center gap-1 rounded-full border border-line bg-bg/35 px-2 py-0.5 text-[10px] text-text2"
              >
                <Clock className="size-3" aria-hidden /> {ageText ?? fetchedFull}
              </time>
            </Tooltip>
          )}
          {data.stale && (
            <span className="text-[10px] text-warn" data-testid="pricebook-stale-threshold">
              older than {staleAge} game time
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <Tooltip content={EXPLAINER_SHORT}>
            <IconButton
              label="About reference data"
              tone="ghost"
              size="sm"
              className="size-7"
            >
              <Info className="size-3.5" aria-hidden />
            </IconButton>
          </Tooltip>
          <button
            type="button"
            aria-expanded={expanded}
            aria-controls={detailsId}
            aria-label={expanded ? 'Hide reference data details' : 'Show reference data details'}
            onClick={() => setExpanded((value) => !value)}
            className="inline-flex h-7 items-center gap-1 rounded-control border border-line bg-raised/60 px-2 text-[11px] font-medium text-text2 transition-colors hover:border-line-strong hover:text-text"
          >
            Details
            {expanded ? (
              <ChevronUp className="size-3" aria-hidden />
            ) : (
              <ChevronDown className="size-3" aria-hidden />
            )}
          </button>
        </div>
      </div>

      <p className="mt-1.5 text-[11px] leading-snug text-text3 sm:pl-9">{status.detail}</p>

      {showCoverage && (
        <div
          className="mt-1.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-[10px] text-text3 sm:pl-9"
          data-testid="pricebook-coverage-compact"
        >
          {coverageMetrics.map((metric, index) => (
            <span key={metric.key} className="inline-flex items-center gap-1.5">
              {index > 0 && (
                <span aria-hidden className="text-text3/60">
                  ·
                </span>
              )}
              <span>
                <span className="num font-semibold text-text2">{formatQty(metric.value)}</span>{' '}
                {metric.compact}
              </span>
            </span>
          ))}
        </div>
      )}

      {expanded && (
        <div
          id={detailsId}
          data-testid="pricebook-details"
          className="mt-2 space-y-2.5 border-t border-line pt-2.5"
        >
          {showCoverage && (
            <div>
              <h3 className="micro-label text-text3">Coverage</h3>
              <dl className="mt-1.5 grid grid-cols-2 gap-1.5 sm:grid-cols-3 lg:grid-cols-6">
                {coverageMetrics.map((metric) => (
                  <CountCell
                    key={metric.key}
                    label={metric.label}
                    value={formatQty(metric.value)}
                  />
                ))}
              </dl>
            </div>
          )}

          <div className="grid gap-2.5 md:grid-cols-2">
            {showMapping && (
              <div className="rounded-lg border border-line/70 bg-bg/35 p-2.5">
                <h3 className="micro-label text-text3">Reference confidence</h3>
                <dl className="mt-1.5 space-y-1">
                  <DetailRow
                    label="PriceBook live median"
                    value={
                      <span className="num font-semibold text-mint">
                        {formatQty(data.confidence_counts.pricebook_live_median)}
                      </span>
                    }
                  />
                  <DetailRow
                    label="Catalog heuristic fallback"
                    value={
                      <span className="num font-semibold text-text">
                        {formatQty(data.confidence_counts.catalog_heuristic_fallback)}
                      </span>
                    }
                  />
                </dl>
                <h3 className="micro-label mt-2.5 text-text3">Applied mapping</h3>
                <dl className="mt-1.5 grid grid-cols-2 gap-x-3 gap-y-1">
                  <DetailRow
                    label="Catalog SKUs"
                    value={<span className="num">{formatQty(data.entry_counts.catalog_skus)}</span>}
                  />
                  <DetailRow
                    label="Mapped SKUs"
                    value={<span className="num">{formatQty(data.entry_counts.mapped_skus)}</span>}
                  />
                  <DetailRow
                    label="Resolved entries"
                    value={
                      <span className="num">{formatQty(data.entry_counts.resolved_entries)}</span>
                    }
                  />
                  <DetailRow
                    label="Applied live"
                    value={<span className="num">{formatQty(data.entry_counts.applied_live)}</span>}
                  />
                </dl>
              </div>
            )}

            {showFallback && (
              <div className="rounded-lg border border-line/70 bg-bg/35 p-2.5">
                <h3 className="micro-label text-text3">Fallback reasons</h3>
                <p className="mt-1.5 text-[10px] text-text3">
                  <span className="num font-semibold text-text2">
                    {formatQty(data.fallback_counts.total)}
                  </span>{' '}
                  total fallback SKUs
                </p>
                {fallbackReasons.length > 0 ? (
                  <dl className="mt-1.5 space-y-1">
                    {fallbackReasons.map((reason) => (
                      <DetailRow
                        key={reason.label}
                        label={reason.label}
                        value={<span className="num">{formatQty(reason.value)}</span>}
                      />
                    ))}
                  </dl>
                ) : (
                  <p className="mt-1.5 text-[10px] text-text3">No nonzero fallback reasons reported.</p>
                )}
              </div>
            )}
          </div>

          <div className="grid gap-2.5 md:grid-cols-2">
            <div className="rounded-lg border border-line/70 bg-bg/35 p-2.5">
              <h3 className="micro-label text-text3">Artifact & application</h3>
              <dl className="mt-1.5 space-y-1">
                <DetailRow label="Filename" value={<span className="num">{data.filename}</span>} />
                <DetailRow
                  label="File loaded"
                  value={data.available ? 'Yes' : 'No'}
                />
                <DetailRow
                  label="Loaded version"
                  value={
                    data.loaded_version ? (
                      <span className="num">{data.loaded_version}</span>
                    ) : (
                      '—'
                    )
                  }
                />
                <DetailRow
                  label="Applied version"
                  value={
                    data.applied_version ? (
                      <span className="num">{data.applied_version}</span>
                    ) : (
                      '—'
                    )
                  }
                />
                <DetailRow
                  label="Applied schema"
                  value={
                    data.applied_schema_version != null ? (
                      <span className="num">v{data.applied_schema_version}</span>
                    ) : (
                      '—'
                    )
                  }
                />
                <DetailRow
                  label="Up to date"
                  value={data.up_to_date ? 'Yes' : 'No'}
                />
                <DetailRow
                  label="Fetched at"
                  value={fetchedAt ? <span className="num">{fetchedAt}</span> : '—'}
                />
                {data.applied_fetched_at &&
                  data.fetched_at &&
                  data.applied_fetched_at !== data.fetched_at && (
                    <DetailRow
                      label="Applied fetched at"
                      value={<span className="num">{data.applied_fetched_at}</span>}
                    />
                  )}
                <DetailRow
                  label="Game-time age"
                  value={
                    data.age_seconds != null ? (
                      <span className="num">{formatQty(data.age_seconds)}s</span>
                    ) : (
                      '—'
                    )
                  }
                />
                {data.loaded_sha256 && (
                  <DetailRow
                    label={
                      data.applied_sha256 && data.applied_sha256 !== data.loaded_sha256
                        ? 'Loaded SHA-256'
                        : 'SHA-256'
                    }
                    value={
                      <span className="num" title={data.loaded_sha256}>
                        {data.loaded_sha256.slice(0, 12)}…
                      </span>
                    }
                  />
                )}
                {data.applied_sha256 && data.applied_sha256 !== data.loaded_sha256 && (
                  <DetailRow
                    label="Applied SHA-256"
                    value={
                      <span className="num" title={data.applied_sha256}>
                        {data.applied_sha256.slice(0, 12)}…
                      </span>
                    }
                  />
                )}
              </dl>
            </div>

            <div className="rounded-lg border border-line/70 bg-bg/35 p-2.5">
              <h3 className="micro-label text-text3">Source & attribution</h3>
              {source ? (
                <dl className="mt-1.5 space-y-1">
                  <DetailRow label="Source" value={source.name} />
                  <DetailRow
                    label="Base URL"
                    value={<span className="num break-all">{source.base_url}</span>}
                  />
                </dl>
              ) : (
                <p className="mt-1.5 text-[10px] text-text3">
                  No PriceBook source metadata reported — reference prices use catalog heuristics.
                </p>
              )}
              {source?.attribution && (
                <p className="mt-2 text-[10px] leading-relaxed text-text2">{source.attribution}</p>
              )}
              {source?.caveats && (
                <p className="mt-1.5 text-[10px] leading-relaxed text-text3">{source.caveats}</p>
              )}
            </div>
          </div>

          {EXPLAINER_FULL}
        </div>
      )}
    </section>
  )
}

/** Compact PriceBook/reference-data status bar shown on the Market page. */
export function PriceBookStatus() {
  const query = useMarketDataStatus()
  const data = query.data

  if (query.isLoading && !data) {
    return (
      <section
        aria-label="Reference data status"
        aria-busy="true"
        data-testid="pricebook-status"
        className={sectionClasses()}
      >
        <div className="flex items-center gap-2.5">
          <ShellIcon>
            <Loader2 className="size-3.5 animate-spin" />
          </ShellIcon>
          <span role="status" className="text-[11px] text-text2">
            Checking reference data…
          </span>
        </div>
      </section>
    )
  }

  if (query.isError && !data) {
    const message = errorMessage(query.error)
    return (
      <section
        aria-label="Reference data status"
        data-testid="pricebook-status"
        className={sectionClasses('border-warn/25 bg-warn/5')}
      >
        <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
          <ShellIcon tone="warn">
            <AlertTriangle className="size-3.5" />
          </ShellIcon>
          <div className="flex min-w-0 flex-1 flex-wrap items-center gap-x-2 gap-y-0.5">
            <span role="status" className="text-[11px] font-medium text-text">
              Reference data status unavailable.
            </span>
            <span
              className="max-w-full truncate text-[10px] text-text3 sm:max-w-[420px]"
              title={message}
            >
              {message}
            </span>
          </div>
          <Button
            variant="secondary"
            size="xs"
            loading={query.isFetching}
            onClick={() => void query.refetch()}
            leftIcon={<RefreshCw className="size-3" aria-hidden />}
          >
            Retry
          </Button>
        </div>
      </section>
    )
  }

  if (!data) {
    return null
  }

  return <StatusContent data={data} />
}
