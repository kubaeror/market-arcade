import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary, VaultItemSummary } from '../../api/types'
import { BasketProvider } from '../../context/BasketContext'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { ToastProvider } from '../ui/ToastProvider'
import { MarketCard } from '../market/MarketCard'
import { VaultCard } from '../vault/VaultCard'

const marketStack: MarketItemSummary = {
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
  image: 'sticker-34.webp',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: true,
  min_float_micro: null,
  max_float_micro: null,
  seed_price_cents: 33,
  reference_price_cents: 100,
  fvm_cents: 33,
  confidence_bps: 8_000,
  last_price_cents: null,
  best_bid_cents: null,
  best_ask_cents: 95,
  mid_cents: 95,
  spread_bps: null,
  change_24h_bps: null,
  change_7d_bps: null,
  volume_24h_qty: 0,
  volume_24h_gross_cents: 0,
  sparkline: [],
  discount_vs_reference_bps: 500,
  demand: { score_bps: 10_000, label: 'steady' },
  preview_float_micro: null,
  preview_wear: null,
  preview_edition: null,
  preview_stickers: [],
  delivery_lock_ms: 1_800_000,
  promo_purchase: false,
}

const vaultStack: VaultItemSummary = {
  sku: 'crate-4090_stack',
  base_id: 'crate-4090',
  name: 'Enfu Sticker Capsule',
  base_name: 'Enfu Sticker Capsule',
  category: 'cases_capsules',
  category_name: 'Cases & Capsules',
  rarity: 'rarity_common',
  rarity_name: 'Base Grade',
  rarity_color: '#b0c3d9',
  collection: null,
  collection_name: null,
  wear: null,
  wear_name: null,
  edition: null,
  kind: 'stackable',
  stackable: true,
  image: 'crate-4090.webp',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: false,
  reference_price_cents: 300,
  fvm_cents: 250,
  sale_cents: 240,
  buyback_cents: 200,
  buyback_available: true,
  stock_units: 10,
  soft_cap_units: 12,
  hard_cap_units: 20,
  target_units_micro: 10_000_000,
  stock_health_bps: 8_000,
  days_of_supply: 2,
  intake_state: 'open',
  category_state: 'open',
  demand_score_bps: 10_000,
  demand_label: 'steady',
  promo: null,
  discount_vs_reference_bps: 2_000,
  promo_purchase: false,
}

function renderWithProviders(node: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <BasketProvider profileId="p_0001">
          <VaultCartProvider profileId="p_0001">
            <MemoryRouter>{node}</MemoryRouter>
          </VaultCartProvider>
        </BasketProvider>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('storefront shared SkinCards', () => {
  it('shows stackable category once and stacks Market discount above Pedigree badges', () => {
    renderWithProviders(
      <MarketCard item={marketStack} watched={false} onToggleWatch={vi.fn()} />,
    )
    const card = screen.getByTestId('market-card')
    expect(within(card).getByText('Stackable · Stickers')).toBeInTheDocument()
    expect(within(card).queryByText('Stickers · Stickers')).not.toBeInTheDocument()
    const badges = within(card).getByTestId('skin-card-badges')
    expect(badges).toHaveTextContent('-5%')
    expect(badges).toHaveTextContent('Pedigree')
    expect(badges.children).toHaveLength(2)
  })

  it('shows vault stackable category once without duplicate variant labels', () => {
    renderWithProviders(
      <VaultCard
        item={vaultStack}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_210_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const card = screen.getByTestId('vault-card')
    expect(within(card).getByText('Stackable · Cases & Capsules')).toBeInTheDocument()
    expect(within(card).queryByText('Cases & Capsules · Cases & Capsules')).not.toBeInTheDocument()
    expect(within(card).getAllByText(/Cases & Capsules/).length).toBe(1)
  })

  it('renders over-Steam market markup once at the price line, not as a duplicate top badge', () => {
    renderWithProviders(
      <MarketCard
        item={{
          ...marketStack,
          best_ask_cents: 110,
          discount_vs_reference_bps: -1_000,
        }}
        watched={false}
        onToggleWatch={vi.fn()}
      />,
    )
    const card = screen.getByTestId('market-card')
    const badges = within(card).queryByTestId('skin-card-badges')
    if (badges) {
      expect(badges).not.toHaveTextContent(/over Steam/i)
    }
    expect(within(card).getAllByText(/over Steam/i)).toHaveLength(1)
  })

  it('omits the vault badge wrapper when a zero-discount promo suppresses the reference discount badge', () => {
    renderWithProviders(
      <VaultCard
        item={{
          ...vaultStack,
          discount_vs_reference_bps: 2_000,
          promo: {
            id: 'promo_1',
            kind: 'flash',
            sku: vaultStack.sku,
            discount_bps: 0,
            qty_limit: 5,
            qty_sold: 0,
            remaining_qty: 5,
            start_at_ms: 1_766_200_000_000,
            end_at_ms: 1_766_210_000_000,
            active: true,
          },
          provenance_eligible: false,
        }}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_210_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const card = screen.getByTestId('vault-card')
    expect(within(card).queryByTestId('skin-card-badges')).not.toBeInTheDocument()
  })

  it('renders over-Steam vault markup once at the price line, not as a duplicate top badge', () => {
    renderWithProviders(
      <VaultCard
        item={{
          ...vaultStack,
          sale_cents: 330,
          discount_vs_reference_bps: -1_000,
        }}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_210_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const card = screen.getByTestId('vault-card')
    const badges = within(card).queryByTestId('skin-card-badges')
    if (badges) {
      expect(badges).not.toHaveTextContent(/over Steam/i)
    }
    expect(within(card).getAllByText(/over Steam/i)).toHaveLength(1)
  })
})
