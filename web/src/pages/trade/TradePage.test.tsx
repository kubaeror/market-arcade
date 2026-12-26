import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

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

const partner: PartnerInfo = {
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

const collectorPartner: PartnerInfo = {
  ...partner,
  id: 'bot_collector',
  actor_id: 'bot_collector',
  kind: 'bot',
  model: 'collector',
  name: 'Collector Fund Bot',
  inventory_positions: 12,
  vault_balance_cents: 1_000_000,
}

const lockedPartner: PartnerInfo = {
  ...partner,
  id: 'contact_locked',
  actor_id: 'contact_locked',
  kind: 'contact',
  model: 'collector',
  name: 'Locked Contact',
  unlocked: false,
}

const siteItem: TradeInventoryItem = {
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

const inventoryItem: InventoryItem = {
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

const tradeResponse: TradeItemsResponse = {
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

const basePreview = (overrides: Partial<ExchangePreview> = {}): ExchangePreview => ({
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

function renderPage(initial = '/trade') {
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

describe('TradePage', () => {
  beforeEach(() => {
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
          reason: 'Partner counters: add 1000 cents Vault Balance to close the gap',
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
  })

  it('renders CS.MONEY Trade layout, filters URL sync, selects items, auto-covers and submits', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade?partner=trade_desk')
    expect(screen.getByRole('heading', { name: 'Trade' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Your inventory/ })).toBeInTheDocument()
    const grid = screen.getByTestId('trade-workspace-grid')
    expect(grid.className).toContain('lg:grid-cols-2')
    expect(grid.children).toHaveLength(2)
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    expect(screen.getByLabelText('Sort trade items')).toHaveValue('default')
    expect(screen.getAllByTestId('trade-item-card').length).toBeGreaterThanOrEqual(2)
    expect(screen.getByText('Below Steam · -3.0%')).toBeInTheDocument()
    expect(screen.getByText('Steam $0.33')).toBeInTheDocument()

    await user.click(filtersButton)
    expect(screen.getByRole('heading', { name: 'Filters' })).toBeInTheDocument()
    expect(screen.getByLabelText('Saved filters')).toBeInTheDocument()
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Toggle Only below Steam -> URL sync + server query params.
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('only_below_steam=1'))
    expect(hoisted.lastParams?.only_below_steam).toBe(true)

    // Sort select -> URL + API sort.
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'below_steam')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('sort=below_steam'))
    expect(hoisted.lastParams?.sort).toBe('below_steam')

    // Category checkbox intersects with single category param.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('categories=stickers'))
    expect(hoisted.lastParams?.categories).toBe('stickers')

    // Fit to my funds uses server Vault balance.
    await user.click(screen.getByRole('button', { name: /Fit to my funds/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('max_price_cents=100000'))

    // Min discount control syncs URL + API query (input in % -> bps).
    const discountInput = screen.getByLabelText('Min discount vs Steam (%)')
    await user.type(discountInput, '5')
    await user.tab()
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('min_discount_bps=500'))
    expect(hoisted.lastParams?.min_discount_bps).toBe(500)
    expect(screen.getByText('Discount ≥ 5%')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Select bot item.
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await screen.findByText('Partner will counter')
    expect(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })).toBeDisabled()
    // Preview totals come from the server preview payload.
    expect(screen.getByTestId('offer-your-offer')).toHaveTextContent('$0.00')
    expect(screen.getByTestId('offer-you-receive')).toHaveTextContent('$0.32')
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$999.99')

    // Auto-cover uses server counter amount -> accepted preview -> Trade enabled.
    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('10.00'),
    )
    await screen.findByText('Partner will accept')
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('10.00')
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$989.99')

    // Select your inventory item too.
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.33/ }))
    await waitFor(() => expect(hoisted.preview.mock.calls.length).toBeGreaterThanOrEqual(3))

    const offerBar = screen.getByTestId('trade-offer-bar')
    const tradeButton = within(offerBar).getByRole('button', { name: 'Trade' })
    await waitFor(() => expect(tradeButton).toBeEnabled())
    await user.click(tradeButton)
    const dialog = await screen.findByRole('dialog', { name: /Confirm trade with VAULT730 Trade Desk/ })
    expect(dialog).toHaveTextContent('Vault Balance after')
    await user.click(screen.getByRole('button', { name: 'Confirm trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect(await screen.findByText(/Trade accepted/i)).toBeInTheDocument()
    expect(screen.getAllByRole('link', { name: /View offers/ }).length).toBeGreaterThan(0)

    // Sell tab opens the real Instant Sell surface event; History links to exchange history.
    const events: string[] = []
    const listener = () => events.push('instant-sell')
    window.addEventListener('vault:open-instant-sell', listener)
    await user.click(screen.getByRole('button', { name: 'Sell' }))
    expect(events).toContain('instant-sell')
    window.removeEventListener('vault:open-instant-sell', listener)
    expect(screen.getAllByRole('link', { name: /History/ }).some((link) => link.getAttribute('href') === '/exchange?tab=history')).toBe(true)
  })

  it('saves and applies a custom saved filter in localStorage and resets filters', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.type(screen.getByLabelText('Saved filter name'), 'My below steam')
    await user.click(screen.getByRole('button', { name: 'Save current' }))
    const stored = JSON.parse(
      window.localStorage.getItem('vault_trade_saved_filters_p_me') ?? '[]',
    ) as Array<{ name: string }>
    expect(stored.some((entry) => entry.name === 'My below steam')).toBe(true)
    // Apply default preset Knives.
    await user.selectOptions(screen.getByLabelText('Saved filters'), 'preset_knives')
    await user.click(screen.getByRole('button', { name: 'Apply' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('category=knives'))
    await user.click(screen.getAllByRole('button', { name: /Reset/ })[0])
    await waitFor(() => expect(screen.getByTestId('location').textContent).not.toContain('category=knives'))
  })

  it('resets selection on partner change and falls back from unknown ?partner=', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner, collectorPartner, lockedPartner]
    renderPage('/trade?partner=does_not_exist')
    await waitFor(() => expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk'))
    expect(hoisted.lastParams?.partner).toBe('trade_desk')
    expect(screen.getByRole('option', { name: 'Locked Contact (locked)' })).toBeDisabled()

    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await user.type(screen.getByLabelText('Your Vault top-up'), '5.00')
    await screen.findByText('Partner will accept')
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'bot_collector')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('partner=bot_collector'))
    await waitFor(() => expect(hoisted.lastParams?.partner).toBe('bot_collector'))
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('')
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    expect(siteCard).toHaveAttribute('aria-pressed', 'false')
    expect(screen.queryByText('Partner will accept')).not.toBeInTheDocument()
  })

  it('supports full-stack default selection and partial stack quantities in the offer request', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    await user.click(siteCard)
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks[0]?.qty).toBe(5)
    })
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 5 of 5')
    const qtyInput = await screen.findByLabelText('Sticker | Banana quantity')
    expect(qtyInput).toHaveValue('5')
    await user.clear(qtyInput)
    await user.type(qtyInput, '3')
    await user.tab()
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks[0]?.qty).toBe(3)
    })
    expect(screen.getByTestId('trade-selected-qty')).toHaveTextContent('Selected 3 of 5')
    expect(within(screen.getByTestId('trade-offer-bar')).getByText(/3 items/)).toBeInTheDocument()
  })

  it('handles declined preview and submit errors with accessible feedback', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.preview.mockResolvedValue(
      basePreview({
        decision: 'decline',
        reason: 'Partner declines: the offer is below their valuation',
      }),
    )
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await screen.findByText('Partner will decline')
    expect(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })).toBeDisabled()

    hoisted.preview.mockImplementation(async (body: { profile_topup_cents: number }) =>
      basePreview({ profile_topup_cents: body.profile_topup_cents }),
    )
    await user.type(screen.getByLabelText('Your Vault top-up'), '10.00')
    await screen.findByText('Partner will accept')
    hoisted.createOffer.mockRejectedValueOnce(new Error('Server exploded'))
    const tradeButton = within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })
    await waitFor(() => expect(tradeButton).toBeEnabled())
    await user.click(tradeButton)
    const dialog = await screen.findByRole('dialog', { name: /Confirm trade with/ })
    await user.click(within(dialog).getByRole('button', { name: 'Confirm trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect((await screen.findAllByText('Server exploded')).length).toBeGreaterThan(0)
    expect(screen.getByRole('dialog', { name: /Confirm trade with/ })).toBeInTheDocument()
  })

  it('renders inventory loading, empty and error states', async () => {
    hoisted.inventory = []
    hoisted.inventoryLoading = true
    const loading = renderPage('/trade')
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.inventoryLoading = false
    hoisted.inventory = []
    const empty = renderPage('/trade')
    expect(await screen.findByText('Your inventory is empty')).toBeInTheDocument()
    empty.unmount()

    hoisted.inventoryError = new Error('Inventory unavailable')
    renderPage('/trade')
    expect(await screen.findByText('Inventory unavailable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
  })

  it('keeps inventory and filters reachable across breakpoints, supports keyboard selection and debounces search', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    const inventoryButton = screen.getByRole('button', { name: /Your inventory \(1\)/ })
    expect(inventoryButton.className).not.toContain('hidden')
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    const inventoryPanel = document.querySelector('section[aria-label="Your inventory"]')
    expect(inventoryPanel?.className).toContain('hidden')
    expect(inventoryPanel?.className).toContain('lg:block')
    const grid = screen.getByTestId('trade-workspace-grid')
    expect(grid.className).toContain('lg:grid-cols-2')
    expect(grid.querySelector('aside[aria-label="Trade filters"]')).toBeNull()

    const cardButton = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    cardButton.focus()
    expect(cardButton).toHaveFocus()
    await user.keyboard(' ')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'true'))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'false'))

    await user.click(filtersButton)
    const search = screen.getByLabelText('Search Trade inventory')
    await user.type(search, 'banana')
    expect(screen.getByTestId('location').textContent).not.toContain('search=banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 4_000 },
    )
    expect(hoisted.lastParams?.search).toBe('banana')
  })

  it('bounds both desktop workspace columns below the measured sticky offer bar', async () => {
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockReturnValue({ height: 132 } as DOMRect)
    try {
      renderPage('/trade')
      await waitFor(() =>
        expect(
          screen.getByTestId('trade-shell').style.getPropertyValue('--trade-offer-bar-height'),
        ).toBe('132px'),
      )
      const grid = screen.getByTestId('trade-workspace-grid')
      expect(grid.className).toContain('lg:grid-cols-2')
      const inventoryPanel = document.querySelector<HTMLElement>(
        'section[aria-label="Your inventory"]',
      )
      const resultsPanel = grid.children[1] as HTMLElement | undefined
      expect(inventoryPanel).toBeTruthy()
      expect(resultsPanel).toBeTruthy()
      for (const panel of [inventoryPanel, resultsPanel]) {
        expect(panel?.className).toContain('min-w-0')
        expect(panel?.className).toContain(
          'lg:top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)]',
        )
        expect(panel?.className).toContain(
          'lg:max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)]',
        )
        expect(panel?.className).toContain('lg:overflow-y-auto')
      }
    } finally {
      rectSpy.mockRestore()
    }
  })

  it('merges duplicate available stack rows sharing a SKU into one quantity card', async () => {
    hoisted.inventory = [
      { ...inventoryItem, id: 'stk_1', qty: 2 },
      { ...inventoryItem, id: 'stk_2', qty: 3 },
    ]
    renderPage('/trade')
    const panel = screen.getByTestId('trade-inventory-panel')
    expect(within(panel).getAllByTestId('trade-item-card')).toHaveLength(1)
    expect(within(panel).getByText('×5')).toBeInTheDocument()
  })

  it('applies server suggestions with auto top-up and exposes cover difference from preview', async () => {
    const user = userEvent.setup({ delay: null })
    const suggestion = {
      kind: 'single',
      receive_instances: [],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      receive_lines: [
        {
          side: 'receive',
          instance_id: null,
          sku: 'sticker-34_stack',
          qty: 1,
          fvm_cents: 32,
          partner_value_cents: 32,
        },
      ],
      receive_items: [siteItem],
      partner_value_cents: 32,
      give_value_cents: 33,
      commission_cents: 1,
      profile_topup_cents: 250,
      profile_required_vault_cents: 251,
      vault_balance_after_cents: 99_749,
      decision: 'accept',
      fit_bps: 9_000,
      score: -300,
      topup_needed: true,
    }
    hoisted.suggest.mockResolvedValue({
      revision: 1,
      world_time_ms: 1_000_000,
      partner: basePreview().partner,
      give_value_cents: 33,
      commission_bps: 300,
      vault_balance_cents: 100_000,
      topup_budget_cents: 100_000,
      total_budget_cents: 100_033,
      include_topup: true,
      suggestions: [suggestion],
      upgrade_targets: [{ ...suggestion, kind: 'upgrade', partner_value_cents: 40 }],
    })
    renderPage('/trade')
    const inventoryCard = within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.33/,
    })
    await user.click(inventoryCard)
    await waitFor(() => expect(hoisted.suggest).toHaveBeenCalled())
    expect(hoisted.suggest.mock.calls[0]?.[0]).toMatchObject({
      partner: 'trade_desk',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
    })
    const panel = await screen.findByTestId('trade-up-suggestions')
    expect(within(panel).getByText('What you can get')).toBeInTheDocument()
    expect(within(panel).getByText('Trade up to')).toBeInTheDocument()
    const applyButtons = await within(panel).findAllByRole('button', { name: /^Apply .*Sticker \| Banana/ })
    await user.click(applyButtons[0])
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('2.50'),
    )
    await waitFor(() => {
      const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Sticker \| Banana.*\$0\.32/,
      })
      expect(siteCard).toHaveAttribute('aria-pressed', 'true')
    })
    // Select only the site card with zero top-up -> preview counters -> Cover difference.
    hoisted.suggest.mockResolvedValue({
      ...(await hoisted.suggest.mock.results[0].value),
      suggestions: [],
      upgrade_targets: [],
    })
    await user.click(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Clear' }))
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    await user.click(siteCard)
    const cover = await within(panel).findByRole('button', { name: /Cover difference/ })
    expect(cover).toHaveTextContent('$10.00')
    await user.click(cover)
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('10.00'),
    )
  })

  it('supports bulk selection, budget selection, favorites, lock filters, presets and recent searches', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner, collectorPartner, lockedPartner]
    renderPage('/trade')
    // Grouped partner dropdown.
    expect(screen.getByRole('group', { name: 'House desk' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Bot firms' })).toBeInTheDocument()
    expect(screen.getByRole('group', { name: 'Contacts' })).toBeInTheDocument()

    // Bulk mode + select all visible + clear.
    await user.click(screen.getByRole('button', { name: 'Bulk select' }))
    expect(screen.getAllByTestId('trade-card-checkbox').length).toBeGreaterThan(0)
    await user.click(
      within(screen.getByTestId('trade-bulk-bar')).getByRole('button', { name: 'Select all visible' }),
    )
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'true'),
    )
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 5 }])
    })
    await user.click(
      within(screen.getByTestId('trade-bulk-bar')).getByRole('button', { name: /^Clear$/ }),
    )
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'false'),
    )

    // Select all within budget calls server with side, category limit and applies selection.
    expect(screen.getByLabelText('Bulk selection side')).toBeInTheDocument()
    await user.selectOptions(screen.getByLabelText('Max selected per category'), '3')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalled())
    expect(hoisted.selectBudget.mock.calls[0]?.[0]).toMatchObject({
      partner: 'trade_desk',
      side: 'receive',
      max_per_category: 3,
      qty: 1,
    })
    await waitFor(() =>
      expect(
        within(screen.getByTestId('trade-grid')).getByRole('button', {
          name: /Sticker \| Banana.*\$0\.32/,
        }),
      ).toHaveAttribute('aria-pressed', 'true'),
    )

    // Favorite star persists via API; Favorites only filter syncs URL/API.
    const star = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add Sticker \| Banana to favorites/,
    })
    await user.click(star)
    expect(hoisted.toggleFavorites[0]).toEqual({
      sku: 'sticker-34_stack',
      favorite: true,
    })
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Favorites only/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('favorites_only=1'))
    expect(hoisted.lastParams?.favorites_only).toBe(true)
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Lock filters: Locked and Ending soon with window + sort.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('button', { name: 'Locked on Vault/Trade' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('lock=locked'))
    await user.click(screen.getByRole('button', { name: 'Ending soon' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('lock=ending_soon'))
    await user.selectOptions(screen.getByLabelText('Ending soon window'), '21600000')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('ending_within_ms=21600000'))
    expect(hoisted.lastParams?.lock).toBe('ending_soon')
    expect(hoisted.lastParams?.ending_within_ms).toBe(21600000)
    // Switching away from Ending soon clears the hidden window so results are not empty.
    await user.click(screen.getByRole('button', { name: 'Instant only' }))
    await waitFor(() => expect(hoisted.lastParams?.lock).toBe('instant'))
    expect(hoisted.lastParams?.ending_within_ms).toBeUndefined()
    await waitFor(() => expect(screen.getByTestId('location').textContent).not.toContain('ending_within_ms'))
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'ending_soon')
    await waitFor(() => expect(hoisted.lastParams?.sort).toBe('ending_soon'))

    // Float < 0.10 preset is available and applies.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.selectOptions(screen.getByLabelText('Saved filters'), 'preset_float_010')
    await user.click(screen.getByRole('button', { name: 'Apply' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('float_max_micro=100000'))

    // Recent searches saved per profile and re-applicable.
    const search = screen.getByLabelText('Search Trade inventory')
    await user.clear(search)
    await user.type(search, 'banana')
    await waitFor(
      () => expect(window.localStorage.getItem('vault_trade_recent_searches_p_me')).toContain('banana'),
      { timeout: 4_000 },
    )
    await waitFor(() => expect(screen.getByLabelText('Recent searches')).toBeInTheDocument())
    await user.clear(search)
    await user.type(search, 'knife')
    await waitFor(
      () => expect(window.localStorage.getItem('vault_trade_recent_searches_p_me')).toContain('knife'),
      { timeout: 4_000 },
    )
    await user.selectOptions(screen.getByLabelText('Recent searches'), 'banana')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('search=banana'))
  })

  it('clears top-up and auto-cover on give side and only sends categories for receive side', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner]
    hoisted.selectBudget.mockImplementation(
      async (body: { side: string; categories?: string[] }) => ({
        revision: 1,
        world_time_ms: 1_000_000,
        partner: basePreview().partner,
        side: body.side,
        selected_instances: [],
        selected_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
        selected_items: body.side === 'give' ? [] : [siteItem],
        total_value_cents: 32,
        selected_units: 1,
        budget_cents: 100_000,
        max_per_category: 2,
        per_category: { stickers: 1 },
      }),
    )
    renderPage('/trade?category=stickers')
    await waitFor(() => expect(hoisted.lastParams?.category).toBe('stickers'))

    const autoCover = () =>
      screen.getByRole('button', { name: /Auto-cover from Vault balance/ })
    const topup = () => screen.getByLabelText('Your Vault top-up') as HTMLInputElement

    await user.type(topup(), '5.00')
    await user.click(autoCover())
    expect(autoCover()).toHaveAttribute('aria-pressed', 'true')

    await user.selectOptions(screen.getByLabelText('Bulk selection side'), 'give')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalledTimes(1))
    expect(hoisted.selectBudget.mock.calls[0]?.[0]).toMatchObject({
      side: 'give',
      max_per_category: 2,
      qty: 1,
    })
    expect(hoisted.selectBudget.mock.calls[0]?.[0].categories).toBeUndefined()
    await waitFor(() => expect(topup()).toHaveValue(''))
    expect(autoCover()).toHaveAttribute('aria-pressed', 'false')

    await user.type(topup(), '3.00')
    await user.click(autoCover())
    expect(autoCover()).toHaveAttribute('aria-pressed', 'true')
    await user.selectOptions(screen.getByLabelText('Bulk selection side'), 'receive')
    await user.click(screen.getByRole('button', { name: 'Select all within budget' }))
    await waitFor(() => expect(hoisted.selectBudget).toHaveBeenCalledTimes(2))
    expect(hoisted.selectBudget.mock.calls[1]?.[0]).toMatchObject({
      side: 'receive',
      categories: ['stickers'],
      max_per_category: 2,
      qty: 1,
    })
    await waitFor(() => expect(topup()).toHaveValue(''))
    expect(autoCover()).toHaveAttribute('aria-pressed', 'false')
  })

  it('opens the inspect modal with float thresholds, stickers, pedigree, chart and arrow navigation', async () => {
    const user = userEvent.setup({ delay: null })
    const instanceItem: TradeInventoryItem = {
      ...siteItem,
      kind: 'instance',
      instance_id: 'inst_site_1',
      qty: 1,
      category: 'rifles',
      category_name: 'Rifles',
      wear: 'fn',
      wear_name: 'Factory New',
      edition: 'normal',
      float_micro: 67_300,
      pattern_tier: 'doppler_phase_2',
      pattern_label: 'Doppler Phase 2',
      pattern_seed: 42,
      collection: 'test_collection',
      collection_name: 'Test Collection',
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-34_stack',
          name: 'Sticker | Banana',
          image: 'sticker-34.png',
          value_cents: 33,
        },
      ],
      sticker_count: 1,
      sticker_slots: 5,
      sticker_slots_free: 4,
      fvm_cents: 1_000,
      reference_price_cents: 1_200,
      partner_value_cents: 970,
      discount_vs_reference_bps: 1_916,
      below_steam: true,
    }
    hoisted.trade = { ...tradeResponse, items: [instanceItem, siteItem], total: 2 }
    renderPage('/trade')
    await user.click(
      within(screen.getByTestId('trade-grid')).getAllByRole('button', {
        name: /Inspect Sticker \| Banana/,
      })[0],
    )
    const dialog = await screen.findByRole('dialog', { name: 'Sticker | Banana' })
    expect(within(dialog).getByTestId('trade-inspect-float-bar')).toHaveTextContent('0.0673')
    expect(within(dialog).getByText(/FN 0\.00/)).toBeInTheDocument()
    expect(within(dialog).getByText('Doppler Phase 2')).toBeInTheDocument()
    expect(within(dialog).getByText('Sticker | Banana', { selector: 'p' })).toBeInTheDocument()
    expect(within(dialog).getByText(/Slot 1 · \$0\.33/)).toBeInTheDocument()
    expect(within(dialog).getByText('Empty slot 5')).toBeInTheDocument()
    expect(within(dialog).queryByText('Empty slot 6')).not.toBeInTheDocument()
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent(/Not eligible/)
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent(/0 entries/)
    expect(within(dialog).getByText(/Mini price history/)).toBeInTheDocument()
    expect(within(dialog).getByText(/to browse/)).toBeInTheDocument()
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(within(dialog).getByText(/2 \/ 2/)).toBeInTheDocument())
    expect(within(dialog).getByText(/No individual float for stack items/)).toBeInTheDocument()
    await user.keyboard('{ArrowLeft}')
    await waitFor(() => expect(within(dialog).getByTestId('trade-inspect-float-bar')).toBeInTheDocument())
    await user.keyboard('{Escape}')
    await waitFor(() => expect(screen.queryByRole('dialog', { name: 'Sticker | Banana' })).not.toBeInTheDocument())
  })

  it('switches between partner books and VAULT730 Shop mode with URL sync', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk')

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'shop')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=shop'),
    )
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('partner=shop'),
    )
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk')
  })

  it('deep-links VAULT730 Shop mode from /trade?partner=shop', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade?partner=shop&search=sticker&sort=price_asc')
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('sticker')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Sort shop items')).toHaveValue('price_asc')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })
})
