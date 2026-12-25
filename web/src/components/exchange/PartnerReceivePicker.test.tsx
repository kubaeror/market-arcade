import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary, PartnerInventoryItem } from '../../api/types'
import { PartnerReceivePicker } from './PartnerReceivePicker'

const hoisted = vi.hoisted(() => ({
  lookup: new Map<string, MarketItemSummary>(),
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => hoisted.lookup,
}))

const sticker: PartnerInventoryItem = {
  kind: 'stack',
  instance_id: null,
  sku: 'sticker-34_stack',
  qty: 4,
  float_micro: null,
  wear: null,
  edition: null,
  pattern_tier: null,
  sticker_count: 0,
  fvm_cents: 33,
  partner_value_cents: 30,
}

const rifle: PartnerInventoryItem = {
  kind: 'instance',
  instance_id: 'inst_2',
  sku: 'skin-ak47-redline_fn',
  qty: 1,
  float_micro: 67_300,
  wear: 'fn',
  edition: 'normal',
  pattern_tier: null,
  sticker_count: 1,
  fvm_cents: 1_500,
  partner_value_cents: 1_400,
}

describe('PartnerReceivePicker', () => {
  beforeEach(() => {
    hoisted.lookup = new Map([
      [
        sticker.sku,
        {
          sku: sticker.sku,
          name: 'Sticker | Banana',
          image: 'sticker-34.png',
          category: 'stickers',
          category_name: 'Stickers',
          rarity_name: 'Consumer Grade',
          rarity_color: '#b0c3d9',
        } as MarketItemSummary,
      ],
      [
        rifle.sku,
        {
          sku: rifle.sku,
          name: 'AK-47 | Redline',
          image: 'skin-ak47-redline.png',
          category: 'rifles',
          category_name: 'Rifles',
          rarity_name: 'Classified',
          rarity_color: '#d32ce6',
        } as MarketItemSummary,
      ],
    ])
  })

  it('derives category filters from catalog lookup and filters rows', async () => {
    const user = userEvent.setup()
    render(
      <PartnerReceivePicker
        items={[sticker, rifle]}
        selection={{ instances: [], stacks: [] }}
        onChange={vi.fn()}
      />,
    )
    expect(screen.getAllByTestId('item-row')).toHaveLength(2)
    await user.selectOptions(screen.getByLabelText('Filter by category'), 'stickers')
    expect(screen.getByTestId('item-row')).toHaveTextContent('Sticker | Banana')
    expect(screen.queryByText('AK-47 | Redline')).not.toBeInTheDocument()

    await user.type(screen.getByPlaceholderText('Search partner items…'), 'zzz')
    expect(screen.getByText(/No partner items match/)).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Clear filters' }))
    expect(screen.getAllByTestId('item-row')).toHaveLength(2)
  })

  it('emits instance toggles and stack quantity changes', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <PartnerReceivePicker
        items={[sticker, rifle]}
        selection={{ instances: [], stacks: [] }}
        onChange={onChange}
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Add AK-47 | Redline' }))
    expect(onChange).toHaveBeenLastCalledWith({ instances: ['inst_2'], stacks: [] })

    const qty = screen.getByLabelText('Sticker | Banana quantity')
    await user.clear(qty)
    await user.type(qty, '2')
    await user.tab()
    expect(onChange).toHaveBeenLastCalledWith({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
    })
  })

  it('hides non-tradable partner items and explains the exclusion', () => {
    const items = [
      {
        kind: 'stack',
        instance_id: null,
        sku: 'sticker-34_stack',
        qty: 3,
        partner_value_cents: 100,
        fvm_cents: 90,
        sticker_count: 0,
      },
      {
        kind: 'stack',
        instance_id: null,
        sku: 'key-cs20_stack',
        qty: 2,
        partner_value_cents: 100,
        fvm_cents: 90,
        sticker_count: 0,
        tradable: false,
      },
    ] as unknown as PartnerInventoryItem[]
    render(
      <PartnerReceivePicker
        items={items}
        selection={{ instances: [], stacks: [] }}
        onChange={vi.fn()}
      />,
    )
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable partner item hidden/i)
    expect(screen.queryByText(/CS20 Case Key/i)).not.toBeInTheDocument()
  })
})
