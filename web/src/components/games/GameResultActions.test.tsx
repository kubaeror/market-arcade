import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { GameAutoSellResult, GameOutcomeRef } from '../../api/games'
import { errorResponse, jsonResponse, makeSellResult } from '../../test/gamesFixtures'
import { renderActions, single } from './GameResultActions.testSupport'

describe('GameResultActions', () => {
  it('Keep dismisses with no API call', async () => {
    const onDone = vi.fn()
    const { fetchMock } = renderActions(single, {
      fetchImpl: () => {
        throw new Error('no API expected')
      },
      onDone,
    })
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Keep' }))
    expect(onDone).toHaveBeenCalledTimes(1)
    expect(fetchMock).not.toHaveBeenCalled()
    expect(screen.getByTestId('game-results-kept')).toBeInTheDocument()
  })

  it('shows grouped summary before actions and sells a single group via exact refs', async () => {
    const outcomes: GameOutcomeRef[] = [
      {
        kind: 'instance',
        item_id: 'inst_a1',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_000,
        float_micro: 100_000,
      },
      {
        kind: 'instance',
        item_id: 'inst_a2',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_500,
        float_micro: 150_000,
      },
      {
        kind: 'stack',
        item_id: 'stk_banana',
        sku: 'sticker-34_stack',
        display_name: 'Sticker | Banana',
        estimated_value_cents: 600,
      },
    ]
    const calls: Array<{ path: string; body: unknown }> = []
    renderActions(outcomes, {
      fetchImpl: (url, init) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            lines: [
              {
                kind: 'instance',
                item_id: 'inst_a1',
                sku: 'skin-ak47-redline_ft_normal',
                display_name: 'AK-47 | Redline (Field-Tested)',
                qty: 1,
                current_intrinsic_value_cents: 2_000,
                selected: true,
                skip_reason: null,
                buyback_unit_cents: 1_500,
                buyback_total_cents: 1_500,
                error: null,
              },
              {
                kind: 'instance',
                item_id: 'inst_a2',
                sku: 'skin-ak47-redline_ft_normal',
                display_name: 'AK-47 | Redline (Field-Tested)',
                qty: 1,
                current_intrinsic_value_cents: 2_500,
                selected: true,
                skip_reason: null,
                buyback_unit_cents: 1_875,
                buyback_total_cents: 1_875,
                error: null,
              },
            ],
            selected_count: 2,
            total_proceeds_cents: 3_375,
            wallet_vault_cents: 100_000,
            can_execute: true,
          })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 4,
            world_time_ms: 1_766_210_000_000,
            ...makeSellResult({
              sold: [
                {
                  kind: 'instance',
                  item_id: 'inst_a1',
                  sku: 'skin-ak47-redline_ft_normal',
                  qty: 1,
                  current_intrinsic_value_cents: 2_000,
                  proceeds_cents: 1_500,
                  ledger_entry_id: 77,
                },
                {
                  kind: 'instance',
                  item_id: 'inst_a2',
                  sku: 'skin-ak47-redline_ft_normal',
                  qty: 1,
                  current_intrinsic_value_cents: 2_500,
                  proceeds_cents: 1_875,
                  ledger_entry_id: 78,
                },
              ],
              skipped: [],
              skipped_groups: [],
              total_proceeds_cents: 3_375,
              wallet_vault_after_cents: 103_375,
              sold_groups: [
                {
                  sku: 'skin-ak47-redline_ft_normal',
                  display_name: 'AK-47 | Redline (Field-Tested)',
                  qty: 2,
                  proceeds_cents: 3_375,
                },
              ],
            }),
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    const groups = screen.getAllByTestId('game-result-group')
    expect(groups).toHaveLength(2)
    expect(groups[0]).toHaveTextContent('AK-47 | Redline (Field-Tested) ×2')
    expect(groups[0]).toHaveTextContent(/float 0\.1000.*0\.1500/)
    expect(groups[1]).toHaveTextContent('Sticker | Banana ×1')
    expect(screen.getByRole('button', { name: 'Sell all' })).toBeInTheDocument()
    const groupSell = within(groups[0]).getByRole('button', { name: 'Sell all ×2' })
    expect(groupSell).toBeEnabled()
    expect(within(groups[1]).getByRole('button', { name: 'Sell all ×1' })).toBeEnabled()

    const user = userEvent.setup()
    await user.click(groupSell)
    await waitFor(() => expect(calls).toHaveLength(1))
    expect(calls[0].path).toBe('/api/games/result-actions/sell-to-vault/preview')
    expect(calls[0].body).toEqual({
      items: [
        { kind: 'instance', item_id: 'inst_a1', qty: 1 },
        { kind: 'instance', item_id: 'inst_a2', qty: 1 },
      ],
    })
    await waitFor(() => {
      expect(screen.getByTestId('game-sell-line')).toHaveTextContent(
        'AK-47 | Redline (Field-Tested) ×2',
      )
      expect(screen.getByTestId('game-sell-line')).toHaveTextContent(
        'intrinsic $20.00–$25.00',
      )
    })
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    const success = await screen.findByTestId('game-result-sell-success')
    expect(success).toHaveTextContent('AK-47 | Redline (Field-Tested) ×2')
    expect(success).toHaveTextContent('$33.75')
    expect(calls[1].body).toEqual(calls[0].body)
  })

  it('removes already auto-sold refs from actions and sells only remaining refs', async () => {
    const outcomes: GameOutcomeRef[] = [
      {
        kind: 'instance',
        item_id: 'inst_sold_1',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_000,
      },
      {
        kind: 'instance',
        item_id: 'inst_sold_2',
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        estimated_value_cents: 2_000,
      },
      {
        kind: 'instance',
        item_id: 'inst_remain_1',
        sku: 'skin-target',
        display_name: 'AK-47 | Target',
        estimated_value_cents: 3_000,
      },
      {
        kind: 'instance',
        item_id: 'inst_remain_2',
        sku: 'skin-target',
        display_name: 'AK-47 | Target',
        estimated_value_cents: 3_000,
      },
    ]
    const autoSell: GameAutoSellResult = {
      threshold_cents: 2_500,
      sold_groups: [
        {
          sku: 'skin-ak47-redline_ft_normal',
          display_name: 'AK-47 | Redline (Field-Tested)',
          qty: 2,
          proceeds_cents: 3_000,
        },
      ],
      skipped_groups: [],
      total_proceeds_cents: 3_000,
      wallet_vault_after_cents: 103_000,
    }
    const calls: Array<{ path: string; body: Record<string, unknown> }> = []
    renderActions(outcomes, {
      autoSell,
      fetchImpl: (url, init) => {
        if (url.pathname === '/api/games/result-actions/sell-to-vault/preview') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 3,
            world_time_ms: 1_766_210_000_000,
            lines: [
              {
                kind: 'instance',
                item_id: 'inst_remain_1',
                sku: 'skin-target',
                display_name: 'AK-47 | Target',
                qty: 1,
                current_intrinsic_value_cents: 3_000,
                selected: true,
                skip_reason: null,
                buyback_unit_cents: 2_000,
                buyback_total_cents: 2_000,
                error: null,
              },
              {
                kind: 'instance',
                item_id: 'inst_remain_2',
                sku: 'skin-target',
                display_name: 'AK-47 | Target',
                qty: 1,
                current_intrinsic_value_cents: 3_000,
                selected: true,
                skip_reason: null,
                buyback_unit_cents: 2_000,
                buyback_total_cents: 2_000,
                error: null,
              },
            ],
            selected_count: 2,
            total_proceeds_cents: 4_000,
            wallet_vault_cents: 103_000,
            can_execute: true,
          })
        }
        if (url.pathname === '/api/games/result-actions/sell-to-vault') {
          calls.push({ path: url.pathname, body: JSON.parse(String(init?.body)) })
          return jsonResponse({
            revision: 4,
            world_time_ms: 1_766_210_000_000,
            ...makeSellResult({
              sold: [
                {
                  kind: 'instance',
                  item_id: 'inst_remain_1',
                  sku: 'skin-target',
                  qty: 1,
                  current_intrinsic_value_cents: 3_000,
                  proceeds_cents: 2_000,
                  ledger_entry_id: 80,
                },
                {
                  kind: 'instance',
                  item_id: 'inst_remain_2',
                  sku: 'skin-target',
                  qty: 1,
                  current_intrinsic_value_cents: 3_000,
                  proceeds_cents: 2_000,
                  ledger_entry_id: 81,
                },
              ],
              skipped: [],
              skipped_groups: [],
              total_proceeds_cents: 4_000,
              wallet_vault_after_cents: 107_000,
              sold_groups: [
                {
                  sku: 'skin-target',
                  display_name: 'AK-47 | Target',
                  qty: 2,
                  proceeds_cents: 4_000,
                },
              ],
            }),
          })
        }
        return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
      },
    })
    expect(screen.getByTestId('game-result-auto-sold-state')).toHaveTextContent(
      /2 outcomes already auto-sold/i,
    )
    const groups = screen.getAllByTestId('game-result-group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toHaveTextContent('AK-47 | Target ×2')
    expect(groups[0]).not.toHaveTextContent('AK-47 | Redline (Field-Tested)')
    expect(screen.getByRole('button', { name: 'Sell all' })).toBeEnabled()
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Sell all' }))
    await waitFor(() => expect(calls).toHaveLength(1))
    expect(calls[0].body).toEqual({
      items: [
        { kind: 'instance', item_id: 'inst_remain_1', qty: 1 },
        { kind: 'instance', item_id: 'inst_remain_2', qty: 1 },
      ],
    })
    expect(JSON.stringify(calls)).not.toContain('inst_sold')
    await user.click(screen.getByRole('button', { name: /Confirm sell/i }))
    const success = await screen.findByTestId('game-result-sell-success')
    expect(success).toHaveTextContent('AK-47 | Target ×2')
    expect(success).toHaveTextContent('$40.00')
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
  })

  it('shows auto-sold state without error actions when all outcomes were auto-sold', () => {
    const { fetchMock } = renderActions([single[0]], {
      autoSell: {
        threshold_cents: 5_000,
        sold_groups: [
          {
            sku: single[0].sku,
            display_name: 'AK-47 | Redline (Field-Tested)',
            qty: 1,
            proceeds_cents: 1_500,
          },
        ],
        skipped_groups: [],
        total_proceeds_cents: 1_500,
        wallet_vault_after_cents: 101_500,
      },
      fetchImpl: () => {
        throw new Error('no API expected')
      },
    })
    expect(screen.getByTestId('game-result-actions-empty')).toHaveTextContent(
      /All 1 outcome was auto-sold to VAULT/i,
    )
    expect(screen.getByTestId('game-result-actions-empty')).toHaveTextContent(/auto-sell summary/i)
    expect(screen.queryByRole('button', { name: /Sell/ })).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'List on Market' })).not.toBeInTheDocument()
    expect(fetchMock).not.toHaveBeenCalled()
  })
})
