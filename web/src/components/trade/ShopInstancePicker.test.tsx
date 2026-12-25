import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { ShopCatalogItem, VaultInstanceSummary } from '../../api/types'
import { ShopInstancePicker } from './ShopInstancePicker'

const hoisted = vi.hoisted(() => ({
  detail: {
    data: undefined as unknown,
    isLoading: false,
    isError: false,
    error: null as unknown,
    refetch: vi.fn(),
  },
}))

vi.mock('../../hooks/vaultQueries', () => ({
  useVaultItemDetail: () => hoisted.detail,
}))

const item: ShopCatalogItem = {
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
  collection: null,
  collection_name: null,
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
  delivery_lock_ms: 1_800_000,
  tradable: true,
}

function instance(overrides: Partial<VaultInstanceSummary> = {}): VaultInstanceSummary {
  return {
    id: 'inst_house_1',
    float_micro: 67_300,
    floatless: false,
    wear: 'fn',
    edition: 'normal',
    pattern_seed: 661,
    pattern_label: 'Blue Gem',
    pattern_tier: 'blue_gem',
    stickers: [],
    provenance: {
      eligible: true,
      featured: false,
      certificate: null,
    } as unknown as VaultInstanceSummary['provenance'],
    sale_cents: 56_400,
    buyback_cents: 50_000,
    promo_id: null,
    ...overrides,
  }
}

function detailWith(instances: VaultInstanceSummary[]) {
  return {
    ...item,
    description: null,
    variants: [],
    instances,
    quote: {} as never,
    quota: null,
    history: [],
    recent_trades: [],
    revision: 1,
    world_time_ms: 1_000_000,
  }
}

describe('ShopInstancePicker', () => {
  beforeEach(() => {
    hoisted.detail = {
      data: detailWith([instance(), instance({ id: 'inst_house_2', float_micro: 12_345, sale_cents: 60_000, pattern_label: 'Fade', pattern_tier: 'fade' })]),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    }
  })

  it('lists concrete house instances with float, pattern and authoritative price', () => {
    render(
      <ShopInstancePicker
        open
        item={item}
        onSelect={vi.fn()}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    )
    const dialog = screen.getByRole('dialog', { name: /Choose instance — AK-47 \| Redline/ })
    expect(within(dialog).getByTestId('shop-instance-picker')).toBeInTheDocument()
    const rows = within(dialog).getAllByTestId('shop-instance-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('0.0673')
    expect(rows[0]).toHaveTextContent('Blue Gem')
    expect(rows[0]).toHaveTextContent('$564.00')
    expect(rows[1]).toHaveTextContent('0.0123')
    expect(rows[1]).toHaveTextContent('Fade')
    expect(rows[1]).toHaveTextContent('$600.00')
  })

  it('selects an instance and closes, or removes the selected instance', async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()
    const onRemove = vi.fn()
    const onClose = vi.fn()
    const { rerender } = render(
      <ShopInstancePicker
        open
        item={item}
        onSelect={onSelect}
        onRemove={onRemove}
        onClose={onClose}
      />,
    )
    await user.click(
      screen.getByRole('button', {
        name: 'Select instance inst_house_2 for AK-47 | Redline',
      }),
    )
    expect(onSelect).toHaveBeenCalledWith(item, expect.objectContaining({ id: 'inst_house_2' }))
    expect(onClose).toHaveBeenCalledTimes(1)

    rerender(
      <ShopInstancePicker
        open
        item={item}
        selectedInstanceId="inst_house_1"
        onSelect={onSelect}
        onRemove={onRemove}
        onClose={onClose}
      />,
    )
    expect(
      screen.getByRole('button', { name: 'Selected instance inst_house_1' }),
    ).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Remove from trade' }))
    expect(onRemove).toHaveBeenCalledTimes(1)
    expect(onClose).toHaveBeenCalledTimes(2)
  })

  it('shows loading, error/retry and empty states', async () => {
    const user = userEvent.setup()
    hoisted.detail = {
      data: undefined,
      isLoading: true,
      isError: false,
      error: null,
      refetch: vi.fn(),
    }
    const { rerender } = render(
      <ShopInstancePicker open item={item} onSelect={vi.fn()} onRemove={vi.fn()} onClose={vi.fn()} />,
    )
    expect(screen.getByText('Loading shop instances')).toBeInTheDocument()

    const refetch = vi.fn()
    hoisted.detail = {
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('Instances unavailable'),
      refetch,
    }
    rerender(
      <ShopInstancePicker open item={item} onSelect={vi.fn()} onRemove={vi.fn()} onClose={vi.fn()} />,
    )
    expect(screen.getByText('Instances unavailable')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Retry' }))
    expect(refetch).toHaveBeenCalledTimes(1)

    hoisted.detail = {
      data: detailWith([]),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    }
    rerender(
      <ShopInstancePicker open item={item} onSelect={vi.fn()} onRemove={vi.fn()} onClose={vi.fn()} />,
    )
    expect(screen.getByText('No instances available')).toBeInTheDocument()
  })

  it('suppresses false float, percentile and badge metadata for floatless instances', () => {
    const floatlessItem: ShopCatalogItem = {
      ...item,
      floatless: true,
      bulk_purchasable: true,
    }
    hoisted.detail = {
      data: detailWith([
        instance({
          floatless: true,
          float_micro: null,
          float_percentile_bps: 0,
          float_tier: 'min_float',
          float_badges: ['min_float'],
        }),
      ]),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    }
    render(
      <ShopInstancePicker
        open
        item={floatlessItem}
        onSelect={vi.fn()}
        onRemove={vi.fn()}
        onClose={vi.fn()}
      />,
    )
    const row = screen.getByTestId('shop-instance-row')
    expect(row).not.toHaveTextContent('0.0000')
    expect(row).not.toHaveTextContent('Min float')
    expect(row).not.toHaveTextContent(/Float\s/)
    expect(screen.queryByTestId('shop-instance-float-badges')).not.toBeInTheDocument()
  })
})
