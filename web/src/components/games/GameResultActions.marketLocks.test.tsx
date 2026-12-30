import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import type { GameOutcomeRef } from '../../api/games'
import { errorResponse, jsonResponse } from '../../test/gamesFixtures'
import { multiple, renderActions, single } from './GameResultActions.testSupport'

describe('GameResultActions', () => {
  it('reuses Market listing flow for single and multiple outcomes; disables blocked items', async () => {
    renderActions(single, {
      fetchImpl: () => errorResponse('not_found', 'no api', 404),
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'List on Market' }))
    expect(screen.getByTestId('location')).toHaveTextContent(
      '/market/skin-ak47-redline_ft_normal?intent=sell',
    )
    expect(globalThis.fetch).not.toHaveBeenCalled()
  })

  it('opens the real shared bulk Market listing modal for multiple outcomes', async () => {
    const { fetchMock } = renderActions(multiple, {
      fetchImpl: (url, init) => {
        if (url.pathname.startsWith('/api/market/items/')) {
          const sku = decodeURIComponent(url.pathname.slice('/api/market/items/'.length))
          return jsonResponse({
            sku,
            best_bid_cents: 100,
            reference_price_cents: 100,
            fvm_cents: 100,
          })
        }
        if (url.pathname === '/api/market/baskets/preview') {
          return jsonResponse({
            revision: 2,
            world_time_ms: 1_766_210_000_000,
            stop_on_failure: false,
            legs: [],
            total_estimated_cost_cents: 0,
            total_estimated_proceeds_cents: 0,
            total_fees_cents: 0,
            failure_count: 0,
            all_ok: true,
          })
        }
        void init
        return errorResponse('not_found', 'no api', 404)
      },
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'List on Market' }))
    const dialog = await screen.findByRole('dialog', { name: /List on Market/i })
    const rows = await within(dialog).findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(3)
    expect(dialog).toHaveTextContent('AK-47 | Redline (Field-Tested) ×1')
    expect(dialog).toHaveTextContent('Target ×1')
    expect(dialog).toHaveTextContent('Sticker | Mystery ×1')
    expect(dialog).not.toHaveTextContent('skin-target')
    expect(dialog).not.toHaveTextContent('sticker-mystery')
    expect(fetchMock).toHaveBeenCalledWith(
      expect.stringContaining('/api/market/items/'),
      expect.anything(),
    )
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(
        ([url]) => String(url) === '/api/market/baskets/preview',
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        legs: Array<Record<string, unknown>>
      }
      expect(body.legs).toEqual([
        {
          kind: 'limit',
          side: 'sell',
          sku: 'skin-ak47-redline_ft_normal',
          price_cents: 100,
          qty: 1,
          instance_ids: ['inst_1'],
        },
        {
          kind: 'limit',
          side: 'sell',
          sku: 'skin-target',
          price_cents: 100,
          qty: 1,
          instance_ids: ['inst_2'],
        },
        {
          kind: 'limit',
          side: 'sell',
          sku: 'sticker-mystery',
          price_cents: 100,
          qty: 1,
        },
      ])
    })
  })

  it('disables sell/list actions for locked or promo outcomes with a clear reason', () => {
    renderActions(
      [{ ...single[0], locked: true, promo: true }],
      { fetchImpl: () => errorResponse('not_found', 'no api', 404) },
    )
    expect(screen.getByRole('button', { name: 'Sell to VAULT' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell all below $X' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    expect(
      screen.getByText(
        /Promo purchase cannot be sold through game result actions; Locked/,
      ),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Keep' })).toBeEnabled()
  })

  it('shows repeated canonical stack quantity in outcome labels and dedupes Market ticket SKUs', async () => {
    const repeated: GameOutcomeRef[] = [
      {
        kind: 'stack',
        item_id: 'stk_1',
        sku: 'sticker-mystery',
        promo: true,
        estimated_value_cents: 600,
      },
      {
        kind: 'stack',
        item_id: 'stk_1',
        sku: 'sticker-mystery',
        promo: true,
        estimated_value_cents: 600,
      },
    ]
    const { unmount } = renderActions(repeated, {
      fetchImpl: () => errorResponse('not_found', 'no api', 404),
    })
    expect(screen.getAllByText(/Sticker \| Mystery ×2/).length).toBeGreaterThan(0)
    unmount()

    renderActions(
      [
        { kind: 'stack', item_id: 'stk_1', sku: 'sticker-mystery', estimated_value_cents: 600 },
        { kind: 'stack', item_id: 'stk_2', sku: 'sticker-mystery', estimated_value_cents: 600 },
        { kind: 'stack', item_id: 'stk_3', sku: 'sticker-other', estimated_value_cents: 700 },
      ],
      { fetchImpl: () => errorResponse('not_found', 'no api', 404) },
    )
    await userEvent.setup().click(screen.getByRole('button', { name: 'List on Market' }))
    const dialog = await screen.findByRole('dialog', { name: /List on Market/i })
    const rows = await within(dialog).findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(2)
    expect(dialog).toHaveTextContent('Sticker | Mystery ×2')
    expect(dialog).toHaveTextContent('Sticker | Other ×1')
  })
})

describe('GameResultActions platform lock matrix', () => {
  it('blocks only Market listing for a Market-only lock', () => {
    renderActions(
      [
        {
          ...single[0],
          locked: true,
          lock_scope: 'market',
          locked_market: true,
          locked_non_market: false,
          unlock_at_ms: 1_766_210_060_000,
        },
      ],
      { fetchImpl: () => errorResponse('not_found', 'no api', 404) },
    )
    expect(screen.getByRole('button', { name: 'Sell to VAULT' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Sell all below $X' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    expect(screen.getAllByText(/Locked on Market/).length).toBeGreaterThan(0)
  })

  it('blocks only Vault sell actions for a Vault/Trade-only lock', () => {
    renderActions(
      [
        {
          ...single[0],
          locked: true,
          lock_scope: 'non_market',
          locked_market: false,
          locked_non_market: true,
          unlock_at_ms: 1_766_210_060_000,
        },
      ],
      { fetchImpl: () => errorResponse('not_found', 'no api', 404) },
    )
    expect(screen.getByRole('button', { name: 'Sell to VAULT' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell all below $X' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeEnabled()
    expect(screen.getAllByText(/Locked on Vault\/Trade/).length).toBeGreaterThan(0)
  })

  it('treats expired cached locks as inert when world time is supplied', () => {
    renderActions(
      [
        {
          ...single[0],
          locked: true,
          lock_scope: 'non_market',
          locked_market: false,
          locked_non_market: true,
          unlock_at_ms: 1_000,
        },
      ],
      {
        worldTimeMs: 2_000,
        fetchImpl: () => errorResponse('not_found', 'no api', 404),
      },
    )
    expect(screen.getByRole('button', { name: 'Sell to VAULT' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Sell all below $X' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeEnabled()
    expect(screen.queryByText(/Locked/)).not.toBeInTheDocument()
  })
})
