import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { GAME_NOW, jsonResponse, makeInventoryItem, makeStackInventoryItem } from '../../test/gamesFixtures'
import {
  UpgraderItemPicker,
  type UpgraderStakeSelection,
} from './UpgraderItemPicker'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function mockInventory(items: InventoryItem[]) {
  const fetchMock = vi.fn(async () =>
    jsonResponse({
      items,
      groups: [],
      total: items.length,
      revision: 3,
      world_time_ms: GAME_NOW,
    }),
  )
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

function renderPicker(
  items: InventoryItem[],
  onChange?: (value: UpgraderStakeSelection) => void,
  worldTimeMs?: number,
) {
  mockInventory(items)
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  function Harness() {
    const [value, setValue] = useState<UpgraderStakeSelection>({
      instance_ids: [],
      stacks: [],
    })
    return (
      <UpgraderItemPicker
        value={value}
        onChange={(next) => {
          setValue(next)
          onChange?.(next)
        }}
        worldTimeMs={worldTimeMs}
      />
    )
  }
  render(
    <QueryClientProvider client={client}>
      <Harness />
    </QueryClientProvider>,
  )
}

describe('UpgraderItemPicker', () => {
  it('disables locked, promo, escrow and collateral items with reasons', async () => {
    renderPicker([
      makeInventoryItem(),
      makeInventoryItem({
        id: 'inst_locked',
        instance_id: 'inst_locked',
        name: 'Locked Skin',
        locked: true,
        status: 'locked',
      }),
      makeInventoryItem({
        id: 'inst_promo',
        instance_id: 'inst_promo',
        name: 'Promo Skin',
        promo_purchase: true,
      }),
      makeInventoryItem({
        id: 'inst_listed',
        instance_id: 'inst_listed',
        name: 'Listed Skin',
        status: 'listed',
        escrow_order_id: 'ord_1',
      }),
      makeInventoryItem({
        id: 'inst_collateral',
        instance_id: 'inst_collateral',
        name: 'Collateral Skin',
        lock_kind: 'collateral',
      }),
    ])
    await waitFor(() => {
      expect(screen.getAllByTestId('upgrader-inventory-item')).toHaveLength(5)
    })
    expect(screen.getByRole('checkbox', { name: /\(instance #1\)$/ })).toBeEnabled()
    for (const [id, pattern] of [
      ['inst_locked', /Locked/i],
      ['inst_promo', /Promo purchase/i],
      ['inst_listed', /Escrow/i],
      ['inst_collateral', /collateral/i],
    ] as const) {
      const row = screen
        .getAllByTestId('upgrader-inventory-item')
        .find((node) => node.getAttribute('data-item-id') === id)!
      expect(within(row).getByRole('checkbox')).toBeDisabled()
      expect(row).toHaveTextContent(pattern)
    }
  })

  it('keeps Market-only locks stakeable while Vault/Trade locks stay disabled', async () => {
    const now = GAME_NOW
    renderPicker([
      makeInventoryItem({
        id: 'inst_market',
        instance_id: 'inst_market',
        name: 'Market Locked Skin',
        locked: true,
        lock_scope: 'market',
        locked_market: true,
        locked_non_market: false,
        unlock_at_ms: now + 3_600_000,
        status: 'locked',
      }),
      makeInventoryItem({
        id: 'inst_vault',
        instance_id: 'inst_vault',
        name: 'Vault Locked Skin',
        locked: true,
        lock_scope: 'non_market',
        locked_market: false,
        locked_non_market: true,
        unlock_at_ms: now + 3_600_000,
        status: 'locked',
      }),
    ])
    await waitFor(() => {
      expect(screen.getAllByTestId('upgrader-inventory-item')).toHaveLength(2)
    })
    expect(screen.getByRole('checkbox', { name: /\(instance #market\)$/ })).toBeEnabled()
    const marketRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_market')!
    expect(marketRow).toHaveTextContent(/Locked on Market/)
    expect(screen.getByRole('checkbox', { name: /\(instance #vault\)$/ })).toBeDisabled()
    const vaultRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_vault')!
    expect(vaultRow).toHaveTextContent(/Locked on Vault\/Trade/)
  })

  it('treats expired cached Vault/Trade locks as inert when world time is supplied', async () => {
    const now = GAME_NOW
    renderPicker(
      [
        makeInventoryItem({
          id: 'inst_expired',
          instance_id: 'inst_expired',
          name: 'Expired Lock Skin',
          locked: true,
          lock_scope: 'non_market',
          locked_market: false,
          locked_non_market: true,
          unlock_at_ms: now - 1_000,
          status: 'locked',
        }),
      ],
      undefined,
      now,
    )
    await waitFor(() => {
      expect(screen.getAllByTestId('upgrader-inventory-item')).toHaveLength(1)
    })
    const row = screen.getByTestId('upgrader-inventory-item')
    expect(within(row).getByRole('checkbox')).toBeEnabled()
    expect(row).not.toHaveTextContent(/Locked/)
    expect(row).not.toHaveTextContent(/No eligible units/)
  })

  it('caps unique and stack units at 20 and emits the exact selected payload shape', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    const instances = Array.from({ length: 19 }, (_, index) =>
      makeInventoryItem({
        id: `inst_${index + 1}`,
        instance_id: `inst_${index + 1}`,
        name: `Skin ${index + 1}`,
        sku: `skin-${index + 1}_ft_normal`,
        unit_value_cents: 1_000,
        value_cents: 1_000,
      }),
    )
    const stack = makeStackInventoryItem({
      id: 'stk_1',
      stack_id: 'stk_1',
      sku: 'sticker-34_stack',
      name: 'Mystery Sticker',
      qty: 25,
      unit_value_cents: 200,
      value_cents: 5_000,
    })
    renderPicker([...instances, stack], onChange)
    await waitFor(() => {
      expect(screen.getAllByTestId('upgrader-inventory-item')).toHaveLength(20)
    })

    await user.click(screen.getByRole('checkbox', { name: /\(instance #1\)$/ }))
    expect(onChange).toHaveBeenLastCalledWith({
      instance_ids: ['inst_1'],
      stacks: [],
    })

    const stackInput = screen.getByRole('spinbutton', { name: /Mystery Sticker/i })
    await user.clear(stackInput)
    await user.type(stackInput, '25')
    // Typing is clamped to the remaining 19 units (20 total cap).
    expect(stackInput).toHaveValue(19)
    expect(onChange).toHaveBeenLastCalledWith({
      instance_ids: ['inst_1'],
      stacks: [{ sku: 'sticker-34_stack', qty: 19 }],
    })
    expect(screen.getByTestId('upgrader-stake-units')).toHaveTextContent('20 / 20 units')
    expect(screen.getByRole('checkbox', { name: /\(instance #2\)$/ })).toBeDisabled()

    const selected = screen.getByTestId('upgrader-selected-stake')
    expect(selected).toHaveTextContent('Skin 1')
    expect(selected).toHaveTextContent('$10.00')
    expect(selected).toHaveTextContent('Mystery Sticker')
    expect(selected).toHaveTextContent('×19')
    expect(selected).toHaveTextContent('$2.00')
    expect(selected).toHaveTextContent('$38.00')

    await user.click(screen.getByRole('button', { name: 'Clear selection' }))
    expect(onChange).toHaveBeenLastCalledWith({ instance_ids: [], stacks: [] })
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent(/No stake selected/i)
  })

  it('shows empty state when inventory has no eligible stake items', async () => {
    renderPicker([
      makeInventoryItem({
        id: 'inst_locked',
        instance_id: 'inst_locked',
        locked: true,
        status: 'locked',
      }),
      makeInventoryItem({
        id: 'inst_promo',
        instance_id: 'inst_promo',
        promo_purchase: true,
      }),
    ])
    const empty = await screen.findByTestId('upgrader-item-empty-state')
    expect(empty).toHaveTextContent(/No eligible stake items/i)
    expect(empty).toHaveTextContent(/locked/i)
    expect(empty).toHaveTextContent(/promo/i)
  })
})
