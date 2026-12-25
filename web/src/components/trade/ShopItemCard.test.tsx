import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { ShopCatalogItem } from '../../api/types'
import type { ShopInstancePick } from '../../lib/shop'
import { ShopItemCard } from './ShopItemCard'

const promoItem: ShopCatalogItem = {
  sku: 'sticker-103_stack',
  base_id: 'sticker-103',
  name: 'Sticker | High',
  base_name: 'Sticker | High',
  image: 'sticker-103.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_rare',
  rarity_name: 'High Grade',
  rarity_color: '#4b69ff',
  collection: null,
  collection_name: null,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  stackable: true,
  floatless: false,
  bulk_purchasable: true,
  kind: 'stackable',
  reference_price_cents: 2000,
  fvm_cents: 1500,
  normal_sale_cents: 2000,
  sale_cents: 1200,
  discount_vs_reference_bps: 4000,
  promo_savings_cents: 800,
  promo: {
    id: 'promo_1',
    kind: 'scheduled',
    sku: 'sticker-103_stack',
    discount_bps: 4000,
    qty_limit: 10,
    qty_sold: 7,
    remaining_qty: 3,
    start_at_ms: 0,
    end_at_ms: 4_600_000,
    active: true,
    promo_available_units: 3,
  },
  promo_id: 'promo_1',
  promo_discount_bps: 4000,
  promo_end_at_ms: 4_600_000,
  promo_ends_in_ms: 3_600_000,
  promo_remaining_qty: 3,
  promo_qty_limit: 10,
  promo_available_units: 3,
  stock_units: 5,
  purchasable_stock_units: 5,
  effective_available_units: 3,
  in_stock: true,
  delivery_lock_ms: 1_800_000,
  tradable: true,
}

const uniqueItem: ShopCatalogItem = {
  ...promoItem,
  sku: 'skin-24736fc09703_fn_normal',
  base_id: 'skin-24736fc09703',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'skin-ak.png',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_mythical_weapon',
  rarity_name: 'Restricted',
  rarity_color: '#8847ff',
  wear: 'fn',
  wear_name: 'Factory New',
  edition: 'normal',
  edition_name: 'Normal',
  stackable: false,
  floatless: false,
  bulk_purchasable: false,
  kind: 'unique_skin_variant',
  reference_price_cents: 60_000,
  fvm_cents: 58_000,
  normal_sale_cents: 56_400,
  sale_cents: 56_400,
  discount_vs_reference_bps: 600,
  promo_savings_cents: 0,
  promo: null,
  promo_id: null,
  promo_discount_bps: null,
  promo_end_at_ms: null,
  promo_ends_in_ms: null,
  promo_remaining_qty: null,
  promo_qty_limit: null,
  promo_available_units: null,
  stock_units: 2,
  purchasable_stock_units: 2,
  effective_available_units: 2,
  in_stock: true,
}

const floatlessItem: ShopCatalogItem = {
  ...uniqueItem,
  sku: 'knife-vanilla_fn_normal',
  base_id: 'knife-vanilla',
  name: '★ Knife',
  base_name: '★ Knife',
  image: 'knife.png',
  category: 'knives',
  category_name: 'Knives',
  rarity: 'rarity_ancient_weapon',
  rarity_name: 'Covert',
  rarity_color: '#eb4b4b',
  kind: 'unique_skin_variant',
  stackable: false,
  floatless: true,
  bulk_purchasable: true,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  reference_price_cents: 11_000,
  fvm_cents: 9_500,
  normal_sale_cents: 10_000,
  sale_cents: 10_000,
  stock_units: 4,
  purchasable_stock_units: 4,
  effective_available_units: 4,
  in_stock: true,
}

const selectedInstance: ShopInstancePick = {
  sku: uniqueItem.sku,
  instance_id: 'inst_house_1',
  expectedUnitPriceCents: 56_400,
  sale_cents: 56_400,
  float_micro: 67_300,
  wear: 'fn',
  pattern_label: 'Blue Gem',
  pattern_tier: 'blue_gem',
  name: uniqueItem.name,
}

