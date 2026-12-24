import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  envelope,
  errorResponse,
  jsonResponse,
  makePreferences,
  makeUpgraderTarget,
  makeUpgraderTargetPage,
} from '../../test/gamesFixtures'
import { UpgraderTargetPicker } from './UpgraderTargetPicker'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderPicker(options: { stakeValueCents?: number | null; favorites?: string[] } = {}) {
  let preferences = makePreferences({
    favorite_target_skus: options.favorites ?? [],
  })
  const targetCalls: Array<Record<string, unknown>> = []
  const preferencePatches: Array<{ key: string | null; body: Record<string, unknown> }> = []
  const onSelectTarget = vi.fn()
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    const method = init?.method ?? 'GET'
    const body = init?.body ? JSON.parse(String(init.body)) : null
    if (url.pathname === '/api/games/preferences' && method === 'GET') {
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/preferences' && method === 'PATCH') {
      preferencePatches.push({
        key: ((init?.headers ?? {}) as Record<string, string>)['X-Idempotency-Key'] ?? null,
        body,
      })
      preferences = { ...preferences, ...body }
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/upgrader/targets' && method === 'POST') {
      targetCalls.push(body)
      const favoriteSkus = new Set(preferences.favorite_target_skus)
      const base = makeUpgraderTarget({
        sku: 'skin-target-a',
        name: 'Target Alpha',
        expected_value_cents: 20_000,
        advisory_chance_bps: 4_750,
        favorite: favoriteSkus.has('skin-target-a'),
      })
      const items = body?.favorites_only
        ? [base].filter((item) => item.favorite)
        : [base]
      return jsonResponse(
        envelope(
          makeUpgraderTargetPage({
            items,
            total: items.length,
            next_cursor: null,
          }),
        ),
      )
    }
    return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  render(
    <QueryClientProvider client={client}>
      <UpgraderTargetPicker
        stakeValueCents={options.stakeValueCents}
        onSelectTarget={onSelectTarget}
      />
    </QueryClientProvider>,
  )
  return { targetCalls, preferencePatches, onSelectTarget, fetchMock }
}

describe('UpgraderTargetPicker', () => {
  it('sends debounced search and filter params with advisory stake', async () => {
    const user = userEvent.setup()
    const made = renderPicker({ stakeValueCents: 10_000 })
    await screen.findByTestId('upgrader-target-row')

    await user.type(screen.getByRole('searchbox', { name: /Search targets/i }), 'dragon')
    await waitFor(() => {
      expect(made.targetCalls.some((body) => body.q === 'dragon')).toBe(true)
    })
    await user.selectOptions(screen.getByLabelText('Category'), 'rifles')
    await user.type(screen.getByLabelText('Min value ($)'), '50')
    await user.type(screen.getByLabelText('Max value ($)'), '500')
    await user.click(screen.getByRole('button', { name: '×5' }))

    await waitFor(() => {
      const last = made.targetCalls[made.targetCalls.length - 1]
      expect(last).toMatchObject({
        q: 'dragon',
        category: 'rifles',
        min_value_cents: 5_000,
        max_value_cents: 50_000,
        preset: 'x5',
        stake_value_cents: 10_000,
        limit: 20,
      })
    })
    const allowedKeys = new Set([
      'q',
      'category',
      'min_value_cents',
      'max_value_cents',
      'preset',
      'stake_value_cents',
      'favorites_only',
      'cursor',
      'limit',
    ])
    for (const call of made.targetCalls) {
      for (const key of Object.keys(call)) {
        expect(allowedKeys.has(key)).toBe(true)
      }
    }

    const row = await screen.findByTestId('upgrader-target-row')
    expect(row).toHaveTextContent('Target Alpha')
    expect(row).toHaveTextContent('$200.00')
    expect(within(row).getByTestId('upgrader-target-advisory-chance')).toHaveTextContent('47.50%')
    await user.click(within(row).getByRole('button', { name: /Use Target Alpha as target/i }))
    expect(made.onSelectTarget).toHaveBeenCalledWith(
      expect.objectContaining({ sku: 'skin-target-a', expected_value_cents: 20_000 }),
    )
  })

  it('disables presets without positive stake and toggles favorites through preferences', async () => {
    const user = userEvent.setup()
    const made = renderPicker({ stakeValueCents: null })
    await screen.findByTestId('upgrader-target-row')
    for (const label of ['×1.5', '×2', '×5', '×10', '50/50']) {
      expect(screen.getByRole('button', { name: label })).toBeDisabled()
    }

    const row = screen.getByTestId('upgrader-target-row')
    const addFavorite = within(row).getByRole('button', {
      name: /Add Target Alpha to favorites/i,
    })
    await waitFor(() => expect(addFavorite).toBeEnabled())
    await user.click(addFavorite)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(1))
    expect(made.preferencePatches[0].key).toBeTruthy()
    expect(made.preferencePatches[0].body).toEqual({
      favorite_target_skus: ['skin-target-a'],
    })
    await waitFor(() => {
      expect(screen.getByTestId('upgrader-pinned-favorites')).toHaveTextContent('Target Alpha')
    })
  })

  it('shows server error with retry and empty state when no targets match', async () => {
    const user = userEvent.setup()
    let calls = 0
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      if (url.pathname === '/api/games/preferences') {
        return jsonResponse(envelope(makePreferences()))
      }
      calls += 1
      if (calls === 1) {
        return errorResponse('games_unavailable', 'Games artifact unavailable', 503)
      }
      return jsonResponse(envelope(makeUpgraderTargetPage({ items: [], total: 0 })))
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <UpgraderTargetPicker stakeValueCents={1_000} onSelectTarget={vi.fn()} />
      </QueryClientProvider>,
    )
    expect(await screen.findByText(/Games artifact unavailable/i)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Retry/i }))
    expect(await screen.findByText(/No targets match these filters/i)).toBeInTheDocument()
  })
})
