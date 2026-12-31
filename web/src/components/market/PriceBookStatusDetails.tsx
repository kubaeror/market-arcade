import type { MarketDataStatusResponse } from '../../api/types'
import { formatQty } from '../../lib/format'
import type { PriceBookStatusView } from './priceBookStatusModel'
import { CountCell, DetailRow, ExplainerFull } from './priceBookStatusParts'

export function PriceBookStatusDetails({
  data,
  view,
  detailsId,
}: {
  data: MarketDataStatusResponse
  view: PriceBookStatusView
  detailsId: string
}) {
  const {
    coverageMetrics,
    showCoverage,
    showMapping,
    showFallback,
    fallbackReasons,
    source,
    fetchedAt,
  } = view

  return (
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
            <p className="mt-1.5 text-micro text-text3">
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
              <p className="mt-1.5 text-micro text-text3">No nonzero fallback reasons reported.</p>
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
            <p className="mt-1.5 text-micro text-text3">
              No PriceBook source metadata reported — reference prices use catalog heuristics.
            </p>
          )}
          {source?.attribution && (
            <p className="mt-2 text-micro leading-relaxed text-text2">{source.attribution}</p>
          )}
          {source?.caveats && (
            <p className="mt-1.5 text-micro leading-relaxed text-text3">{source.caveats}</p>
          )}
        </div>
      </div>

      <ExplainerFull />
    </div>
  )
}
