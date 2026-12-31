import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import type { GameOutcomeRef } from '../../api/games'
import {
  errorResponse,
  jsonResponse,
  makeSellPreview,
  makeSellResult,
} from '../../test/gamesFixtures'
import {
  buybackPreview,
  buybackResult,
  multiple,
  renderActions,
  single,
} from './GameResultActions.testSupport'

describe('GameResultActions', () => {
  it('single Sell to VAULT previews then executes via existing buyback endpoints; cancel skips execute', async () => {
    const calls: Array<{ path: string; body: unknown }> = []
    renderActions(single, {
      fetchImpl: (url, init) => {
        if (url.pathname === '/api/vault/buyback/preview') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse(buybackPreview())
        }
        if (url.pathname === '/api/vault/buyback') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse(buybackResult())
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell to VAULT' }))
    await screen.findByRole('dialog', { name: /Sell to VAULT/i })
    expect(screen.getByTestId('game-single-sell-total')).toHaveTextContent('$15.00')
    expect(calls).toEqual([
      { path: '/api/vault/buyback/preview', body: { items: [{ instance_id: 'inst_1', qty: 1 }] } },
    ])
    await user.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/api/vault/buyback')).toHaveLength(0)

    await user.click(screen.getByRole('button', { name: 'Sell to VAULT' }))
    await screen.findByRole('dialog', { name: /Sell to VAULT/i })
    expect(screen.getByTestId('game-single-sell-total')).toHaveTextContent('$15.00')
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    expect(await screen.findByText(/Sale complete/i)).toBeInTheDocument()
    expect(calls.filter((call) => call.path === '/api/vault/buyback')).toEqual([
      { path: '/api/vault/buyback', body: { items: [{ instance_id: 'inst_1', qty: 1 }] } },
    ])
  })

  it('Sell all below $X previews strict threshold, executes atomic batch with idempotency key and reports proceeds', async () => {
    const requests: Array<{ path: string; method: string; key: string | null; body: Record<string, unknown> }> = []
    renderActions(multiple, {
      thresholdDefault: 5_000,
      fetchImpl: (url, init) => {
        const headers = (init?.headers ?? {}) as Record<string, string>
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          requests.push({
            path: url.pathname,
            method: init?.method ?? 'GET',
            key: headers['X-Idempotency-Key'] ?? null,
            body: JSON.parse(String(init?.body)),
          })
          return jsonResponse({ revision: 3, world_time_ms: 1_766_210_000_000, ...makeSellPreview() })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          requests.push({
            path: url.pathname,
            method: init?.method ?? 'GET',
            key: headers['X-Idempotency-Key'] ?? null,
            body: JSON.parse(String(init?.body)),
          })
          return jsonResponse({ revision: 4, world_time_ms: 1_766_210_000_000, ...makeSellResult() })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    const threshold = await screen.findByRole('textbox', { name: /Threshold/i })
    expect(threshold).toHaveValue('50.00')
    await waitFor(() => expect(requests).toHaveLength(1))
    expect(requests[0].path).toBe('/api/games/result-actions/sell-to-vault/preview')
    expect(requests[0].method).toBe('POST')
    expect(requests[0].key).toBeNull()
    expect(requests[0].body).toEqual({
      items: multiple.map((item) => ({ kind: item.kind, item_id: item.item_id, qty: 1 })),
      threshold_cents: 5_000,
    })
    await waitFor(() => {
      expect(screen.getByTestId('game-batch-sell-total')).toHaveTextContent('$15.00')
    })
    expect(screen.getByText('threshold_not_met')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    expect(await screen.findByTestId('game-result-sell-success')).toHaveTextContent('$15.00')
    expect(screen.getByTestId('game-result-sell-success')).toHaveTextContent('Sold 1')
    expect(screen.getByTestId('game-result-sell-success')).toHaveTextContent('Skipped 1')
    expect(requests).toHaveLength(2)
    expect(requests[1].path).toBe('/api/games/result-actions/sell-to-vault')
    expect(requests[1].method).toBe('POST')
    expect(requests[1].key).toBeTruthy()
    expect(requests[1].body).toEqual(requests[0].body)

    // Corrected threshold uses an integer cents value and a fresh key on the next sale.
    await user.click(screen.getByRole('button', { name: 'Done' }))
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    const nextThreshold = await screen.findByRole('textbox', { name: /Threshold/i })
    await user.clear(nextThreshold)
    await user.type(nextThreshold, '12.34')
    await waitFor(() => {
      expect(
        requests.some(
          (request) =>
            request.path === '/api/games/result-actions/sell-to-vault/preview' &&
            request.body.threshold_cents === 1_234,
        ),
      ).toBe(true)
    })
    const newPreview = requests.filter((r) => r.path.endsWith('/preview')).at(-1)
    expect(newPreview?.body.items).toEqual(requests[0].body.items)
    expect(newPreview?.body.threshold_cents).toBe(1_234)
    const firstExecuteKey = requests.find((request) =>
      request.path.endsWith('/sell-to-vault'),
    )?.key
    await waitFor(() => {
      expect(screen.getByTestId('game-batch-sell-total')).toHaveTextContent('$15.00')
    })
    expect(screen.getAllByTestId('game-sell-line')[0]).toHaveTextContent('qty ×1')
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    await waitFor(() => {
      expect(
        requests.filter((request) => request.path.endsWith('/sell-to-vault')),
      ).toHaveLength(2)
    })
    const secondExecute = requests.filter((request) =>
      request.path.endsWith('/sell-to-vault'),
    )[1]
    expect(secondExecute.body.threshold_cents).toBe(1_234)
    expect(secondExecute.key).not.toBe(firstExecuteKey)
  })

  it('retries batch execute with the same key on network failure and keeps item list on error', async () => {
    const executeKeys: Array<string | null> = []
    let attempts = 0
    renderActions(multiple, {
      thresholdDefault: 5_000,
      fetchImpl: (url, init) => {
        const headers = (init?.headers ?? {}) as Record<string, string>
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          return jsonResponse({ revision: 3, world_time_ms: 1_766_210_000_000, ...makeSellPreview() })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          executeKeys.push(headers['X-Idempotency-Key'] ?? null)
          attempts += 1
          if (attempts === 1) {
            return Promise.reject(new TypeError('Failed to fetch'))
          }
          return jsonResponse({ revision: 4, world_time_ms: 1_766_210_000_000, ...makeSellResult() })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    await waitFor(() => {
      expect(screen.getByTestId('game-batch-sell-total')).toHaveTextContent('$15.00')
    })
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    expect(await screen.findByText(/Cannot reach the VAULT730 server/i)).toBeInTheDocument()
    expect(screen.getAllByTestId('game-sell-line')).toHaveLength(2)
    await user.click(screen.getByRole('button', { name: /Retry sell/i }))
    await screen.findByTestId('game-result-sell-success')
    expect(executeKeys).toHaveLength(2)
    expect(executeKeys[0]).toBeTruthy()
    expect(executeKeys[1]).toBe(executeKeys[0])
    expect(screen.getByTestId('game-result-sell-success')).toBeInTheDocument()
  })

  it('shows per-item item_id and item_code errors and keeps positions on atomic failure', async () => {
    renderActions(multiple, {
      thresholdDefault: 5_000,
      nameForSku: (sku) => (sku === 'skin-target' ? 'AK-47 | Target' : undefined),
      fetchImpl: (url) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          return jsonResponse({ revision: 3, world_time_ms: 1_766_210_000_000, ...makeSellPreview() })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          return errorResponse('game_result_action_failed', 'buyback rejected', 400, {
            item_id: 'inst_2',
            item_code: 'vault_buyback_suspended',
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    await waitFor(() => {
      expect(screen.getByTestId('game-batch-sell-total')).toHaveTextContent('$15.00')
    })
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('AK-47 | Target')
    expect(alert).not.toHaveTextContent('inst_2')
    expect(alert).toHaveTextContent('vault_buyback_suspended')
    expect(screen.getAllByTestId('game-sell-line')).toHaveLength(2)
  })

  it('resolves catalog names for outcome and sell preview labels without raw SKUs', async () => {
    const named: GameOutcomeRef[] = [
      {
        kind: 'instance',
        item_id: 'inst_1',
        sku: 'crate-4669_stack',
        display_name: 'CS20 Case',
        estimated_value_cents: 1_900,
      },
    ]
    renderActions(named, {
      nameForSku: (sku) => (sku === 'crate-4669_stack' ? 'CS20 Case' : undefined),
      fetchImpl: (url) => {
        if (url.pathname === '/api/vault/buyback/preview') {
          return jsonResponse({
            ...buybackPreview(),
            lines: [
              {
                ...buybackPreview().lines[0],
                sku: 'crate-4669_stack',
                display_name: 'CS20 Case',
              },
            ],
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell to VAULT' }))
    const dialog = await screen.findByRole('dialog', { name: /Sell to VAULT/i })
    expect(within(dialog).getAllByText(/CS20 Case/).length).toBeGreaterThan(0)
    expect(within(dialog).queryByText(/crate-4669_stack/)).not.toBeInTheDocument()
    expect(within(dialog).queryByText(/Container #4669/)).not.toBeInTheDocument()
  })

  it('shows catalog names for batch sell preview lines and hide raw item ids/skus', async () => {
    const named: GameOutcomeRef[] = [
      {
        kind: 'instance',
        item_id: 'inst_container',
        sku: 'crate-4669_stack',
        display_name: 'CS20 Case',
        estimated_value_cents: 1_900,
      },
      {
        kind: 'stack',
        item_id: 'stk_sticker',
        sku: 'sticker-34_stack',
        display_name: 'Sticker | Banana',
        estimated_value_cents: 600,
      },
    ]
    const previewLines = [
      {
        kind: 'instance',
        item_id: 'inst_container',
        sku: 'crate-4669_stack',
        display_name: 'CS20 Case',
        qty: 1,
        current_intrinsic_value_cents: 1_900,
        selected: true,
        skip_reason: null,
        buyback_unit_cents: 1_500,
        buyback_total_cents: 1_500,
        error: null,
      },
      {
        kind: 'stack',
        item_id: 'stk_sticker',
        sku: 'sticker-34_stack',
        display_name: null,
        qty: 1,
        current_intrinsic_value_cents: 600,
        selected: false,
        skip_reason: 'threshold_not_met',
        buyback_unit_cents: null,
        buyback_total_cents: null,
        error: null,
      },
    ]
    renderActions(named, {
      nameForSku: (sku) => (sku === 'sticker-34_stack' ? 'Sticker | Banana' : undefined),
      fetchImpl: (url) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            lines: previewLines,
            selected_count: 1,
            total_proceeds_cents: 1_500,
            wallet_vault_cents: 100_000,
            can_execute: true,
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all' }))
    await waitFor(() => expect(screen.getAllByTestId('game-sell-line')).toHaveLength(2))
    const lines = screen.getAllByTestId('game-sell-line')
    expect(lines[0]).toHaveTextContent('CS20 Case')
    expect(lines[0]).not.toHaveTextContent('crate-4669_stack')
    expect(lines[0]).not.toHaveTextContent('inst_container')
    expect(lines[1]).toHaveTextContent('Sticker | Banana')
    expect(lines[1]).not.toHaveTextContent('sticker-34_stack')
    expect(lines[1]).not.toHaveTextContent('stk_sticker')
  })

  it('dedupes repeated canonical stack ids in batch sell preview/execute and labels the quantity', async () => {
    const repeated: GameOutcomeRef[] = [
      { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
      { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
      { kind: 'stack', item_id: 'stk_2', sku: 'sticker-other', estimated_value_cents: 700 },
    ]
    const bodies: Array<{ path: string; body: unknown }> = []
    renderActions(repeated, {
      fetchImpl: (url, init) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          bodies.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            ...makeSellPreview({
              selected_count: 2,
              lines: [
                {
                  kind: 'stack',
                  item_id: 'stk_1',
                  sku: 'sticker-mystery',
                  qty: 2,
                  current_intrinsic_value_cents: 600,
                  selected: true,
                  skip_reason: null,
                  buyback_unit_cents: 450,
                  buyback_total_cents: 900,
                  error: null,
                },
                {
                  kind: 'stack',
                  item_id: 'stk_2',
                  sku: 'sticker-other',
                  qty: 1,
                  current_intrinsic_value_cents: 700,
                  selected: true,
                  skip_reason: null,
                  buyback_unit_cents: 525,
                  buyback_total_cents: 525,
                  error: null,
                },
              ],
              total_proceeds_cents: 1_425,
            }),
          })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          bodies.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 4,
            world_time_ms: 1_766_210_000_000,
            ...makeSellResult({
              sold: [
                {
                  kind: 'stack',
                  item_id: 'stk_1',
                  sku: 'sticker-mystery',
                  qty: 2,
                  current_intrinsic_value_cents: 600,
                  proceeds_cents: 900,
                  ledger_entry_id: 77,
                },
              ],
              skipped: [],
              total_proceeds_cents: 900,
            }),
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all' }))
    await waitFor(() => expect(bodies).toHaveLength(1))
    expect(bodies[0]?.body).toEqual({
      items: [
        { kind: 'stack', item_id: 'stk_1', qty: 2 },
        { kind: 'stack', item_id: 'stk_2', qty: 1 },
      ],
    })
    expect(screen.getAllByTestId('game-sell-line')).toHaveLength(2)
    expect(screen.getAllByTestId('game-sell-line')[0]).toHaveTextContent('qty ×2')
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    await waitFor(() => expect(bodies).toHaveLength(2))
    expect(bodies[1]?.body).toEqual({
      items: [
        { kind: 'stack', item_id: 'stk_1', qty: 2 },
        { kind: 'stack', item_id: 'stk_2', qty: 1 },
      ],
    })
    expect(await screen.findByTestId('game-result-sell-success')).toHaveTextContent(
      '2 units sold',
    )
  })

  it('renders grouped sold/skipped server summaries with names and reasons', async () => {
    renderActions(multiple, {
      thresholdDefault: 5_000,
      fetchImpl: (url) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          return jsonResponse({ revision: 3, world_time_ms: 1_766_210_000_000, ...makeSellPreview() })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          return jsonResponse({
            revision: 4,
            world_time_ms: 1_766_210_000_000,
            ...makeSellResult({
              sold_groups: [
                {
                  sku: 'skin-ak47-redline_ft_normal',
                  display_name: 'AK-47 | Redline (Field-Tested)',
                  qty: 1,
                  proceeds_cents: 1_500,
                },
              ],
              skipped_groups: [
                {
                  sku: 'sticker-mystery',
                  display_name: 'Sticker | Banana',
                  qty: 1,
                  reason: 'threshold_not_met',
                },
              ],
            }),
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all below $X' }))
    await waitFor(() => {
      expect(screen.getByTestId('game-batch-sell-total')).toHaveTextContent('$15.00')
    })
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    const success = await screen.findByTestId('game-result-sell-success')
    expect(success).toHaveTextContent('AK-47 | Redline (Field-Tested) ×1')
    expect(success).toHaveTextContent('$15.00')
    expect(success).toHaveTextContent('Sticker | Banana ×1')
    expect(success).toHaveTextContent('threshold_not_met')
  })

  it('offers explicit opt-in auto-sell setting with grouped preview and idempotent PATCH', async () => {
    const patchCalls: Array<{ body: unknown; key: string | null }> = []
    renderActions(multiple, {
      thresholdDefault: null,
      fetchImpl: (url, init) => {
        if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            favorite_case_ids: [],
            favorite_target_skus: [],
            instant_resolve: false,
            default_battle_mode: 'highest',
            auto_sell_threshold_cents: 1_250,
          })
        }
        if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
          const headers = (init.headers ?? {}) as Record<string, string>
          patchCalls.push({
            body: JSON.parse(String(init.body)),
            key: headers['X-Idempotency-Key'] ?? null,
          })
          return jsonResponse({
            revision: 4,
            world_time_ms: 1_766_210_000_000,
            favorite_case_ids: [],
            favorite_target_skus: [],
            instant_resolve: false,
            default_battle_mode: 'highest',
            auto_sell_threshold_cents: 1_250,
          })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            ...makeSellPreview({
              lines: [
                {
                  kind: 'instance',
                  item_id: 'inst_1',
                  sku: 'skin-ak47-redline_ft_normal',
                  display_name: 'AK-47 | Redline (Field-Tested)',
                  qty: 1,
                  current_intrinsic_value_cents: 2_000,
                  selected: false,
                  skip_reason: 'threshold_not_met',
                  buyback_unit_cents: null,
                  buyback_total_cents: null,
                  error: null,
                },
              ],
              selected_count: 0,
              total_proceeds_cents: 0,
              can_execute: false,
            }),
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Auto-sell groups below $X' }))
    const dialog = await screen.findByRole('dialog', { name: /Auto-sell groups below \$X/i })
    expect(dialog).toHaveTextContent(/opt-in/i)
    expect(dialog).toHaveTextContent(/future results/i)
    const threshold = within(dialog).getByRole('textbox', { name: /Threshold/i })
    await user.type(threshold, '12.50')
    expect(threshold).toHaveValue('12.50')
    await waitFor(() => {
      expect(screen.getByTestId('game-sell-line')).toHaveTextContent(
        'AK-47 | Redline (Field-Tested) ×1',
      )
    })
    await user.click(within(dialog).getByRole('button', { name: /Save auto-sell/i }))
    await waitFor(() => expect(patchCalls).toHaveLength(1))
    expect(patchCalls[0].body).toEqual({ auto_sell_threshold_cents: 1_250 })
    expect(patchCalls[0].key).toBeTruthy()
    expect(await within(dialog).findByText(/Auto-sell preference saved/i)).toBeInTheDocument()
  })
})
