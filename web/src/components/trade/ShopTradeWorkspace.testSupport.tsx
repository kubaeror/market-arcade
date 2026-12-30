import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeEach, expect, vi } from 'vitest'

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

export const promoItem: ShopCatalogItem = {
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

export const uniqueItem: ShopCatalogItem = {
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

export const floatlessItem: ShopCatalogItem = {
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

export const giveStack: InventoryItem = {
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

export function catalogResponse(items: ShopCatalogItem[]): ShopCatalogResponse {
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

export function previewForRequest(body: ShopTradeRequest): ShopTradePreview {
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

export function resultFor(body: ShopTradeRequest): ShopTradeResult {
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

export function renderWorkspace(options: {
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

export function cardMainButton(container: HTMLElement, testId: string, sku: string): HTMLElement {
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

export async function selectPromoAndGive(user: ReturnType<typeof userEvent.setup>) {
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

export { hoisted }

export function resetShopTradeWorkspaceMocks() {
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
}
