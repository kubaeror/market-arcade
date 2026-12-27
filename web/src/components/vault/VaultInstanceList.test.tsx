import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { VaultInstanceSummary, VaultItemDetail } from '../../api/types'
import { VaultInstanceList } from './VaultInstanceList'

function instance(overrides: Partial<VaultInstanceSummary> = {}): VaultInstanceSummary {
  return {
    id: 'inst_1',
    float_micro: 67_300,
    wear: 'fn',
    edition: 'normal',
    pattern_seed: 1,
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    sticker_slots: 5,
    sticker_slots_free: 5,
    provenance: {
      eligible: false,
      featured: false,
      certificate: null,
    } as unknown as VaultInstanceSummary['provenance'],
    sale_cents: 12_000,
    buyback_cents: 10_000,
    promo_id: 'promo_1',
    ...overrides,
  }
}

function detail(overrides: Partial<VaultItemDetail> = {}): VaultItemDetail {
  return {
    sku: 'skin-x_fn_normal',
    base_id: 'skin-x',
    name: 'AK-47 | Test',
    base_name: 'AK-47 | Test',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_rare_weapon',
    rarity_name: 'Mil-Spec',
    rarity_color: '#4b69ff',
    collection: null,
    collection_name: null,
    wear: 'fn',
    wear_name: 'Factory New',
    edition: 'normal',
    kind: 'unique_skin_variant',
    stackable: false,
    floatless: false,
    bulk_purchasable: false,
    image: 'skin-x.png',
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'none',
    provenance_eligible: false,
    reference_price_cents: 13_000,
    fvm_cents: 12_000,
    sale_cents: 12_000,
    buyback_cents: 10_000,
    buyback_available: true,
    stock_units: 1,
    soft_cap_units: 2,
    hard_cap_units: 4,
    target_units_micro: 1_000_000,
    stock_health_bps: 5_000,
    days_of_supply: 1,
    intake_state: 'open',
    category_state: 'open',
    demand_score_bps: 5_000,
    demand_label: 'steady',
    promo: {
      id: 'promo_1',
      kind: 'flash',
      sku: 'skin-x_fn_normal',
      discount_bps: 2_500,
      qty_limit: 10,
      qty_sold: 4,
      remaining_qty: 6,
      start_at_ms: 1,
      end_at_ms: 10_000_000,
      active: true,
      promo_available_units: 2,
    },
    promo_available_units: 2,
    discount_vs_reference_bps: 2_500,
    tradable: true,
    description: null,
    variants: [],
    instances: [instance()],
    quote: {} as never,
    quota: null,
    history: [],
    recent_trades: [],
    revision: 1,
    world_time_ms: 1_000,
    ...overrides,
  }
}

