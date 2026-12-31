import { Activity, Database, Gauge, Users } from 'lucide-react'

import {
  formatPercentBps,
  formatQty,
  formatSignedUsd,
  formatUsd,
  humanizeKey,
} from '../../lib/format'
import { DonutChart } from '../../components/ui/DonutChart'
import { EmptyState } from '../../components/ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { formatBytes } from './economyHelpers'
import { Kpi, Panel } from './economyParts'
import type { EconomyDashboardModel } from './useEconomyDashboard'

export function EconomyKpis({ model }: { model: EconomyDashboardModel }) {
  const { metrics } = model
  if (!metrics) return null

  return (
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
  )
}

export function EconomyPanels({ model }: { model: EconomyDashboardModel }) {
  const { metrics, statusSegments, venueBars } = model
  if (!metrics) return null

  return (
    <>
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
    </>
  )
}
