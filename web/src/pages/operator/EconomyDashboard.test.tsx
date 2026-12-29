import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { operatorApi } from '../../api/domainApi'
import type {
  OperatorEconomyMetricsResponse,
  OperatorEconomyPauseResponse,
  OperatorEconomyPopulationResponse,
  OperatorEconomyStepResponse,
} from '../../api/types'
import { useOperatorEconomyMetrics } from '../../hooks/operatorQueries'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { EconomyDashboard } from './EconomyDashboard'

vi.mock('../../api/domainApi', () => ({
  operatorApi: {
    economyMetrics: vi.fn(),
    pauseEconomy: vi.fn(),
    stepEconomy: vi.fn(),
    populationControl: vi.fn(),
  },
}))

function fixture(
  overrides: Partial<OperatorEconomyMetricsResponse> = {},
): OperatorEconomyMetricsResponse {
  return {
    revision: 5,
    world_time_ms: 1_766_210_000_000,
    server_time_ms: 1_766_210_001_000,
    auth_class: 'operator_bearer',
    redaction: 'aggregate_only_no_pii',
    cache: { key: 'economy:v1:rev=5:wt=1766210000000', hit: false, max_entries: 2 },
    controls: {
      paused: false,
      tick_ms: 300_000,
      max_step_ticks: 240,
      active_session: true,
      catching_up: false,
      catchup_failed: false,
      writer_lock_healthy: true,
      last_persistence_failed: false,
    },
    population: {
      profiles: { active: 2, retired: 1, total: 3 },
      agents: {
        active: 12,
        archived: 2,
        known: 14,
        by_status: { active: 12, former: 1, bankrupt: 1, retired: 0 },
        by_archetype: { market_maker: 2, flipper: 4, analyst: 1 },
        births_total: 5,
        deaths_total: 2,
        bankruptcies_total: 1,
        pending_replenishes: 0,
      },
    },
    money: {
      conservation_ok: true,
      total_cents: 131_820_000,
      by_wallet: { market_cents: 74_300_000, vault_cents: 57_520_000 },
      profiles_cents: 70_000,
      agents_cents: 104_820_000,
      prediction_pools_cents: 0,
      house_cents: 27_000_000,
      escrow_cents: 0,
      external_net_inflow_cents: 131_820_000,
      external_issuance_cents: 131_820_000,
      external_remittance_cents: 0,
      external_sector_balance_cents: -131_820_000,
      house_fees_cents: 12_000,
      minted_entrant_capital_cents: 0,
      minted_entrant_inventory_basis_cents: 0,
      minted_player_capital_cents: 70_000,
      minted_venue_seed_capital_cents: 104_750_000,
      minted_house_capital_cents: 27_000_000,
      credit_net_issuance_cents: 0,
      conservation_residual_cents: 0,
      wallet_count: 38,
      active_agent_count: 12,
    },
    fees: {
      house_fees_cents: 12_000,
      profile_fees_cents: 3_000,
      agent_fees_cents: 9_000,
      predictions_fees_cents: 0,
      tape_seller_fees_cents: 25_000,
    },
    wealth: {
      participants: 14,
      profiles: 2,
      agents: 12,
      total_net_worth_cents: 131_750_000,
      mean_net_worth_cents: 9_410_714,
      min_net_worth_cents: 0,
      p10_net_worth_cents: 2_000_000,
      p25_net_worth_cents: 3_000_000,
      p50_net_worth_cents: 8_000_000,
      p75_net_worth_cents: 12_000_000,
      p90_net_worth_cents: 16_000_000,
      p99_net_worth_cents: 20_000_000,
      max_net_worth_cents: 20_000_000,
      gini_bps: 4_100,
      top_1_share_bps: 1_800,
      top_10_share_bps: 7_200,
      total_realized_pnl_cents: 50_000,
      total_unrealized_pnl_cents: -5_000,
      mean_realized_pnl_cents: 3_571,
      profitable_count: 6,
      losing_count: 3,
    },
    venues: {
      window: 'retained_tape',
      total_fills: 5,
      total_volume_cents: 520_000,
      by_venue: {
        market: { fills: 4, qty: 10, volume_cents: 500_000, fees_cents: 25_000 },
        vault_retail: { fills: 1, qty: 1, volume_cents: 20_000, fees_cents: 1_000 },
      },
    },
    market_quality: {
      catalog_skus: 4_000,
      tradable_skus: 3_500,
      coverage_bps: 8_750,
      touched_skus: 24,
      quoted_skus: 8,
      executable_skus: 5,
      order_count: 12,
      bid_depth_units: 100,
      ask_depth_units: 120,
      avg_spread_bps: 420,
      median_spread_bps: 380,
      max_spread_bps: 900,
      volatility_bps: 610,
      depth_score_bps: 4_200,
      index_value_micros: 1_020_000,
      index_change_24h_bps: 120,
      index_change_7d_bps: 340,
      breadth_bps: 5_800,
      regime: 'bull',
    },
    supply: {
      live_units: 500,
      minted_units: 600,
      burned_units: 100,
      float_units: 350,
      house_units: 150,
      escrowed_units: 20,
      locked_units: 10,
      float_estimate_skus: 2,
      estimated_float_units: 350,
    },
    activity: {
      rivalry: {
        npc_total_pairs: 4,
        npc_active_pairs: 3,
        active_challenges: 2,
      },
      news: {
        articles: 42,
        wires: 17,
        active_events: 2,
        active_booms: 1,
      },
      npc_games: {
        attempted: 11,
        succeeded: 8,
        spend_cents: 45_000,
      },
      seasonality: {
        enabled: true,
        now_ms: 1_766_210_000_000,
        day_index: 10,
        weekday_index: 4,
        is_weekend: false,
        bucket_index: 5,
        buckets_per_day: 12,
        is_peak: false,
        season_index: 1,
        season_day: 3,
        season_days: 14,
        season_multiplier_bps: 10_500,
        day_multiplier_bps: 10_000,
        bucket_multiplier_bps: 10_000,
        base_activity_multiplier_bps: 10_500,
        activity_multiplier_bps: 11_000,
        campaign_active: false,
        bursts_today: 1,
        max_bursts_per_day: 3,
        active_burst_reason: null,
        burst_actions_cap: 0,
        schedule_fingerprint: 'abc123',
      },
    },
    runtime: {
      snapshot: {
        schema_version: 2,
        codec_format_version: 1,
        codec: 'zstd',
        header_bytes: 52,
        size_target_bytes: 33_554_432,
        last_serialized_bytes: 1_000_000,
        last_stored_bytes: 250_000,
        compression_ratio_bps: 2_500,
        last_journal_delta_bytes: 1_000,
        last_journal_stored_bytes: 400,
        last_serialize_ms: 12,
        last_store_save_ms: 4,
        last_save_duration_ms: 16,
        full_snapshot_serializes: 3,
        journal_attempted: 10,
        journal_succeeded: 10,
        journal_failed: 0,
        journal_skipped_unchanged: 1,
        journal_delta_bytes_total: 10_000,
        save_attempted: 4,
        save_succeeded: 4,
        save_failed: 0,
        save_skipped_unchanged: 1,
        save_skipped_stale: 0,
        tick_persist_requests: 20,
        tick_persist_coalesced: 5,
        tick_persist_flushes: 15,
        last_save_success_ms: 1_766_210_000_000,
        last_save_failure_ms: null,
      },
      latency: {
        tick: {
          batches_total: 7,
          ticks_total: 14,
          last_ms: 2,
          max_ms: 9,
          latency_ms_sum: 21,
        },
        commit_last_ms: 3,
        commit_max_ms: 11,
        save_last_ms: 16,
        serialize_last_ms: 12,
        histograms: {
          tick_batch_total_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          tick_wait_save_lock_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          tick_wait_world_lock_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          tick_work_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          ticks_per_batch: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          tick_backlog_ticks: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          persist_save_lock_wait_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          persist_serialize_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          persist_store_save_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
          persist_total_ms: { count: 0, sum: 0, min: 0, max: 0, p50: 0, p95: 0, p99: 0 },
        },
      },
      scheduler: {
        total_actions: 120,
        starved: 4,
        late_skips: 1,
        fairness_violations: 0,
        fairness_ticks: 10,
        max_fairness_gap_ticks: 3,
        agent_index_rebuilds: 1,
        agent_slots_visited: 120,
        active_agents: 12,
        by_venue: { market: { successful: 50, failed: 1, skipped: 10, starved: 2 } },
        last_tick: 12,
        last_tick_total_actions: 6,
        last_tick_effective_actions_per_tick: 6,
        last_tick_fairness_overdue_agents: 0,
        last_tick_fairness_overdue_served: 0,
        last_tick_fairness_window_violations: 0,
        last_tick_starvation_late_skips: 0,
        last_tick_calendar_activity_multiplier_bps: 11_000,
        last_tick_calendar_season_index: 1,
        last_tick_calendar_burst_active: false,
      },
      deadlines: {
        ticks: 12,
        stage_runs: 156,
        late_skips: 0,
        missed_stage_ticks: 0,
        last_tick_index: 12,
        stage_last_tick: { market: 12 },
        last_tick_stages: ['calendar', 'market'],
        last_tick_deadline_ms: 250,
        tick_deadline_ms: 250,
        catchup_deadline_ms: 5_000,
        max_catchup_ticks_per_batch: 64,
        fairness_window_ticks: 20,
      },
    },
    alerts: {
      thresholds: {
        conservation_residual_cents: 0,
        gini_bps_warn: 6_500,
        snapshot_stored_bytes_warn: 33_554_432,
        scheduler_starvation_bps_warn: 1_000,
        scheduler_min_actions: 100,
        avg_spread_bps_warn: 1_500,
        deadline_skips_warn: 1,
        save_failure_total_warn: 1,
      },
      items: [],
    },
    ...overrides,
  }
}

