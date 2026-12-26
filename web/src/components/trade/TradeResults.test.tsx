import { useState } from 'react'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { TradeInventoryItem } from '../../api/types'
import type { ItemSelection } from '../../lib/items'
import { setSelectionStackQty } from '../../lib/items'
import { TradeResults } from './TradeResults'

function tradeItem(overrides: Partial<TradeInventoryItem>): TradeInventoryItem {
  return {
    kind: 'instance',
    instance_id: 'inst_1',
    base_id: 'skin-ak-redline',
    sku: 'skin-ak-redline_ft_normal',
    qty: 1,
    name: 'AK-47 | Redline (Field-Tested)',
    base_name: 'AK-47 | Redline',
    image: 'skin-ak.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_classified_weapon',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_tier: null,
    pattern_label: null,
    pattern_seed: 1,
    float_micro: 150_000,
    floatless: false,
    stickers: [],
    sticker_count: 0,
    fvm_cents: 1_000,
    reference_price_cents: 1_100,
    partner_value_cents: 1_000,
    discount_vs_reference_bps: 500,
    below_steam: true,
    unlock_at_ms: null,
    locked: false,
    lock_scope: null,
    locked_market: false,
    locked_non_market: false,
    lock_kind: null,
    ...overrides,
  }
}

const offers = [
  tradeItem({
    instance_id: 'inst_expensive',
    partner_value_cents: 300,
    fvm_cents: 300,
    float_micro: 300_000,
  }),
  tradeItem({
    instance_id: 'inst_cheap',
    partner_value_cents: 100,
    fvm_cents: 100,
    float_micro: 100_000,
  }),
  tradeItem({
    instance_id: 'inst_mid',
    partner_value_cents: 200,
    fvm_cents: 200,
    float_micro: 200_000,
  }),
]

function Harness({
  items = offers,
  onSelection,
}: {
  items?: TradeInventoryItem[]
  onSelection?: (selection: ItemSelection) => void
}) {
  const [receive, setReceive] = useState<ItemSelection>({ instances: [], stacks: [] })
  const updateReceive = (next: ItemSelection) => {
    setReceive(next)
    onSelection?.(next)
  }
  return (
    <MemoryRouter>
      <TradeResults
        items={items}
        receive={receive}
        setReceive={updateReceive}
        worldTimeMs={1_766_210_000_000}
        onToggleItem={(item) => {
          if (item.kind === 'instance') {
            const id = item.instance_id ?? ''
            updateReceive({
              ...receive,
              instances: receive.instances.includes(id)
                ? receive.instances.filter((entry) => entry !== id)
                : [...receive.instances, id],
            })
          } else {
            const qty = receive.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
            updateReceive(
              setSelectionStackQty(receive, item.sku, qty > 0 ? 0 : item.qty, item.qty),
            )
          }
        }}
        loading={false}
        error={null}
        hasData
        isFetching={false}
        onRetry={vi.fn()}
        total={items.length}
        page={1}
        totalPages={1}
        onPage={vi.fn()}
        onResetFilters={vi.fn()}
      />
    </MemoryRouter>
  )
}

describe('TradeResults grouped receive offers', () => {
  it('aggregates duplicate unique SKU offers into one group card and expands concrete instances', async () => {
    const user = userEvent.setup()
    render(<Harness />)
    expect(screen.getAllByTestId('trade-item-card')).toHaveLength(1)
    expect(screen.getAllByTestId('trade-group-card')).toHaveLength(1)
    expect(screen.getByTestId('trade-item-card')).toHaveTextContent('AK-47 | Redline (Field-Tested)')
    expect(screen.getByTestId('trade-item-card')).toHaveTextContent('×3')
    expect(screen.queryByText(/skin-ak-redline|inst_cheap/)).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Show 3 instances/i }))
    const rows = screen.getAllByTestId('trade-group-instance-row')
    expect(rows).toHaveLength(3)
    expect(rows.map((row) => row.getAttribute('data-instance-id'))).toEqual([
      'inst_expensive',
      'inst_cheap',
      'inst_mid',
    ])
    expect(within(rows[0]!).getByRole('checkbox')).toBeInTheDocument()
  })

  it('partial receive selection sends exact cheapest instance ids', async () => {
    const user = userEvent.setup()
    const selections: ItemSelection[] = []
    render(<Harness onSelection={(selection) => selections.push(selection)} />)

    await user.click(screen.getByRole('button', { name: /Add.*AK-47 \| Redline/ }))
    expect(selections[selections.length - 1]?.instances.slice().sort()).toEqual([
      'inst_cheap',
      'inst_expensive',
      'inst_mid',
    ])

    const qtyInput = screen.getByLabelText('AK-47 | Redline (Field-Tested) quantity')
    await user.clear(qtyInput)
    await user.type(qtyInput, '2')
    expect(selections[selections.length - 1]?.instances.slice().sort()).toEqual([
      'inst_cheap',
      'inst_mid',
    ])
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 2 of 3')
  })

  it('keeps stack receive controls unchanged alongside group cards', async () => {
    const user = userEvent.setup()
    const stack = tradeItem({
      kind: 'stack',
      instance_id: null,
      sku: 'sticker-34_stack',
      name: 'Sticker | Banana',
      qty: 5,
      partner_value_cents: 33,
      fvm_cents: 33,
      float_micro: null,
    })
    const selections: ItemSelection[] = []
    render(
      <Harness
        items={[stack, ...offers]}
        onSelection={(selection) => selections.push(selection)}
      />,
    )
    expect(screen.getAllByTestId('trade-item-card')).toHaveLength(2)
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana/ }))
    expect(selections[selections.length - 1]?.stacks).toEqual([
      { sku: 'sticker-34_stack', qty: 5 },
    ])
  })
})
