import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { PromoView, VaultItemSummary } from '../../api/types'
import { FlashDealsStrip } from './FlashDealsStrip'

const promo: PromoView = {
  id: 'promo_1',
  kind: 'flash',
  sku: 'sticker-34_stack',
  discount_bps: 2_500,
  qty_limit: 20,
  qty_sold: 4,
  remaining_qty: 16,
  start_at_ms: 1,
  end_at_ms: 1_766_210_000_000,
  active: true,
  promo_available_units: 3,
}

function item(overrides: Partial<VaultItemSummary> = {}): VaultItemSummary {
  return {
    sku: 'sticker-34_stack',
    base_id: 'sticker-34',
    name: 'Sticker | Banana',
    base_name: 'Sticker | Banana',
    category: 'stickers',
    category_name: 'Stickers',
    rarity: 'rarity_common',
    rarity_name: 'Consumer Grade',
    rarity_color: '#b0c3d9',
    collection: null,
    collection_name: null,
    wear: null,
    wear_name: null,
    edition: null,
    kind: 'stackable',
    stackable: true,
    floatless: false,
    bulk_purchasable: true,
    image: 'sticker-34.webp',
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'none',
    provenance_eligible: false,
    reference_price_cents: 100,
    fvm_cents: 99,
    sale_cents: 48,
    buyback_cents: 30,
    buyback_available: true,
    stock_units: 3,
    soft_cap_units: 5,
    hard_cap_units: 10,
    target_units_micro: 4_000_000,
    stock_health_bps: 7_500,
    days_of_supply: 2,
    intake_state: 'open',
    category_state: 'open',
    demand_score_bps: 10_000,
    demand_label: 'steady',
    promo,
    promo_available_units: 3,
    discount_vs_reference_bps: 5_151,
    promo_purchase: true,
    tradable: true,
    ...overrides,
  }
}

describe('FlashDealsStrip', () => {
  it('shows effective promo units and sold-out state instead of raw remaining', () => {
    render(
      <MemoryRouter>
        <FlashDealsStrip
          worldTimeMs={1_766_200_000_000}
          items={[
            item(),
            item({
              sku: 'sticker-35_stack',
              name: 'Sticker | Sold Out',
              stock_units: 0,
              promo_available_units: 0,
              promo: { ...promo, id: 'promo_2', sku: 'sticker-35_stack', promo_available_units: 0 },
            }),
            item({
              sku: 'key-cs20_stack',
              name: 'CS20 Key',
              category: 'keys',
              tradable: false,
              promo_available_units: 99,
              promo: { ...promo, id: 'promo_key', sku: 'key-cs20_stack', promo_available_units: 99 },
            }),
          ]}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('3 of 20 left at promo price')).toBeInTheDocument()
    expect(screen.queryByText(/16 of 20/)).not.toBeInTheDocument()
    expect(screen.getByText('Promo sold out')).toBeInTheDocument()
    expect(screen.queryByText('CS20 Key')).not.toBeInTheDocument()
    expect(screen.getByTitle(/3 of 20 left at promo price — \$0\.48 each/)).toBeInTheDocument()
    const allocation = screen.getAllByRole('progressbar')[0]
    expect(allocation).toHaveAttribute('aria-valuenow', '4')
    expect(allocation).toHaveAttribute('aria-valuemax', '20')
    expect(allocation.getAttribute('title')).toMatch(
      /Promo allocation progress: 4 of 20 sold \(3 currently purchasable\)/,
    )
  })
})
