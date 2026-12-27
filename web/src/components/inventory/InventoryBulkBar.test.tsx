import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { InventoryItem } from '../../api/types'
import { NON_TRADABLE_REASON } from '../../lib/tradability'
import { InventoryBulkBar } from './InventoryBulkBar'

function entry(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak-redline_ft_normal',
    base_id: 'skin-ak-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin-ak.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_200,
    unit_value_cents: 1_200,
    pnl_cents: 200,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: 'locker_1',
    tags: [],
    provenance_eligible: false,
    ...overrides,
  }
}

describe('InventoryBulkBar non-tradable guards', () => {
  it('disables trading actions with an accessible reason while keeping move and container actions available', async () => {
    const user = userEvent.setup()
    const handlers = {
      onSellToMarket: vi.fn(),
      onSellToVault: vi.fn(),
      onList: vi.fn(),
      onExchange: vi.fn(),
      onUseInTradeUp: vi.fn(),
      onAddToBasket: vi.fn(),
      onMove: vi.fn(),
      onOpenContainers: vi.fn(),
      onCancelOrders: vi.fn(),
    }
    const key = entry({
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: 'key-cs20_stack',
      name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      qty: 3,
      tradable: false,
    })
    const tradable = entry({ id: 'inst_ok', instance_id: 'inst_ok' })

    render(
      <InventoryBulkBar
        selectedEntries={[key, tradable]}
        displayedCount={2}
        onSelectAllFiltered={vi.fn()}
        onClear={vi.fn()}
        {...handlers}
      />,
    )

    for (const name of [
      'Sell to Market',
      'Sell to VAULT730',
      'List on Market',
      'Exchange',
      'Use in Trade-Up',
      'Add to basket',
    ]) {
      expect(screen.getByRole('button', { name })).toBeDisabled()
    }
    expect(screen.getByRole('button', { name: 'Move to locker' })).toBeEnabled()
    expect(screen.getByRole('note')).toHaveTextContent(NON_TRADABLE_REASON)

    await user.click(screen.getByRole('button', { name: 'Sell to VAULT730' }))
    expect(handlers.onSellToVault).not.toHaveBeenCalled()
    await user.click(screen.getByRole('button', { name: 'Move to locker' }))
    expect(handlers.onMove).toHaveBeenCalledWith([key, tradable])
  })

  it('keeps trading actions enabled for tradable-only selections (including missing tradable flag fixtures)', () => {
    const tradable = entry({ id: 'inst_ok', instance_id: 'inst_ok' })
    render(
      <InventoryBulkBar
        selectedEntries={[tradable]}
        displayedCount={1}
        onSelectAllFiltered={vi.fn()}
        onClear={vi.fn()}
        onSellToMarket={vi.fn()}
        onSellToVault={vi.fn()}
        onList={vi.fn()}
        onMove={vi.fn()}
        onOpenContainers={vi.fn()}
        onExchange={vi.fn()}
        onUseInTradeUp={vi.fn()}
        onCancelOrders={vi.fn()}
        onAddToBasket={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Add to basket' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toHaveAttribute(
      'aria-keyshortcuts',
      'Alt+L',
    )
    expect(screen.getByRole('button', { name: 'Move to locker' })).toHaveAttribute(
      'aria-keyshortcuts',
      'Alt+M',
    )
    expect(screen.getByTestId('bulk-shortcuts')).toHaveTextContent(/Ctrl\/⌘\+A/)
    expect(screen.getByTestId('bulk-shortcuts')).toHaveTextContent(/Esc clear selection/)
    expect(screen.queryByRole('note')).not.toBeInTheDocument()
  })

  it('enables List on Market and Add to basket for multi-SKU selections and calls the modal handlers', async () => {
    const user = userEvent.setup()
    const onList = vi.fn()
    const onAddToBasket = vi.fn()
    const onSellToMarket = vi.fn()
    const selected = [
      entry({ id: 'inst_ok', instance_id: 'inst_ok' }),
      entry({
        id: 'inst_second',
        instance_id: 'inst_second',
        sku: 'sticker-34_stack',
        base_id: 'sticker-34',
        name: 'Sticker | Banana',
        qty: 2,
      }),
    ]
    render(
      <InventoryBulkBar
        selectedEntries={selected}
        displayedCount={2}
        onSelectAllFiltered={vi.fn()}
        onClear={vi.fn()}
        onSellToMarket={onSellToMarket}
        onSellToVault={vi.fn()}
        onList={onList}
        onMove={vi.fn()}
        onOpenContainers={vi.fn()}
        onExchange={vi.fn()}
        onUseInTradeUp={vi.fn()}
        onCancelOrders={vi.fn()}
        onAddToBasket={onAddToBasket}
      />,
    )
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Add to basket' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'List on Market' }))
    expect(onList).toHaveBeenCalledWith(selected)
    await user.click(screen.getByRole('button', { name: 'Add to basket' }))
    expect(onAddToBasket).toHaveBeenCalledWith(selected)
    expect(onSellToMarket).not.toHaveBeenCalled()
  })
})


describe('InventoryBulkBar platform lock matrix', () => {
  const now = 1_766_210_000_000
  const unlock = now + 60 * 60_000
  const handlers = {
    onSelectAllFiltered: vi.fn(),
    onClear: vi.fn(),
    onSellToMarket: vi.fn(),
    onSellToVault: vi.fn(),
    onList: vi.fn(),
    onMove: vi.fn(),
    onOpenContainers: vi.fn(),
    onExchange: vi.fn(),
    onUseInTradeUp: vi.fn(),
    onCancelOrders: vi.fn(),
    onAddToBasket: vi.fn(),
  }
  function renderBar(selectedEntries: InventoryItem[], worldTimeMs = now) {
    return render(
      <InventoryBulkBar
        selectedEntries={selectedEntries}
        worldTimeMs={worldTimeMs}
        displayedCount={selectedEntries.length}
        {...handlers}
      />,
    )
  }

  it('disables only Market actions for a Market-only lock and keeps Vault/Trade actions enabled', () => {
    renderBar([
      entry({
        locked: true,
        lock_scope: 'market',
        locked_market: true,
        locked_non_market: false,
        unlock_at_ms: unlock,
        status: 'locked',
      }),
    ])
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add to basket' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeEnabled()
  })

  it('disables only Vault/Trade actions for a Vault/Trade-only lock', () => {
    renderBar([
      entry({
        locked: true,
        lock_scope: 'non_market',
        locked_market: false,
        locked_non_market: true,
        unlock_at_ms: unlock,
        status: 'locked',
      }),
    ])
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'List on Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Add to basket' })).toBeEnabled()
  })

  it('blocks all venue actions for legacy Both locks but treats expired locks as inert', () => {
    const legacy = entry({ locked: true, unlock_at_ms: unlock, status: 'locked' })
    const { rerender } = renderBar([legacy])
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeDisabled()

    rerender(
      <InventoryBulkBar
        selectedEntries={[
          entry({
            locked: true,
            lock_scope: 'both',
            locked_market: true,
            locked_non_market: true,
            unlock_at_ms: now - 1,
            status: 'locked',
          }),
        ]}
        worldTimeMs={now}
        displayedCount={1}
        {...handlers}
      />,
    )
    expect(screen.getByRole('button', { name: 'Sell to Market' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Sell to VAULT730' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Exchange' })).toBeEnabled()
  })
})
