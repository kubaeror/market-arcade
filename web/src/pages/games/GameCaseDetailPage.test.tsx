import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { GamesPreferences } from '../../api/games'
import type { MarketItemSummary, MeResponse } from '../../api/types'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeCaseDetail,
  makeMe,
  makeOpenResult,
  makeOutcome,
  makePreferences,
  makeSellPreview,
} from '../../test/gamesFixtures'
import { GameCaseDetailPage } from './GameCaseDetailPage'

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

function marketSummary(sku: string, name: string, image: string): MarketItemSummary {
  return {
    sku,
    base_id: `base-${sku}`,
    name,
    base_name: name,
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_legendary_weapon',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    kind: 'unique_skin_variant',
    stackable: false,
    image,
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'none',
    provenance_eligible: false,
    min_float_micro: null,
    max_float_micro: null,
    seed_price_cents: 2_000,
    reference_price_cents: 2_000,
    fvm_cents: 2_000,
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
  }
}

type OpenHandler = (
  init: RequestInit,
) => Promise<Response> | Response

function renderDetail(options: {
  me?: Partial<MeResponse>
  preferences?: Partial<GamesPreferences>
  openHandlers?: OpenHandler[]
  lookup?: Record<string, { name: string; image: string }>
} = {}) {
  const me = makeMe(options.me)
  const preferences = makePreferences(options.preferences)
  const preferencePatches: Array<{ key: string | null; body: Record<string, unknown> }> = []
  const detail = makeCaseDetail()
  const openHandlers = [...(options.openHandlers ?? [])]
  const openCalls: Array<{ key: string | null; body: unknown }> = []
  const lookup = options.lookup ?? {
    'skin-ak47-redline_ft_normal': { name: 'AK-47 | Redline', image: 'redline.png' },
  }
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    if (url.pathname === '/api/games/cases/gcase_0001/open') {
      const headers = (init?.headers ?? {}) as Record<string, string>
      openCalls.push({
        key: headers['X-Idempotency-Key'] ?? null,
        body: init?.body ? JSON.parse(String(init.body)) : null,
      })
      const handler = openHandlers.shift()
      if (handler) {
        return handler(init ?? {})
      }
      return jsonResponse(envelope(makeOpenResult()))
    }
    if (url.pathname === '/api/games/cases/gcase_0001') {
      return jsonResponse(envelope(detail))
    }
    if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
      const headers = (init.headers ?? {}) as Record<string, string>
      const body = JSON.parse(String(init.body)) as Record<string, unknown>
      preferencePatches.push({ key: headers['X-Idempotency-Key'] ?? null, body })
      Object.assign(preferences, body)
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
      return jsonResponse(envelope(makeSellPreview({ lines: [], selected_count: 0, total_proceeds_cents: 0, can_execute: false })))
    }
    if (url.pathname === '/api/me') {
      return jsonResponse(me)
    }
    if (url.pathname === '/api/catalog/lookup') {
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      const items = skus
        .filter((sku) => lookup[sku])
        .map((sku) => marketSummary(sku, lookup[sku].name, lookup[sku].image))
      return jsonResponse({
        items,
        missing: skus.filter((sku) => !lookup[sku]),
        revision: 3,
        world_time_ms: 1_766_210_000_000,
      })
    }
    return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
    <MemoryRouter initialEntries={['/games/cases/gcase_0001']}>
      <QueryClientProvider client={client}>
        <Routes>
          <Route path="/games/cases/:caseId" element={<GameCaseDetailPage />} />
        </Routes>
      </QueryClientProvider>
    </MemoryRouter>,
  )
  return { view, fetchMock, openCalls, preferences, preferencePatches }
}

