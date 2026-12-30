import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { vi } from 'vitest'

import type { ExchangePreview, InventoryItem, PartnerInfo, TradeInventoryItem, TradeItemsResponse } from '../../api/types'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { TradePage } from './TradePage'

const hoisted = vi.hoisted(() => ({
  preview: vi.fn(),
  createOffer: vi.fn(),
  lastParams: null as Record<string, unknown> | null,
  partners: [] as PartnerInfo[],
  trade: null as TradeItemsResponse | null,
  inventory: [] as InventoryItem[],
  inventoryLoading: false,
  inventoryError: null as unknown,
  favoritesItems: [] as string[],
  toggleFavorites: [] as Array<{ sku: string; favorite?: boolean }>,
  suggest: vi.fn(),
  selectBudget: vi.fn(),
  favorites: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  exchangeApi: {
    preview: hoisted.preview,
    createOffer: hoisted.createOffer,
    suggest: hoisted.suggest,
    selectBudget: hoisted.selectBudget,
    favorites: hoisted.favorites,
    toggleFavorite: hoisted.toggleFavorites,
    shopItems: vi.fn(async () => ({
      items: [],
      total: 0,
      page: 1,
      per_page: 24,
      total_pages: 1,
      facets: { categories: [], rarities: [], collections: [], wears: [], editions: [] },
      revision: 1,
      world_time_ms: 1_000_000,
    })),
    shopPreview: vi.fn(),
    shopExecute: vi.fn(),
  },
  vaultApi: {
    detail: vi.fn(),
  },
  marketApi: {
    candles: vi.fn(async () => ({
      sku: 'sticker-34_stack',
      interval: '1h',
      tick_ms: 300_000,
      items: [],
      reference_price_cents: 33,
      fvm_cents: 33,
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

vi.mock('../../hooks/queries', () => ({
  useMe: () => ({
    data: {
      id: 'p_me',
      name: 'Alice',
      avatar: { initials: 'A', color: '#444' },
      difficulty: 'standard',
      created_at_ms: 0,
      last_played_at_ms: null,
      retired: false,
      balances: { market_cents: 0, vault_cents: 100_000 },
      escrow: { market_cents: 0, vault_cents: 0 },
      net_worth_cents: 100_000,
      external_inflow_cents: 0,
      inventory_fvm_cents: 0,
      debt_cents: 0,
      settings: {},
      flags: [],
      titles: [],
      achievements: [],
      lockers: [],
      auto_file_rules: [],
      lock_rules: { purchase_lock_ms: 0, reward_lock_ms: 0, offer_expiry_ms: 0, trade_lock_multiplier_default_bps: 10000 },
      contacts: {},
      recent_notifications: [],
      recent_journal: [],
    },
  }),
}))

vi.mock('../../hooks/venueQueries', () => ({
  useExchangePartners: () => ({
    data: { items: hoisted.partners, total: hoisted.partners.length, revision: 1, world_time_ms: 1_000_000 },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useTradeItems: (params: Record<string, unknown>) => {
    hoisted.lastParams = params
    return {
      data: hoisted.trade,
      isLoading: false,
      isError: false,
      isFetching: false,
      error: null,
      refetch: vi.fn(),
    }
  },
  useTradeFavorites: () => ({
    data: {
      items: hoisted.favoritesItems,
      total: hoisted.favoritesItems.length,
      revision: 1,
      world_time_ms: 1_000_000,
    },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useToggleTradeFavorite: () => ({
    mutate: (
      vars: { sku: string; favorite?: boolean },
      options?: { onSuccess?: (data: unknown) => void },
    ) => {
      hoisted.toggleFavorites.push(vars)
      if (vars.favorite) {
        if (!hoisted.favoritesItems.includes(vars.sku)) {
          hoisted.favoritesItems = [...hoisted.favoritesItems, vars.sku]
        }
      } else {
        hoisted.favoritesItems = hoisted.favoritesItems.filter((sku) => sku !== vars.sku)
      }
      options?.onSuccess?.({
        items: hoisted.favoritesItems,
        total: hoisted.favoritesItems.length,
        sku: vars.sku,
        favorite: vars.favorite,
        revision: 2,
        world_time_ms: 1_000_000,
      })
    },
    isPending: false,
  }),
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: hoisted.inventoryLoading
      ? undefined
      : {
          items: hoisted.inventory,
          total: hoisted.inventory.length,
          revision: 1,
          world_time_ms: 1_000_000,
        },
    isLoading: hoisted.inventoryLoading,
    isError: Boolean(hoisted.inventoryError),
    error: hoisted.inventoryError,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 1_000_000,
}))

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="location">{location.pathname + location.search}</output>
}

export const partner: PartnerInfo = {
  id: 'trade_desk',
  actor_id: 'vault_trade_desk',
  kind: 'trade_desk',
  model: 'trade_desk',
  contact: null,
  profile_id: null,
  unlocked: true,
  name: 'VAULT730 Trade Desk',
  margin_bps: 100,
  counter_max_shortfall_bps: 2500,
  vault_balance_cents: 10_000_000,
  inventory_positions: 100,
}

export const collectorPartner: PartnerInfo = {
  ...partner,
  id: 'bot_collector',
  actor_id: 'bot_collector',
  kind: 'bot',
  model: 'collector',
  name: 'Collector Fund Bot',
  inventory_positions: 12,
  vault_balance_cents: 1_000_000,
}

export const lockedPartner: PartnerInfo = {
  ...partner,
  id: 'contact_locked',
  actor_id: 'contact_locked',
  kind: 'contact',
  model: 'collector',
  name: 'Locked Contact',
  unlocked: false,
}

export const siteItem: TradeInventoryItem = {
  kind: 'stack',
  instance_id: null,
  base_id: 'sticker-34',
  sku: 'sticker-34_stack',
  qty: 5,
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
  wear: null,
  wear_name: null,
  edition: null,
  pattern_tier: null,
  float_micro: null,
  stickers: [],
  sticker_count: 0,
  fvm_cents: 33,
  reference_price_cents: 33,
  partner_value_cents: 32,
  discount_vs_reference_bps: 303,
  below_steam: true,
  unlock_at_ms: null,
  locked: false,
}

export const inventoryItem: InventoryItem = {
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

export const tradeResponse: TradeItemsResponse = {
  partner,
  items: [siteItem],
  total: 1,
  page: 1,
  per_page: 24,
  total_pages: 1,
  facets: {
    categories: [{ id: 'stickers', name: 'Stickers', count: 1 }],
    wears: [{ id: 'fn', name: 'Factory New', count: 1 }],
    editions: [{ id: 'normal', name: 'Normal', count: 1 }],
    rarities: [{ id: 'rarity_common', name: 'Consumer Grade', count: 1 }],
    collections: [],
    pattern_tiers: [],
    below_steam_count: 1,
  },
  revision: 1,
  world_time_ms: 1_000_000,
}

export const basePreview = (overrides: Partial<ExchangePreview> = {}): ExchangePreview => ({
  partner: {
    id: 'trade_desk',
    actor_id: 'vault_trade_desk',
    kind: 'trade_desk',
    model: 'trade_desk',
    contact: null,
    profile_id: null,
    unlocked: true,
  },
  give_lines: [],
  receive_lines: [],
  profile_gives_value_cents: 0,
  partner_gives_value_cents: 32,
  commission_bps: 300,
  commission_cents: 1,
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  profile_required_vault_cents: 1,
  partner_required_vault_cents: 0,
  profile_vault_balance_cents: 100_000,
  partner_vault_balance_cents: 10_000_000,
  profile_can_afford: true,
  partner_can_afford: true,
  items_valid: true,
  decision: 'accept',
  counter_profile_topup_cents: null,
  reason: null,
  expires_at_ms: 2_000_000,
  ...overrides,
})

export function renderPage(initial = '/trade') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter initialEntries={[initial]}>
          <TradePage />
          <LocationProbe />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

export { hoisted }

export function resetTradePageMocks() {
  vi.clearAllMocks()
  localStorage.clear()
  hoisted.partners = [partner]
  hoisted.trade = tradeResponse
  hoisted.inventory = [inventoryItem]
  hoisted.inventoryLoading = false
  hoisted.inventoryError = null
  hoisted.lastParams = null
  hoisted.favoritesItems = []
  hoisted.toggleFavorites = []
  hoisted.suggest.mockResolvedValue({
    revision: 1,
    world_time_ms: 1_000_000,
    partner: {
      id: 'trade_desk',
      actor_id: 'vault_trade_desk',
      kind: 'trade_desk',
      model: 'trade_desk',
      contact: null,
      profile_id: null,
      unlocked: true,
    },
    give_value_cents: 33,
    commission_bps: 300,
    vault_balance_cents: 100_000,
    topup_budget_cents: 100_000,
    total_budget_cents: 100_033,
    include_topup: true,
    suggestions: [],
    upgrade_targets: [],
  })
  hoisted.selectBudget.mockResolvedValue({
    revision: 1,
    world_time_ms: 1_000_000,
    partner: {
      id: 'trade_desk',
      actor_id: 'vault_trade_desk',
      kind: 'trade_desk',
      model: 'trade_desk',
      contact: null,
      profile_id: null,
      unlocked: true,
    },
    side: 'receive',
    selected_instances: [],
    selected_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
    selected_items: [siteItem],
    total_value_cents: 32,
    selected_units: 1,
    budget_cents: 100_000,
    max_per_category: 2,
    per_category: { stickers: 1 },
  })
  hoisted.preview.mockImplementation(async (body: {
    profile_topup_cents: number
    receive_stacks: Array<{ sku: string; qty: number }>
    give_stacks: Array<{ sku: string; qty: number }>
  }) => {
    if (body.receive_stacks.length > 0 && body.profile_topup_cents === 0) {
      return basePreview({
        decision: 'counter',
        counter_profile_topup_cents: 1_000,
        reason: 'Partner counters: add $10.00 Vault Balance to close the gap',
      })
    }
    return basePreview({
      profile_topup_cents: body.profile_topup_cents,
      profile_required_vault_cents: body.profile_topup_cents + 1,
      partner_gives_value_cents: body.receive_stacks.length > 0 ? 32 : 0,
    })
  })
  hoisted.createOffer.mockResolvedValue({
    id: 'xoff_000001',
    profile_id: 'p_me',
    partner_id: 'trade_desk',
    partner_actor: 'vault_trade_desk',
    model: 'trade_desk',
    initiator: 'profile',
    status: 'accepted',
    profile_gives_instances: [],
    profile_gives_stacks: [],
    profile_receives_instances: [],
    profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
    profile_topup_cents: 1000,
    partner_topup_cents: 0,
    commission_bps: 300,
    commission_cents: 1,
    profile_gives_value_cents: 0,
    partner_gives_value_cents: 32,
    message: '',
    decline_reason: null,
    counter_profile_topup_cents: null,
    counter_of: null,
    created_at_ms: 0,
    expires_at_ms: 2_000_000,
    settlement: null,
  })
}
