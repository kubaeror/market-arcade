import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from '../../api/client'
import type {
  InventoryItem,
  PartnerInfo,
  ShopCatalogItem,
  ShopCatalogResponse,
  ShopTradePreview,
  ShopTradeRequest,
  ShopTradeResult,
  VaultItemDetail,
} from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { ShopTradeWorkspace } from './ShopTradeWorkspace'

const hoisted = vi.hoisted(() => ({
  shopItems: vi.fn(),
  shopPreview: vi.fn(),
  shopExecute: vi.fn(),
  inventoryList: vi.fn(),
  vaultDetail: vi.fn(),
  lastShopParams: null as Record<string, unknown> | null,
  catalog: [] as ShopCatalogItem[],
  inventory: [] as InventoryItem[],
  detail: null as VaultItemDetail | null,
  previewImpl: null as null | ((body: ShopTradeRequest) => Promise<ShopTradePreview>),
  executeImpl: null as null | ((body: ShopTradeRequest, key: string) => Promise<ShopTradeResult>),
}))

vi.mock('../../api/endpoints', () => ({
  exchangeApi: {
    shopItems: hoisted.shopItems,
    shopPreview: hoisted.shopPreview,
    shopExecute: hoisted.shopExecute,
  },
  inventoryApi: {
    list: hoisted.inventoryList,
  },
  vaultApi: {
    detail: hoisted.vaultDetail,
  },
  marketApi: {
    candles: vi.fn(async () => ({
      sku: 'sticker-103_stack',
      interval: '1h',
      tick_ms: 300_000,
      items: [],
      reference_price_cents: 2000,
      fvm_cents: 1500,
      world_time_ms: 1_000_000,
    })),
  },
  itemSystemsApi: {
    pedigree: vi.fn(async () => ({
      revision: 1,
      world_time_ms: 1_000_000,
      instance_id: 'inst_1',
      sku: 'skin-x',
      eligible: false,
      activated_at_ms: null,
      certificate: null,
      featured: false,
      premium_bps: 0,
      entries: [],
    })),
  },
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 1_000_000,
}))

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="location">{location.pathname + location.search}</output>
}

const tradeDesk: PartnerInfo = {
  id: 'trade_desk',
  actor_id: 'vault_trade_desk',
  kind: 'trade_desk',
  model: 'trade_desk',
  contact: null,
  profile_id: null,
  unlocked: true,
  name: 'VAULT730 Trade Desk',
  margin_bps: 100,
  counter_max_shortfall_bps: 2_500,
  vault_balance_cents: 10_000_000,
  inventory_positions: 100,
}

const promoItem: ShopCatalogItem = {
  sku: 'sticker-103_stack',
  base_id: 'sticker-103',
  name: 'Sticker | High',
  base_name: 'Sticker | High',
  image: 'sticker-103.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_rare',
  rarity_name: 'High Grade',
  rarity_color: '#4b69ff',
  collection: null,
  collection_name: null,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  stackable: true,
  floatless: false,
  bulk_purchasable: true,
  kind: 'stackable',
  reference_price_cents: 2000,
  fvm_cents: 1500,
  normal_sale_cents: 2000,
  sale_cents: 1200,
  discount_vs_reference_bps: 4000,
  promo_savings_cents: 800,
  promo: {
    id: 'promo_1',
    kind: 'scheduled',
    sku: 'sticker-103_stack',
    discount_bps: 4000,
    qty_limit: 10,
    qty_sold: 7,
    remaining_qty: 3,
    start_at_ms: 0,
    end_at_ms: 4_600_000,
    active: true,
    promo_available_units: 3,
  },
  promo_id: 'promo_1',
  promo_discount_bps: 4000,
  promo_end_at_ms: 4_600_000,
  promo_ends_in_ms: 3_600_000,
  promo_remaining_qty: 3,
  promo_qty_limit: 10,
  promo_available_units: 3,
  stock_units: 5,
  purchasable_stock_units: 5,
  effective_available_units: 3,
  in_stock: true,
  delivery_lock_ms: 1_800_000,
  tradable: true,
}

const uniqueItem: ShopCatalogItem = {
  ...promoItem,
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
}

const floatlessItem: ShopCatalogItem = {
  ...uniqueItem,
  sku: 'knife-vanilla_fn_normal',
  base_id: 'knife-vanilla',
  name: '★ Knife',
  base_name: '★ Knife',
  image: 'knife.png',
  category: 'knives',
  category_name: 'Knives',
  rarity: 'rarity_ancient_weapon',
  rarity_name: 'Covert',
  rarity_color: '#eb4b4b',
  kind: 'unique_skin_variant',
  stackable: false,
  floatless: true,
  bulk_purchasable: true,
  wear: null,
  wear_name: null,
  edition: null,
  edition_name: null,
  reference_price_cents: 11_000,
  fvm_cents: 9_500,
  normal_sale_cents: 12_000,
  sale_cents: 10_000,
  discount_vs_reference_bps: 1_667,
  stock_units: 4,
  purchasable_stock_units: 4,
  effective_available_units: 4,
  in_stock: true,
}