describe('ShopItemCard', () => {
  it('renders promo badge, effective availability, countdown and sale price', () => {
    render(
      <ShopItemCard
        item={promoItem}
        selected={false}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByTestId('shop-item-card')).toHaveAttribute('data-sku', 'sticker-103_stack')
    expect(screen.getByText('$12.00')).toBeInTheDocument()
    expect(screen.getByText('Normal $20.00 · save $8.00 each')).toBeInTheDocument()
    expect(screen.getByText('-40%')).toBeInTheDocument()
    expect(screen.getByTestId('shop-promo-availability')).toHaveTextContent(
      '3 of 10 left at promo price',
    )
    expect(screen.getByTestId('shop-promo-availability')).toHaveAttribute(
      'title',
      '3 of 10 left at promo price — $12.00 each',
    )
    expect(screen.getByTestId('shop-promo-countdown')).toHaveTextContent(/ends/)
    expect(screen.getByTestId('shop-promo-countdown')).toHaveTextContent('01:00:00')
  })

  it('never displays raw promo remaining above effective stock', () => {
    render(
      <ShopItemCard
        item={{
          ...promoItem,
          promo_available_units: 2,
          promo: { ...promoItem.promo!, remaining_qty: 99, promo_available_units: 2 },
          stock_units: 5,
          effective_available_units: 2,
        }}
        selected={false}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByTestId('shop-promo-availability')).toHaveTextContent(
      '2 of 10 left at promo price',
    )
    expect(screen.queryByText(/99/)).not.toBeInTheDocument()
  })

  it('shows sold-out state as disabled with no selection action', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    render(
      <ShopItemCard
        item={{
          ...promoItem,
          promo: null,
          promo_id: null,
          promo_discount_bps: null,
          promo_end_at_ms: null,
          promo_available_units: null,
          in_stock: false,
          effective_available_units: 0,
          stock_units: 0,
          purchasable_stock_units: 0,
        }}
        selected={false}
        worldTimeMs={1_000_000}
        onToggle={onToggle}
      />,
    )
    expect(screen.getAllByText('Sold out').length).toBeGreaterThan(0)
    const button = screen.getByRole('button', { name: /Add.*Sticker \| High/ })
    expect(button).toBeDisabled()
    await user.click(button)
    expect(onToggle).not.toHaveBeenCalled()
  })

  it('lets a selected sold-out stack card be toggled off and a selected unique card reopen its picker', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const soldOutStack = {
      ...promoItem,
      in_stock: false,
      effective_available_units: 0,
      stock_units: 0,
      purchasable_stock_units: 0,
    }
    const { rerender } = render(
      <ShopItemCard
        item={soldOutStack}
        selected
        selectedQty={1}
        worldTimeMs={1_000_000}
        onToggle={onToggle}
      />,
    )
    const stackToggle = screen
      .getByTestId('shop-item-card')
      .querySelector('button[aria-pressed]') as HTMLButtonElement
    expect(stackToggle).toBeEnabled()
    await user.click(stackToggle)
    expect(onToggle).toHaveBeenCalledTimes(1)

    rerender(
      <ShopItemCard
        item={{ ...uniqueItem, in_stock: false, effective_available_units: 0, stock_units: 0 }}
        selected
        selectedInstance={selectedInstance}
        worldTimeMs={1_000_000}
        onToggle={onToggle}
      />,
    )
    const change = screen.getByRole('button', {
      name: /Change instance — AK-47 \| Redline/,
    })
    expect(change).toBeEnabled()
    await user.click(change)
    expect(onToggle).toHaveBeenCalledTimes(2)
  })

  it('renders stack quantity stepper when selected and reports quantity changes', async () => {
    const user = userEvent.setup()
    const onQtyChange = vi.fn()
    render(
      <ShopItemCard
        item={promoItem}
        selected
        selectedQty={2}
        maxQty={3}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
        onQtyChange={onQtyChange}
      />,
    )
    const input = screen.getByLabelText('Sticker | High quantity')
    expect(input).toHaveValue('2')
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 3')
    await user.click(screen.getByRole('button', { name: /Increase sticker \| high quantity/i }))
    expect(onQtyChange).toHaveBeenCalledWith(3)
  })

  it('opens the instance picker for unique SKUs and shows the selected instance details', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const { rerender } = render(
      <ShopItemCard
        item={uniqueItem}
        selected={false}
        worldTimeMs={1_000_000}
        onToggle={onToggle}
      />,
    )
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent(
      'Choose a concrete house instance',
    )
    await user.click(screen.getByRole('button', { name: /Choose instance — AK-47 \| Redline/ }))
    expect(onToggle).toHaveBeenCalledTimes(1)

    rerender(
      <ShopItemCard
        item={uniqueItem}
        selected
        selectedInstance={selectedInstance}
        worldTimeMs={1_000_000}
        onToggle={onToggle}
      />,
    )
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('Instance FN · 0.0673')
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('Blue Gem')
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('$564.00 selected')
    expect(screen.getByRole('button', { name: /Change instance — AK-47 \| Redline/ })).toBeInTheDocument()
  })

  it('renders floatless bulk items as quantity stepper cards without an instance picker', async () => {
    const user = userEvent.setup()
    const onQtyChange = vi.fn()
    const { rerender } = render(
      <ShopItemCard
        item={floatlessItem}
        selected={false}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
      />,
    )
    const card = screen.getByTestId('shop-item-card')
    expect(card.querySelector('button[aria-pressed]')).toBeTruthy()
    expect(screen.queryByTestId('shop-instance-selection')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Choose instance/ })).not.toBeInTheDocument()
    expect(card).toHaveTextContent('Bulk')
    expect(card).not.toHaveTextContent('0.0000')

    rerender(
      <ShopItemCard
        item={floatlessItem}
        selected
        selectedQty={2}
        maxQty={4}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
        onQtyChange={onQtyChange}
      />,
    )
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 4')
    expect(screen.getByLabelText('★ Knife quantity')).toHaveValue('2')
    await user.click(screen.getByRole('button', { name: /Increase ★ knife quantity/i }))
    expect(onQtyChange).toHaveBeenCalledWith(3)

    rerender(
      <ShopItemCard
        item={{ ...floatlessItem, effective_available_units: 0, in_stock: false }}
        selected
        selectedQty={2}
        maxQty={0}
        worldTimeMs={1_000_000}
        onToggle={vi.fn()}
        onQtyChange={onQtyChange}
      />,
    )
    expect(screen.queryByTestId('shop-selected-qty')).not.toBeInTheDocument()
    expect(screen.queryByLabelText('★ Knife quantity')).not.toBeInTheDocument()
  })
})
