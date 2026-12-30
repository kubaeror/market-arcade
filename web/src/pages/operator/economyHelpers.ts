import type { BadgeTone } from '../../components/ui/Badge'
import type { useOperatorEconomyMetrics } from '../../hooks/operatorQueries'
import { formatPercentBps, formatQty, formatSignedUsd } from '../../lib/format'

export type MetricsQuery = ReturnType<typeof useOperatorEconomyMetrics>

export const CHART_COLORS = ['#26ff85', '#ccd2ff', '#806cf5', '#fac343', '#f05f75', '#47ae66']

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`
  return `${Math.round(bytes)} B`
}

export function severityTone(severity: string): BadgeTone {
  return severity === 'critical' ? 'loss' : 'warn'
}

export function formatAlertValue(metric: string, value: number): string {
  if (metric.endsWith('_cents')) {
    return formatSignedUsd(value)
  }
  if (metric.endsWith('_bps')) {
    return formatPercentBps(value, { signed: false })
  }
  if (metric.endsWith('_bytes')) {
    return formatBytes(value)
  }
  if (metric.endsWith('_ms')) {
    return `${formatQty(value)} ms`
  }
  return formatQty(value)
}