const giveStack: InventoryItem = {
  kind: 'stack',
  id: 'stk_1',
  instance_id: null,
  stack_id: 'stk_1',
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  image: 'sticker-34.png',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_common',
  rarity_name: 'Consumer Grade',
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
  sticker_previews: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 90,
  unit_cost_cents: 30,
  value_cents: 99,
  unit_value_cents: 33,
  pnl_cents: 9,
  acquired_at_ms: 0,
  source: 'reward',
  locker_id: null,
  effective_locker_id: null,
  tags: [],
  provenance_eligible: false,
}

const nonTradableKey: InventoryItem = {
  ...giveStack,
  kind: 'stack',
  id: 'stk_key',
  stack_id: 'stk_key',
  sku: 'key-1385_stack',
  base_id: 'key-1385',
  name: 'CS20 Case Key',
  base_name: 'CS20 Case Key',
  qty: 1,
  tradable: false,
}

const uniqueDetail = {
  ...uniqueItem,
  description: null,
  variants: [],
  instances: [
    {
      id: 'inst_house_1',
      float_micro: 67_300,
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
      } as unknown as VaultItemDetail['instances'][number]['provenance'],
      sale_cents: 56_400,
      buyback_cents: 50_000,
      promo_id: null,
    },
    {
      id: 'inst_house_2',
      float_micro: 12_345,
      wear: 'fn',
      edition: 'normal',
      pattern_seed: 12,
      pattern_label: 'Fade',
      pattern_tier: 'fade',
      stickers: [],
      provenance: {
        eligible: false,
        featured: false,
        certificate: null,
      } as unknown as VaultItemDetail['instances'][number]['provenance'],
      sale_cents: 60_000,
      buyback_cents: 52_000,
      promo_id: null,
    },
  ],
  quote: {} as never,
  quota: null,
  history: [],
  recent_trades: [],
  revision: 1,
  world_time_ms: 1_000_000,
} as unknown as VaultItemDetail

function catalogResponse(items: ShopCatalogItem[]): ShopCatalogResponse {
  return {
    items,
    total: items.length > 0 ? 48 : 0,
    page: 1,
    per_page: 24,
    total_pages: items.length > 0 ? 3 : 1,
    facets: {
      categories: [
        { id: 'stickers', name: 'Stickers', count: 1 },
        { id: 'rifles', name: 'Rifles', count: 1 },
        { id: 'knives', name: 'Knives', count: 1 },
      ],
      rarities: [
        { id: 'rarity_rare', name: 'High Grade', count: 1 },
        { id: 'rarity_mythical_weapon', name: 'Restricted', count: 1 },
      ],
      collections: [{ id: 'collection-set-dust', name: 'The Dust Collection', count: 1 }],
      wears: [{ id: 'fn', name: 'Factory New', count: 1 }],
      editions: [{ id: 'normal', name: 'Normal', count: 1 }],
    },
    revision: 1,
    world_time_ms: 1_000_000,
  }
}

