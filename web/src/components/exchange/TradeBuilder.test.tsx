import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  ExchangeOffer,
  ExchangePreview,
  InventoryItem,
  PartnerInfo,
  TradeInventoryItem,
  TradeItemsResponse,
} from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { TradeBuilder, type ExchangeDraft } from './TradeBuilder'

const hoisted = vi.hoisted(() => ({
  preview: vi.fn(),
  createOffer: vi.fn(),
  counterOffer: vi.fn(),
  suggest: vi.fn(),
  selectBudget: vi.fn(),
  lastParams: null as Record<string, unknown> | null,
  partners: [] as PartnerInfo[],
  trade: null as TradeItemsResponse | null,
  tradeLoading: false,
  tradeError: null as unknown,
  inventory: [] as InventoryItem[],
  inventoryLoading: false,
  inventoryError: null as unknown,
  favoritesItems: [] as string[],
  toggleFavorites: [] as Array<{ sku: string; favorite?: boolean }>,
}))

vi.mock('../../api/endpoints', () => ({
  exchangeApi: {
    preview: hoisted.preview,
    createOffer: hoisted.createOffer,
    counterOffer: hoisted.counterOffer,
    suggest: hoisted.suggest,
    selectBudget: hoisted.selectBudget,
    favorites: vi.fn(),
    toggleFavorite: vi.fn(),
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
      isLoading: hoisted.tradeLoading,
      isError: Boolean(hoisted.tradeError),
      isFetching: false,
      error: hoisted.tradeError,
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

const botCollector: PartnerInfo = {
  ...tradeDesk,
  id: 'bot_collector',
  actor_id: 'bot_collector',
  kind: 'bot',
  model: 'collector',
  name: 'Collector Fund Bot',
  inventory_positions: 12,
  vault_balance_cents: 1_000_000,
}

const contactIris: PartnerInfo = {
  ...tradeDesk,
  id: 'contact_iris',
  actor_id: 'contact_iris',
  kind: 'contact',
  model: 'collector',
  contact: 'iris_chen',
  name: 'Iris Chen — Curator',
  inventory_positions: 4,
  vault_balance_cents: 500_000,
}

const localProfile: PartnerInfo = {
  ...tradeDesk,
  id: 'profile_p_other',
  actor_id: 'p_other',
  kind: 'profile',
  model: 'profile',
  profile_id: 'p_other',
  name: 'Nova Trader',
  inventory_positions: 3,
  vault_balance_cents: 250_000,
}

const lockedContact: PartnerInfo = {
  ...tradeDesk,
  id: 'contact_locked',
  actor_id: 'contact_locked',
  kind: 'contact',
  model: 'collector',
  contact: 'cipher_nowak',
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

const siteInstance: TradeInventoryItem = {
  ...siteItem,
  kind: 'instance',
  instance_id: 'inst_partner_1',
  sku: 'sticker-34_stack_fn',
  qty: 1,
  wear: 'fn',
  wear_name: 'Factory New',
  float_micro: 67_300,
  partner_value_cents: 970,
  reference_price_cents: 1_200,
  discount_vs_reference_bps: 1_916,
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
  partner: tradeDesk,
  items: [siteInstance, siteItem],
  total: 48,
  page: 1,
  per_page: 24,
  total_pages: 3,
  facets: {
    categories: [{ id: 'stickers', name: 'Stickers', count: 1 }],
    wears: [{ id: 'fn', name: 'Factory New', count: 1 }],
    editions: [{ id: 'normal', name: 'Normal', count: 1 }],
    rarities: [{ id: 'rarity_common', name: 'Consumer Grade', count: 1 }],
    collections: [],
    pattern_tiers: [],
    below_steam_count: 2,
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

function renderBuilder(options: {
  initialEntry?: string
  draft?: ExchangeDraft | null
  initialPartnerId?: string
  onCreated?: (offer: ExchangeOffer) => void
  onDraftConsumed?: () => void
  vaultBalanceCents?: number
} = {}) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const onCreated = options.onCreated ?? vi.fn()
  const onDraftConsumed = options.onDraftConsumed ?? vi.fn()
  const result = render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <MemoryRouter initialEntries={[options.initialEntry ?? '/exchange?tab=trade']}>
          <TradeBuilder
            profileId="p_me"
            vaultBalanceCents={options.vaultBalanceCents ?? 100_000}
            draft={options.draft ?? null}
            initialPartnerId={options.initialPartnerId}
            onDraftConsumed={onDraftConsumed}
            onCreated={onCreated}
          />
          <LocationProbe />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { ...result, onCreated, onDraftConsumed }
}

function createdOffer(overrides: Partial<ExchangeOffer> = {}): ExchangeOffer {
  return {
    id: 'xoff_000020',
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
    partner_topup_cents: 10,
    commission_bps: 300,
    commission_cents: 1,
    profile_gives_value_cents: 33,
    partner_gives_value_cents: 32,
    message: 'Enjoy',
    decline_reason: null,
    counter_profile_topup_cents: null,
    counter_of: null,
    created_at_ms: 0,
    expires_at_ms: 2_000_000,
    settlement: null,
    ...overrides,
  }
}

describe('Exchange TradeBuilder CS.MONEY workspace', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    localStorage.clear()
    hoisted.partners = [tradeDesk, botCollector, contactIris, localProfile, lockedContact]
    hoisted.trade = tradeResponse
    hoisted.tradeLoading = false
    hoisted.tradeError = null
    hoisted.inventory = [inventoryItem]
    hoisted.inventoryLoading = false
    hoisted.inventoryError = null
    hoisted.lastParams = null
    hoisted.favoritesItems = []
    hoisted.toggleFavorites = []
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
      suggestions: [],
      upgrade_targets: [],
    })
    hoisted.selectBudget.mockResolvedValue({
      revision: 1,
      world_time_ms: 1_000_000,
      partner: basePreview().partner,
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
      partner_id: string
    }) => {
      if (body.receive_stacks.length > 0 && body.profile_topup_cents === 0) {
        return basePreview({
          decision: 'counter',
          counter_profile_topup_cents: 1_000,
          reason: 'Partner counters: add 1000 cents Vault Balance to close the gap',
        })
      }
      return basePreview({
        partner: { ...basePreview().partner, id: body.partner_id },
        profile_topup_cents: body.profile_topup_cents,
        profile_required_vault_cents: body.profile_topup_cents + 1,
        partner_gives_value_cents: body.receive_stacks.length > 0 ? 32 : 0,
      })
    })
    hoisted.createOffer.mockResolvedValue(createdOffer())
    hoisted.counterOffer.mockResolvedValue(
      createdOffer({ id: 'xoff_000021', counter_of: 'xoff_1', status: 'pending' }),
    )
  })

  it('renders CS.MONEY layout, deep-linked partner book, icons, sort/search/pagination and favorites', async () => {
    const user = userEvent.setup()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=bot_collector&sort=price_asc',
    })
    expect(screen.getByTestId('trade-offer-bar')).toBeInTheDocument()
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    expect(screen.getByTestId('trade-workspace-grid').className).toContain('lg:grid-cols-2')
    expect(screen.getByTestId('trade-inventory-panel')).toBeInTheDocument()
    expect(screen.getByTestId('trade-grid')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Your inventory/ })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByRole('heading', { name: 'Filters' })).toBeInTheDocument()
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByLabelText('Trade partner')).toHaveValue('bot_collector')
    expect(hoisted.lastParams).toMatchObject({ partner: 'bot_collector', sort: 'price_asc' })

    // Partner selector groups every partner kind and keeps locked contacts disabled.
    const partnerSelect = screen.getByLabelText('Trade partner')
    expect(within(partnerSelect).getByRole('group', { name: 'House desk' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Bot firms' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Contacts' })).toBeInTheDocument()
    expect(within(partnerSelect).getByRole('group', { name: 'Local profiles' })).toBeInTheDocument()
    expect(
      within(partnerSelect).getByRole('option', { name: 'Locked Contact (locked)' }),
    ).toBeDisabled()
    expect(
      within(partnerSelect).getByRole('option', { name: 'Nova Trader' }),
    ).toBeInTheDocument()

    // Cards keep CS.MONEY price/below-Steam/steam line and inspect/favorite affordances.
    expect(screen.getAllByTestId('trade-item-card').length).toBeGreaterThanOrEqual(3)
    expect(screen.getByText('Below Steam · -3.0%')).toBeInTheDocument()
    expect(screen.getByText('Steam $0.33')).toBeInTheDocument()

    // Sort and URL sync preserve the tab + partner params.
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'below_steam')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('sort=below_steam'),
    )
    await waitFor(() => expect(hoisted.lastParams?.sort).toBe('below_steam'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=bot_collector')

    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('only_below_steam=1'),
    )
    expect(hoisted.lastParams?.only_below_steam).toBe(true)

    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('categories=stickers'),
    )
    expect(hoisted.lastParams?.categories).toBe('stickers')

    // Debounced search syncs URL and API params.
    await user.type(screen.getByLabelText('Search Trade inventory'), 'banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 1500 },
    )
    expect(hoisted.lastParams?.search).toBe('banana')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Pagination writes page to the URL and API query.
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('page=2'))
    expect(hoisted.lastParams?.page).toBe(2)

    // Favorites toggle persists through the shared API and filters the book.
    const star = within(screen.getByTestId('trade-grid')).getAllByRole('button', {
      name: /Add Sticker \| Banana to favorites/,
    })[0]
    await user.click(star)
    expect(hoisted.toggleFavorites[0]).toEqual({ sku: 'sticker-34_stack_fn', favorite: true })
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Favorites only/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('favorites_only=1'),
    )
    expect(hoisted.lastParams?.favorites_only).toBe(true)
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )
    expect(
      within(screen.getByTestId('trade-grid')).getAllByRole('button', {
        name: /Remove Sticker \| Banana from favorites/,
      }).length,
    ).toBeGreaterThan(0)

    // Switching to a local profile keeps filters in the URL and requests that partner book.
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'profile_p_other')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=profile_p_other'),
    )
    await waitFor(() => expect(hoisted.lastParams?.partner).toBe('profile_p_other'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('sort=below_steam')
  })

  it('selects items, handles counter preview/auto-cover, message/top-ups, confirm and creates an offer', async () => {
    const user = userEvent.setup()
    const { onCreated } = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })

    // Select a partner item card and a give inventory card.
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await waitFor(() => expect(screen.getByText('Partner will counter')).toBeInTheDocument())
    expect(screen.getByTestId('offer-you-receive')).toHaveTextContent('$0.32')

    await user.click(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.33/,
      }),
    )
    await waitFor(() =>
      expect(hoisted.preview.mock.calls.at(-1)?.[0]).toMatchObject({
        partner_id: 'trade_desk',
        give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
        receive_stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
      }),
    )

    // Auto-cover uses the server's countered Vault top-up amount, then previews accept.
    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    await waitFor(() =>
      expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('10.00'),
    )
    await waitFor(() => expect(screen.getByText('Partner will accept')).toBeInTheDocument())
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$989.99')

    // Exchange builder preserves partner top-up + message fields in the request body.
    await user.type(screen.getByLabelText('Partner top-up'), '0.10')
    await user.type(screen.getByLabelText('Offer message'), 'Enjoy')
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await waitFor(() =>
      expect(hoisted.preview.mock.calls.at(-1)?.[0]).toMatchObject({
        partner_topup_cents: 10,
        message: 'Enjoy',
      }),
    )

    const bar = screen.getByTestId('trade-offer-bar')
    const submit = within(bar).getByRole('button', { name: 'Request trade' })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', {
      name: 'Request trade with VAULT730 Trade Desk?',
    })
    expect(dialog).toHaveTextContent('Vault Balance after')
    expect(dialog).toHaveTextContent('Partner Vault after')
    expect(dialog).toHaveTextContent('Exchange commission')
    expect(dialog).toHaveTextContent('Enjoy')
    expect(dialog).toHaveTextContent('Partner will accept')
    await user.click(within(dialog).getByRole('button', { name: 'Request trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect(hoisted.createOffer.mock.calls[0]?.[0]).toMatchObject({
      partner_id: 'trade_desk',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
      profile_topup_cents: 1000,
      partner_topup_cents: 10,
      message: 'Enjoy',
    })
    await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1))
    expect(hoisted.counterOffer).not.toHaveBeenCalled()
    expect(await screen.findByText(/Trade accepted|Offer sent/i)).toBeInTheDocument()
  })

  it('keeps legacy decline submission with explicit warning', async () => {
    const user = userEvent.setup()
    hoisted.preview.mockResolvedValue(
      basePreview({
        decision: 'decline',
        reason: 'Partner declines: the offer is below their valuation',
      }),
    )
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    await waitFor(() => expect(screen.getByText('Partner will decline')).toBeInTheDocument())
    const submit = within(screen.getByTestId('trade-offer-bar')).getByRole('button', {
      name: 'Request trade',
    })
    // Decline-warning semantics: unlike /trade, Exchange still allows sending.
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog')
    expect(dialog).toHaveTextContent(
      'The partner is expected to decline these terms — you can still send the offer, or cancel and improve it.',
    )
    await user.click(within(dialog).getByRole('button', { name: 'Request trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
  })

  it('surfaces preview affordability/item blockers, partner Vault after and accessible disabled reason', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    const bar = screen.getByTestId('trade-offer-bar')
    const submit = within(bar).getByRole('button', { name: 'Request trade' })
    expect(submit).toBeDisabled()
    expect(submit).toHaveAttribute('aria-describedby', 'trade-offer-status')
    expect(within(bar).getByTestId('trade-offer-status')).toHaveTextContent(
      'Add items or a Vault top-up to start an offer.',
    )
    expect(screen.getByText('Partner has $100,000.00')).toBeInTheDocument()

    hoisted.preview.mockResolvedValue(
      basePreview({
        items_valid: false,
        profile_can_afford: false,
        partner_can_afford: false,
        partner_vault_balance_cents: 500,
        partner_required_vault_cents: 700,
        reason: 'Items stale or unaffordable',
      }),
    )
    await user.click(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Add.*Sticker \| Banana.*\$0\.32/,
      }),
    )
    const blockers = await screen.findByTestId('trade-offer-blockers')
    expect(blockers).toHaveAttribute('role', 'alert')
    expect(blockers).toHaveTextContent(
      'Some selected items are locked on Vault/Trade, escrowed or no longer available.',
    )
    expect(blockers).toHaveTextContent(
      'Your Vault Balance cannot cover the top-up and commission.',
    )
    expect(blockers).toHaveTextContent('The partner cannot cover its Vault top-up.')
    expect(screen.getByTestId('offer-partner-balance-after')).toHaveTextContent(
      'Partner Vault after -$2.00',
    )
    expect(within(bar).getByTestId('trade-offer-status')).toHaveTextContent(
      'Items stale or unaffordable',
    )
    expect(submit).toBeDisabled()
    expect(submit).toHaveAttribute('aria-describedby', 'trade-offer-status')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('prefills a counter draft, syncs partner URL, and sends a counter offer', async () => {
    const user = userEvent.setup()
    const draftOffer: ExchangeOffer = {
      id: 'xoff_000001',
      profile_id: 'p_me',
      partner_id: 'contact_iris',
      partner_actor: 'contact_iris',
      model: 'collector',
      initiator: 'profile',
      status: 'countered',
      profile_gives_instances: [],
      profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_receives_instances: [],
      profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 250,
      partner_topup_cents: 10,
      commission_bps: 300,
      commission_cents: 1,
      profile_gives_value_cents: 33,
      partner_gives_value_cents: 32,
      message: 'Original note',
      decline_reason: null,
      counter_profile_topup_cents: 500,
      counter_of: null,
      created_at_ms: 0,
      expires_at_ms: 2_000_000,
      settlement: null,
    }
    const onDraftConsumed = vi.fn()
    const { onCreated } = renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      draft: { offer: draftOffer, counterId: 'xoff_000001' },
      onDraftConsumed,
    })
    await waitFor(() => expect(onDraftConsumed).toHaveBeenCalled())
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toBe(
        '/exchange?tab=trade&partner=contact_iris',
      ),
    )
    expect(screen.getByLabelText('Trade partner')).toHaveValue('contact_iris')
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('2.50')
    expect(screen.getByLabelText('Partner top-up')).toHaveValue('0.10')
    expect(screen.getByLabelText('Offer message')).toHaveValue('Original note')
    expect(
      within(screen.getByTestId('trade-grid')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')

    const submit = within(screen.getByTestId('trade-offer-bar')).getByRole('button', {
      name: 'Send counter offer',
    })
    await waitFor(() => expect(submit).toBeEnabled())
    await user.click(submit)
    const dialog = await screen.findByRole('dialog', { name: 'Send counter offer?' })
    expect(dialog).toHaveTextContent('Vault Balance after')
    await user.click(within(dialog).getByRole('button', { name: 'Send counter offer' }))
    await waitFor(() => expect(hoisted.counterOffer).toHaveBeenCalledTimes(1))
    expect(hoisted.counterOffer.mock.calls[0]?.[0]).toBe('xoff_000001')
    expect(hoisted.counterOffer.mock.calls[0]?.[1]).toMatchObject({
      partner_id: 'contact_iris',
      give_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      receive_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 250,
      partner_topup_cents: 10,
      message: 'Original note',
    })
    expect(hoisted.createOffer).not.toHaveBeenCalled()
    await waitFor(() => expect(onCreated).toHaveBeenCalledTimes(1))
  })

  it('sanitizes non-tradable and missing counter draft give lines before prefilling', async () => {
    hoisted.inventory = [
      inventoryItem,
      {
        ...inventoryItem,
        id: 'stk_key',
        stack_id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        base_name: 'CS20 Case Key',
        qty: 5,
        tradable: false,
      },
    ]
    const draftOffer: ExchangeOffer = {
      id: 'xoff_000002',
      profile_id: 'p_me',
      partner_id: 'contact_iris',
      partner_actor: 'contact_iris',
      model: 'collector',
      initiator: 'profile',
      status: 'countered',
      profile_gives_instances: ['inst_missing'],
      profile_gives_stacks: [
        { sku: 'key-cs20_stack', qty: 2 },
        { sku: 'sticker-34_stack', qty: 5 },
        { sku: 'gone-sku_stack', qty: 1 },
      ],
      profile_receives_instances: [],
      profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
      profile_topup_cents: 0,
      partner_topup_cents: 0,
      commission_bps: 300,
      commission_cents: 1,
      profile_gives_value_cents: 33,
      partner_gives_value_cents: 32,
      message: '',
      decline_reason: null,
      counter_profile_topup_cents: null,
      counter_of: null,
      created_at_ms: 0,
      expires_at_ms: 2_000_000,
      settlement: null,
    }
    const onDraftConsumed = vi.fn()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      draft: { offer: draftOffer, counterId: 'xoff_000002' },
      onDraftConsumed,
    })
    await waitFor(() => expect(onDraftConsumed).toHaveBeenCalled())
    const selectedGive = screen
      .getByTestId('trade-inventory-panel')
      .querySelectorAll('button[aria-pressed="true"]')
    expect(selectedGive).toHaveLength(1)
    expect(
      within(screen.getByTestId('trade-inventory-panel')).getByRole('button', {
        name: /Remove.*Sticker \| Banana/,
      }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(screen.queryByText('CS20 Case Key')).not.toBeInTheDocument()
    // Valid stack quantity is clamped to owned inventory (3) and missing/non-tradable lines dropped.
    expect(screen.getByTestId('trade-inventory-panel')).toHaveTextContent('3 selected')
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    const previewBody = hoisted.preview.mock.calls.at(-1)?.[0] as {
      give_stacks: Array<{ sku: string; qty: number }>
      give_instances: string[]
    }
    expect(previewBody.give_instances).toEqual([])
    expect(previewBody.give_stacks).toEqual([{ sku: 'sticker-34_stack', qty: 3 }])
  })

  it('shows loading, error, empty and retry states for the partner book', async () => {
    hoisted.trade = null
    hoisted.tradeLoading = true
    const loading = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.tradeLoading = false
    hoisted.tradeError = new Error('Partner book unavailable')
    const errored = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    expect(await screen.findByText('Partner book unavailable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    errored.unmount()

    hoisted.tradeError = null
    hoisted.trade = {
      ...tradeResponse,
      items: [],
      total: 0,
      total_pages: 1,
      page: 1,
    }
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk&sort=below_steam&search=banana',
    })
    expect(await screen.findByText('No Trade items match these filters')).toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Reset filters' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('sort=below_steam'),
    )
    expect(screen.getByTestId('location').textContent).not.toContain('search=banana')
    expect(screen.getByTestId('location').textContent).toContain('partner=trade_desk')
  })

  it('supports inspect modal, mobile drawers, keyboard selection and accessible labels', async () => {
    const user = userEvent.setup()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      vaultBalanceCents: 50_000,
    })
    // Inspect modal opens and navigates with keyboard.
    const inspect = within(screen.getByTestId('trade-grid')).getAllByRole('button', {
      name: /^Inspect /,
    })[0]
    await user.click(inspect)
    const dialog = await screen.findByRole('dialog', { name: 'Sticker | Banana' })
    expect(within(dialog).getByTestId('trade-inspect-float-bar')).toHaveTextContent('0.0673')
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent('Not eligible')
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(within(dialog).getByText(/2 \/ 2/)).toBeInTheDocument())
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Sticker | Banana' })).not.toBeInTheDocument(),
    )

    // Keyboard toggling on the trade card.
    const cardButton = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    cardButton.focus()
    expect(cardButton).toHaveFocus()
    await user.keyboard(' ')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'true'))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'false'))

    // Mobile inventory and filter drawers are the same shared accessible drawers.
    await user.click(screen.getByRole('button', { name: /Your inventory \(1\)/ }))
    const inventoryDrawer = await screen.findByRole('dialog', { name: 'Your inventory' })
    expect(within(inventoryDrawer).getByTestId('trade-inventory-panel')).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Your inventory' })).not.toBeInTheDocument(),
    )
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    const filterDrawer = await screen.findByRole('dialog', { name: 'Trade filters' })
    expect(within(filterDrawer).getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trade filters' })).not.toBeInTheDocument(),
    )
  })

  it('switches to VAULT730 Shop mode from /exchange?tab=trade and preserves tab/partner URL sync', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade' })
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'shop')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=shop'),
    )
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('partner=shop'),
    )
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
  })

  it('deep-links VAULT730 Shop mode from /exchange?tab=trade&partner=shop', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=shop&search=sticker' })
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('sticker')
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })
})
