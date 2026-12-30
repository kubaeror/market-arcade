import { ChevronDown, ChevronUp, Clock, Database, Info } from 'lucide-react'

import type { MarketDataStatusResponse } from '../../api/types'
import { formatQty } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { IconButton } from '../ui/IconButton'
import { Tooltip } from '../ui/Tooltip'
import type { PriceBookStatusView } from './priceBookStatusModel'
import { ExplainerShort, ShellIcon } from './priceBookStatusParts'

export function PriceBookStatusHeader({
  data,
  view,
  expanded,
  detailsId,
  onToggleExpanded,
}: {
  data: MarketDataStatusResponse
  view: PriceBookStatusView
  expanded: boolean
  detailsId: string
  onToggleExpanded: () => void
}) {
  const {
    status,
    source,
    fetchedAt,
    ageText,
    fetchedFull,
    version,
    schemaVersion,
    showCoverage,
    coverageMetrics,
    staleAge,
  } = view

  return (
    <>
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
            <span className="num rounded-md border border-line bg-bg/40 px-1.5 py-0.5 text-micro text-text2">
              schema v{schemaVersion}
            </span>
          )}
          {version && (
            <span className="num rounded-md border border-line bg-bg/40 px-1.5 py-0.5 text-micro text-text2">
              v{version}
            </span>
          )}
          {source?.name && (
            <span className="truncate text-micro font-medium text-text2">{source.name}</span>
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
                className="inline-flex items-center gap-1 rounded-full border border-line bg-bg/35 px-2 py-0.5 text-micro text-text2"
              >
                <Clock className="size-3" aria-hidden /> {ageText ?? fetchedFull}
              </time>
            </Tooltip>
          )}
          {data.stale && (
            <span className="text-micro text-warn" data-testid="pricebook-stale-threshold">
              older than {staleAge} game time
            </span>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1">
          <Tooltip content={<ExplainerShort />}>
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
            onClick={onToggleExpanded}
            className="inline-flex h-7 items-center gap-1 rounded-control border border-line bg-raised/60 px-2 text-micro font-medium text-text2 transition-colors hover:border-line-strong hover:text-text"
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

      <p className="mt-1.5 text-micro leading-snug text-text3 sm:pl-9">{status.detail}</p>

      {showCoverage && (
        <div
          className="mt-1.5 flex flex-wrap items-center gap-x-1.5 gap-y-1 text-micro text-text3 sm:pl-9"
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
    </>
  )
}