function previewForRequest(body: ShopTradeRequest): ShopTradePreview {
  const giveLines = [
    ...body.give_instances.map((instanceId, index) => ({
      index,
      kind: 'instance',
      instance_id: instanceId,
      sku: 'skin-owned',
      qty: 1,
      unit_fvm_cents: 600,
      unit_value_cents: 500,
      line_value_cents: 500,
      promo_purchase: false,
      promo_guard_cap_cents: null,
    })),
    ...body.give_stacks.map((line, offset) => ({
      index: body.give_instances.length + offset,
      kind: 'stack',
      instance_id: null,
      sku: line.sku,
      qty: line.qty,
      unit_fvm_cents: 40,
      unit_value_cents: 33,
      line_value_cents: 33 * line.qty,
      promo_purchase: false,
      promo_guard_cap_cents: null,
    })),
  ]
  const receiveLines = body.receive_items.map((line, index) => {
    if (line.instance_id) {
      return {
        index,
        kind: 'instance',
        instance_id: line.instance_id,
        sku: uniqueItem.sku,
        qty: 1,
        valid: true,
        reason: null,
        available: 1,
        stock_units: 2,
        normal_unit_price_cents: 56_400,
        unit_price_cents: 56_400,
        promo_savings_cents: 0,
        line_total_cents: 56_400,
        promo: null,
        promo_id: null,
        promo_discount_bps: null,
        promo_end_at_ms: null,
        promo_remaining_qty: null,
        promo_qty_limit: null,
        promo_available_units: null,
      }
    }
    const qty = line.qty ?? 1
    if (line.sku === floatlessItem.sku) {
      return {
        index,
        kind: 'bulk',
        instance_id: null,
        sku: line.sku,
        qty,
        valid: true,
        reason: null,
        available: 4,
        stock_units: 4,
        normal_unit_price_cents: 12_000,
        unit_price_cents: 10_000,
        promo_savings_cents: 0,
        line_total_cents: 10_000 * qty,
        promo: null,
        promo_id: null,
        promo_discount_bps: null,
        promo_end_at_ms: null,
        promo_remaining_qty: null,
        promo_qty_limit: null,
        promo_available_units: null,
      }
    }
    return {
      index,
      kind: 'stack',
      instance_id: null,
      sku: line.sku ?? '',
      qty,
      valid: true,
      reason: null,
      available: 3,
      stock_units: 5,
      normal_unit_price_cents: 2000,
      unit_price_cents: 1200,
      promo_savings_cents: 800 * qty,
      line_total_cents: 1200 * qty,
      promo: promoItem.promo,
      promo_id: 'promo_1',
      promo_discount_bps: 4000,
      promo_end_at_ms: 4_600_000,
      promo_remaining_qty: 3,
      promo_qty_limit: 10,
      promo_available_units: 3,
    }
  })
  const giveValue = giveLines.reduce((sum, line) => sum + line.line_value_cents, 0)
  const receiveValue = receiveLines.reduce((sum, line) => sum + line.line_total_cents, 0)
  const promoSavings = receiveLines.reduce((sum, line) => sum + line.promo_savings_cents, 0)
  const giveExceeds = giveValue > receiveValue
  const topup = Math.max(0, receiveValue - giveValue)
  const wallet = 100_000
  const sufficient = wallet >= topup
  const valid = !giveExceeds
  const issues = []
  if (giveExceeds) {
    issues.push({
      code: 'insufficient_shop_value',
      message: 'Give-side value exceeds receive-side value; excess value is not paid out',
    })
  }
  if (!sufficient) {
    issues.push({ code: 'insufficient_funds', message: 'Vault Balance short' })
  }
  return {
    revision: 1,
    world_time_ms: 1_000_000,
    valid,
    can_execute: valid && sufficient && receiveValue > 0,
    all_available: true,
    sufficient_balance: sufficient,
    give_lines: giveLines,
    receive_lines: receiveLines,
    changed_lines: [],
    issues,
    give_value_cents: giveValue,
    receive_value_cents: receiveValue,
    promo_savings_cents: promoSavings,
    required_topup_cents: topup,
    excess_give_value_cents: Math.max(0, giveValue - receiveValue),
    give_exceeds_receive: giveExceeds,
    wallet_vault_cents: wallet,
    vault_balance_after_cents: Math.max(0, wallet - topup),
    shortfall_cents: Math.max(0, topup - wallet),
    give_item_count: giveLines.reduce((sum, line) => sum + line.qty, 0),
    receive_item_count: receiveLines.reduce((sum, line) => sum + line.qty, 0),
    expected_give_value_cents: body.expected_give_value_cents ?? null,
    expected_receive_value_cents: body.expected_receive_value_cents ?? null,
    expected_topup_cents: body.expected_topup_cents ?? null,
  }
}

function resultFor(body: ShopTradeRequest): ShopTradeResult {
  const preview = previewForRequest(body)
  const purchasedInstances = preview.receive_lines.flatMap((line) => {
    if (line.kind === 'bulk') {
      return Array.from(
        { length: line.qty },
        (_, index) => `inst_bulk_${line.index}_${index + 1}`,
      )
    }
    if (line.kind === 'instance' && line.instance_id) {
      return [line.instance_id]
    }
    return []
  })
  return {
    revision: 2,
    world_time_ms: 1_000_000,
    give_lines: preview.give_lines,
    receive_lines: preview.receive_lines.map((line) => ({
      index: line.index,
      kind: line.kind,
      instance_id: line.kind === 'bulk' ? null : line.instance_id,
      stack_id: line.kind === 'stack' ? 'stk_new' : null,
      sku: line.sku,
      qty: line.qty,
      normal_unit_price_cents: line.normal_unit_price_cents,
      unit_price_cents: line.unit_price_cents,
      promo_savings_cents: line.promo_savings_cents,
      line_total_cents: line.line_total_cents,
      promo_id: line.promo_id,
      promo_discount_bps: line.promo_discount_bps,
      promo_remaining_qty: line.promo_remaining_qty,
      promo_qty_limit: line.promo_qty_limit,
    })),
    give_value_cents: preview.give_value_cents,
    receive_value_cents: preview.receive_value_cents,
    promo_savings_cents: preview.promo_savings_cents,
    required_topup_cents: preview.required_topup_cents,
    balance_before_cents: preview.wallet_vault_cents,
    balance_after_cents: preview.vault_balance_after_cents,
    ledger_entry_id: 7,
    lock_until_ms: 2_800_000,
    tape_entry_ids: [1, 2],
    purchased_instances: purchasedInstances,
    purchased_stacks: [],
    removed_instances: [],
    removed_stacks: [],
    give_item_count: preview.give_item_count,
    receive_item_count: preview.receive_item_count,
    message: `Shop trade complete — received ${preview.receive_item_count} item${preview.receive_item_count === 1 ? '' : 's'}.`,
  }
}