describe('VaultInstanceList promo availability', () => {
  it('advertises five free sticker slots on eligible weapon skins', () => {
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail()}
          instances={[instance()]}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('5 free sticker slots')).toBeInTheDocument()
  })

  it('resolves applied sticker titles from server sticker previews', () => {
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail()}
          instances={[
            instance({
              stickers: [
                {
                  slot: 0,
                  sticker_sku: 'sticker-34_stack',
                  applied_at_ms: 1_766_210_000_000,
                  cost_basis_cents: 33,
                },
              ],
              sticker_previews: [
                {
                  slot: 0,
                  sticker_sku: 'sticker-34_stack',
                  name: 'Sticker | Crown (Foil)',
                  image: 'sticker-34.png',
                  value_cents: 33,
                },
              ],
              sticker_slots: 5,
              sticker_slots_free: 4,
            }),
          ]}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTitle('Slot 1: Sticker | Crown (Foil)')).toBeInTheDocument()
    expect(screen.queryByTitle(/sticker-34/)).not.toBeInTheDocument()
    expect(screen.queryByText('1/4')).not.toBeInTheDocument()
  })

  it('omits free sticker slot advertising on knives, gloves and agents', () => {
    for (const category of ['knives', 'gloves', 'agents']) {
      const { unmount } = render(
        <MemoryRouter>
          <VaultInstanceList
            detail={{
              ...detail({ promo: null, promo_available_units: null }),
              category,
              category_name: category,
            }}
            instances={[
              instance({
                stickers: [],
                sticker_slots: 0,
                sticker_slots_free: 0,
                promo_id: null,
              }),
            ]}
            onAdd={vi.fn()}
            onBuy={vi.fn()}
          />
        </MemoryRouter>,
      )
      const row = screen.getByTestId('vault-instance-row')
      expect(row).not.toHaveTextContent(/free sticker slots/i)
      expect(row).not.toHaveTextContent(/0\/0/)
      expect(row).not.toHaveTextContent(/\/0\b/)
      unmount()
    }
  })

  it('keeps instance buy actions enabled while effective promo units remain', () => {
    const onAdd = vi.fn()
    const onBuy = vi.fn()
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail()}
          instances={[instance()]}
          onAdd={onAdd}
          onBuy={onBuy}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Promo price')).toBeInTheDocument()
    expect(screen.getByText('seed 1')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Buy · \$120\.00/ })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Add AK-47 | Test to cart' })).toBeEnabled()
    expect(screen.queryByText(/promo allocation is exhausted/i)).not.toBeInTheDocument()
  })

  it('suppresses float overlays, labels and badges for floatless instances', () => {
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail({ floatless: true, promo: null, promo_available_units: null })}
          instances={[
            instance({
              floatless: true,
              float_micro: null,
              float_percentile_bps: null,
              float_tier: 'min_float',
              float_badges: ['min_float'],
              pattern_seed: 0,
              pattern_label: 'Ruby',
              pattern_tier: 'ruby',
              promo_id: null,
            }),
          ]}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
        />
      </MemoryRouter>,
    )
    const row = screen.getByTestId('vault-instance-row')
    expect(row).not.toHaveTextContent('0.0000')
    expect(row).not.toHaveTextContent(/Float\s/)
    expect(row).not.toHaveTextContent(/Ruby|seed 0|Pattern seed/i)
    expect(screen.queryByTestId('vault-instance-float-badges')).not.toBeInTheDocument()
  })

  it('shows Promo sold out and disables instance actions when effective promo units hit zero', () => {
    const exhausted = detail({
      promo_available_units: 0,
      promo: {
        ...detail().promo!,
        promo_available_units: 0,
      },
      stock_units: 0,
    })
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={exhausted}
          instances={[instance()]}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByRole('button', { name: 'Promo sold out' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Add AK-47 | Test to cart' })).toBeDisabled()
    expect(screen.getByText(/promo allocation is exhausted/i)).toBeInTheDocument()
  })
})

