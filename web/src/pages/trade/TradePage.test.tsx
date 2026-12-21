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
}))

vi.mock('../../api/endpoints', () => ({
  exchangeApi: {
    preview: hoisted.preview,
    createOffer: hoisted.createOffer,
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
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: {
      items: hoisted.inventory,
      total: hoisted.inventory.length,
      revision: 1,
      world_time_ms: 1_000_000,
    },
    isLoading: false,
    isError: false,
    error: null,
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
    hoisted.lastParams = null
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
    const user = userEvent.setup()
    renderPage('/trade?partner=trade_desk')
    expect(screen.getByRole('heading', { name: 'Trade' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Your inventory/ })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Filters' })).toBeInTheDocument()
    expect(screen.getByLabelText('Saved filters')).toBeInTheDocument()
    expect(screen.getByLabelText('Sort trade items')).toHaveValue('default')
    expect(screen.getAllByTestId('trade-item-card').length).toBeGreaterThanOrEqual(2)
    expect(screen.getByText('Below Steam · -3.0%')).toBeInTheDocument()
    expect(screen.getByText('Steam $0.33')).toBeInTheDocument()

    // Toggle Only below Steam -> URL sync + server query params.
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('only_below_steam=1'))
    expect(hoisted.lastParams?.only_below_steam).toBe(true)

    // Sort select -> URL + API sort.
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'below_steam')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('sort=below_steam'))
    expect(hoisted.lastParams?.sort).toBe('below_steam')

    // Category checkbox intersects with single category param.
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('categories=stickers'))
    expect(hoisted.lastParams?.categories).toBe('stickers')

    // Fit to my funds uses server Vault balance.
    await user.click(screen.getByRole('button', { name: /Fit to my funds/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('max_price_cents=100000'))

    // Select bot item.
    await user.click(screen.getByRole('button', { name: /Add Sticker \| Banana — \$0\.32/ }))
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await screen.findByText('Partner will counter')
    expect(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })).toBeDisabled()

    // Auto-cover uses server counter amount -> accepted preview -> Trade enabled.
    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('10.00'),
    )
    await screen.findByText('Partner will accept')
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('10.00')

    // Select your inventory item too.
    await user.click(screen.getByRole('button', { name: /Add Sticker \| Banana — \$0\.33/ }))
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
    const user = userEvent.setup()
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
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
})
