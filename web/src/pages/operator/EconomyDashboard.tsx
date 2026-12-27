import { useMemo, useState, type ReactNode } from 'react'
import {
  Activity,
  AlertTriangle,
  Database,
  Gauge,
  Pause,
  Play,
  RefreshCw,
  StepForward,
  Users,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import {
  useOperatorEconomyMetrics,
  useOperatorPauseEconomy,
  useOperatorPopulationControl,
  useOperatorStepEconomy,
} from '../../hooks/operatorQueries'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import { Badge, type BadgeTone } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { DonutChart } from '../../components/ui/DonutChart'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useToast } from '../../components/ui/ToastContext'

type MetricsQuery = ReturnType<typeof useOperatorEconomyMetrics>

const CHART_COLORS = ['#26ff85', '#ccd2ff', '#806cf5', '#fac343', '#f05f75', '#47ae66']

function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`
  return `${Math.round(bytes)} B`
}

function severityTone(severity: string): BadgeTone {
  return severity === 'critical' ? 'loss' : 'warn'
}

function formatAlertValue(metric: string, value: number): string {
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

export function EconomyDashboard({
  operatorKey,
  metricsQuery,
  maxStepFallback = 240,
}: {
  operatorKey: string
  metricsQuery: MetricsQuery
  maxStepFallback?: number
}) {
  const toast = useToast()
  const pauseMutation = useOperatorPauseEconomy(operatorKey)
  const stepMutation = useOperatorStepEconomy(operatorKey)
  const populationMutation = useOperatorPopulationControl(operatorKey)

  const [pauseOpen, setPauseOpen] = useState(false)
  const [stepOpen, setStepOpen] = useState(false)
  const [stepInput, setStepInput] = useState('1')
  const [populationOpen, setPopulationOpen] = useState(false)
  const [populationMode, setPopulationMode] = useState<'seed' | 'scale'>('seed')
  const [populationStress, setPopulationStress] = useState(false)
  const [confirmText, setConfirmText] = useState('')
  const [controlError, setControlError] = useState<unknown>(null)
  const [lastWarning, setLastWarning] = useState<string | null>(null)

  const metrics = metricsQuery.data
  const controls = metrics?.controls
  const maxStep = controls?.max_step_ticks ?? maxStepFallback
  const stepValue = Number(stepInput)
  const stepValid = Number.isInteger(stepValue) && stepValue >= 1 && stepValue <= maxStep
  const expectedConfirm = populationMode === 'seed' ? 'SEED' : 'SCALE'
  const populationConfirmMatches = confirmText === expectedConfirm
  const busy = pauseMutation.isPending || stepMutation.isPending || populationMutation.isPending

  const statusSegments = useMemo(() => {
    if (!metrics) return []
    return Object.entries(metrics.population.agents.by_status)
      .filter(([, count]) => count > 0)
      .map(([status, count], index) => ({
        label: humanizeKey(status),
        value: count,
        color: CHART_COLORS[index % CHART_COLORS.length],
      }))
  }, [metrics])

  const venueBars = useMemo(() => {
    if (!metrics) return []
    const rows = Object.entries(metrics.venues.by_venue)
    const max = rows.reduce((best, [, activity]) => Math.max(best, activity.volume_cents), 0)
    return rows
      .slice()
      .sort((a, b) => b[1].volume_cents - a[1].volume_cents || a[0].localeCompare(b[0]))
      .map(([venue, activity]) => ({
        key: venue,
        label: humanizeKey(venue),
        ...activity,
        share: max > 0 ? Math.max(2, Math.round((activity.volume_cents / max) * 100)) : 0,
      }))
  }, [metrics])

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

  const openPauseDialog = () => {
    setControlError(null)
    setPauseOpen(true)
  }

  const confirmPause = () => {
    const nextPaused = !controls.paused
    pauseMutation.mutate(
      { paused: nextPaused, confirm: nextPaused ? 'PAUSE' : 'RESUME' },
      {
        onSuccess: (data) => {
          setPauseOpen(false)
          setControlError(null)
          toast.success(
            nextPaused
              ? `World paused at revision ${data.revision}. Reads remain available; manual steps are enabled.`
              : `World resumed at revision ${data.revision}.`,
            nextPaused ? 'World paused' : 'World resumed',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Pause control failed')
        },
      },
    )
  }

  const openStepDialog = () => {
    setControlError(null)
    setStepOpen(true)
  }

  const confirmStep = () => {
    if (!stepValid || !controls.paused || busy) return
    stepMutation.mutate(
      { ticks: stepValue, confirm: 'STEP' },
      {
        onSuccess: (data) => {
          setStepOpen(false)
          setControlError(null)
          toast.success(
            `Stepped ${formatQty(data.ticks)} ticks to ${formatWorldTime(data.world_time_ms)}.`,
            'Tick step applied',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Step control failed')
        },
      },
    )
  }

  const openPopulationDialog = () => {
    setControlError(null)
    setConfirmText('')
    setPopulationOpen(true)
  }

  const confirmPopulation = () => {
    if (!populationConfirmMatches || busy) return
    populationMutation.mutate(
      {
        mode: populationMode,
        stress: populationMode === 'seed' ? populationStress : false,
        confirm: confirmText,
      },
      {
        onSuccess: (data) => {
          setPopulationOpen(false)
          setConfirmText('')
          setControlError(null)
          setLastWarning(data.warning)
          toast.success(
            `${humanizeKey(data.mode)} applied: ${formatQty(data.active_delta)} active agents added (${formatQty(data.active_agents_after)} active).`,
            'Population control applied',
          )
        },
        onError: (err) => {
          setControlError(err)
          toast.error(errorMessage(err), 'Population control failed')
        },
      },
    )
  }

  return (
    <div className="space-y-4" data-testid="economy-dashboard">
      <section className="panel-surface overflow-hidden" aria-labelledby="economy-controls-title">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
              <Gauge className="size-4" aria-hidden />
            </span>
            <div>
              <h2 id="economy-controls-title" className="font-display text-sm font-semibold text-text">
                Economy controls
              </h2>
              <p className="text-micro text-text3">
                Revision-keyed aggregate read model · {metrics.auth_class} · {metrics.redaction}
              </p>
            </div>
          </div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => void metricsQuery.refetch()}
            loading={metricsQuery.isFetching}
            leftIcon={<RefreshCw className="size-3.5" />}
          >
            Refresh metrics
          </Button>
        </header>
        <div className="grid gap-3 p-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
          <div className="space-y-2 rounded-card border border-line bg-raised/30 p-3 text-xs">
            <div className="flex flex-wrap items-center gap-2">
              <Badge tone={controls.paused ? 'warn' : 'profit'} dot>
                {controls.paused ? 'Paused — time frozen' : 'Running'}
              </Badge>
              {controls.active_session && <Badge tone="lavender">Session active</Badge>}
              {controls.catching_up && <Badge tone="warn">Catching up</Badge>}
              {!controls.writer_lock_healthy && <Badge tone="loss">Writer lock lost</Badge>}
              {controls.last_persistence_failed && <Badge tone="loss">Persistence failed</Badge>}
            </div>
            <dl className="grid gap-1.5 sm:grid-cols-2">
              <InfoRow label="Revision" value={formatQty(metrics.revision)} />
              <InfoRow label="World time" value={formatWorldTime(metrics.world_time_ms)} />
              <InfoRow label="Tick length" value={`${formatQty(controls.tick_ms / 1000)} s`} />
              <InfoRow label="Server time" value={formatWorldTime(metrics.server_time_ms)} />
              <InfoRow
                label="Metrics cache"
                value={metrics.cache.hit ? `Hit (${metrics.cache.key})` : `Built fresh (${metrics.cache.key})`}
              />
              <InfoRow label="Step limit" value={formatQty(maxStep)} />
            </dl>
            <div className="flex flex-wrap gap-2 pt-1">
              <Button
                variant={controls.paused ? 'primary' : 'secondary'}
                size="sm"
                onClick={openPauseDialog}
                disabled={busy}
                leftIcon={
                  controls.paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />
                }
              >
                {controls.paused ? 'Resume world' : 'Pause world'}
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={openStepDialog}
                disabled={!controls.paused || busy}
                leftIcon={<StepForward className="size-3.5" />}
              >
                Step ticks
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={openPopulationDialog}
                disabled={busy}
                leftIcon={<Users className="size-3.5" />}
              >
                Population control
              </Button>
            </div>
            {!controls.paused && (
              <p className="text-micro text-text3">
                Pause the world to enable bounded manual stepping.
              </p>
            )}
            {lastWarning && (
              <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-2.5 py-2 text-micro text-warn">
                {lastWarning}
              </p>
            )}
            {controlError != null && !pauseOpen && !stepOpen && !populationOpen && (
              <InlineError error={controlError} />
            )}
          </div>

          <div className="space-y-2 rounded-card border border-line bg-raised/30 p-3 text-xs">
            <h3 className="font-display text-xs font-semibold text-text">Alerts</h3>
            {metrics.alerts.items.length === 0 ? (
              <p role="status" className="text-text2">
                No active economy alerts at revision {formatQty(metrics.revision)}.
              </p>
            ) : (
              <ul className="space-y-2">
                {metrics.alerts.items.map((alert) => (
                  <li
                    key={alert.code}
                    className="flex items-start gap-2 rounded-card border border-line/70 px-2.5 py-2"
                  >
                    <AlertTriangle
                      className={cn(
                        'mt-0.5 size-3.5 shrink-0',
                        alert.severity === 'critical' ? 'text-loss' : 'text-warn',
                      )}
                      aria-hidden
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="font-medium text-text">{humanizeKey(alert.code)}</span>
                        <Badge tone={severityTone(alert.severity)}>{alert.severity}</Badge>
                      </div>
                      <p className="mt-0.5 text-text2">{alert.message}</p>
                      <p className="num mt-0.5 text-micro text-text3">
                        Observed {formatAlertValue(alert.metric, alert.observed)} · threshold{' '}
                        {formatAlertValue(alert.metric, alert.threshold)}
                      </p>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </div>
        </div>
      </section>

      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <Kpi label="Money supply" value={formatUsd(metrics.money.total_cents)} />
        <Kpi
          label="Conservation"
          value={metrics.money.conservation_ok ? 'Conserved' : `Residual ${formatSignedUsd(metrics.money.conservation_residual_cents)}`}
          tone={metrics.money.conservation_ok ? 'profit' : 'loss'}
        />
        <Kpi
          label="Active agents"
          value={`${formatQty(metrics.population.agents.active)} / ${formatQty(metrics.population.agents.known)}`}
        />
        <Kpi
          label="Wealth Gini"
          value={formatPercentBps(metrics.wealth.gini_bps, { signed: false })}
        />
        <Kpi
          label="Top 10% share"
          value={formatPercentBps(metrics.wealth.top_10_share_bps, { signed: false })}
        />
        <Kpi
          label="Average spread"
          value={formatPercentBps(metrics.market_quality.avg_spread_bps, { signed: false })}
        />
        <Kpi
          label="Volatility"
          value={formatPercentBps(metrics.market_quality.volatility_bps, { signed: false })}
        />
        <Kpi
          label="Stored snapshot"
          value={formatBytes(metrics.runtime.snapshot.last_stored_bytes)}
        />
      </div>

      <div className="grid gap-4 xl:grid-cols-2">
        <Panel
          title="Population"
          subtitle="Active and archived agents by status and archetype"
          icon={<Users className="size-4" aria-hidden />}
        >
          {statusSegments.length > 0 ? (
            <DonutChart
              segments={statusSegments}
              centerLabel="agents"
              centerValue={formatQty(metrics.population.agents.known)}
              size={150}
              className="mb-4"
            />
          ) : (
            <EmptyState
              title="No agent population yet"
              description="Seed an enabled population or advance the world to initialize agents."
              className="mb-4"
            />
          )}
          <Table compact aria-label="Agent population by status">
            <THead>
              <TR>
                <TH>Status</TH>
                <TH className="text-right">Agents</TH>
              </TR>
            </THead>
            <TBody>
              {Object.entries(metrics.population.agents.by_status).map(([status, count]) => (
                <TR key={status}>
                  <TD>{humanizeKey(status)}</TD>
                  <TD className="num text-right">{formatQty(count)}</TD>
                </TR>
              ))}
              <TR>
                <TD>Lifecycle births / deaths</TD>
                <TD className="num text-right">
                  {formatQty(metrics.population.agents.births_total)} /{' '}
                  {formatQty(metrics.population.agents.deaths_total)}
                </TD>
              </TR>
              <TR>
                <TD>Pending replenishes</TD>
                <TD className="num text-right">
                  {formatQty(metrics.population.agents.pending_replenishes)}
                </TD>
              </TR>
              <TR>
                <TD>Profiles active / retired</TD>
                <TD className="num text-right">
                  {formatQty(metrics.population.profiles.active)} /{' '}
                  {formatQty(metrics.population.profiles.retired)}
                </TD>
              </TR>
            </TBody>
          </Table>
          <details className="mt-3 text-xs">
            <summary className="cursor-pointer text-text2">Archetype breakdown</summary>
            <Table compact className="mt-2" aria-label="Active agents by archetype">
              <THead>
                <TR>
                  <TH>Archetype</TH>
                  <TH className="text-right">Active</TH>
                </TR>
              </THead>
              <TBody>
                {Object.entries(metrics.population.agents.by_archetype).map(([archetype, count]) => (
                  <TR key={archetype}>
                    <TD>{humanizeKey(archetype)}</TD>
                    <TD className="num text-right">{formatQty(count)}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          </details>
        </Panel>

        <Panel
          title="Venue activity"
          subtitle="Retained public tape fills, volume and fees"
          icon={<Activity className="size-4" aria-hidden />}
        >
          <div
            className="mb-4 space-y-1.5"
            role="list"
            aria-label="Venue volume mix bar chart"
          >
            {venueBars.map((venue) => (
              <div key={venue.key} role="listitem" className="text-micro">
                <div className="mb-0.5 flex items-center justify-between gap-2">
                  <span className="text-text2">{venue.label}</span>
                  <span className="num text-text3">
                    {formatUsd(venue.volume_cents)} · {formatQty(venue.fills)} fills
                  </span>
                </div>
                <div className="h-1.5 overflow-hidden rounded-full bg-line">
                  <div
                    className="h-full rounded-full bg-lavender-dim transition-[width] duration-300 motion-reduce:transition-none"
                    style={{ width: `${venue.share}%` }}
                  />
                </div>
              </div>
            ))}
          </div>
          <Table compact aria-label="Venue fills and volume">
            <THead>
              <TR>
                <TH>Venue</TH>
                <TH className="text-right">Fills</TH>
                <TH className="text-right">Units</TH>
                <TH className="text-right">Volume</TH>
                <TH className="text-right">Fees</TH>
              </TR>
            </THead>
            <TBody>
              {Object.entries(metrics.venues.by_venue).map(([venue, activity]) => (
                <TR key={venue}>
                  <TD>{humanizeKey(venue)}</TD>
                  <TD className="num text-right">{formatQty(activity.fills)}</TD>
                  <TD className="num text-right">{formatQty(activity.qty)}</TD>
                  <TD className="num text-right">{formatUsd(activity.volume_cents)}</TD>
                  <TD className="num text-right">{formatUsd(activity.fees_cents)}</TD>
                </TR>
              ))}
            </TBody>
          </Table>
        </Panel>
      </div>

      <div className="grid gap-4 xl:grid-cols-2">
        <Panel
          title="Wealth & PnL distribution"
          subtitle="Aggregate only — no profile names or ids"
          icon={<Gauge className="size-4" aria-hidden />}
        >
          <Table compact aria-label="Wealth percentiles">
            <THead>
              <TR>
                <TH>Measure</TH>
                <TH className="text-right">Value</TH>
              </TR>
            </THead>
            <TBody>
              {[
                ['Participants', formatQty(metrics.wealth.participants)],
                ['Total net worth', formatUsd(metrics.wealth.total_net_worth_cents)],
                ['Mean net worth', formatUsd(metrics.wealth.mean_net_worth_cents)],
                ['P10 net worth', formatUsd(metrics.wealth.p10_net_worth_cents)],
                ['P25 net worth', formatUsd(metrics.wealth.p25_net_worth_cents)],
                ['Median net worth', formatUsd(metrics.wealth.p50_net_worth_cents)],
                ['P75 net worth', formatUsd(metrics.wealth.p75_net_worth_cents)],
                ['P90 net worth', formatUsd(metrics.wealth.p90_net_worth_cents)],
                ['P99 net worth', formatUsd(metrics.wealth.p99_net_worth_cents)],
                ['Top 1% share', formatPercentBps(metrics.wealth.top_1_share_bps, { signed: false })],
                ['Top 10% share', formatPercentBps(metrics.wealth.top_10_share_bps, { signed: false })],
                ['Gini coefficient', formatPercentBps(metrics.wealth.gini_bps, { signed: false })],
                ['Realized PnL total', formatSignedUsd(metrics.wealth.total_realized_pnl_cents)],
                ['Unrealized PnL total', formatSignedUsd(metrics.wealth.total_unrealized_pnl_cents)],
                [
                  'Profitable / losing',
                  `${formatQty(metrics.wealth.profitable_count)} / ${formatQty(metrics.wealth.losing_count)}`,
                ],
              ].map(([label, value]) => (
                <TR key={label}>
                  <TD>{label}</TD>
                  <TD className="num text-right">{value}</TD>
                </TR>
              ))}
            </TBody>
          </Table>
        </Panel>

        <Panel
          title="Market quality & supply"
          subtitle="Coverage, spread, depth, volatility and circulating float"
          icon={<Database className="size-4" aria-hidden />}
        >
          <div className="grid gap-3 sm:grid-cols-2">
            <Table compact aria-label="Market quality metrics">
              <THead>
                <TR>
                  <TH>Market quality</TH>
                  <TH className="text-right">Value</TH>
                </TR>
              </THead>
              <TBody>
                {[
                  ['Catalog SKUs', formatQty(metrics.market_quality.catalog_skus)],
                  ['Tradable SKUs', formatQty(metrics.market_quality.tradable_skus)],
                  ['Coverage', formatPercentBps(metrics.market_quality.coverage_bps, { signed: false })],
                  ['Touched SKUs', formatQty(metrics.market_quality.touched_skus)],
                  ['Executable SKUs', formatQty(metrics.market_quality.executable_skus)],
                  ['Bid / ask depth', `${formatQty(metrics.market_quality.bid_depth_units)} / ${formatQty(metrics.market_quality.ask_depth_units)}`],
                  ['Median spread', formatPercentBps(metrics.market_quality.median_spread_bps, { signed: false })],
                  ['Max spread', formatPercentBps(metrics.market_quality.max_spread_bps, { signed: false })],
                  ['Volatility', formatPercentBps(metrics.market_quality.volatility_bps, { signed: false })],
                  ['Regime', humanizeKey(metrics.market_quality.regime)],
                ].map(([label, value]) => (
                  <TR key={label}>
                    <TD>{label}</TD>
                    <TD className="num text-right">{value}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
            <Table compact aria-label="Supply and float metrics">
              <THead>
                <TR>
                  <TH>Supply / float</TH>
                  <TH className="text-right">Value</TH>
                </TR>
              </THead>
              <TBody>
                {[
                  ['Live units', formatQty(Number(metrics.supply.live_units ?? 0))],
                  ['Minted units', formatQty(Number(metrics.supply.minted_units ?? 0))],
                  ['Burned units', formatQty(Number(metrics.supply.burned_units ?? 0))],
                  ['Float units', formatQty(Number(metrics.supply.float_units ?? 0))],
                  ['House units', formatQty(Number(metrics.supply.house_units ?? 0))],
                  ['Escrowed units', formatQty(Number(metrics.supply.escrowed_units ?? 0))],
                  ['Locked units', formatQty(Number(metrics.supply.locked_units ?? 0))],
                  ['Float estimate SKUs', formatQty(metrics.supply.float_estimate_skus)],
                ].map(([label, value]) => (
                  <TR key={label}>
                    <TD>{label}</TD>
                    <TD className="num text-right">{value}</TD>
                  </TR>
                ))}
              </TBody>
            </Table>
          </div>
        </Panel>
      </div>

      <div className="grid gap-4 xl:grid-cols-2">
        <Panel
          title="Rivalry, news & seasonality"
          subtitle="Aggregate activity from simulation subsystems"
          icon={<Activity className="size-4" aria-hidden />}
        >
          <Table compact aria-label="Rivalry news and seasonality activity">
            <THead>
              <TR>
                <TH>Subsystem</TH>
                <TH>Counter</TH>
                <TH className="text-right">Value</TH>
              </TR>
            </THead>
            <TBody>
              {[
                ['Rivalry', 'NPC pairs', formatQty(Number(metrics.activity.rivalry.npc_total_pairs ?? 0))],
                ['Rivalry', 'Active pairs', formatQty(Number(metrics.activity.rivalry.npc_active_pairs ?? 0))],
                ['Rivalry', 'Active challenges', formatQty(Number(metrics.activity.rivalry.active_challenges ?? 0))],
                ['News', 'Articles', formatQty(Number(metrics.activity.news.articles ?? 0))],
                ['News', 'Wires', formatQty(Number(metrics.activity.news.wires ?? 0))],
                ['News', 'Active events', formatQty(Number(metrics.activity.news.active_events ?? 0))],
                ['News', 'Active booms', formatQty(Number(metrics.activity.news.active_booms ?? 0))],
                ['NPC games', 'Attempted actions', formatQty(Number(metrics.activity.npc_games.attempted ?? 0))],
                ['NPC games', 'Succeeded actions', formatQty(Number(metrics.activity.npc_games.succeeded ?? 0))],
                ['NPC games', 'NPC spend', formatUsd(Number(metrics.activity.npc_games.spend_cents ?? 0))],
                ['Seasonality', 'Season', formatQty(metrics.activity.seasonality.season_index)],
                ['Seasonality', 'Activity multiplier', formatPercentBps(metrics.activity.seasonality.activity_multiplier_bps, { signed: false })],
                ['Seasonality', 'Bursts today', formatQty(metrics.activity.seasonality.bursts_today)],
                ['Seasonality', 'Peak bucket', metrics.activity.seasonality.is_peak ? 'Yes' : 'No'],
              ].map(([group, counter, value]) => (
                <TR key={`${group}-${counter}`}>
                  <TD>{group}</TD>
                  <TD>{counter}</TD>
                  <TD className="num text-right">{value}</TD>
                </TR>
              ))}
            </TBody>
          </Table>
        </Panel>

        <Panel
          title="Runtime & scheduler"
          subtitle="Snapshot codec bytes, tick latency, scheduler starvation and deadlines"
          icon={<Database className="size-4" aria-hidden />}
        >
          <Table compact aria-label="Runtime scheduler and deadline metrics">
            <THead>
              <TR>
                <TH>Metric</TH>
                <TH className="text-right">Value</TH>
              </TR>
            </THead>
            <TBody>
              {[
                ['Snapshot schema', String(metrics.runtime.snapshot.schema_version)],
                ['Snapshot codec', metrics.runtime.snapshot.codec],
                ['Serialized bytes', formatBytes(metrics.runtime.snapshot.last_serialized_bytes)],
                ['Stored bytes', formatBytes(metrics.runtime.snapshot.last_stored_bytes)],
                ['Compression ratio', formatPercentBps(metrics.runtime.snapshot.compression_ratio_bps, { signed: false })],
                ['Save duration', `${formatQty(metrics.runtime.snapshot.last_save_duration_ms)} ms`],
                ['Journal deltas', formatQty(metrics.runtime.snapshot.journal_succeeded)],
                ['Tick batches', formatQty(metrics.runtime.latency.tick.batches_total)],
                ['Tick latency max', `${formatQty(metrics.runtime.latency.tick.max_ms)} ms`],
                ['Commit latency max', `${formatQty(metrics.runtime.latency.commit_max_ms)} ms`],
                ['Scheduler actions', formatQty(metrics.runtime.scheduler.total_actions)],
                ['Scheduler starved', formatQty(metrics.runtime.scheduler.starved)],
                ['Scheduler late skips', formatQty(metrics.runtime.scheduler.late_skips)],
                ['Fairness violations', formatQty(metrics.runtime.scheduler.fairness_violations)],
                ['Deadline ticks', formatQty(metrics.runtime.deadlines.ticks)],
                ['Deadline stage runs', formatQty(metrics.runtime.deadlines.stage_runs)],
                ['Deadline late / missed', `${formatQty(metrics.runtime.deadlines.late_skips)} / ${formatQty(metrics.runtime.deadlines.missed_stage_ticks)}`],
                ['Tick deadline', `${formatQty(metrics.runtime.deadlines.tick_deadline_ms)} ms`],
              ].map(([label, value]) => (
                <TR key={label}>
                  <TD>{label}</TD>
                  <TD className="num text-right">{value}</TD>
                </TR>
              ))}
            </TBody>
          </Table>
        </Panel>
      </div>

      <ConfirmDialog
        open={pauseOpen}
        onClose={() => {
          if (!pauseMutation.isPending) setPauseOpen(false)
        }}
        onConfirm={confirmPause}
        title={controls.paused ? 'Resume world time?' : 'Pause world time?'}
        description={
          controls.paused
            ? 'Resume wall-clock tick advance, offline catch-up and idle timeout for the world.'
            : 'Pause freezes wall-clock tick advance, offline catch-up and idle timeout. Reads remain safe and you can manually step bounded ticks. Active sessions stay signed in.'
        }
        confirmLabel={controls.paused ? 'Resume world' : 'Pause world'}
        variant={controls.paused ? 'primary' : 'danger'}
        loading={pauseMutation.isPending}
      >
        {controlError != null && <InlineError error={controlError} />}
      </ConfirmDialog>

      <ConfirmDialog
        open={stepOpen}
        onClose={() => {
          if (!stepMutation.isPending) setStepOpen(false)
        }}
        onConfirm={confirmStep}
        title={`Step ${stepValid ? formatQty(stepValue) : '—'} ticks?`}
        description={`Advance the paused world manually by 1–${formatQty(maxStep)} ticks. This persists a new revision and cannot exceed the bounded step limit.`}
        confirmLabel="Step ticks"
        variant="primary"
        loading={stepMutation.isPending}
        disabled={!stepValid || !controls.paused}
      >
        <label className="block">
          <span className="mb-1 block text-xs font-medium text-text2">Ticks to step</span>
          <input
            type="number"
            min={1}
            max={maxStep}
            step={1}
            value={stepInput}
            onChange={(event) => setStepInput(event.target.value)}
            className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/60"
          />
          {!stepValid && (
            <span className="mt-1 block text-micro text-warn">
              Enter a whole number between 1 and {formatQty(maxStep)}.
            </span>
          )}
        </label>
        {!controls.paused && (
          <p className="mt-2 text-micro text-warn">Pause the world before stepping ticks.</p>
        )}
        {controlError != null && (
          <div className="mt-2">
            <InlineError error={controlError} />
          </div>
        )}
      </ConfirmDialog>

      <ConfirmDialog
        open={populationOpen}
        onClose={() => {
          if (!populationMutation.isPending) setPopulationOpen(false)
        }}
        onConfirm={confirmPopulation}
        title="Apply population control?"
        description="Seed initializes configured T28a population bands once. Scale runs bounded replenishment up to configured bands, max_births_per_tick and max_active. Existing agents are never wiped here; use the guarded Danger zone reset for a full wipe."
        confirmLabel="Apply population control"
        variant="danger"
        loading={populationMutation.isPending}
        disabled={!populationConfirmMatches}
      >
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">Mode</span>
            <select
              value={populationMode}
              onChange={(event) => {
                const next = event.target.value === 'scale' ? 'scale' : 'seed'
                setPopulationMode(next)
                setConfirmText('')
                if (next === 'scale') setPopulationStress(false)
              }}
              className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/60"
            >
              <option value="seed">Seed population</option>
              <option value="scale">Scale / replenish population</option>
            </select>
          </label>
          {populationMode === 'seed' && (
            <label className="flex items-start gap-2 text-xs text-text2">
              <input
                type="checkbox"
                checked={populationStress}
                onChange={(event) => setPopulationStress(event.target.checked)}
                className="mt-0.5 size-3.5 accent-lavender"
              />
              <span>Apply stress band scaling (respects configured max_active).</span>
            </label>
          )}
          <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-3 py-2 text-micro text-warn">
            Seed only works on an uninitialized population and warns that a destructive full wipe
            requires the separate guarded world reset. Scale requires existing initialization.
          </p>
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Type <code className="num text-loss">{expectedConfirm}</code> to confirm
            </span>
            <input
              type="text"
              value={confirmText}
              onChange={(event) => setConfirmText(event.target.value)}
              autoComplete="off"
              spellCheck={false}
              placeholder={expectedConfirm}
              className="num h-10 w-full rounded-control border border-loss/35 bg-bg/70 px-3 text-sm tracking-[0.15em] text-text outline-none placeholder:text-text3 focus:border-loss/60"
            />
          </label>
          {controlError != null && <InlineError error={controlError} />}
        </div>
      </ConfirmDialog>
    </div>
  )
}

function Panel({
  title,
  subtitle,
  icon,
  children,
}: {
  title: string
  subtitle: string
  icon: ReactNode
  children: ReactNode
}) {
  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
        <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
          {icon}
        </span>
        <div>
          <h2 className="font-display text-sm font-semibold text-text">{title}</h2>
          <p className="text-micro text-text3">{subtitle}</p>
        </div>
      </header>
      <div className="p-4">{children}</div>
    </section>
  )
}

function Kpi({
  label,
  value,
  tone,
}: {
  label: string
  value: string
  tone?: 'profit' | 'loss'
}) {
  return (
    <div className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'mt-1 font-display text-sm font-semibold text-text',
          tone === 'profit' && 'text-profit',
          tone === 'loss' && 'text-loss',
        )}
      >
        {value}
      </p>
    </div>
  )
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line/60 pb-1.5 last:border-0">
      <dt className="text-text3">{label}</dt>
      <dd className="num max-w-full break-all text-right font-medium text-text">{value}</dd>
    </div>
  )
}