function Harness() {
  const metricsQuery = useOperatorEconomyMetrics('op-key')
  return <EconomyDashboard operatorKey="op-key" metricsQuery={metricsQuery} />
}

function renderDashboard() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <Harness />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('EconomyDashboard', () => {
  beforeEach(() => {
    vi.mocked(operatorApi.economyMetrics).mockReset()
    vi.mocked(operatorApi.pauseEconomy).mockReset()
    vi.mocked(operatorApi.stepEconomy).mockReset()
    vi.mocked(operatorApi.populationControl).mockReset()
    vi.mocked(operatorApi.economyMetrics).mockResolvedValue(fixture())
  })

  afterEach(() => {
    vi.clearAllMocks()
  })

  it('renders formatted metrics, charts, tables and empty alerts without raw cents or ids', async () => {
    renderDashboard()
    await screen.findByText('Economy controls')
    expect(screen.getByText('Conserved')).toBeInTheDocument()
    expect(screen.getByText('$1,318,200.00')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: /agents 14/i })).toBeInTheDocument()
    expect(
      screen.getByRole('list', { name: 'Venue volume mix bar chart' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('table', { name: 'Wealth percentiles' })).toBeInTheDocument()
    expect(screen.getByRole('table', { name: 'Agent population by status' })).toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent(/No active economy alerts/i)
    expect(screen.getByText('Market quality & supply')).toBeInTheDocument()
    expect(screen.getByText('Runtime & scheduler')).toBeInTheDocument()
    expect(screen.queryByText('131820000')).not.toBeInTheDocument()
    expect(screen.queryByText('p_0001')).not.toBeInTheDocument()
  })

  it('shows alerts with severity and observed/threshold values', async () => {
    vi.mocked(operatorApi.economyMetrics).mockResolvedValue(
      fixture({
        alerts: {
          thresholds: fixture().alerts.thresholds,
          items: [
            {
              code: 'conservation_residual',
              severity: 'critical',
              metric: 'conservation_residual_cents',
              observed: -7,
              threshold: 0,
              message: 'Total wallet cash differs from tracked external net inflow.',
            },
          ],
        },
      }),
    )
    renderDashboard()
    await screen.findByText('Conservation residual')
    expect(
      screen.getByText('Total wallet cash differs from tracked external net inflow.'),
    ).toBeInTheDocument()
    expect(screen.getByText('critical')).toBeInTheDocument()
    expect(screen.getByText(/Observed -\$0\.07 · threshold \$0\.00/)).toBeInTheDocument()
  })

  it('shows an error state and retries the metrics query', async () => {
    const user = userEvent.setup()
    vi.mocked(operatorApi.economyMetrics).mockRejectedValueOnce(new Error('metrics offline'))
    renderDashboard()
    expect(await screen.findByText('Economy metrics unavailable')).toBeInTheDocument()
    expect(screen.getByText('metrics offline')).toBeInTheDocument()
    vi.mocked(operatorApi.economyMetrics).mockResolvedValue(fixture())
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText('Economy controls')).toBeInTheDocument()
    expect(operatorApi.economyMetrics).toHaveBeenCalledTimes(2)
  })

  it('confirms pause and resumes with the explicit confirm values', async () => {
    const user = userEvent.setup()
    const pausedResponse: OperatorEconomyPauseResponse = {
      revision: 6,
      world_time_ms: 1_766_210_000_000,
      paused: true,
      changed: true,
    }
    vi.mocked(operatorApi.pauseEconomy).mockResolvedValue(pausedResponse)
    renderDashboard()
    await screen.findByText('Economy controls')
    await user.click(screen.getByRole('button', { name: 'Pause world' }))
    const dialog = screen.getByRole('dialog', { name: 'Pause world time?' })
    expect(dialog).toHaveTextContent(/Reads remain safe/i)
    await user.click(within(dialog).getByRole('button', { name: 'Pause world' }))
    await waitFor(() => {
      expect(operatorApi.pauseEconomy).toHaveBeenCalledWith('op-key', {
        paused: true,
        confirm: 'PAUSE',
      })
    })
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Pause world time?' }),
      ).not.toBeInTheDocument()
    })
  })

  it('validates bounded ticks and submits a paused step and resume controls', async () => {
    const user = userEvent.setup()
    vi.mocked(operatorApi.economyMetrics).mockResolvedValue(
      fixture({
        controls: { ...fixture().controls, paused: true },
      }),
    )
    const stepResponse: OperatorEconomyStepResponse = {
      revision: 7,
      world_time_ms: 1_766_210_600_000,
      ticks: 5,
      ticks_processed: 5,
      paused: true,
    }
    vi.mocked(operatorApi.stepEconomy).mockResolvedValue(stepResponse)
    vi.mocked(operatorApi.pauseEconomy).mockResolvedValue({
      revision: 8,
      world_time_ms: 1_766_210_600_000,
      paused: false,
      changed: true,
    })
    renderDashboard()
    await screen.findByText('Economy controls')
    expect(screen.getByRole('button', { name: 'Resume world' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Step ticks' }))
    const stepDialog = screen.getByRole('dialog', { name: 'Step 1 ticks?' })
    const input = within(stepDialog).getByLabelText('Ticks to step')
    await user.clear(input)
    await user.type(input, '0')
    expect(within(stepDialog).getByRole('button', { name: 'Step ticks' })).toBeDisabled()
    expect(within(stepDialog).getByText(/between 1 and 240/i)).toBeInTheDocument()
    await user.clear(input)
    await user.type(input, '241')
    expect(within(stepDialog).getByRole('button', { name: 'Step ticks' })).toBeDisabled()
    await user.clear(input)
    await user.type(input, '5')
    expect(within(stepDialog).getByRole('button', { name: 'Step ticks' })).toBeEnabled()
    await user.click(within(stepDialog).getByRole('button', { name: 'Step ticks' }))
    await waitFor(() => {
      expect(operatorApi.stepEconomy).toHaveBeenCalledWith('op-key', {
        ticks: 5,
        confirm: 'STEP',
      })
    })

    // Resume requires its own confirmation dialog.
    await user.click(screen.getByRole('button', { name: 'Resume world' }))
    const resumeDialog = screen.getByRole('dialog', { name: 'Resume world time?' })
    await user.click(within(resumeDialog).getByRole('button', { name: 'Resume world' }))
    await waitFor(() => {
      expect(operatorApi.pauseEconomy).toHaveBeenCalledWith('op-key', {
        paused: false,
        confirm: 'RESUME',
      })
    })
  })

  it('requires a typed population confirmation and forwards stress mode', async () => {
    const user = userEvent.setup()
    const response: OperatorEconomyPopulationResponse = {
      revision: 9,
      world_time_ms: 1_766_210_000_000,
      mode: 'seed',
      stress: true,
      active_agents_before: 0,
      active_agents_after: 16,
      active_delta: 16,
      by_archetype: { market_maker: 2 },
      warning:
        'Seed initializes configured T28a population bands only once; use guarded reset to wipe.',
    }
    vi.mocked(operatorApi.populationControl).mockResolvedValue(response)
    renderDashboard()
    await screen.findByText('Economy controls')
    await user.click(screen.getByRole('button', { name: 'Population control' }))
    const dialog = screen.getByRole('dialog', { name: 'Apply population control?' })
    expect(dialog).toHaveTextContent(/never wiped here/i)
    const confirm = within(dialog).getByRole('button', {
      name: 'Apply population control',
    })
    expect(confirm).toBeDisabled()
    const input = within(dialog).getByLabelText(/Type SEED to confirm/i)
    await user.type(input, 'SEED')
    await waitFor(() => {
      expect(
        within(dialog).getByRole('button', { name: 'Apply population control' }),
      ).toBeEnabled()
    })
    await user.click(within(dialog).getByRole('checkbox'))
    await user.click(
      within(dialog).getByRole('button', { name: 'Apply population control' }),
    )
    await waitFor(() => {
      expect(operatorApi.populationControl).toHaveBeenCalledWith('op-key', {
        mode: 'seed',
        stress: true,
        confirm: 'SEED',
      })
    })
    await waitFor(() => {
      expect(screen.getByText(/use guarded reset to wipe/i)).toBeInTheDocument()
    })
  })
})
