import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { marketApi } from '../api/endpoints'
import type {
  ContainerOutcome,
  InventoryItem,
  MarketItemSummary,
  TradeUpResultResponse,
} from '../api/types'
import { BasketProvider } from '../context/BasketContext'
import { ContainerOutcomeCard } from './containers/ContainerOutcomeCard'
import { ContainerTileCard } from './containers/ContainerTile'
import { InstanceDetailDrawer } from './inventory/InstanceDetailDrawer'
import { MarketCard } from './market/MarketCard'
import { SkinCard } from './skins/SkinCard'
import { TradeUpRevealModal } from './tradeup/TradeUpRevealModal'
import { ToastProvider } from './ui/ToastProvider'
import { resolveTradeUpOutputName } from '../lib/tradeUpDisplay'
import type { ContainerTile } from '../lib/containers'
import type { SkinCardData } from '../lib/skinCard'

const RAW_SKIN_SKU = 'skin-41061f8a5cc4_fn_normal'
const RAW_SKIN_BASE = 'skin-41061f8a5cc4'

afterEach(() => {
  vi.restoreAllMocks()
})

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

  it('formats stack references without a raw stk_ prefix in InstanceDetailDrawer', () => {
    const stack: InventoryItem = {
      kind: 'stack',
      id: 'stk_000012345678',
      instance_id: null,
      stack_id: 'stk_000012345678',
      sku: 'sticker-34_stack',
      base_id: 'sticker-34',
      name: 'Sticker | Banana',
      base_name: 'Sticker | Banana',
      image: '',
      category: 'stickers',
      category_name: 'Stickers',
      rarity: 'rarity_common',
      rarity_name: 'Base Grade',
      rarity_color: '#b0c3d9',
      collection: null,
      collection_name: null,
      qty: 3,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      pattern_label: null,
      pattern_tier: null,
      stickers: [],
      locked: false,
      lock_kind: null,
      unlock_at_ms: null,
      escrow_order_id: null,
      status: 'available',
      cost_basis_cents: 300,
      unit_cost_cents: 100,
      value_cents: 300,
      unit_value_cents: 100,
      pnl_cents: 0,
      acquired_at_ms: 1,
      source: 'vault',
      locker_id: null,
      effective_locker_id: 'locker_1',
      tags: [],
      provenance_eligible: false,
      certificate: null,
      provenance_premium_bps: 0,
      item_type: 'sticker',
      container_type: null,
      is_container: false,
      container_key_sku: null,
      container_keys_owned: null,
      container_opens_available: null,
      container_ev_per_open_cents: null,
      promo_purchase: false,
    }
    renderWithProviders(
      <InstanceDetailDrawer
        open
        entry={stack}
        lockers={[]}
        worldTimeMs={1_766_210_000_000}
        onClose={vi.fn()}
        onSell={vi.fn()}
        onMove={vi.fn()}
        onApplySticker={vi.fn()}
        onCertify={vi.fn()}
      />,
    )
    expect(screen.getByText(/Stack #00001234/)).toBeInTheDocument()
    expect(screen.queryByText(/Stack #stk_/)).not.toBeInTheDocument()
    expect(screen.queryByText(/stk_000012345678/)).not.toBeInTheDocument()
  })

  it('resolves Trade-Up output names from the catalog without duplicating wear or showing raw ids', async () => {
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
    const resolvedName = '★ AK-47 | Redline (Field-Tested)'
    const lookupSpy = vi.spyOn(marketApi, 'lookup').mockResolvedValue({
      items: [
        {
          sku: result.output_sku,
          base_id: result.output_base_id,
          name: resolvedName,
          base_name: 'AK-47 | Redline',
        } as MarketItemSummary,
      ],
      missing: [],
      revision: 1,
      world_time_ms: result.world_time_ms,
    })
    renderWithProviders(
      <TradeUpRevealModal open result={result} onClose={vi.fn()} />,
    )
    expect(
      await screen.findByRole('heading', { name: resolvedName }),
    ).toBeInTheDocument()
    expect(lookupSpy).toHaveBeenCalledWith([result.output_sku])
    const root = screen.getByTestId('tradeup-result')
    expect(root).not.toHaveTextContent(result.output_sku)
    expect(root).not.toHaveTextContent('Skin #41061f8a5cc4')
    expect(root.textContent?.match(/Field-Tested/g)).toHaveLength(1)
    expect(screen.getByText('Instance #abcdef12')).toBeInTheDocument()
    expect(screen.queryByText('inst_abcdef123456')).not.toBeInTheDocument()
  })

  it('prefers the catalog display name for Trade-Up toast labels', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const result = {
      output_sku: 'skin-41061f8a5cc4_ft_normal',
      output_base_id: RAW_SKIN_BASE,
    } as TradeUpResultResponse
    const resolvedName = '★ AK-47 | Redline (Field-Tested)'
    vi.spyOn(marketApi, 'lookup').mockResolvedValue({
      items: [
        {
          sku: result.output_sku,
          base_id: result.output_base_id,
          name: resolvedName,
          base_name: 'AK-47 | Redline',
        } as MarketItemSummary,
      ],
      missing: [],
      revision: 1,
      world_time_ms: 0,
    })
    await expect(resolveTradeUpOutputName(client, result)).resolves.toBe(resolvedName)
  })

  it('uses a readable fallback for Trade-Up toast names when catalog lookup fails', async () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    vi.spyOn(marketApi, 'lookup').mockRejectedValue(new Error('offline'))
    const result = {
      output_sku: 'skin-41061f8a5cc4_ft_normal',
      output_base_id: RAW_SKIN_BASE,
    } as TradeUpResultResponse
    await expect(resolveTradeUpOutputName(client, result)).resolves.toBe(
      'Skin #41061f8a5cc4 (Field-Tested)',
    )
  })
})
