import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  envelope,
  errorResponse,
  jsonResponse,
  makeBattleRecord,
  makeCard,
  makeCaseOpenRecord,
  makeCasesOverview,
  makeUpgradeRecord,
} from '../../test/gamesFixtures'
import { GameReplayPanel } from './GameReplayPanel'

const originalMatchMedia = window.matchMedia

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: originalMatchMedia,
  })
})

function setReducedMotion(matches: boolean) {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: vi.fn((query: string) => ({
      matches: query.includes('reduce') ? matches : false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  })
}

function renderPanel(
  record: Parameters<typeof GameReplayPanel>[0]['record'],
  options: { overviewError?: boolean } = {},
) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    if (url.pathname === '/api/games/overview' && (init?.method ?? 'GET') === 'GET') {
      if (options.overviewError) {
        return errorResponse('games_unavailable', 'overview unavailable', 503)
      }
      return jsonResponse(
        envelope({
          ...makeCasesOverview(),
          cases: [makeCard({ id: 'gcase_0001', name: 'Standard Alpha Case' })],
          case_count: 1,
          case_of_day: 'gcase_0001',
        }),
      )
    }
    if (url.pathname === '/api/catalog/lookup' && (init?.method ?? 'GET') === 'GET') {
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      const known: Record<string, { name: string; image: string }> = {
        'skin-ak47-redline_ft_normal': { name: 'AK-47 | Redline', image: 'redline.png' },
        'skin-target': { name: 'AK-47 | Target', image: 'target.png' },
        'skin-input': { name: 'AK-47 | Input', image: 'input.png' },
      }
      return jsonResponse({
        items: skus.filter((sku) => known[sku]).map((sku) => ({
          sku,
          base_id: `base-${sku}`,
          name: known[sku].name,
          base_name: known[sku].name,
          category: 'rifles',
          category_name: 'Rifles',
          rarity: 'rarity_rare',
          rarity_name: 'Rare',
          rarity_color: '#4b69ff',
          collection: null,
          collection_name: null,
          wear: null,
          wear_name: null,
          edition: null,
          kind: 'unique_skin_variant',
          stackable: false,
          image: known[sku].image,
          liquidity_tier: 'high',
          tags: [],
          provenance_class: 'none',
          provenance_eligible: false,
          min_float_micro: null,
          max_float_micro: null,
          seed_price_cents: 1_000,
          reference_price_cents: 1_000,
          fvm_cents: 1_000,
          confidence_bps: 9_000,
          last_price_cents: null,
          best_bid_cents: null,
          best_ask_cents: null,
          mid_cents: null,
          spread_bps: null,
          change_24h_bps: null,
          change_7d_bps: null,
          volume_24h_qty: 0,
          volume_24h_gross_cents: 0,
          sparkline: [],
          discount_vs_reference_bps: null,
          demand: { score_bps: 10_000, label: 'steady' },
        })),
        missing: skus.filter((sku) => !known[sku]),
        revision: 3,
        world_time_ms: 1_766_210_000_000,
      })
    }
    return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <GameReplayPanel record={record} />
    </QueryClientProvider>,
  )
}

describe('GameReplayPanel', () => {
  it('renders stored case-open tuples via lookup/fallback and replays without mutation calls', async () => {
    setReducedMotion(false)
    const record = makeCaseOpenRecord()
    renderPanel(record)
    expect(screen.getByTestId('game-replay-panel')).toHaveAttribute('data-record-id', 'game_000007')
    expect(screen.getByTestId('game-replay-panel')).toHaveAttribute('data-kind', 'case_open')
    expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('game_000007')
    expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('serial 7')
    expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('gcase_0001')
    await waitFor(() => {
      expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('Standard Alpha Case')
    })
    expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('$26.00')
    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    })
    expect(screen.getAllByTestId('game-outcome')[0]).toHaveTextContent('AK-47 | Redline')
    expect(screen.getAllByTestId('game-outcome')[0]).toHaveAttribute('data-roll-bps', '4200')
    expect(screen.getAllByTestId('game-outcome')[1]).toHaveTextContent('Sticker | Mystery')

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /^Replay$/i }))
    expect(screen.queryAllByTestId('game-outcome').length).toBeLessThan(2)
    await user.click(screen.getByRole('button', { name: /Skip reveal/i }))
    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    })
    const nonGet = (globalThis.fetch as ReturnType<typeof vi.fn>).mock.calls.filter(
      ([, init]) => ((init as RequestInit | undefined)?.method ?? 'GET') !== 'GET',
    )
    expect(nonGet).toHaveLength(0)
  })

  it('renders stored upgrade steps, chance/roll/won audit fields and delivered outcome', async () => {
    setReducedMotion(true)
    renderPanel(makeUpgradeRecord())
    expect(screen.getByTestId('game-replay-panel')).toHaveAttribute('data-kind', 'upgrade')
    expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('serial 8')
    const step = screen.getByTestId('game-replay-step')
    expect(step).toHaveTextContent('Step 1')
    expect(step).toHaveTextContent('3958 bps')
    expect(step).toHaveTextContent('roll 1200 bps')
    expect(step).toHaveTextContent('Won')
    await waitFor(() => {
      expect(step).toHaveTextContent('AK-47 | Target')
      expect(screen.getByTestId('game-outcome')).toHaveTextContent('AK-47 | Target')
      expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('AK-47 | Input')
    })
    expect(screen.getByTestId('game-outcome')).toHaveTextContent('$50.00')
  })

  it('renders stored battle seats, mode, winner and compact outcomes', async () => {
    setReducedMotion(true)
    renderPanel(makeBattleRecord())
    const panel = screen.getByTestId('game-replay-panel')
    expect(panel).toHaveAttribute('data-kind', 'battle')
    expect(panel).toHaveTextContent('Underdog')
    expect(panel).toHaveTextContent('Seat 0')
    expect(panel).toHaveTextContent('Alice')
    expect(panel).toHaveTextContent('Bot One')
    expect(panel).toHaveTextContent('-$5.00')
    await waitFor(() => {
      expect(panel).toHaveTextContent('Cases: Standard Alpha Case')
    })
    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
      expect(screen.getAllByTestId('game-outcome')[0]).toHaveTextContent('AK-47 | Redline')
      expect(screen.getAllByTestId('game-outcome')[1]).toHaveTextContent('AK-47 | Target')
    })
  })

  it('replays immediately under prefers-reduced-motion without skip controls', async () => {
    setReducedMotion(true)
    renderPanel(makeCaseOpenRecord())
    const user = userEvent.setup()
    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    })
    await user.click(screen.getByRole('button', { name: /^Replay$/i }))
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
  })

  it('falls back to raw case ids when the games overview catalog is unavailable', async () => {
    setReducedMotion(true)
    renderPanel(makeCaseOpenRecord(), { overviewError: true })
    await waitFor(() => {
      expect(screen.getByTestId('game-replay-panel')).toHaveTextContent('2 × gcase_0001')
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    })
    expect(screen.getByTestId('game-replay-panel')).not.toHaveTextContent('Standard Alpha Case')
  })
})
