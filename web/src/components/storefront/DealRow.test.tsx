import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { CampaignItemView, DealSectionView } from '../../api/types'
import { DealRow } from './DealRow'

function item(overrides: Partial<CampaignItemView> = {}): CampaignItemView {
  return {
    sku: 'skin-ak47-redline_ft_normal',
    base_id: 'skin-ak47-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin-redline.png',
    category: 'rifles',
    rarity: 'rarity_legendary_weapon',
    collection: null,
    stackable: false,
    reference_price_cents: 2000,
    fvm_cents: 1900,
    price_cents: 1900,
    sale_price_cents: 1500,
    discount_bps: 2500,
    promo_id: 'promo_1',
    promo_discount_bps: 2500,
    stock_units: 3,
    promo_remaining: 3,
    ...overrides,
  }
}

function section(items: CampaignItemView[]): DealSectionView {
  return {
    id: 'best_deals',
    title: 'Best Deals',
    subtitle: 'Deepest real promo discounts.',
    badge: 'TOP DISCOUNTS',
    kind: 'best_deals',
    theme: 'best_deals',
    accent: '#f97316',
    gradient: 'linear-gradient(135deg,#f97316,#ef4444)',
    campaign_id: null,
    cta: {
      label: 'View all',
      link: '/vault?promo_only=true&sort=discount',
      filter: {
        categories: [],
        category: null,
        collection: null,
        promo_only: true,
        max_price_cents: null,
        sort: 'discount',
      },
    },
    items,
    total: items.length,
  }
}

describe('DealRow', () => {
  it('omits the default Normal edition from card variant lines', async () => {
    const onViewItem = vi.fn()
    const user = userEvent.setup()
    render(
      <DealRow
        section={section([
          item(),
          item({
            sku: 'skin-ak47-redline_mw_stattrak',
            name: 'AK-47 | Redline StatTrak',
            promo_id: null,
            promo_remaining: 0,
          }),
        ])}
        onShopLink={vi.fn()}
        onViewItem={onViewItem}
      />,
    )

    expect(screen.getByText('FT')).toBeInTheDocument()
    expect(screen.getByText('MW · StatTrak™')).toBeInTheDocument()
    expect(screen.queryByText(/Normal/)).not.toBeInTheDocument()

    const cardButton = screen.getByText('AK-47 | Redline').closest('button')
    expect(cardButton).not.toBeNull()
    await user.click(cardButton!)
    expect(onViewItem).toHaveBeenCalledWith(expect.objectContaining({ sku: 'skin-ak47-redline_ft_normal' }))
  })
})