describe('VaultInstanceList multi-offer selection', () => {
  const offers = [
    instance({ id: 'inst_exp', sale_cents: 300, float_micro: 300_000, promo_id: null }),
    instance({ id: 'inst_cheap', sale_cents: 100, float_micro: 100_000, promo_id: null }),
    instance({ id: 'inst_mid', sale_cents: 200, float_micro: 200_000, promo_id: null }),
  ]

  function renderList({
    instances = offers,
    onBuyMany = vi.fn(),
    onBuy = vi.fn(),
  }: {
    instances?: VaultInstanceSummary[]
    onBuyMany?: (instances: VaultInstanceSummary[]) => void
    onBuy?: (instance: VaultInstanceSummary) => void
  } = {}) {
    const result = render(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail({ promo: null, promo_available_units: null, instances })}
          instances={instances}
          onAdd={vi.fn()}
          onBuy={onBuy}
          onBuyMany={onBuyMany}
        />
      </MemoryRouter>,
    )
    return { ...result, onBuyMany, onBuy }
  }

  it('renders concrete u32 offer metadata and keeps offer ids in Buy-all selection', async () => {
    const user = userEvent.setup()
    const withOffers = [
      instance({
        id: 'vinst_299_skin-x_fn_normal',
        sale_cents: 100,
        promo_id: null,
        offer_id: 299,
        slot_id: 299,
        level: 1,
        price_cents: 100,
        available_qty: 1,
        owner_actor_id: 'vault_retail',
        owner_label: 'VAULT730 Store',
        source: 'vault_house_retail',
        executable: true,
        generation: 12,
        revision: 4,
        issued_tick: 100,
        expires_tick: 105,
        ttl_ticks: 5,
        expires_at_ms: 1_766_210_300_000,
      }),
      instance({
        id: 'vinst_300_skin-x_fn_normal',
        sale_cents: 200,
        promo_id: null,
        offer_id: 300,
        slot_id: 300,
        owner_label: 'VAULT730 Store',
        source: 'vault_house_retail',
        executable: true,
      }),
    ]
    const onBuyMany = vi.fn()
    renderList({ instances: withOffers, onBuyMany })
    const rows = screen.getAllByTestId('vault-instance-row')
    expect(rows[0]).toHaveAttribute('data-offer-id', '299')
    expect(rows[0]).toHaveAttribute('data-slot-id', '299')
    expect(rows[0]).toHaveAttribute('data-owner-label', 'VAULT730 Store')
    expect(rows[0]).toHaveAttribute('data-source', 'vault_house_retail')
    expect(within(rows[0]!).getByTestId('vault-offer-meta')).toHaveTextContent(
      'Offer #299 · VAULT730 Store · vault_house_retail',
    )
    await user.click(screen.getByRole('button', { name: 'Buy all 2 · $3.00' }))
    expect(onBuyMany).toHaveBeenCalledWith(withOffers)
  })

  it('shows per-offer checkboxes and Buy all 3 with the summed total', async () => {
    const user = userEvent.setup()
    const onBuyMany = vi.fn()
    renderList({ onBuyMany })
    const rows = screen.getAllByTestId('vault-instance-row')
    expect(rows).toHaveLength(3)
    for (const row of rows) {
      expect(within(row).getByRole('checkbox')).toBeInTheDocument()
      expect(within(row).getByRole('button', { name: /Buy · \$/ })).toBeInTheDocument()
    }
    expect(screen.queryByText(/inst_exp|inst_cheap|inst_mid/)).not.toBeInTheDocument()
    const buyAll = screen.getByRole('button', { name: 'Buy all 3 · $6.00' })
    expect(buyAll).toBeEnabled()
    await user.click(buyAll)
    expect(onBuyMany).toHaveBeenCalledTimes(1)
    expect(onBuyMany).toHaveBeenCalledWith(offers)
  })

  it('selects the cheapest N offers by quantity and sends exact ids', async () => {
    const user = userEvent.setup()
    const onBuyMany = vi.fn()
    renderList({ onBuyMany })
    const qty = screen.getByRole('textbox', { name: 'Offers to buy (cheapest first)' })
    await user.clear(qty)
    await user.type(qty, '2')
    const buySelected = screen.getByRole('button', { name: 'Buy 2 of 3 · $3.00' })
    expect(buySelected).toBeEnabled()
    await user.click(buySelected)
    expect(onBuyMany).toHaveBeenCalledWith([offers[1], offers[2]])
  })

  it('supports manual checkboxes, select all and preserves selection across refresh', async () => {
    const user = userEvent.setup()
    const onBuyMany = vi.fn()
    const { rerender } = renderList({ onBuyMany })
    await user.click(screen.getByRole('checkbox', { name: 'Select all 3 offers' }))
    expect(screen.getByRole('button', { name: 'Buy 3 of 3 · $6.00' })).toBeEnabled()

    // Refresh drops inst_mid; selection keeps the still-present inst_exp/inst_cheap.
    const refreshed = [offers[0]!, offers[1]!]
    rerender(
      <MemoryRouter>
        <VaultInstanceList
          detail={detail({ promo: null, promo_available_units: null, instances: refreshed })}
          instances={refreshed}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
          onBuyMany={onBuyMany}
        />
      </MemoryRouter>,
    )
    expect(screen.getByRole('button', { name: 'Buy 2 of 2 · $4.00' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Clear offer selection' }))
    expect(screen.getByRole('button', { name: 'Buy 0 of 2 · $0.00' })).toBeDisabled()
    await user.click(screen.getByRole('checkbox', { name: 'Select all 2 offers' }))
    expect(screen.getByRole('button', { name: 'Buy all 2 · $4.00' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Buy all 2 · $4.00' }))
    expect(onBuyMany).toHaveBeenLastCalledWith(refreshed)
  })

  it('disables multi-offer selection when promo allocation is exhausted', () => {
    const exhausted = detail({
      promo_available_units: 0,
      promo: { ...detail().promo!, promo_available_units: 0 },
      stock_units: 0,
      instances: offers,
    })
    render(
      <MemoryRouter>
        <VaultInstanceList
          detail={exhausted}
          instances={offers}
          onAdd={vi.fn()}
          onBuy={vi.fn()}
          onBuyMany={vi.fn()}
        />
      </MemoryRouter>,
    )
    expect(screen.getByRole('button', { name: 'Buy all 3 · $6.00' })).toBeDisabled()
    expect(screen.getByRole('checkbox', { name: 'Select all 3 offers' })).toBeDisabled()
  })
})
