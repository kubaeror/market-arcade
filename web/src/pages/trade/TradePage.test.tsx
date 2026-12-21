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

    // Min discount control syncs URL + API query (input in % -> bps).
    const discountInput = screen.getByLabelText('Min discount vs Steam (%)')
    await user.type(discountInput, '5')
    await user.tab()
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('min_discount_bps=500'))
    expect(hoisted.lastParams?.min_discount_bps).toBe(500)
    expect(screen.getByText('Discount ≥ 5%')).toBeInTheDocument()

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

  it('resets selection on partner change and falls back from unknown ?partner=', async () => {
    const user = userEvent.setup()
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

  it('supports partial stack quantities in the offer request', async () => {
    const user = userEvent.setup()
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    const qtyInput = await screen.findByLabelText('Sticker | Banana quantity')
    await user.clear(qtyInput)
    await user.type(qtyInput, '3')
    await user.tab()
    await waitFor(() => {
      const calls = hoisted.preview.mock.calls
      const last = calls[calls.length - 1]?.[0] as { receive_stacks: Array<{ qty: number }> } | undefined
      expect(last?.receive_stacks[0]?.qty).toBe(3)
    })
    expect(within(screen.getByTestId('trade-offer-bar')).getByText(/3 items/)).toBeInTheDocument()
  })

  it('handles declined preview and submit errors with accessible feedback', async () => {
    const user = userEvent.setup()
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

  it('keeps inventory reachable at 1024-1279, supports keyboard selection and debounces search', async () => {
    const user = userEvent.setup()
    renderPage('/trade')
    const inventoryButton = screen.getByRole('button', { name: /Your inventory \(1\)/ })
    expect(inventoryButton.className).toContain('xl:hidden')
    expect(screen.getByRole('button', { name: 'Filters' }).className).toContain('lg:hidden')
    const inventoryAside = document.querySelector('aside[aria-label="Your inventory"]')
    expect(inventoryAside?.className).toContain('hidden')
    expect(inventoryAside?.className).toContain('xl:block')

    const cardButton = screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ })
    cardButton.focus()
    expect(cardButton).toHaveFocus()
    await user.keyboard(' ')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'true'))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'false'))

    const search = screen.getByLabelText('Search Trade inventory')
    await user.type(search, 'banana')
    expect(screen.getByTestId('location').textContent).not.toContain('search=banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 1500 },
    )
    expect(hoisted.lastParams?.search).toBe('banana')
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

})
