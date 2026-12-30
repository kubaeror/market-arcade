import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { vi } from 'vitest'

import type {
  GamesPreferences,
  UpgradeRequest,
  UpgraderTargetView,
} from '../../api/games'
import type { InventoryItem } from '../../api/types'
import {
  GAME_NOW,
  envelope,
  errorResponse,
  jsonResponse,
  makeCasesOverview,
  makeInventoryItem,
  makePreferences,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgraderTarget,
  makeUpgraderTargetPage,
} from '../../test/gamesFixtures'
import { GamesUpgraderPage } from './GamesUpgraderPage'

type JsonInit = RequestInit & { headers?: Record<string, string> }

export interface TargetCall {
  body: Record<string, unknown>
  key: string | null
}

export interface PreviewCall {
  body: UpgradeRequest
}

export interface ExecuteCall {
  body: UpgradeRequest
  key: string | null
}

export type TargetHandler = (
  body: Record<string, unknown>,
) => Response | Promise<Response> | undefined

export type PreviewHandler = (
  body: UpgradeRequest,
) => Response | Promise<Response> | undefined

export type ExecuteHandler = (
  body: UpgradeRequest,
  key: string | null,
) => Response | Promise<Response> | undefined

export interface HarnessOptions {
  inventory?: InventoryItem[]
  preferences?: Partial<GamesPreferences> | null
  targetItems?: UpgraderTargetView[]
  targetHandlers?: TargetHandler[]
  previewHandlers?: PreviewHandler[]
  executeHandlers?: ExecuteHandler[]
}

export function renderUpgrader(options: HarnessOptions = {}) {
  const inventory = options.inventory ?? [
    makeInventoryItem({
      id: 'inst_1',
      instance_id: 'inst_1',
      unit_value_cents: 10_000,
      value_cents: 10_000,
      cost_basis_cents: 9_000,
    }),
  ]
  let preferences: Partial<GamesPreferences> | null =
    options.preferences === undefined ? makePreferences() : options.preferences
  const targetItems = options.targetItems ?? [makeUpgraderTarget()]
  const targetHandlers = [...(options.targetHandlers ?? [])]
  const previewHandlers = [...(options.previewHandlers ?? [])]
  const executeHandlers = [...(options.executeHandlers ?? [])]
  const targetsCalls: TargetCall[] = []
  const previewCalls: PreviewCall[] = []
  const executeCalls: ExecuteCall[] = []
  const preferencePatches: Array<{ key: string | null; body: Record<string, unknown> }> = []

  const fetchMock = vi.fn(async (input: RequestInfo | URL, rawInit?: RequestInit) => {
    const init = (rawInit ?? {}) as JsonInit
    const url = new URL(String(input), 'http://localhost')
    const method = init.method ?? 'GET'
    const headers = (init.headers ?? {}) as Record<string, string>
    const body = init.body ? JSON.parse(String(init.body)) : null

    if (url.pathname === '/api/inventory' && method === 'GET') {
      return jsonResponse({
        items: inventory,
        groups: [],
        total: inventory.length,
        revision: 3,
        world_time_ms: GAME_NOW,
      })
    }
    if (url.pathname === '/api/games/preferences' && method === 'GET') {
      if (preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      return jsonResponse(envelope(preferences as GamesPreferences))
    }
    if (url.pathname === '/api/games/preferences' && method === 'PATCH') {
      if (preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      preferencePatches.push({ key: headers['X-Idempotency-Key'] ?? null, body })
      preferences = { ...preferences, ...body }
      return jsonResponse(envelope(preferences as GamesPreferences))
    }
    if (url.pathname === '/api/games/upgrader/targets' && method === 'POST') {
      targetsCalls.push({ body: body ?? {}, key: headers['X-Idempotency-Key'] ?? null })
      const handler = targetHandlers.shift()
      if (handler) {
        const response = await handler(body ?? {})
        if (response) {
          return response
        }
      }
      const favoriteSkus = new Set(preferences?.favorite_target_skus ?? [])
      let items = targetItems.map((item) => ({
        ...item,
        favorite: favoriteSkus.has(item.sku) || item.favorite,
      }))
      if (body?.favorites_only) {
        items = items.filter((item) => item.favorite)
      }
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
    if (url.pathname === '/api/games/upgrader/preview' && method === 'POST') {
      previewCalls.push({ body: body as UpgradeRequest })
      const handler = previewHandlers.shift()
      if (handler) {
        const response = await handler(body as UpgradeRequest)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(makeUpgradePreviewResult()))
    }
    if (url.pathname === '/api/games/upgrader/execute' && method === 'POST') {
      const key = headers['X-Idempotency-Key'] ?? null
      executeCalls.push({ body: body as UpgradeRequest, key })
      const handler = executeHandlers.shift()
      if (handler) {
        const response = await handler(body as UpgradeRequest, key)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(makeUpgradeResult()))
    }
    if (url.pathname === '/api/games/overview' && method === 'GET') {
      return jsonResponse(envelope(makeCasesOverview()))
    }
    if (url.pathname === '/api/catalog/lookup' && method === 'GET') {
      return jsonResponse({ items: [], missing: [], revision: 3, world_time_ms: GAME_NOW })
    }
    if (url.pathname === '/api/me' && method === 'GET') {
      return jsonResponse({ ...makePreferences(), id: 'p_1' })
    }
    return errorResponse('not_found', `unmocked ${method} ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
    <MemoryRouter initialEntries={['/games/upgrader']}>
      <QueryClientProvider client={client}>
        <GamesUpgraderPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
  return {
    view,
    fetchMock,
    targetsCalls,
    previewCalls,
    executeCalls,
    preferencePatches,
    client,
  }
}

export async function selectStake(user: ReturnType<typeof userEvent.setup>, id = 'inst_1') {
  const suffix = id.replace(/^inst_/, '')
  const checkbox = await screen.findByRole('checkbox', {
    name: new RegExp(`\\(instance #${suffix}\\)$`),
  })
  await user.click(checkbox)
}

export async function selectTarget(
  user: ReturnType<typeof userEvent.setup>,
  name: RegExp | string = /Use target: AWP \| Dragon Lore/i,
) {
  const button = await screen.findByRole('button', { name })
  await user.click(button)
}