function renderWorkspace(options: {
  initialEntry?: string
  favorites?: Set<string>
  onToggleFavorite?: (sku: string) => void
  onPartnerChange?: (id: string) => void
  vaultBalanceCents?: number
} = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const invalidateSpy = vi.spyOn(client, 'invalidateQueries')
  const onToggleFavorite = options.onToggleFavorite ?? vi.fn()
  const onPartnerChange = options.onPartnerChange ?? vi.fn()
  const result = render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter initialEntries={[options.initialEntry ?? '/exchange?tab=trade&partner=shop']}>
          <ShopTradeWorkspace
            profileId="p_me"
            vaultBalanceCents={options.vaultBalanceCents ?? 100_000}
            partners={[tradeDesk]}
            partnersError={null}
            onRetryPartners={vi.fn()}
            onPartnerChange={onPartnerChange}
            favorites={options.favorites ?? new Set()}
            onToggleFavorite={onToggleFavorite}
          />
          <LocationProbe />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { ...result, client, invalidateSpy, onToggleFavorite, onPartnerChange }
}

function cardMainButton(container: HTMLElement, testId: string, sku: string): HTMLElement {
  const card = within(container)
    .getAllByTestId(testId)
    .find((entry) => entry.getAttribute('data-sku') === sku)
  if (!card) {
    throw new Error(`card ${sku} not found`)
  }
  const button = card.querySelector('button[aria-pressed]')
  if (!button) {
    throw new Error(`card ${sku} has no toggle button`)
  }
  return button as HTMLElement
}

async function selectPromoAndGive(user: ReturnType<typeof userEvent.setup>) {
  await user.click(
    cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
  )
  await user.click(
    cardMainButton(
      screen.getByTestId('trade-inventory-panel'),
      'trade-item-card',
      'sticker-34_stack',
    ),
  )
  await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled(), { timeout: 2000 })
}

