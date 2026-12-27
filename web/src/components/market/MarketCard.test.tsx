import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary } from '../../api/types'
import { BasketProvider } from '../../context/BasketContext'
import { useBasket } from '../../context/basket'
import { ToastProvider } from '../ui/ToastProvider'
import { MarketCard } from './MarketCard'

const baseItem: MarketItemSummary = {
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
  image: 'sticker-34.webp',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: false,
  min_float_micro: null,
  max_float_micro: null,
  seed_price_cents: 90,
  reference_price_cents: 120,
  fvm_cents: 90,
  confidence_bps: 8_000,
  last_price_cents: null,
  best_bid_cents: 88,
  best_bid_qty: 4,
  best_ask_cents: 100,
  best_ask_qty: 5,
  mid_cents: 94,
  spread_bps: null,
  change_24h_bps: null,
  change_7d_bps: null,
  volume_24h_qty: 10,
  volume_24h_gross_cents: 1_000,
  sparkline: [],
  discount_vs_reference_bps: 1_000,
  demand: { score_bps: 10_000, label: 'steady' },
  preview_float_micro: null,
  preview_wear: null,
  preview_edition: null,
  preview_stickers: [],
  promo_purchase: false,
}

function BasketProbe() {
  const basket = useBasket()
  return <output data-testid="basket-legs">{JSON.stringify(basket.items.map((item) => item.leg))}</output>
}

function renderCard(item: MarketItemSummary) {
  return render(
    <MemoryRouter>
      <ToastProvider>
        <BasketProvider profileId="p_market_card">
          <MarketCard item={item} watched={false} onToggleWatch={vi.fn()} />
          <BasketProbe />
        </BasketProvider>
      </ToastProvider>
    </MemoryRouter>,
  )
}

describe('MarketCard quick quantity selector', () => {
  it('changes stackable qty and sends the selected qty to Buy and basket with USD totals', async () => {
    const user = userEvent.setup()
    localStorage.clear()
    renderCard(baseItem)
    const card = screen.getByTestId('market-card')
    const slider = within(card).getByRole('slider', { name: 'Sticker | Banana quantity slider' })
    expect(slider).toHaveAttribute('min', '1')
    expect(slider).toHaveAttribute('max', '5')
    expect(slider).toHaveValue('1')
    expect(within(card).getByTestId('market-qty-readout')).toHaveAttribute('aria-live', 'polite')
    fireEvent.change(slider, { target: { value: '3' } })
    expect(within(card).getByTestId('market-qty-readout')).toHaveTextContent('×3')
    expect(within(card).getByRole('button', { name: /Buy ×3/ })).toHaveTextContent('$3.00')
    expect(within(card).queryByText('300')).not.toBeInTheDocument()

    await user.click(within(card).getByRole('button', { name: /Buy ×3/ }))
    expect(JSON.parse(screen.getByTestId('basket-legs').textContent ?? '[]')).toEqual([
      { kind: 'limit', side: 'buy', sku: 'sticker-34_stack', price_cents: 100, qty: 3 },
    ])

    await user.click(within(card).getByRole('button', { name: 'Add Sticker | Banana to basket' }))
    expect(JSON.parse(screen.getByTestId('basket-legs').textContent ?? '[]')).toEqual([
      { kind: 'limit', side: 'buy', sku: 'sticker-34_stack', price_cents: 100, qty: 6 },
    ])
    await waitFor(() =>
      expect(localStorage.getItem('vault_basket_p_market_card') ?? '').toContain('"qty":6'),
    )
  })

  it('shows the selector on floatless bulk uniques and clamps when ask depth shrinks or disappears', () => {
    localStorage.clear()
    const floatless: MarketItemSummary = {
      ...baseItem,
      sku: 'knife-vanilla_fn_normal',
      name: '★ Knife',
      base_name: '★ Knife',
      kind: 'unique_skin_variant',
      stackable: false,
      floatless: true,
      best_ask_cents: 500,
      best_ask_qty: 4,
    }
    const { rerender } = render(
      <MemoryRouter>
        <ToastProvider>
          <BasketProvider profileId="p_market_card_2">
            <MarketCard item={floatless} watched={false} onToggleWatch={vi.fn()} />
          </BasketProvider>
        </ToastProvider>
      </MemoryRouter>,
    )
    const slider = screen.getByRole('slider', { name: '★ Knife quantity slider' })
    fireEvent.change(slider, { target: { value: '4' } })
    expect(screen.getByTestId('market-qty-readout')).toHaveTextContent('×4')

    rerender(
      <MemoryRouter>
        <ToastProvider>
          <BasketProvider profileId="p_market_card_2">
            <MarketCard
              item={{ ...floatless, best_ask_qty: 2 }}
              watched={false}
              onToggleWatch={vi.fn()}
            />
          </BasketProvider>
        </ToastProvider>
      </MemoryRouter>,
    )
    expect(screen.getByTestId('market-qty-slider')).toHaveAttribute('max', '2')
    expect(screen.getByTestId('market-qty-readout')).toHaveTextContent('×2')

    rerender(
      <MemoryRouter>
        <ToastProvider>
          <BasketProvider profileId="p_market_card_2">
            <MarketCard
              item={{ ...floatless, best_ask_cents: null, best_ask_qty: null }}
              watched={false}
              onToggleWatch={vi.fn()}
            />
          </BasketProvider>
        </ToastProvider>
      </MemoryRouter>,
    )
    expect(screen.queryByTestId('market-qty-slider')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /No asks/ })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add ★ Knife to basket' })).toBeDisabled()
  })

  it('routes unique per-instance offers to the detail buyer instead of showing a qty slider', () => {
    localStorage.clear()
    const unique: MarketItemSummary = {
      ...baseItem,
      sku: 'skin-ak-redline_ft_normal',
      name: 'AK-47 | Redline',
      base_name: 'AK-47 | Redline',
      kind: 'unique_skin_variant',
      stackable: false,
      floatless: false,
      best_ask_cents: 2_000,
      best_ask_qty: 3,
    }
    renderCard(unique)
    const card = screen.getByTestId('market-card')
    expect(within(card).queryByRole('slider')).not.toBeInTheDocument()
    const buy = within(card).getByRole('link', { name: /Buy · \$20\.00/ })
    expect(buy).toHaveAttribute(
      'href',
      `/market/${encodeURIComponent(unique.sku)}?intent=buy`,
    )
  })

  it('exposes accessible slider labels, live readout and disabled empty state', () => {
    localStorage.clear()
    const { rerender } = render(
      <MemoryRouter>
        <ToastProvider>
          <BasketProvider profileId="p_market_card_a11y">
            <MarketCard
              item={{ ...baseItem, best_ask_qty: 1 }}
              watched={false}
              onToggleWatch={vi.fn()}
            />
          </BasketProvider>
        </ToastProvider>
      </MemoryRouter>,
    )
    expect(screen.queryByRole('slider')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Buy · \$1\.00/ })).toBeEnabled()

    rerender(
      <MemoryRouter>
        <ToastProvider>
          <BasketProvider profileId="p_market_card_a11y">
            <MarketCard
              item={{ ...baseItem, best_ask_cents: null, best_ask_qty: null }}
              watched={false}
              onToggleWatch={vi.fn()}
            />
          </BasketProvider>
        </ToastProvider>
      </MemoryRouter>,
    )
    expect(screen.getByRole('button', { name: /No asks/ })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add Sticker | Banana to basket' })).toBeDisabled()
  })
})
