import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import { cardFromMarketItem, cardFromVaultItem, type SkinCardData } from '../../lib/skinCard'
import type { MarketItemSummary, VaultItemSummary } from '../../api/types'
import { SkinCard } from './SkinCard'

const base: SkinCardData = {
  kind: 'instance',
  instance_id: 'inst_1',
  sku: 'skin-x_fn_stattrak',
  qty: 1,
  name: 'AK-47 | Test Skin',
  image: 'skin-x.png',
  rarity_color: '#eb4b4b',
  wear: 'fn',
  edition: 'stattrak',
  float_micro: 67_300,
  stickers: [
    { slot: 0, sticker_sku: 'sticker-34_stack', name: 'Sticker | Banana', image: 'sticker-34.png', value_cents: 0 },
  ],
  sticker_count: 1,
  price_cents: 9_700,
  reference_price_cents: 10_000,
  discount_vs_reference_bps: 300,
  below_steam: true,
  unlock_at_ms: null,
  locked: false,
}

const marketItem: MarketItemSummary = {
  sku: 'skin-x_fn_stattrak',
  base_id: 'skin-x',
  name: 'AK-47 | Test Skin',
  base_name: 'AK-47 | Test Skin',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_legendary_weapon',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  collection: 'collection-set-test',
  collection_name: 'Test Collection',
  wear: 'fn',
  wear_name: 'Factory New',
  edition: 'stattrak',
  kind: 'unique_skin_variant',
  stackable: false,
  image: 'skin-x.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: true,
  min_float_micro: 0,
  max_float_micro: 100_000,
  seed_price_cents: 10_000,
  reference_price_cents: 10_000,
  fvm_cents: 9_900,
  confidence_bps: 9_000,
  last_price_cents: 9_800,
  best_bid_cents: 9_400,
  best_ask_cents: 9_500,
  mid_cents: 9_450,
  spread_bps: 100,
  change_24h_bps: 120,
  change_7d_bps: 400,
  volume_24h_qty: 12,
  volume_24h_gross_cents: 114_000,
  sparkline: [9_200, 9_500],
  discount_vs_reference_bps: 500,
  demand: { score_bps: 10_000, label: 'steady' },
  preview_float_micro: 42_000,
  preview_float_percentile_bps: 4_200,
  preview_float_tier: 'top_1_pct',
  preview_float_badges: ['top_1_pct'],
  preview_wear: 'fn',
  preview_edition: 'stattrak',
  preview_stickers: base.stickers,
  delivery_lock_ms: 1_800_000,
  promo_purchase: false,
}

const vaultItem: VaultItemSummary = {
  sku: 'skin-x_fn_stattrak',
  base_id: 'skin-x',
  name: 'AK-47 | Test Skin',
  base_name: 'AK-47 | Test Skin',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_legendary_weapon',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  collection: 'collection-set-test',
  collection_name: 'Test Collection',
  wear: 'fn',
  wear_name: 'Factory New',
  edition: 'stattrak',
  kind: 'unique_skin_variant',
  stackable: false,
  floatless: false,
  bulk_purchasable: false,
  image: 'skin-x.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: true,
  reference_price_cents: 10_000,
  fvm_cents: 9_900,
  sale_cents: 8_900,
  buyback_cents: 7_000,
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
  promo: {
    id: 'promo_1',
    kind: 'flash',
    sku: 'skin-x_fn_stattrak',
    discount_bps: 1_100,
    qty_limit: 10,
    qty_sold: 4,
    remaining_qty: 6,
    start_at_ms: 1,
    end_at_ms: 10_000_000,
    active: true,
  },
  discount_vs_reference_bps: 1_100,
  preview_float_micro: 42_000,
  preview_float_percentile_bps: 4_200,
  preview_float_tier: 'top_1_pct',
  preview_float_badges: ['top_1_pct'],
  preview_wear: 'fn',
  preview_edition: 'stattrak',
  preview_stickers: base.stickers,
  delivery_lock_ms: 1_800_000,
  promo_purchase: true,
}