describe('ShopTradeWorkspace', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    hoisted.catalog = [promoItem, uniqueItem]
    hoisted.inventory = [giveStack, nonTradableKey]
    hoisted.detail = uniqueDetail
    hoisted.lastShopParams = null
    hoisted.previewImpl = null
    hoisted.executeImpl = null
    hoisted.shopItems.mockImplementation(async (params: Record<string, unknown>) => {
      hoisted.lastShopParams = params
      return catalogResponse(hoisted.catalog)
    })
    hoisted.shopPreview.mockImplementation(async (body: ShopTradeRequest) =>
      hoisted.previewImpl ? hoisted.previewImpl(body) : previewForRequest(body),
    )
    hoisted.shopExecute.mockImplementation(async (body: ShopTradeRequest, key: string) =>
      hoisted.executeImpl ? hoisted.executeImpl(body, key) : resultFor(body),
    )
    hoisted.inventoryList.mockImplementation(async () => ({
      items: hoisted.inventory,
      total: hoisted.inventory.length,
      revision: 1,
      world_time_ms: 1_000_000,
    }))
    hoisted.vaultDetail.mockImplementation(async () => hoisted.detail)
  })

  it('syncs shop filters/search/sort/facets/pagination with the URL and preserves partner/tab', async () => {
    const user = userEvent.setup()
    const onPartnerChange = vi.fn()
    renderWorkspace({
      initialEntry:
        '/exchange?tab=trade&partner=shop&search=ak&sort=price_asc&categories=rifles&only_promo=1&in_stock=1',
      onPartnerChange,
    })
    await screen.findByTestId('shop-grid')
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    expect(hoisted.lastShopParams).toMatchObject({
      search: 'ak',
      sort: 'price_asc',
      categories: 'rifles',
      only_promo: true,
      in_stock: true,
      page: 1,
      per_page: 24,
    })
    await user.click(filtersButton)
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /Rifles/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /On sale only/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /In stock only/ })).toBeChecked()

    await user.click(screen.getByRole('checkbox', { name: /On sale only/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('only_promo=1'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.only_promo).toBeUndefined())

    await user.click(screen.getByRole('checkbox', { name: /Rifles/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('categories=rifles'),
    )
    await user.click(screen.getByRole('checkbox', { name: /Knives/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('categories=knives'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.categories).toBe('knives'))

    const search = screen.getByLabelText('Search VAULT730 Shop')
    await user.clear(search)
    await user.type(search, 'banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 1500 },
    )
    await waitFor(() => expect(hoisted.lastShopParams?.search).toBe('banana'), { timeout: 1500 })

    await user.selectOptions(screen.getByLabelText('Shop exterior'), 'fn')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('wear=fn'))
    await waitFor(() => expect(hoisted.lastShopParams?.wear).toBe('fn'))
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('banana')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument(),
    )

    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'discount_desc')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('sort=discount_desc'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.sort).toBe('discount_desc'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')

    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('page=2'))
    await waitFor(() => expect(hoisted.lastShopParams?.page).toBe(2))

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    expect(onPartnerChange).toHaveBeenCalledWith('trade_desk')
  })

  it('renders loading, error/retry and empty catalog states', async () => {
    hoisted.shopItems.mockImplementationOnce(() => new Promise(() => {}))
    const loading = renderWorkspace()
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.shopItems.mockRejectedValueOnce(new Error('Shop unavailable'))
    const errored = renderWorkspace()
    expect(await screen.findByText('Shop unavailable')).toBeInTheDocument()
    hoisted.shopItems.mockImplementation(async (params: Record<string, unknown>) => {
      hoisted.lastShopParams = params
      return catalogResponse(hoisted.catalog)
    })
    await userEvent.setup().click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByTestId('shop-grid')).toBeInTheDocument()
    errored.unmount()

    hoisted.catalog = []
    renderWorkspace({ initialEntry: '/trade?partner=shop&search=none' })
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Reset filters' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('search=none'),
    )
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })

  it('hides non-tradable inventory, previews promo trade, confirms, executes idempotently and invalidates', async () => {
    const user = userEvent.setup()
    const { invalidateSpy } = renderWorkspace()
    await screen.findByTestId('shop-grid')

    // Non-tradable keys are hidden with the shared B guard note.
    expect(screen.getByRole('note')).toHaveTextContent(/1 non-tradable item hidden/i)
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()

    // Promo card shows effective availability, countdown and promo badge.
    const card = within(screen.getByTestId('shop-grid'))
      .getAllByTestId('shop-item-card')
      .find((entry) => entry.getAttribute('data-sku') === 'sticker-103_stack')!
    expect(card).toHaveTextContent('3 of 10 left at promo price')
    expect(card).toHaveTextContent('01:00:00')
    expect(card).toHaveTextContent('-40%')

    await selectPromoAndGive(user)
    await waitFor(() =>
      expect(screen.getByTestId('shop-offer-bar').querySelector('button')).toBeTruthy(),
    )
    await waitFor(() =>
      expect(screen.getByTestId('shop-required-topup')).toHaveTextContent('Top-up $35.01'),
    )
    expect(screen.getByTestId('shop-balance-after')).toHaveTextContent('$964.99')
    expect(screen.getByTestId('shop-promo-savings')).toHaveTextContent('Promo savings $24.00')
    expect(screen.getByTestId('shop-offer-status')).toHaveTextContent('Ready to trade')
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 3 of 3')
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 3 of 3')
    expect(screen.getByLabelText('Sticker | High quantity')).toHaveValue('3')
    expect(screen.getByLabelText('Sticker | Banana quantity')).toHaveValue('3')

    const firstPreviewBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(firstPreviewBody).toMatchObject({
      give_instances: [],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1200 },
      ],
    })
    expect(firstPreviewBody.expected_give_value_cents).toBeUndefined()

    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    expect(dialog).toHaveTextContent('Give items (3)')
    expect(dialog).toHaveTextContent('Receive shop items (3)')
    expect(dialog).toHaveTextContent('Sticker | High')
    expect(dialog).toHaveTextContent('Promo savings $24.00')
    expect(dialog).toHaveTextContent('promo ends')
    expect(dialog).toHaveTextContent('Required Vault top-up')
    expect(dialog).toHaveTextContent('$35.01')
    expect(dialog).toHaveTextContent('Vault Balance after')
    expect(dialog).toHaveTextContent('$964.99')
    expect(dialog).toHaveTextContent('TradeDesk 83% FVM')
    expect(dialog).toHaveTextContent('Market Balance is never used')

    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [executeBody, executeKey] = hoisted.shopExecute.mock.calls[0] as [
      ShopTradeRequest,
      string,
    ]
    expect(executeBody).toMatchObject({
      give_instances: [],
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1200 },
      ],
      expected_give_value_cents: 99,
      expected_receive_value_cents: 3600,
      expected_topup_cents: 3501,
    })
    expect(executeKey).toMatch(/^shop-/)

    const resultBanner = await screen.findByTestId('shop-trade-result')
    expect(resultBanner).toHaveTextContent('Shop trade complete')
    expect(resultBanner).toHaveTextContent('Received 3 items')
    expect(resultBanner).toHaveTextContent('Vault Balance after $964.99')
    expect(resultBanner).toHaveTextContent('Sticker | High')
    expect(
      await screen.findByText('Shop trade complete — received 3 items.'),
    ).toBeInTheDocument()

    // Selection resets after success.
    await waitFor(() =>
      expect(screen.getByTestId('shop-offer-status')).toHaveTextContent(
        'Add VAULT730 Shop items and tradable inventory items to start a trade.',
      ),
    )
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
    expect(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    ).toHaveAttribute('aria-pressed', 'false')

    const invalidatedKeys = invalidateSpy.mock.calls.map((call) =>
      JSON.stringify((call[0] as { queryKey?: unknown } | undefined)?.queryKey),
    )
    expect(invalidatedKeys).toContain(JSON.stringify(['exchange', 'shop']))
    expect(invalidatedKeys).toContain(JSON.stringify(['inventory']))
    expect(invalidatedKeys).toContain(JSON.stringify(['me']))
    expect(invalidatedKeys).toContain(JSON.stringify(['vault']))
    expect(invalidatedKeys).toContain(JSON.stringify(['tape']))
  })

  it('selects a concrete unique instance from the vault detail picker and passes instance_id + price', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      within(screen.getByTestId('shop-grid')).getByRole('button', {
        name: /Choose instance — AK-47 \| Redline/,
      }),
    )
    const picker = await screen.findByRole('dialog', {
      name: /Choose instance — AK-47 \| Redline/,
    })
    await waitFor(() => expect(hoisted.vaultDetail).toHaveBeenCalledWith(uniqueItem.sku))
    const rows = within(picker).getAllByTestId('shop-instance-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('0.0673')
    expect(rows[0]).toHaveTextContent('Blue Gem')
    expect(rows[0]).toHaveTextContent('$564.00')
    await user.click(
      within(picker).getByRole('button', {
        name: 'Select instance inst_house_1 for AK-47 | Redline',
      }),
    )
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: /Choose instance/ })).not.toBeInTheDocument(),
    )
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('Instance FN · 0.0673')
    expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent('$564.00 selected')

    await user.click(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    )
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled(), { timeout: 2000 })
    const previewBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(previewBody.receive_items).toEqual([
      { instance_id: 'inst_house_1', qty: 1, expected_unit_price_cents: 56_400 },
    ])

    // Reopen picker and remove the selected instance.
    await user.click(
      within(screen.getByTestId('shop-grid')).getByRole('button', {
        name: /Change instance — AK-47 \| Redline/,
      }),
    )
    const reopen = await screen.findByRole('dialog', { name: /Choose instance/ })
    await user.click(within(reopen).getByRole('button', { name: 'Remove from trade' }))
    await waitFor(() =>
      expect(screen.getByTestId('shop-instance-selection')).toHaveTextContent(
        'Choose a concrete house instance',
      ),
    )
  })

  it('shows no-payout and insufficient-funds blockers with execute disabled', async () => {
    const user = userEvent.setup()
    hoisted.previewImpl = async (body) => {
      const base = previewForRequest(body)
      return {
        ...base,
        valid: false,
        can_execute: false,
        give_exceeds_receive: true,
        give_value_cents: 5000,
        receive_value_cents: 1200,
        excess_give_value_cents: 3800,
        required_topup_cents: 0,
        issues: [
          {
            code: 'insufficient_shop_value',
            message: 'Give-side value exceeds receive-side value; excess value is not paid out',
          },
        ],
      }
    }
    const { unmount } = renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    expect(await screen.findByTestId('shop-no-payout-warning')).toHaveTextContent(
      'never pays cash or Vault Balance',
    )
    expect(screen.getByTestId('shop-issues')).toHaveTextContent(
      'Give value exceeds receive value — no payout is made for excess give value.',
    )
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
    unmount()

    hoisted.previewImpl = async (body) => {
      const base = previewForRequest(body)
      return {
        ...base,
        valid: false,
        can_execute: false,
        sufficient_balance: false,
        shortfall_cents: 500,
        required_topup_cents: 1167,
        vault_balance_after_cents: 0,
        issues: [{ code: 'insufficient_funds', message: 'Vault Balance short' }],
      }
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    expect(await screen.findByTestId('shop-insufficient-funds')).toHaveTextContent(
      'Vault Balance is $5.00 short of the $11.67 top-up. Market Balance is never used.',
    )
    expect(screen.getByTestId('shop-shortfall')).toHaveTextContent('Shortfall $5.00')
    expect(screen.getByRole('button', { name: 'Trade with Shop' })).toBeDisabled()
  })

  it('revalidates a 409 shop_trade_conflict, requires re-confirm and uses a new idempotency key', async () => {
    const user = userEvent.setup()
    let previewPhase = 0
    hoisted.previewImpl = async (body) => {
      previewPhase += 1
      const base = previewForRequest(body)
      if (previewPhase === 1) {
        return base
      }
      if (previewPhase === 2) {
        return {
          ...base,
          can_execute: false,
          receive_lines: base.receive_lines.map((line) => ({
            ...line,
            unit_price_cents: 1300,
            line_total_cents: 1300,
            promo_savings_cents: 700,
          })),
          receive_value_cents: 1300,
          promo_savings_cents: 700,
          required_topup_cents: 1267,
          vault_balance_after_cents: 98_733,
          changed_lines: [
            {
              index: 0,
              sku: 'sticker-103_stack',
              instance_id: null,
              expected_unit_price_cents: 1200,
              current_unit_price_cents: 1300,
              available: 3,
              reason: 'price_changed',
              message: 'price changed',
            },
            {
              index: 1,
              sku: 'total',
              instance_id: null,
              expected_unit_price_cents: 1200,
              current_unit_price_cents: 1300,
              available: 0,
              reason: 'total_changed',
              message: 'total changed',
            },
          ],
        }
      }
      return {
        ...base,
        receive_lines: base.receive_lines.map((line) => ({
          ...line,
          unit_price_cents: 1300,
          line_total_cents: 1300,
          promo_savings_cents: 700,
        })),
        receive_value_cents: 1300,
        promo_savings_cents: 700,
        required_topup_cents: 1267,
        vault_balance_after_cents: 98_733,
      }
    }
    let executeCalls = 0
    hoisted.executeImpl = async (body) => {
      executeCalls += 1
      if (executeCalls === 1) {
        throw new ApiError(409, 'shop_trade_conflict', 'Shop trade quote changed', {
          changed_lines: [
            {
              index: 0,
              sku: 'sticker-103_stack',
              instance_id: null,
              expected_unit_price_cents: 1200,
              current_unit_price_cents: 1300,
              available: 3,
              reason: 'price_changed',
              message: 'price changed',
            },
          ],
          new_total_cents: 1300,
          give_value_cents: 33,
          required_topup_cents: 1267,
        })
      }
      return resultFor(body)
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))

    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent(
      'Shop trade conflict',
    )
    expect(await within(dialog).findByTestId('shop-confirm-changed-lines')).toHaveTextContent(
      'price changed from $12.00 to $13.00',
    )
    const confirmButton = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    expect(confirmButton).toBeDisabled()
    const revalidate = await within(dialog).findByRole('button', {
      name: 'Accept updated prices',
    })
    await user.click(revalidate)
    await waitFor(() => expect(confirmButton).toBeEnabled())
    await user.click(confirmButton)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(2))

    const [firstBody, firstKey] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    const [secondBody, secondKey] = hoisted.shopExecute.mock.calls[1] as [
      ShopTradeRequest,
      string,
    ]
    expect(firstBody.expected_receive_value_cents).toBe(3600)
    expect(secondBody).toMatchObject({
      receive_items: [
        { sku: 'sticker-103_stack', qty: 3, expected_unit_price_cents: 1300 },
      ],
      expected_give_value_cents: 99,
      expected_receive_value_cents: 1300,
      expected_topup_cents: 1267,
    })
    expect(secondKey).not.toBe(firstKey)
    expect(await screen.findByTestId('shop-trade-result')).toHaveTextContent('Shop trade complete')
  })

  it('reuses the same idempotency key on retry of the same body and rotates it after key reuse errors', async () => {
    const user = userEvent.setup()
    let attempt = 0
    hoisted.executeImpl = async (body) => {
      attempt += 1
      if (attempt === 1) {
        throw new Error('Network down')
      }
      if (attempt === 2) {
        throw new ApiError(409, 'idempotency_key_reused', 'Idempotency key reused')
      }
      return resultFor(body)
    }
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const confirm = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    await user.click(confirm)
    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent('Network down')
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(2))
    expect(hoisted.shopExecute.mock.calls[1]?.[1]).toBe(hoisted.shopExecute.mock.calls[0]?.[1])
    expect(await within(dialog).findByTestId('shop-submit-error')).toHaveTextContent(
      'Request key reused',
    )
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(3))
    expect(hoisted.shopExecute.mock.calls[2]?.[1]).not.toBe(
      hoisted.shopExecute.mock.calls[0]?.[1],
    )
    expect(await screen.findByTestId('shop-trade-result')).toBeInTheDocument()
  })

  it('prevents double-submit while execute is pending', async () => {
    const user = userEvent.setup()
    let resolveExecute!: (value: ShopTradeResult) => void
    hoisted.executeImpl = (body) =>
      new Promise<ShopTradeResult>((resolve) => {
        resolveExecute = () => resolve(resultFor(body))
      })
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const confirm = within(dialog).getByRole('button', { name: 'Confirm shop trade' })
    await user.click(confirm)
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    await user.click(confirm)
    expect(hoisted.shopExecute).toHaveBeenCalledTimes(1)
    expect(confirm).toBeDisabled()
    resolveExecute(resultFor(hoisted.shopExecute.mock.calls[0]?.[0] as ShopTradeRequest))
    expect(await screen.findByTestId('shop-trade-result')).toBeInTheDocument()
  })

  it('reduces selected stack quantities and sends the UI qty in Shop preview and execute', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await selectPromoAndGive(user)
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled())
    await waitFor(() => expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 3 of 3'))

    await user.click(screen.getByRole('button', { name: /Decrease sticker \| high quantity/i }))
    await waitFor(() => {
      const calls = hoisted.shopPreview.mock.calls
      const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
      expect(last.receive_items).toEqual([
        { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 },
      ])
      expect(last.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 3 }])
    })
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 3')

    await user.click(screen.getByRole('button', { name: /Decrease sticker \| banana quantity/i }))
    await waitFor(() => {
      const calls = hoisted.shopPreview.mock.calls
      const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
      expect(last.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 2 }])
      expect(last.receive_items).toEqual([
        { sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 },
      ])
    })
    await waitFor(() =>
      expect(screen.getByTestId('shop-required-topup')).toHaveTextContent('Top-up $23.34'),
    )

    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [body] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    expect(body).toMatchObject({
      give_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
      receive_items: [{ sku: 'sticker-103_stack', qty: 2, expected_unit_price_cents: 1200 }],
      expected_give_value_cents: 66,
      expected_receive_value_cents: 2400,
      expected_topup_cents: 2334,
    })
  })

  it('treats floatless bulk shop items as quantity steppers and renders bulk preview/result ids', async () => {
    const user = userEvent.setup()
    hoisted.catalog = [promoItem, uniqueItem, floatlessItem]
    hoisted.inventory = [giveStack]
    renderWorkspace()
    await screen.findByTestId('shop-grid')

    const grid = screen.getByTestId('shop-grid')
    const floatlessCard = within(grid)
      .getAllByTestId('shop-item-card')
      .find((entry) => entry.getAttribute('data-sku') === floatlessItem.sku)!
    expect(floatlessCard).toHaveTextContent('Bulk')
    expect(floatlessCard).not.toHaveTextContent('0.0000')

    await user.click(cardMainButton(grid, 'shop-item-card', floatlessItem.sku))
    expect(
      screen.queryByRole('dialog', { name: /Choose instance/ }),
    ).not.toBeInTheDocument()
    expect(hoisted.vaultDetail).not.toHaveBeenCalled()
    expect(within(floatlessCard).getByTestId('shop-selected-qty')).toHaveTextContent(
      'Selected 4 of 4',
    )
    expect(within(floatlessCard).getByLabelText('★ Knife quantity')).toHaveValue('4')

    await user.click(
      cardMainButton(
        screen.getByTestId('trade-inventory-panel'),
        'trade-item-card',
        'sticker-34_stack',
      ),
    )
    await waitFor(() => expect(hoisted.shopPreview).toHaveBeenCalled(), { timeout: 2000 })
    const firstBody = hoisted.shopPreview.mock.calls[0]?.[0] as ShopTradeRequest
    expect(firstBody.receive_items).toEqual([
      { sku: floatlessItem.sku, qty: 4, expected_unit_price_cents: 10_000 },
    ])
    expect(firstBody.receive_items[0]).not.toHaveProperty('instance_id')

    await user.click(within(floatlessCard).getByRole('button', { name: /Decrease ★ knife quantity/i }))
    await waitFor(
      () => {
        const calls = hoisted.shopPreview.mock.calls
        const last = calls[calls.length - 1]?.[0] as ShopTradeRequest
        expect(last.receive_items).toEqual([
          { sku: floatlessItem.sku, qty: 3, expected_unit_price_cents: 10_000 },
        ])
      },
      { timeout: 2000 },
    )
    const submit = screen.getByRole('button', { name: 'Trade with Shop' })
    await waitFor(() => expect(submit).toBeEnabled(), { timeout: 2000 })
    await user.click(submit)

    const dialog = await screen.findByRole('dialog', { name: 'Confirm VAULT730 Shop trade?' })
    const receiveLine = within(dialog).getByTestId('shop-confirm-receive-line')
    expect(receiveLine).toHaveAttribute('data-kind', 'bulk')
    expect(receiveLine).toHaveTextContent('★ Knife')
    expect(receiveLine).toHaveTextContent('×3')
    await user.click(within(dialog).getByRole('button', { name: 'Confirm shop trade' }))
    await waitFor(() => expect(hoisted.shopExecute).toHaveBeenCalledTimes(1))
    const [executeBody] = hoisted.shopExecute.mock.calls[0] as [ShopTradeRequest, string]
    expect(executeBody.receive_items).toEqual([
      { sku: floatlessItem.sku, qty: 3, expected_unit_price_cents: 10_000 },
    ])

    const resultBanner = await screen.findByTestId('shop-trade-result')
    const resultLine = within(resultBanner).getByTestId('shop-result-receive-lines')
    expect(resultLine.querySelector('[data-kind="bulk"]')).toBeTruthy()
    expect(resultBanner).toHaveTextContent('★ Knife')
    expect(screen.getByTestId('shop-result-purchased-instances')).toHaveTextContent(
      'Added 3 new items to your inventory.',
    )
    expect(screen.getByTestId('shop-result-purchased-instances')).not.toHaveTextContent(
      'inst_bulk_0_1',
    )
  })

  it('clamps a selected bulk quantity when shop stock drops after refresh', async () => {
    const user = userEvent.setup()
    hoisted.catalog = [floatlessItem]
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', floatlessItem.sku),
    )
    expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 4 of 4')

    hoisted.catalog = [
      {
        ...floatlessItem,
        stock_units: 2,
        purchasable_stock_units: 2,
        effective_available_units: 2,
      },
    ]
    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'price_desc')
    await waitFor(() => {
      expect(screen.getByTestId('shop-selected-qty')).toHaveTextContent('Selected 2 of 2')
    })
    expect(screen.getByLabelText('★ Knife quantity')).toHaveValue('2')
  })

  it('lets a selected sold-out stack be deselected from the refreshed shop card', async () => {
    const user = userEvent.setup()
    renderWorkspace()
    await screen.findByTestId('shop-grid')
    await user.click(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
    )
    expect(
      cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
    ).toHaveAttribute('aria-pressed', 'true')

    hoisted.catalog = [
      {
        ...promoItem,
        in_stock: false,
        effective_available_units: 0,
        stock_units: 0,
        purchasable_stock_units: 0,
      },
      uniqueItem,
    ]
    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'price_desc')
    await waitFor(() =>
      expect(
        screen.getByTestId('shop-grid').querySelector('[data-sku="sticker-103_stack"]'),
      ).toHaveTextContent(/Sold out/),
    )
    const soldOutToggle = cardMainButton(
      screen.getByTestId('shop-grid'),
      'shop-item-card',
      'sticker-103_stack',
    )
    expect(soldOutToggle).toBeEnabled()
    expect(soldOutToggle).toHaveAttribute('aria-pressed', 'true')
    await user.click(soldOutToggle)
    await waitFor(() =>
      expect(
        cardMainButton(screen.getByTestId('shop-grid'), 'shop-item-card', 'sticker-103_stack'),
      ).toHaveAttribute('aria-pressed', 'false'),
    )
  })
})
