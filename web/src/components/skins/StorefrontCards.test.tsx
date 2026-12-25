import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary, VaultItemSummary } from '../../api/types'
import { BasketProvider } from '../../context/BasketContext'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { ToastProvider } from '../ui/ToastProvider'
import { MarketCard, MarketListRow } from '../market/MarketCard'
import { VaultCard } from '../vault/VaultCard'
import { VaultListRow } from '../vault/VaultListRow'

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

const vaultKey: VaultItemSummary = {
  ...vaultStack,
  sku: 'key-cs20_stack',
  base_id: 'key-cs20',
  name: 'CS20 Case Key',
  base_name: 'CS20 Case Key',
  category: 'keys',
  category_name: 'Keys',
  reference_price_cents: 260,
  fvm_cents: 250,
  sale_cents: 250,
  buyback_cents: null,
  buyback_available: false,
  stock_units: 5,
  discount_vs_reference_bps: 0,
  promo: {
    id: 'promo_key',
    kind: 'flash',
    sku: 'key-cs20_stack',
    discount_bps: 1_100,
    qty_limit: 10,
    qty_sold: 10,
    remaining_qty: 0,
    start_at_ms: 1,
    end_at_ms: 10_000_000,
    active: true,
  },
  tradable: false,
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

  it('shows keys as non-tradable at normal price without promo badge or buyback while keeping purchase enabled', () => {
    renderWithProviders(
      <VaultCard
        item={vaultKey}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_210_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const card = screen.getByTestId('vault-card')
    expect(within(card).getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)
    expect(within(card).getByText(/Not tradable · buyback off/)).toBeInTheDocument()
    const off = within(card).getByText('Off')
    expect(off).toHaveClass('text-text3')
    expect(off).not.toHaveClass('text-loss')
    expect(within(card).queryByText(/Flash deal/)).not.toBeInTheDocument()
    expect(within(card).queryByText(/promo units left/)).not.toBeInTheDocument()
    expect(within(card).getByRole('button', { name: /Buy now/ })).toBeEnabled()
    expect(within(card).getAllByText(/\$2\.50/).length).toBeGreaterThanOrEqual(1)
  })

  it('shows the same key state in the Vault list row', () => {
    renderWithProviders(
      <VaultListRow
        item={vaultKey}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_210_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const row = screen.getByTestId('vault-list-row')
    expect(within(row).getByText('Not tradable')).toBeInTheDocument()
    expect(within(row).queryByText(/promo ends/)).not.toBeInTheDocument()
    expect(within(row).getByText('Buy now')).toBeEnabled()
    const off = within(row).getByText('Off')
    expect(off).toHaveClass('text-text3')
    expect(off).not.toHaveClass('text-loss')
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

  it('shows Market best-ask quantity on grid and list cards without inventing it when absent', () => {
    const { unmount } = renderWithProviders(
      <MarketCard
        item={{ ...marketStack, best_ask_cents: 4_200, best_ask_qty: 1 }}
        watched={false}
        onToggleWatch={vi.fn()}
      />,
    )
    const singular = screen.getByTestId('market-card')
    expect(within(singular).getByText('1 available at best ask $42.00')).toBeInTheDocument()
    expect(
      within(singular).getByTitle(/1 available at best ask \$42\.00 — Sticker \| Banana/),
    ).toBeInTheDocument()
    unmount()

    const { unmount: unmountPlural } = renderWithProviders(
      <MarketCard
        item={{ ...marketStack, best_ask_cents: 4_200, best_ask_qty: 12_500 }}
        watched={false}
        onToggleWatch={vi.fn()}
      />,
    )
    expect(screen.getByText('12,500 available at best ask $42.00')).toBeInTheDocument()
    unmountPlural()

    renderWithProviders(
      <>
        <MarketCard
          item={{ ...marketStack, best_ask_cents: 4_200, best_ask_qty: null }}
          watched={false}
          onToggleWatch={vi.fn()}
        />
        <MarketCard
          item={{ ...marketStack, sku: 'sticker-zero_stack', best_ask_cents: 4_200, best_ask_qty: 0 }}
          watched={false}
          onToggleWatch={vi.fn()}
        />
      </>,
    )
    expect(screen.queryByText(/available at best ask/)).not.toBeInTheDocument()
    expect(screen.getAllByText('$42.00').length).toBeGreaterThanOrEqual(1)

    renderWithProviders(
      <MarketListRow
        item={{ ...marketStack, best_ask_cents: 4_200, best_ask_qty: 2 }}
        watched={false}
        onToggleWatch={vi.fn()}
      />,
    )
    const row = screen.getByTestId('market-list-row')
    expect(within(row).getByText('2 available at best ask $42.00')).toBeInTheDocument()
  })

  it('shows effective Vault promo units, fills out state and hides raw remaining counters', () => {
    const promoItem: VaultItemSummary = {
      ...vaultStack,
      stock_units: 3,
      promo: {
        id: 'promo_1',
        kind: 'flash',
        sku: vaultStack.sku,
        discount_bps: 2_500,
        qty_limit: 20,
        qty_sold: 4,
        remaining_qty: 16,
        start_at_ms: 1,
        end_at_ms: 1_766_210_000_000,
        active: true,
        promo_available_units: 3,
      },
      promo_available_units: 3,
      discount_vs_reference_bps: 2_500,
    }
    const { unmount } = renderWithProviders(
      <VaultCard
        item={promoItem}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_200_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const card = screen.getByTestId('vault-card')
    expect(within(card).getByText('3 of 20 left at promo price')).toBeInTheDocument()
    expect(within(card).queryByText(/16 of 20/)).not.toBeInTheDocument()
    expect(within(card).getByTitle(/3 of 20 left at promo price — \$2\.40 each/)).toBeInTheDocument()
    const progress = within(card).getByRole('progressbar')
    expect(progress).toHaveAttribute('aria-valuenow', '4')
    expect(progress.getAttribute('title')).toMatch(
      /Promo allocation progress: 4 of 20 sold \(3 currently purchasable\)/,
    )
    unmount()

    const { unmount: unmountRow } = renderWithProviders(
      <VaultListRow
        item={promoItem}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_200_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const row = screen.getByTestId('vault-list-row')
    expect(within(row).getByText('3 of 20 left at promo price')).toBeInTheDocument()
    unmountRow()

    renderWithProviders(
      <VaultCard
        item={{
          ...promoItem,
          stock_units: 0,
          promo_available_units: 0,
          promo: { ...promoItem.promo!, promo_available_units: 0 },
        }}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_200_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const soldOut = screen.getByTestId('vault-card')
    expect(within(soldOut).getByText('Promo sold out')).toBeInTheDocument()
    expect(within(soldOut).queryByText('-25%')).not.toBeInTheDocument()
    expect(within(soldOut).getByRole('button', { name: /Sold out/ })).toBeDisabled()

    const soldOutPromoItem = {
      ...promoItem,
      stock_units: 0,
      promo_available_units: 0,
      promo: { ...promoItem.promo!, promo_available_units: 0 },
    }
    const { unmount: unmountSoldOutRow } = renderWithProviders(
      <VaultListRow
        item={soldOutPromoItem}
        watched={false}
        onToggleWatch={vi.fn()}
        worldTimeMs={1_766_200_000_000}
        onQuickBuy={vi.fn()}
      />,
    )
    const soldOutRow = screen.getByTestId('vault-list-row')
    expect(within(soldOutRow).getByText('Promo sold out')).toBeInTheDocument()
    expect(within(soldOutRow).queryByText('-25%')).not.toBeInTheDocument()
    expect(within(soldOutRow).queryByTestId('skin-card-badges')).not.toBeInTheDocument()
    unmountSoldOutRow()
  })

})