describe('shared SkinCard', () => {
  it('renders the CS.MONEY visual contract in trade mode with accessible selection', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    render(
      <SkinCard
        mode="trade"
        item={base}
        selected={false}
        worldTimeMs={1_700_006_400_000}
        onToggle={onToggle}
        checkbox
        bulkMode
        onInspect={vi.fn()}
        onToggleFavorite={vi.fn()}
        favorite
      />,
    )
    const card = screen.getByTestId('trade-item-card')
    expect(card.className).toContain('bg-surface')
    expect(card.className).toContain('rounded-[9px]')
    expect(screen.getByText('ST / FN / 0.0673')).toBeInTheDocument()
    expect(screen.getByText('$97.00')).toBeInTheDocument()
    expect(screen.getByText(/Below Steam/)).toBeInTheDocument()
    expect(screen.getByText(/Steam \$100\.00/)).toBeInTheDocument()
    expect(screen.getByTitle('Sticker | Banana')).toBeInTheDocument()
    expect(document.querySelector('[class*="aspect-[4/3]"]')).toBeTruthy()
    expect(screen.getByTestId('trade-card-checkbox')).toBeInTheDocument()
    expect(screen.queryByText(/Bid|Ask|Spread|FVM|Place bid/)).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Add.*AK-47 \| Test Skin/ }))
    expect(onToggle).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: /Inspect AK-47/ })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Remove AK-47 \| Test Skin from favorites/ })).toBeInTheDocument()
  })

  it('stacks promo and top badges in one non-overlapping column', () => {
    render(
      <MemoryRouter>
        <SkinCard
          mode="market"
          item={cardFromMarketItem(marketItem)}
          href="/market/skin-x_fn_stattrak"
          promoBadge={<span>-5%</span>}
          topBadges={<span>Pedigree</span>}
        />
      </MemoryRouter>,
    )
    const badges = screen.getByTestId('skin-card-badges')
    expect(badges.className).toContain('flex-col')
    expect(badges).toHaveTextContent('-5%')
    expect(badges).toHaveTextContent('Pedigree')
    const children = Array.from(badges.children)
    expect(children).toHaveLength(2)
    expect(children[0]).toHaveTextContent('-5%')
    expect(children[1]).toHaveTextContent('Pedigree')
  })

  it('keeps promo/top badges, top-right markers and corner actions above the skin image', () => {
    render(
      <MemoryRouter>
        <SkinCard
          mode="market"
          item={cardFromMarketItem(marketItem)}
          href="/market/skin-x_fn_stattrak"
          promoBadge={<span>-5%</span>}
          topBadges={<span>Pedigree</span>}
          imageTopRight={<span>×2</span>}
          cornerActions={<button type="button">Watch</button>}
        />
      </MemoryRouter>,
    )
    const badges = screen.getByTestId('skin-card-badges')
    expect(badges.className).toContain('z-20')
    const topRight = screen.getByTestId('skin-card-top-right')
    expect(topRight.className).toContain('z-20')
    const actions = screen.getByTestId('skin-card-corner-actions')
    expect(actions.className).toContain('z-20')
    const image = screen.getByRole('img', { name: /AK-47 \| Test Skin/ })
    expect(image.className).toContain('z-10')
    expect(image.className).not.toContain('z-20')
    expect(image.parentElement?.className).toContain('isolate')
    expect(image.parentElement?.className).toContain('z-0')
  })

  it('uses the server promo_purchase flag for Vault cards with promo fallback', () => {
    expect(
      cardFromVaultItem({ ...vaultItem, promo_purchase: false, promo: vaultItem.promo }).promo_purchase,
    ).toBe(false)
    expect(
      cardFromVaultItem({ ...vaultItem, promo_purchase: true, promo: null }).promo_purchase,
    ).toBe(true)
    expect(
      cardFromVaultItem({ ...vaultItem, promo_purchase: undefined, promo: vaultItem.promo })
        .promo_purchase,
    ).toBe(true)
  })

  it('renders market adapter preview float, float badges, stickers and below-Steam discount', () => {
    const data = cardFromMarketItem(marketItem)
    expect(data.float_micro).toBe(42_000)
    expect(data.float_percentile_bps).toBe(4_200)
    expect(data.float_tier).toBe('top_1_pct')
    expect(data.float_badges).toEqual(['top_1_pct'])
    expect(data.stickers).toHaveLength(1)
    expect(data.price_cents).toBe(9_500)
    expect(data.below_steam).toBe(true)
    render(
      <MemoryRouter>
        <SkinCard mode="market" item={data} href="/market/skin-x_fn_stattrak" />
      </MemoryRouter>,
    )
    const badges = screen.getByTestId('skin-card-float-badges')
    expect(badges).toHaveAccessibleName('Rare float: Top 1% of range')
    expect(badges).toHaveTextContent('Top 1% of range')
  })

  it('renders the market variant with link semantics and quick action slot', () => {
    const data = cardFromMarketItem(marketItem)
    render(
      <MemoryRouter>
        <SkinCard
          mode="market"
          item={data}
          href="/market/skin-x_fn_stattrak"
          variantLineOverride="ST / FN / 0.0420"
          footer={<button type="button">Buy · $95.00</button>}
          promoBadge={<span>-5.0%</span>}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('market-card')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /View.*AK-47 \| Test Skin/ })).toHaveAttribute(
      'href',
      '/market/skin-x_fn_stattrak',
    )
    expect(screen.getByText('ST / FN / 0.0420')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Buy · $95.00' })).toBeInTheDocument()
    expect(screen.getByText('-5.0%')).toBeInTheDocument()
    expect(screen.getByTitle('Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText(/Bid|Ask|Spread|FVM/)).not.toBeInTheDocument()
  })

  it('renders the vault variant with promo badge, stock meta and cart/buy footer', () => {
    const data = cardFromVaultItem(vaultItem)
    expect(data.price_cents).toBe(8_900)
    expect(data.promo_purchase).toBe(true)
    render(
      <MemoryRouter>
        <SkinCard
          mode="vault"
          item={data}
          href="/vault/skin-x_fn_stattrak"
          promoBadge={<span>PROMO -11%</span>}
          meta={<p>Stock 3</p>}
          footer={<button type="button">Buy now · $89.00</button>}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('vault-card')).toBeInTheDocument()
    expect(screen.getByText('PROMO -11%')).toBeInTheDocument()
    expect(screen.getByText('Stock 3')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Buy now · $89.00' })).toBeInTheDocument()
    expect(screen.getByText('$89.00')).toBeInTheDocument()
    expect(screen.getByText(/Below Steam/)).toBeInTheDocument()
  })

  it('renders inventory variant with checkbox, lock badge, promo marker and stack badge', async () => {
    const user = userEvent.setup()
    const onOpen = vi.fn()
    const onSelect = vi.fn()
    const { rerender } = render(
      <SkinCard
        mode="inventory"
        item={{
          ...base,
          kind: 'stack',
          instance_id: null,
          name: 'Sticker | Banana',
          wear: null,
          edition: null,
          float_micro: null,
          qty: 4,
          unlock_at_ms: null,
          locked: true,
          promo_purchase: true,
        }}
        selected={false}
        leadingControl={
          <input
            type="checkbox"
            aria-label="Select Sticker | Banana"
            checked={false}
            onChange={onSelect}
          />
        }
        onOpen={onOpen}
        openLabel="Open Sticker | Banana details"
        imageTopRight={<span>×4</span>}
        variantLineOverride="Stickers · Sticker"
        showSteamLine={false}
        topBadges={<span>Promo purchase</span>}
      />,
    )
    expect(screen.getByTestId('inventory-tile')).toBeInTheDocument()
    expect(screen.getByText('×4')).toBeInTheDocument()
    expect(screen.getByText('Stickers · Sticker')).toBeInTheDocument()
    expect(screen.getByText('Promo purchase')).toBeInTheDocument()
    expect(screen.getByText('Locked')).toBeInTheDocument()
    await user.click(screen.getByRole('checkbox', { name: 'Select Sticker | Banana' }))
    expect(onSelect).toHaveBeenCalledTimes(1)
    await user.click(screen.getByRole('button', { name: /Open Sticker \| Banana details/ }))
    expect(onOpen).toHaveBeenCalledTimes(1)
    expect(screen.queryByText(/Bid|Ask|Spread|FVM/)).not.toBeInTheDocument()

    rerender(
      <SkinCard
        mode="inventory"
        item={base}
        variantLineOverride="ST / FN / 0.0673"
        selected
        showSteamLine={false}
      />,
    )
    expect(screen.getByText('ST / FN / 0.0673')).toBeInTheDocument()
  })

  it('announces listed/locked status mode-appropriately instead of always Trade locked', () => {
    const { rerender } = render(
      <SkinCard mode="market" item={{ ...base, status: 'listed' }} />,
    )
    expect(screen.getByLabelText('Listed in open order')).toBeInTheDocument()
    expect(screen.queryByLabelText(/Trade locked/)).not.toBeInTheDocument()

    rerender(<SkinCard mode="inventory" item={{ ...base, locked: true, unlock_at_ms: null }} />)
    expect(
      screen.getByLabelText(/Locked — Market and Vault\/Trade actions are disabled/i),
    ).toBeInTheDocument()
    expect(screen.queryByLabelText(/Trade locked/)).not.toBeInTheDocument()
  })
})
