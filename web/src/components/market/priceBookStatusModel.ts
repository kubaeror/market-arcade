import type { MarketDataStatusResponse } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatDuration } from '../../lib/format'
import {
  formatAgeSeconds,
  formatFetchedTimestamp,
  hasAppliedPriceBook,
  presentReferenceStatus,
} from '../../lib/pricebookStatus'

export function sectionClasses(className?: string) {
  return cn(
    'rounded-card border border-line bg-surface/60 px-3 py-2 text-micro shadow-card',
    className,
  )
}

export function derivePriceBookStatusView(data: MarketDataStatusResponse) {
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

  return {
    status,
    applied,
    coverage,
    source,
    fetchedAt,
    ageText,
    fetchedFull,
    version,
    schemaVersion,
    totalEntries,
    liveListings,
    suggestedOnly,
    unavailable,
    illiquid,
    withHistory,
    showCoverage,
    coverageMetrics,
    showMapping,
    fallbackReasons,
    showFallback,
    staleAge,
  }
}

export type PriceBookStatusView = ReturnType<typeof derivePriceBookStatusView>