describe('GameCaseDetailPage', () => {
  it('applies the scoped games-theme visual layer to the page root', async () => {
    setReducedMotion(true)
    const { view } = renderDetail()
    await screen.findByTestId('game-odds-total')
    expect(view.container.querySelector('.games-theme')).not.toBeNull()
    expect(screen.getByTestId('game-case-detail-card')).toHaveClass(
      'games-card',
      'games-card-accent',
      'games-panel-glow',
    )
    expect(screen.getByTestId('game-case-open-panel')).toHaveClass('games-panel')
  })

  it('renders a presentation-only opening reel of actual outcomes hidden from a11y and settles via CSS', async () => {
    setReducedMotion(false)
    const outcomes = [
      makeOutcome(),
      makeOutcome({
        item_id: 'inst_2',
        sku: 'skin-mystery_fn_normal',
        estimated_value_cents: 9_999,
        roll_bps: 9_900,
        float_micro: null,
        pattern_tier: null,
        pattern_seed: null,
      }),
    ]
    renderDetail({
      openHandlers: [() => jsonResponse(envelope(makeOpenResult({ qty: 2, outcomes })))],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))

    const reel = await screen.findByTestId('game-opening-reel')
    expect(reel).toHaveAttribute('aria-hidden', 'true')
    expect(reel).toHaveAttribute('data-animated', 'true')
    expect(screen.getByTestId('game-opening-reel-track')).toHaveClass('games-reel-track-settle')
    const initialCards = screen.getAllByTestId('game-opening-reel-card')
    expect(initialCards).toHaveLength(1)
    expect(initialCards[0]).toHaveAttribute('aria-hidden', 'true')
    expect(initialCards[0]).toHaveAttribute('data-sku', outcomes[0].sku)
    expect(initialCards[0]).toHaveClass('games-reel-card-settle')
    expect(within(reel).queryByTestId('game-outcome')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(1)

    await user.click(await screen.findByRole('button', { name: /Skip reveal/i }))
    await waitFor(() => expect(screen.getAllByTestId('game-outcome')).toHaveLength(2))
    expect(screen.getByTestId('game-opening-reel')).toHaveAttribute('data-animated', 'false')
    expect(screen.getByTestId('game-opening-reel-track')).not.toHaveClass(
      'games-reel-track-settle',
    )
    const finalCards = screen.getAllByTestId('game-opening-reel-card')
    expect(finalCards.map((node) => node.getAttribute('data-sku'))).toEqual(
      outcomes.map((outcome) => outcome.sku),
    )
    for (const card of finalCards) {
      expect(card).toHaveAttribute('aria-hidden', 'true')
      expect(card).not.toHaveClass('games-reel-card-settle')
    }
  })

  it('renders the opening reel final state immediately without animation under reduced motion alone', async () => {
    setReducedMotion(true)
    const outcomes = [
      makeOutcome(),
      makeOutcome({
        item_id: 'inst_2',
        sku: 'skin-mystery_fn_normal',
        estimated_value_cents: 9_999,
        roll_bps: 9_900,
      }),
    ]
    renderDetail({
      preferences: { instant_resolve: false },
      openHandlers: [() => jsonResponse(envelope(makeOpenResult({ qty: 2, outcomes })))],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await waitFor(() => expect(screen.getAllByTestId('game-outcome')).toHaveLength(2))

    const reel = screen.getByTestId('game-opening-reel')
    expect(reel).toHaveAttribute('data-animated', 'false')
    expect(reel).toHaveAttribute('data-revealed-count', '2')
    expect(screen.getByTestId('game-opening-reel-track')).not.toHaveClass(
      'games-reel-track-settle',
    )
    const cards = screen.getAllByTestId('game-opening-reel-card')
    expect(cards).toHaveLength(2)
    for (const card of cards) {
      expect(card).not.toHaveClass('games-reel-card-settle')
    }
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('renders the opening reel final state immediately without animation under instant_resolve alone', async () => {
    setReducedMotion(false)
    const outcomes = [
      makeOutcome(),
      makeOutcome({
        item_id: 'inst_2',
        sku: 'skin-mystery_fn_normal',
        estimated_value_cents: 9_999,
        roll_bps: 9_900,
      }),
    ]
    renderDetail({
      preferences: { instant_resolve: true },
      openHandlers: [() => jsonResponse(envelope(makeOpenResult({ qty: 2, outcomes })))],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await waitFor(() => expect(screen.getAllByTestId('game-outcome')).toHaveLength(2))

    const reel = screen.getByTestId('game-opening-reel')
    expect(reel).toHaveAttribute('data-animated', 'false')
    expect(reel).toHaveAttribute('data-revealed-count', '2')
    expect(screen.getByTestId('game-opening-reel-track')).not.toHaveClass(
      'games-reel-track-settle',
    )
    const cards = screen.getAllByTestId('game-opening-reel-card')
    expect(cards).toHaveLength(2)
    for (const card of cards) {
      expect(card).not.toHaveClass('games-reel-card-settle')
    }
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('renders drop table sum, reference/live EV labels, presets and funds gating', async () => {
    setReducedMotion(false)
    renderDetail()
    expect(await screen.findByTestId('game-odds-total')).toHaveTextContent('100.00%')
    expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(screen.getByText('Reference EV')).toBeInTheDocument()
    expect(screen.getByText('Live EV')).toBeInTheDocument()
    expect(screen.getByText('Reference RTP')).toBeInTheDocument()
    expect(screen.getByText('Live RTP')).toBeInTheDocument()
    expect(screen.getByTestId('game-case-detail-card')).toHaveTextContent('Standard Alpha Case')
    for (const preset of ['1', '5', '10', '25', '50', '100']) {
      expect(screen.getByRole('button', { name: preset })).toBeInTheDocument()
    }
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$25.00')

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: '50' }))
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$1,250.00')
    expect(screen.getByRole('button', { name: /Open case/i })).toBeDisabled()
    expect(screen.getByText(/Insufficient Vault balance/i)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: '5' }))
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$125.00')
    expect(screen.getByRole('button', { name: /Open case/i })).toBeEnabled()

    const input = screen.getByRole('textbox', { name: /Open quantity/i })
    await user.clear(input)
    await user.type(input, '999{Enter}')
    expect(input).toHaveValue('100')
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$2,500.00')
  })

  it('opens with idempotency key, retries network errors with same key and uses fresh keys after success/repeat', async () => {
    setReducedMotion(false)
    const outcomes = [
      makeOutcome(),
      makeOutcome({
        item_id: 'inst_2',
        sku: 'skin-mystery_fn_normal',
        estimated_value_cents: 9_999,
        roll_bps: 9_900,
        float_micro: null,
        pattern_tier: null,
        pattern_seed: null,
      }),
    ]
    const made = renderDetail({
      openHandlers: [
        () => Promise.reject(new TypeError('Failed to fetch')),
        () => jsonResponse(envelope(makeOpenResult({ qty: 2, outcomes }))),
        () => jsonResponse(envelope(makeOpenResult({ record_id: 'game_000002', serial: 2, outcomes }))),
        () => jsonResponse(envelope(makeOpenResult({ record_id: 'game_000003', serial: 3, outcomes }))),
      ],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    expect(await screen.findByRole('button', { name: /Retry/i })).toBeInTheDocument()
    expect(made.openCalls).toHaveLength(1)
    expect(made.openCalls[0].key).toBeTruthy()

    await user.click(screen.getByRole('button', { name: /Retry/i }))
    await waitFor(() => expect(made.openCalls).toHaveLength(2))
    expect(made.openCalls[1].key).toBe(made.openCalls[0].key)
    expect(await screen.findByRole('button', { name: /Skip reveal/i })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Skip reveal/i }))

    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    })
    const outcomeCards = screen.getAllByTestId('game-outcome')
    expect(outcomeCards[0]).toHaveTextContent('AK-47 | Redline')
    expect(outcomeCards[1]).toHaveTextContent('Mystery (Factory New)')
    expect(outcomeCards[1]).toHaveAttribute('data-sku', 'skin-mystery_fn_normal')

    await user.click(screen.getByRole('button', { name: /Repeat last/i }))
    await waitFor(() => expect(made.openCalls).toHaveLength(3))
    expect(made.openCalls[2].key).not.toBe(made.openCalls[0].key)
    await screen.findByRole('button', { name: /Skip reveal/i })
    await user.click(screen.getByRole('button', { name: /Skip reveal/i }))

    await user.click(screen.getByRole('button', { name: /Open again/i }))
    await waitFor(() => expect(made.openCalls).toHaveLength(4))
    expect(made.openCalls[3].key).not.toBe(made.openCalls[2].key)
    expect(made.openCalls[3].key).not.toBe(made.openCalls[0].key)
  })

  it('uses a fresh key after a validation error and preserves selections when corrected', async () => {
    setReducedMotion(true)
    const made = renderDetail({
      openHandlers: [
        () => errorResponse('insufficient_funds', 'Not enough Vault Balance', 400),
        () => jsonResponse(envelope(makeOpenResult({ qty: 5, outcomes: [makeOutcome()] }))),
      ],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    expect(await screen.findByText(/Not enough Vault Balance/)).toBeInTheDocument()
    expect(screen.getByRole('textbox', { name: /Open quantity/i })).toHaveValue('1')
    expect(made.openCalls).toHaveLength(1)

    await user.click(screen.getByRole('button', { name: '5' }))
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await waitFor(() => expect(made.openCalls).toHaveLength(2))
    expect(made.openCalls[1].key).not.toBe(made.openCalls[0].key)
    expect(made.openCalls[1].body).toEqual({ qty: 5 })
    await waitFor(() => {
      expect(screen.getByTestId('game-outcome')).toBeInTheDocument()
    })
  })

  it('honors reduced motion and instant resolve preferences without skip controls', async () => {
    setReducedMotion(true)
    renderDetail()
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await waitFor(() => {
      expect(screen.getByTestId('game-outcome')).toBeInTheDocument()
    })
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('disables open on unavailable cases with the server reason', async () => {
    const detail = makeCaseDetail({
      card: {
        ...makeCaseDetail().card,
        available: false,
        unavailable_reason: 'event',
        event_tag: 'boom:sticker_boom',
      },
    })
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const path = new URL(String(input), 'http://localhost').pathname
        if (path === '/api/games/cases/gcase_0001') {
          return jsonResponse(envelope(detail))
        }
        if (path === '/api/games/preferences') {
          return jsonResponse(envelope(makePreferences({ instant_resolve: true })))
        }
        if (path === '/api/me') {
          return jsonResponse(makeMe())
        }
        return errorResponse('not_found', 'unmocked', 404)
      }),
    )
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <MemoryRouter initialEntries={['/games/cases/gcase_0001']}>
        <QueryClientProvider client={client}>
          <Routes>
            <Route path="/games/cases/:caseId" element={<GameCaseDetailPage />} />
          </Routes>
        </QueryClientProvider>
      </MemoryRouter>,
    )
    expect(await screen.findByText('Locked · Event inactive')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Open case/i })).toBeDisabled()
  })

  it('reveals bulk outcomes in chunks and skip reveals the remaining tuples', async () => {
    setReducedMotion(false)
    const outcomes = [
      ...Array.from({ length: 4 }, (_, index) =>
        makeOutcome({
          item_id: `inst_${index + 1}`,
          sku: index === 0 ? 'skin-ak47-redline_ft_normal' : `skin-mystery-${index}_fn_normal`,
          roll_bps: 100 + index,
        }),
      ),
    ]
    renderDetail({
      openHandlers: [
        () => jsonResponse(envelope(makeOpenResult({ qty: 4, outcomes }))),
      ],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    const skip = await screen.findByRole('button', { name: /Skip reveal/i })
    expect(screen.getAllByTestId('game-outcome').length).toBeLessThan(4)
    await user.click(skip)
    await waitFor(() => {
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(4)
    })
  })

  it('uses instant_resolve preference to render results immediately', async () => {
    setReducedMotion(false)
    renderDetail({ preferences: { instant_resolve: true } })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await waitFor(() => {
      expect(screen.getByTestId('game-outcome')).toBeInTheDocument()
    })
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('toggles favorite status on the detail card with fresh idempotency keys', async () => {
    setReducedMotion(true)
    const made = renderDetail({ preferences: { favorite_case_ids: [] } })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    const addButton = await screen.findByRole('button', {
      name: /Add Standard Alpha Case to favorites/i,
    })
    await user.click(addButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(1))
    expect(made.preferencePatches[0].key).toBeTruthy()
    expect(made.preferencePatches[0].body).toEqual({ favorite_case_ids: ['gcase_0001'] })
    const removeButton = await screen.findByRole('button', {
      name: /Remove Standard Alpha Case from favorites/i,
    })
    await user.click(removeButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(2))
    expect(made.preferencePatches[1].key).not.toBe(made.preferencePatches[0].key)
    expect(made.preferencePatches[1].body).toEqual({ favorite_case_ids: [] })
  })

  it('wires result actions with preferences threshold and renders the preferences panel', async () => {
    setReducedMotion(true)
    const made = renderDetail({
      preferences: { auto_sell_threshold_cents: 5_000, instant_resolve: true },
      openHandlers: [
        () => jsonResponse(envelope(makeOpenResult({ qty: 1, outcomes: [makeOutcome()] }))),
      ],
    })
    await screen.findByTestId('game-odds-total')
    expect(
      await screen.findByRole('heading', { name: 'Game preferences' }),
    ).toBeInTheDocument()
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    await screen.findByTestId('game-open-result')
    expect(screen.getByRole('button', { name: 'Keep' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Sell to VAULT' })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    const threshold = await screen.findByRole('textbox', { name: 'Threshold ($)' })
    expect(threshold).toHaveValue('50.00')
    await waitFor(() => {
      const previewCall = made.fetchMock.mock.calls.find(([input]) =>
        String(input).includes('/api/games/result-actions/sell-to-vault/preview'),
      )
      expect(previewCall).toBeDefined()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body))
      expect(body).toMatchObject({ threshold_cents: 5_000 })
    })
    await user.click(screen.getByRole('button', { name: 'Cancel' }))
    const executeCalls = made.fetchMock.mock.calls.filter(([input]) => {
      const path = new URL(String(input), 'http://localhost').pathname
      return path === '/api/games/result-actions/sell-to-vault'
    })
    expect(executeCalls).toHaveLength(0)
  })

  it('shows grouped outcomes and the server opt-in auto-sell summary after open', async () => {
    setReducedMotion(true)
    const outcomes = [
      makeOutcome({
        item_id: 'inst_g1',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_000,
      }),
      makeOutcome({
        item_id: 'inst_g2',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_000,
      }),
      makeOutcome({
        item_id: 'inst_g3',
        sku: 'skin-mystery_fn_normal',
        display_name: 'Mystery (Factory New)',
        estimated_value_cents: 9_000,
      }),
    ]
    const made = renderDetail({
      preferences: { auto_sell_threshold_cents: 5_000, instant_resolve: true },
      openHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeOpenResult({
                qty: 3,
                outcomes,
                auto_sell: {
                  threshold_cents: 5_000,
                  sold_groups: [
                    {
                      sku: 'skin-ak47-redline_ft_normal',
                      display_name: 'AK-47 | Redline (Field-Tested)',
                      qty: 2,
                      proceeds_cents: 3_000,
                    },
                  ],
                  skipped_groups: [
                    {
                      sku: 'skin-mystery_fn_normal',
                      display_name: 'Mystery (Factory New)',
                      qty: 1,
                      reason: 'threshold_not_met',
                    },
                  ],
                  total_proceeds_cents: 3_000,
                  wallet_vault_after_cents: 103_000,
                },
              }),
            ),
          ),
      ],
    })
    await screen.findByTestId('game-odds-total')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    const summary = await screen.findByTestId('game-auto-sell-summary')
    expect(summary).toHaveTextContent(/Auto-sell/i)
    expect(summary).toHaveTextContent(/opt-in/i)
    expect(summary).toHaveTextContent('AK-47 | Redline (Field-Tested) ×2')
    expect(summary).toHaveTextContent('$30.00')
    expect(summary).toHaveTextContent('Mystery (Factory New) ×1')
    expect(summary).toHaveTextContent('threshold_not_met')
    expect(summary).toHaveTextContent('$1,030.00')
    expect(screen.getAllByTestId('game-outcome-group')).toHaveLength(1)
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(1)
    const actions = screen.getByTestId('game-result-actions')
    expect(within(actions).getByTestId('game-result-auto-sold-state')).toHaveTextContent(
      /2 outcomes already auto-sold/i,
    )
    await user.click(within(actions).getByRole('button', { name: 'Sell to VAULT' }))
    await waitFor(() => {
      const previewCall = made.fetchMock.mock.calls.find(([input]) =>
        String(input).includes('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeDefined()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body))
      expect(body).toEqual({ items: [{ instance_id: 'inst_g3', qty: 1 }] })
    })
    expect(within(actions).queryByText(/inst_g1|inst_g2/)).not.toBeInTheDocument()
  })
})
