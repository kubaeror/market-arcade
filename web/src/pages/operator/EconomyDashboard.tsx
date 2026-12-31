import { SkeletonRows } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'
import type { MetricsQuery } from './economyHelpers'
import { EconomyControls, EconomyDialogs } from './EconomyControls'
import { EconomyKpis, EconomyPanels } from './EconomyPanels'
import { useEconomyDashboard } from './useEconomyDashboard'

export function EconomyDashboard({
  operatorKey,
  metricsQuery,
  maxStepFallback = 240,
}: {
  operatorKey: string
  metricsQuery: MetricsQuery
  maxStepFallback?: number
}) {
  const model = useEconomyDashboard({ operatorKey, metricsQuery, maxStepFallback })
  const { metrics, controls } = model

  if (metricsQuery.isLoading && !metrics) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={10} label="Loading economy observability metrics…" />
      </div>
    )
  }
  if (metricsQuery.isError && !metrics) {
    return (
      <ErrorState
        error={metricsQuery.error}
        title="Economy metrics unavailable"
        onRetry={() => void metricsQuery.refetch()}
      />
    )
  }
  if (!metrics || !controls) return null

  return (
    <div className="space-y-4" data-testid="economy-dashboard">
      <EconomyControls model={model} />
      <EconomyKpis model={model} />
      <EconomyPanels model={model} />
      <EconomyDialogs model={model} />
    </div>
  )
}
