import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, vi } from 'vitest'

import type { GameAutoSellResult, GameOutcomeRef } from '../../api/games'
import { GameResultActions } from './GameResultActions'
import { GameResultActionsLocationProbe } from './GameResultActionsLocationProbe'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

export const single: GameOutcomeRef[] = [
  {
    kind: 'instance',
    item_id: 'inst_1',
    sku: 'skin-ak47-redline_ft_normal',
    estimated_value_cents: 2_000,
  },
]

export const multiple: GameOutcomeRef[] = [
  { kind: 'instance', item_id: 'inst_1', sku: 'skin-ak47-redline_ft_normal', estimated_value_cents: 2_000 },
  { kind: 'instance', item_id: 'inst_2', sku: 'skin-target', estimated_value_cents: 8_000 },
  { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
]

export function buybackPreview() {
  return {
    revision: 3,
    world_time_ms: 1_766_210_000_000,
    lines: [
      {
        index: 0,
        kind: 'instance',
        instance_id: 'inst_1',
        sku: 'skin-ak47-redline_ft_normal',
        qty: 1,
        unit_price_cents: 1_500,
        line_total_cents: 1_500,
        retail_sale_cents: 1_900,
        intake_state: 'open',
        category_state: 'open',
      },
    ],
    total_cents: 1_500,
    item_count: 1,
    quota: { used_units: 0, limit_units: 10, remaining_units: 10 },
    reserve_cents: 10_000,
    reserve_after_cents: 8_500,
    balance_cents: 100_000,
    quota_reset_at_ms: null,
  }
}

export function buybackResult() {
  return {
    revision: 4,
    world_time_ms: 1_766_210_000_000,
    sold_instances: ['inst_1'],
    sold_stacks: [],
    total_cents: 1_500,
    balance_after_cents: 101_500,
    reserve_after_cents: 8_500,
    ledger_entry_id: 9,
    quota: { used_units: 1, limit_units: 10, remaining_units: 9 },
    message: 'Sold to VAULT730',
  }
}

export function renderActions(
  outcomes: GameOutcomeRef[],
  options: {
    thresholdDefault?: number | null
    fetchImpl: (url: URL, init?: RequestInit) => Promise<Response> | Response
    onDone?: () => void
    worldTimeMs?: number
    nameForSku?: (sku: string) => string | undefined
    autoSell?: GameAutoSellResult | null
  },
) {
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    return options.fetchImpl(url, init)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return {
    fetchMock,
    ...render(
      <MemoryRouter initialEntries={['/games/cases/gcase_0001']}>
        <QueryClientProvider client={client}>
          <Routes>
            <Route
              path="*"
              element={
                <>
                  <GameResultActions
                    outcomes={outcomes}
                    thresholdDefault={options.thresholdDefault}
                    worldTimeMs={options.worldTimeMs}
                    onDone={options.onDone}
                    nameForSku={options.nameForSku}
                    autoSell={options.autoSell}
                  />
                  <GameResultActionsLocationProbe />
                </>
              }
            />
          </Routes>
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  }
}
