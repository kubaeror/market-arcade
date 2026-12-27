import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { GamesPreferences } from '../../api/games'
import { queryKeys } from '../../api/queryKeys'
import { envelope, errorResponse, jsonResponse, makePreferences } from '../../test/gamesFixtures'
import { GamePreferencesPanel } from './GamePreferencesPanel'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderPanel(fetchImpl: (url: URL, init?: RequestInit) => Promise<Response> | Response) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    return fetchImpl(url, init)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return {
    fetchMock,
    client,
    ...render(
      <QueryClientProvider client={client}>
        <GamePreferencesPanel />
      </QueryClientProvider>,
    ),
  }
}

function patchCalls(fetchMock: ReturnType<typeof vi.fn>) {
  return fetchMock.mock.calls
    .filter(([input, init]) => {
      const path = new URL(String(input), 'http://localhost').pathname
      return path === '/api/games/preferences' && (init as RequestInit | undefined)?.method === 'PATCH'
    })
    .map(([, init]) => {
      const typed = init as RequestInit
      const headers = (typed.headers ?? {}) as Record<string, string>
      return {
        body: JSON.parse(String(typed.body)) as Record<string, unknown>,
        key: headers['X-Idempotency-Key'] ?? null,
      }
    })
}

describe('GamePreferencesPanel', () => {
  it('updates patch body, explicit null threshold and idempotency key', async () => {
    let stored: GamesPreferences = makePreferences({
      favorite_case_ids: ['gcase_0001'],
      favorite_target_skus: ['skin-x'],
      instant_resolve: false,
      default_battle_mode: 'highest',
      auto_sell_threshold_cents: 5_000,
    })
    const { fetchMock } = renderPanel((url, init) => {
      if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse(envelope(stored))
      }
      if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
        const body = JSON.parse(String(init.body)) as Record<string, unknown>
        stored = {
          ...stored,
          favorite_case_ids: Array.isArray(body.favorite_case_ids)
            ? (body.favorite_case_ids as string[])
            : stored.favorite_case_ids,
          favorite_target_skus: Array.isArray(body.favorite_target_skus)
            ? (body.favorite_target_skus as string[])
            : stored.favorite_target_skus,
          instant_resolve:
            typeof body.instant_resolve === 'boolean'
              ? body.instant_resolve
              : stored.instant_resolve,
          default_battle_mode:
            body.default_battle_mode === 'highest' || body.default_battle_mode === 'underdog'
              ? body.default_battle_mode
              : stored.default_battle_mode,
          auto_sell_threshold_cents:
            'auto_sell_threshold_cents' in body
              ? (body.auto_sell_threshold_cents as number | null)
              : stored.auto_sell_threshold_cents,
        }
        return jsonResponse(envelope(stored))
      }
      return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
    })
    await screen.findByLabelText('Favorite case IDs')
    const cases = screen.getByLabelText('Favorite case IDs')
    expect(cases).toHaveValue('gcase_0001')
    expect(screen.getByLabelText('Auto-sell threshold ($)')).toHaveValue('50.00')
    expect(screen.getByTestId('auto-sell-opt-in-copy')).toHaveTextContent(/opt-in/i)
    expect(screen.getByTestId('auto-sell-opt-in-copy')).toHaveTextContent(/turn off|empty/i)
    const user = userEvent.setup()
    await user.clear(cases)
    await user.type(cases, 'gcase_0001, gcase_0002')
    await user.click(screen.getByLabelText('Instant resolve'))
    await user.selectOptions(screen.getByLabelText('Default battle mode'), 'underdog')
    await user.clear(screen.getByLabelText('Auto-sell threshold ($)'))
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    await waitFor(() => expect(patchCalls(fetchMock)).toHaveLength(1))
    const call = patchCalls(fetchMock)[0]
    expect(call.key).toBeTruthy()
    expect(call.body).toEqual({
      favorite_case_ids: ['gcase_0001', 'gcase_0002'],
      instant_resolve: true,
      default_battle_mode: 'underdog',
      auto_sell_threshold_cents: null,
    })
    expect('auto_sell_threshold_cents' in call.body).toBe(true)
  })

  it('leaves auto_sell_threshold absent when loaded null is untouched', async () => {
    let stored = makePreferences({ auto_sell_threshold_cents: null })
    const { fetchMock } = renderPanel((url, init) => {
      if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse(envelope(stored))
      }
      if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
        const body = JSON.parse(String(init.body)) as Record<string, unknown>
        stored = {
          ...stored,
          instant_resolve: body.instant_resolve === true,
        }
        return jsonResponse(envelope(stored))
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    await screen.findByLabelText('Instant resolve')
    const user = userEvent.setup()
    await user.click(screen.getByLabelText('Instant resolve'))
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    await waitFor(() => expect(patchCalls(fetchMock)).toHaveLength(1))
    const body = patchCalls(fetchMock)[0].body
    expect(body).toEqual({ instant_resolve: true })
    expect(Object.prototype.hasOwnProperty.call(body, 'auto_sell_threshold_cents')).toBe(false)
  })

  it('enforces the 50 favorite cap client-side before any API call', async () => {
    const { fetchMock } = renderPanel((url) => {
      if (url.pathname === '/api/games/preferences') {
        return jsonResponse(envelope(makePreferences()))
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    await screen.findByLabelText('Favorite case IDs')
    const ids = Array.from({ length: 51 }, (_, index) => `gcase_${String(index + 1).padStart(4, '0')}`).join(', ')
    const user = userEvent.setup({ delay: null })
    const cases = screen.getByLabelText('Favorite case IDs')
    await user.click(cases)
    await user.paste(ids)
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    expect(await screen.findByText(/maximum 50 favorite cases/i)).toBeInTheDocument()
    expect(patchCalls(fetchMock)).toHaveLength(0)
    expect(screen.getByLabelText('Favorite target SKUs')).toBeInTheDocument()
  })

  it('reverts on 4xx errors and reuses the key only for ambiguous network retry', async () => {
    let mode: 'error400' | 'network' | 'success' = 'network'
    let stored = makePreferences({
      favorite_case_ids: ['gcase_0001'],
      favorite_target_skus: [],
      instant_resolve: false,
      auto_sell_threshold_cents: null,
    })
    let patchAttempts = 0
    const { fetchMock } = renderPanel((url, init) => {
      if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse(envelope(stored))
      }
      if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
        patchAttempts += 1
        if (mode === 'network' && patchAttempts === 1) {
          return Promise.reject(new TypeError('Failed to fetch'))
        }
        if (mode === 'error400') {
          return errorResponse('invalid_game_preferences', 'unknown favorite game case `gcase_9999`', 400)
        }
        const body = JSON.parse(String(init.body)) as Record<string, unknown>
        stored = {
          ...stored,
          favorite_case_ids: Array.isArray(body.favorite_case_ids)
            ? (body.favorite_case_ids as string[])
            : stored.favorite_case_ids,
          instant_resolve: typeof body.instant_resolve === 'boolean' ? body.instant_resolve : stored.instant_resolve,
        }
        return jsonResponse(envelope(stored))
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    await screen.findByLabelText('Favorite case IDs')
    const user = userEvent.setup({ delay: null })
    const cases = screen.getByLabelText('Favorite case IDs')
    await user.clear(cases)
    await user.click(cases)
    await user.paste('gcase_0001, gcase_0002')
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/Cannot reach the VAULT730 server/i)
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    await waitFor(() => expect(patchCalls(fetchMock)).toHaveLength(2))
    expect(patchCalls(fetchMock)[1].key).toBe(patchCalls(fetchMock)[0].key)
    await waitFor(() => expect(screen.getByLabelText('Favorite case IDs')).toHaveValue('gcase_0001, gcase_0002'))

    mode = 'error400'
    const casesAfterError = screen.getByLabelText('Favorite case IDs')
    await user.clear(casesAfterError)
    await user.click(casesAfterError)
    await user.paste('gcase_9999')
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/unknown favorite game case/)
    expect(screen.getByLabelText('Favorite case IDs')).toHaveValue('gcase_0001, gcase_0002')
    expect(patchCalls(fetchMock)[2].key).not.toBe(patchCalls(fetchMock)[1].key)
  })

  it('preserves dirty draft and pending key across live refetch with new revision/time', async () => {
    let revision = 3
    let worldTime = 1_766_210_000_000
    let stored = makePreferences({
      favorite_case_ids: ['gcase_0001'],
      favorite_target_skus: [],
      auto_sell_threshold_cents: null,
    })
    let patchAttempts = 0
    const patchKeys: Array<string | null> = []
    const { fetchMock, client } = renderPanel((url, init) => {
      if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse({ revision, world_time_ms: worldTime, ...stored })
      }
      if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
        patchAttempts += 1
        const headers = (init.headers ?? {}) as Record<string, string>
        patchKeys.push(headers['X-Idempotency-Key'] ?? null)
        if (patchAttempts === 1) {
          return Promise.reject(new TypeError('Failed to fetch'))
        }
        const body = JSON.parse(String(init.body)) as Record<string, unknown>
        if (Array.isArray(body.favorite_case_ids)) {
          stored = { ...stored, favorite_case_ids: body.favorite_case_ids as string[] }
        }
        revision += 1
        worldTime += 1_000
        return jsonResponse({ revision, world_time_ms: worldTime, ...stored })
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    const getPreferenceCalls = () =>
      fetchMock.mock.calls.filter(([input, init]) => {
        const path = new URL(String(input), 'http://localhost').pathname
        return path === '/api/games/preferences' && ((init as RequestInit | undefined)?.method ?? 'GET') === 'GET'
      })
    await screen.findByLabelText('Favorite case IDs')
    const user = userEvent.setup({ delay: null })
    const cases = screen.getByLabelText('Favorite case IDs')
    await user.clear(cases)
    await user.click(cases)
    await user.paste('gcase_0001, gcase_0002')
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/Cannot reach the VAULT730 server/i)

    // Simulate a live tick/refetch: same preference fields, new envelope revision/time.
    revision = 8
    worldTime += 5_000
    await act(async () => {
      await client.invalidateQueries({ queryKey: queryKeys.games.preferences })
    })
    await waitFor(() => expect(getPreferenceCalls()).toHaveLength(2))
    expect(screen.getByLabelText('Favorite case IDs')).toHaveValue('gcase_0001, gcase_0002')

    // Pending ambiguous request key also survived the live refetch.
    await user.click(screen.getByRole('button', { name: 'Save preferences' }))
    await waitFor(() => expect(patchKeys).toHaveLength(2))
    expect(patchKeys[0]).toBeTruthy()
    expect(patchKeys[1]).toBe(patchKeys[0])
  })
})
