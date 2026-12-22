import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type {
  ContainerOutcome,
  MarketItemSummary,
  TradeUpResultResponse,
} from '../api/types'
import { BasketProvider } from '../context/BasketContext'
import { ContainerOutcomeCard } from './containers/ContainerOutcomeCard'
import { ContainerTileCard } from './containers/ContainerTile'
import { MarketCard } from './market/MarketCard'
import { SkinCard } from './skins/SkinCard'
import { TradeUpRevealModal } from './tradeup/TradeUpRevealModal'
import { ToastProvider } from './ui/ToastProvider'
import type { ContainerTile } from '../lib/containers'
import type { SkinCardData } from '../lib/skinCard'

const RAW_SKIN_SKU = 'skin-41061f8a5cc4_fn_normal'
const RAW_SKIN_BASE = 'skin-41061f8a5cc4'

function renderWithProviders(node: React.ReactNode) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <BasketProvider profileId="p_0001">
          <MemoryRouter>{node}</MemoryRouter>
        </BasketProvider>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('human-readable item naming in primary UI', () => {
  it('never renders a raw crate slug or key slug as the primary Container Bay tile label', () => {
    const tile: ContainerTile = {
      sku: 'crate-1234_stack',
      containerId: 'crate-1234',
      name: 'crate-1234',
      image: '',
      rarity: 'rarity_common',
      rarityName: 'Base Grade',
      rarityColor: '#b0c3d9',
      categoryName: 'Cases & Capsules',
      containerType: 'case',
      requiresKey: true,
      keySku: 'key-99_stack',
      keyName: '',
      qty: 2,
      keysOwned: 1,
      opensAvailable: 1,
      evPerOpenCents: 100,
      unitValueCents: 50,
      locked: false,
      stackIds: ['stk_1'],
    }
    render(
      <MemoryRouter>
        <ContainerTileCard tile={tile} onOpen={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.getByText('Container #1234')).toBeInTheDocument()
    expect(screen.getByAltText('Container #1234')).toBeInTheDocument()
    expect(screen.getByText(/Key #99/)).toBeInTheDocument()
    expect(screen.queryByText('crate-1234')).not.toBeInTheDocument()
    expect(screen.queryByText('crate-1234_stack')).not.toBeInTheDocument()
    expect(screen.queryByText('key-99_stack')).not.toBeInTheDocument()
  })

  it('formats raw outcome labels and hides raw instance ids in ContainerOutcomeCard', () => {
    const outcome: ContainerOutcome = {
      sku: RAW_SKIN_SKU,
      base_id: RAW_SKIN_BASE,
      display_name: RAW_SKIN_SKU,
      rarity: 'rarity_ancient_weapon',
      group: 'knives',
      is_rare_special: true,
      instance_id: 'inst_abcdef123456',
      stack_id: null,
      float_micro: 151_900,
      wear: 'fn',
      edition: 'normal',
      pattern_seed: 7,
      pattern_label: null,
      stat_trak: false,
      estimated_value_cents: 10_000,
      cost_basis_cents: 0,
      big_pull: false,
    }
    render(
      <ContainerOutcomeCard
        outcome={outcome}
        index={0}
        checked={false}
        skipAnimation
        bigPullThresholdCents={5_000}
        displayName={RAW_SKIN_SKU}
        image={null}
        onToggle={vi.fn()}
      />,
    )
    expect(screen.getByText('Skin #41061f8a5cc4 (Factory New)')).toBeInTheDocument()
    expect(screen.getByText('Instance #abcdef12')).toBeInTheDocument()
    expect(screen.queryByText(RAW_SKIN_SKU)).not.toBeInTheDocument()
    expect(screen.queryByText('inst_abcdef123456')).not.toBeInTheDocument()
  })

  it('validates raw names in shared SkinCard for inventory and vault cards', () => {
    const rawItem: SkinCardData = {
      kind: 'unique_skin_variant',
      instance_id: 'inst_abcdef123456',
      sku: RAW_SKIN_SKU,
      qty: 1,
      name: RAW_SKIN_SKU,
      base_name: RAW_SKIN_BASE,
      image: '',
      rarity_color: '#eb4b4b',
      wear: 'fn',
      edition: 'normal',
      float_micro: 151_900,
      stickers: [],
      sticker_count: 0,
      price_cents: 10_000,
    }
    render(<SkinCard mode="inventory" item={rawItem} />)
    expect(screen.getByText('Skin #41061f8a5cc4 (Factory New)')).toBeInTheDocument()
    expect(screen.getByAltText('Skin #41061f8a5cc4 (Factory New)')).toBeInTheDocument()
    expect(screen.queryByText(RAW_SKIN_SKU)).not.toBeInTheDocument()
    expect(screen.queryByText(RAW_SKIN_BASE)).not.toBeInTheDocument()
  })

  it('formats MarketCard names, alts and action labels from raw server fields', () => {
    const item: MarketItemSummary = {
      sku: RAW_SKIN_SKU,
      base_id: RAW_SKIN_BASE,
      name: RAW_SKIN_SKU,
      base_name: RAW_SKIN_BASE,
      category: 'knives',
      category_name: 'Knives',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
      rarity_color: '#eb4b4b',
      collection: null,
      collection_name: null,
      wear: 'fn',
      wear_name: 'Factory New',
      edition: 'normal',
      kind: 'unique_skin_variant',
      stackable: false,
      image: '',
      liquidity_tier: 'high',
      tags: [],
      provenance_class: 'none',
      provenance_eligible: false,
      min_float_micro: 0,
      max_float_micro: 100_000,
      seed_price_cents: 10_000,
      reference_price_cents: 10_000,
      fvm_cents: 9_900,
      confidence_bps: 8_000,
      last_price_cents: null,
      best_bid_cents: null,
      best_ask_cents: 9_500,
      mid_cents: 9_500,
      spread_bps: null,
      change_24h_bps: null,
      change_7d_bps: null,
      volume_24h_qty: 0,
      volume_24h_gross_cents: 0,
      sparkline: [],
      discount_vs_reference_bps: 0,
      demand: null,
    }
    renderWithProviders(
      <MarketCard item={item} watched={false} onToggleWatch={vi.fn()} />,
    )
    const card = screen.getByTestId('market-card')
    expect(within(card).getAllByText('Skin #41061f8a5cc4 (Factory New)').length).toBeGreaterThan(0)
    expect(within(card).getByAltText('Skin #41061f8a5cc4 (Factory New)')).toBeInTheDocument()
    expect(
      within(card).getByRole('button', {
        name: 'Add Skin #41061f8a5cc4 (Factory New) to basket',
      }),
    ).toBeInTheDocument()
    expect(within(card).queryByText(RAW_SKIN_SKU)).not.toBeInTheDocument()
  })

  it('formats Trade-Up output names and instance references in the reveal modal', () => {
    const result: TradeUpResultResponse = {
      revision: 1,
      world_time_ms: 1_766_210_000_000,
      consumed_instance_ids: ['inst_1', 'inst_2'],
      collection: null,
      output_instance_id: 'inst_abcdef123456',
      output_sku: 'skin-41061f8a5cc4_ft_normal',
      output_base_id: RAW_SKIN_BASE,
      output_rarity: 'rarity_ancient_weapon',
      float_micro: 250_000,
      wear: 'ft',
      edition: 'normal',
      pattern_seed: 12,
      pattern_label: null,
      cost_basis_cents: 5_000,
      estimated_value_cents: 8_000,
      lock_until_ms: 1_766_211_800_000,
      normalized_float_avg_micro: 200_000,
      message: 'Forged.',
    }
    render(
      <MemoryRouter>
        <TradeUpRevealModal open result={result} onClose={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.getByText('Skin #41061f8a5cc4 (Field-Tested)')).toBeInTheDocument()
    expect(screen.getByText('Instance #abcdef12')).toBeInTheDocument()
    expect(screen.queryByText('skin-41061f8a5cc4_ft_normal')).not.toBeInTheDocument()
    expect(screen.queryByText('inst_abcdef123456')).not.toBeInTheDocument()
  })
})
