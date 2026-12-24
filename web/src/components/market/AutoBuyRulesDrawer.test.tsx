import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { type ComponentProps } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { AutoBuyRule, AutoBuyRulesResponse } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { AutoBuyRulesDrawer } from './AutoBuyRulesDrawer'

const NOW = 1_766_000_000_000

const activeRule: AutoBuyRule = {
  id: 'abr_000001',
  label: 'Ruby sniper',
  enabled: true,
  sku: 'skin-24736fc09703_fn_normal',
  base_id: null,
  wear: 'fn',
  edition: 'normal',
  float_min_micro: null,
  float_max_micro: 10_000,
  float_percentile_max_bps: 100,
  pattern_tier: 'ruby',
  phase: null,
  min_stickers: null,
  max_stickers: null,
  required_sticker_sku: null,
  required_sticker_slot: null,
  certified_only: false,
  featured_only: false,
  crafted_only: false,
  max_unit_price_cents: 12_500,
  min_discount_bps: 500,
  max_qty_per_fill: 1,
  total_qty: 2,
  budget_cents: 50_000,
  spent_cents: 12_500,
  filled_qty: 1,
  cooldown_ms: 300_000,
  expires_at_ms: null,
  created_at_ms: NOW - 1_000,
  updated_at_ms: NOW,
  last_trigger_at_ms: NOW - 600_000,
  trigger_count: 1,
  triggers: [
    {
      at_ms: NOW - 600_000,
      tick_index: 10,
      sku: 'skin-24736fc09703_fn_normal',
      qty: 1,
      unit_price_cents: 12_500,
      gross_cents: 12_500,
      order_id: 'ord_00000001',
      maker_order_id: 'ord_00000002',
      tape_id: 1,
      trade_id: 1,
    },
  ],
  status: 'active',
  remaining_budget_cents: 37_500,
  remaining_qty: 1,
  target_name: 'AK-47 | Ruby Test',
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderDrawer(props: Partial<ComponentProps<typeof AutoBuyRulesDrawer>> = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <AutoBuyRulesDrawer open onClose={() => undefined} {...props} />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('AutoBuyRulesDrawer', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('lists rules with status/progress, toggles pause and deletes with confirmation', async () => {
    const user = userEvent.setup()
    const responses: Record<string, AutoBuyRulesResponse> = {
      'GET /api/me/auto-buy-rules': {
        revision: 5,
        world_time_ms: NOW,
        total: 1,
        items: [activeRule],
      },
      'POST /api/me/auto-buy-rules/abr_000001/toggle': {
        revision: 6,
        world_time_ms: NOW,
        total: 1,
        items: [{ ...activeRule, enabled: false, status: 'paused' }],
        rule: { ...activeRule, enabled: false, status: 'paused' },
      },
      'DELETE /api/me/auto-buy-rules/abr_000001': {
        revision: 7,
        world_time_ms: NOW,
        total: 0,
        items: [],
        rule: activeRule,
        removed: true,
      },
    }
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const key = `${init?.method ?? 'GET'} ${String(input)}`
      if (key in responses) {
        return jsonResponse(responses[key])
      }
      if (key.startsWith('POST /api/me/auto-buy-rules/abr_000001/toggle')) {
        return jsonResponse(responses['POST /api/me/auto-buy-rules/abr_000001/toggle'])
      }
      if (String(input).startsWith('/api/catalog/lookup')) {
        return jsonResponse({ items: [], missing: [], revision: 5, world_time_ms: NOW })
      }
      throw new Error(`unexpected ${key}`)
    })

    renderDrawer()
    expect(await screen.findByText('AK-47 | Ruby Test')).toBeInTheDocument()
    expect(screen.getByText('Active')).toBeInTheDocument()
    expect(screen.getByText(/\$375\.00/)).toBeInTheDocument()
    expect(screen.getAllByText(/1 \/ 2/).length).toBeGreaterThan(0)
    expect(screen.getByText(/Min discount 5%/)).toBeInTheDocument()
    expect(screen.getByText(/Wear Factory New/)).toBeInTheDocument()
    expect(screen.getByText(/Edition Normal/)).toBeInTheDocument()
    expect(screen.getByText(/Pattern Ruby/)).toBeInTheDocument()
    expect(screen.queryByText(/Wear FN|Pattern ruby|Edition normal/)).not.toBeInTheDocument()
    expect(screen.getByText(/Last buy/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Pause Ruby sniper' }))
    await waitFor(() => {
      expect(fetchMock.mock.calls.some(([u, i]) =>
        String(u) === '/api/me/auto-buy-rules/abr_000001/toggle' && i?.method === 'POST',
      )).toBe(true)
    })
    expect(await screen.findByText('Paused')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Delete Ruby sniper' }))
    expect(await screen.findByRole('heading', { name: 'Delete auto-buy rule?' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Delete rule' }))
    expect(await screen.findByText('No sniper rules yet')).toBeInTheDocument()
    expect(fetchMock.mock.calls.some(([u, i]) =>
      String(u) === '/api/me/auto-buy-rules/abr_000001' && i?.method === 'DELETE',
    )).toBe(true)
  })

  it('validates and creates a rule prefilled from a market detail preset', async () => {
    const user = userEvent.setup()
    const fetchMock = vi.spyOn(globalThis, 'fetch').mockImplementation(async (input, init) => {
      const key = `${init?.method ?? 'GET'} ${String(input)}`
      if (key === 'GET /api/me/auto-buy-rules') {
        return jsonResponse({ revision: 1, world_time_ms: NOW, total: 0, items: [] })
      }
      if (key === 'GET /api/catalog/lookup') {
        return jsonResponse({ items: [], missing: [], revision: 1, world_time_ms: NOW })
      }
      if (key === 'POST /api/me/auto-buy-rules') {
        const body = JSON.parse(String(init?.body)) as Record<string, unknown>
        return jsonResponse({
          revision: 2,
          world_time_ms: NOW,
          total: 1,
          items: [{ ...activeRule, ...body, target_name: 'AK-47 | Preset' }],
          rule: { ...activeRule, ...body, target_name: 'AK-47 | Preset' },
        })
      }
      throw new Error(`unexpected ${key}`)
    })

    renderDrawer({ presetSku: 'skin-24736fc09703_fn_normal', presetName: 'AK-47 | Preset' })
    expect(await screen.findByText('AK-47 | Preset')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Create rule' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(/label/i)

    await user.type(screen.getByLabelText('Rule label'), 'Preset sniper')
    await user.type(screen.getByLabelText('Max unit price in USD'), '125')
    await user.type(screen.getByLabelText('Total budget in USD'), '500')
    await user.type(screen.getByLabelText('Minimum discount percent'), '5')
    await user.click(screen.getByRole('button', { name: 'Create rule' }))
    await waitFor(() => {
      const call = fetchMock.mock.calls.find(([u, i]) =>
        String(u) === '/api/me/auto-buy-rules' && i?.method === 'POST',
      )
      expect(call).toBeTruthy()
    })
    const postCall = fetchMock.mock.calls.find(([u, i]) =>
      String(u) === '/api/me/auto-buy-rules' && i?.method === 'POST',
    )
    const body = JSON.parse(String(postCall?.[1]?.body)) as Record<string, unknown>
    expect(body).toMatchObject({
      label: 'Preset sniper',
      sku: 'skin-24736fc09703_fn_normal',
      base_id: null,
      max_unit_price_cents: 12_500,
      budget_cents: 50_000,
      min_discount_bps: 500,
      max_qty_per_fill: 1,
      total_qty: 1,
    })
    expect(await screen.findByText('AK-47 | Preset')).toBeInTheDocument()
  })
})
