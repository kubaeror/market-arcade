import type { MarketDataStatusResponse } from '../api/types'
import { formatDateTime } from './format'

export type ReferenceStatusTone = 'neutral' | 'profit' | 'warn' | 'info'

export interface ReferenceStatusPresentation {
  label: string
  tone: ReferenceStatusTone
  loaded: boolean
  applied: boolean
  detail: string
}

/** True when the world snapshot reports an applied PriceBook artifact. */
export function hasAppliedPriceBook(data: MarketDataStatusResponse): boolean {
  return (
    data.applied_version != null ||
    data.applied_sha256 != null ||
    data.applied_fetched_at != null ||
    data.applied_schema_version != null
  )
}

/** Compact relative age from the server-reported `age_seconds` field. */
export function formatAgeSeconds(seconds: number | null | undefined): string | null {
  if (seconds == null || !Number.isFinite(seconds)) {
    return null
  }
  const total = Math.max(0, Math.floor(seconds))
  if (total < 5) {
    return 'just now'
  }
  if (total < 60) {
    return `${total}s ago`
  }
  const minutes = Math.floor(total / 60)
  if (minutes < 60) {
    return `${minutes}m ago`
  }
  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return `${hours}h ago`
  }
  return `${Math.floor(hours / 24)}d ago`
}

/** Full UTC timestamp for the fetched-at tooltip; falls back to the raw value. */
export function formatFetchedTimestamp(value: string | null | undefined): string | null {
  if (!value) {
    return null
  }
  const ms = Date.parse(value)
  if (!Number.isFinite(ms)) {
    return value
  }
  return `${formatDateTime(ms)} UTC`
}

/** Derives the visible PriceBook availability/applied status from API fields only. */
export function presentReferenceStatus(data: MarketDataStatusResponse): ReferenceStatusPresentation {
  const loaded = data.available
  const applied = hasAppliedPriceBook(data)
  if (!loaded && !applied) {
    return {
      label: 'Catalog heuristics',
      tone: 'neutral',
      loaded,
      applied,
      detail: 'No PriceBook file loaded or applied — reference prices use catalog heuristics.',
    }
  }
  if (!loaded && applied) {
    return {
      label: 'PriceBook file absent · applied snapshot',
      tone: 'info',
      loaded,
      applied,
      detail:
        'No PriceBook artifact loaded at boot; the world snapshot still reports an applied PriceBook.',
    }
  }
  if (data.up_to_date) {
    return {
      label: 'PriceBook applied · up to date',
      tone: 'profit',
      loaded,
      applied,
      detail: 'Loaded artifact version and hash match the PriceBook applied to the world.',
    }
  }
  if (applied) {
    return {
      label: 'PriceBook loaded · applied differs',
      tone: 'warn',
      loaded,
      applied,
      detail: 'Loaded artifact version/hash differs from the PriceBook applied to the world.',
    }
  }
  return {
    label: 'PriceBook loaded · not applied',
    tone: 'warn',
    loaded,
    applied,
    detail: 'PriceBook artifact loaded at boot but not applied to the current world yet.',
  }
}
