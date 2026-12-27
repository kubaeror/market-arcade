import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer, InventoryItem, PartnerInfo } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { OfferInbox } from './OfferInbox'

const hoisted = vi.hoisted(() => ({
  offers: [] as ExchangeOffer[],
  partners: [] as PartnerInfo[],
  inventory: [] as InventoryItem[],
  loading: false,
  error: null as unknown,
  acceptOffer: vi.fn(),
  declineOffer: vi.fn(),
  cancelOffer: vi.fn(),
  lookup: new Map<string, { name: string; image: string; rarity_name: string; rarity_color: string }>(),
}))

vi.mock('../../api/endpoints', () => ({
  exchangeApi: {
    acceptOffer: hoisted.acceptOffer,
    declineOffer: hoisted.declineOffer,
    cancelOffer: hoisted.cancelOffer,
  },
}))

vi.mock('../../hooks/venueQueries', () => ({
  useExchangeOffers: () => ({
    data: hoisted.loading ? undefined : { items: hoisted.offers, total: hoisted.offers.length },
    isLoading: hoisted.loading,
    isError: Boolean(hoisted.error),
    isFetching: false,
    error: hoisted.error,
    refetch: vi.fn(),
  }),
  useExchangePartners: () => ({
    data: { items: hoisted.partners, total: hoisted.partners.length },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({
    data: { items: hoisted.inventory, total: hoisted.inventory.length },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => hoisted.lookup,
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 2_000,
}))

vi.mock('../../hooks/useActorDirectory', () => ({
  useActorDirectory: () => ({
    label: (id: string | null | undefined, fallback?: string) =>
      id === 'p_other' ? 'Nova Trader' : (fallback ?? id ?? 'Trader'),
    title: (id: string | null | undefined) => id ?? undefined,
    names: new Map(),
    isLoading: false,
  }),
}))

const maraPartner: PartnerInfo = {
  id: 'contact_mara_voss',
  actor_id: 'contact_mara_voss',
  kind: 'contact',
  model: 'fair_value',
  contact: 'mara_voss',
  profile_id: null,
  unlocked: true,
  name: 'Mara Voss — The Ledger',
  margin_bps: 100,
  counter_max_shortfall_bps: 2_500,
  vault_balance_cents: 100_000,
  inventory_positions: 2,
}

const botPartner: PartnerInfo = {
  ...maraPartner,
  id: 'bot_collector',
  actor_id: 'bot_collector',
  kind: 'bot',
  model: 'collector',
  contact: null,
  name: 'Collector Fund Bot',
}

const localPartner: PartnerInfo = {
  ...maraPartner,
  id: 'profile_p_other',
  actor_id: 'p_other',
  kind: 'profile',
  model: 'profile',
  contact: null,
  profile_id: 'p_other',
  name: 'Nova Trader',
}

function offer(overrides: Partial<ExchangeOffer> = {}): ExchangeOffer {
  return {
    id: 'xoff_000100',
    profile_id: 'p_me',
    partner_id: 'contact_mara_voss',
    partner_actor: 'contact_mara_voss',
    model: 'fair_value',
    initiator: 'partner',
    status: 'pending',
    profile_gives_instances: [],
    profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
    profile_receives_instances: ['inst_1'],
    profile_receives_stacks: [],
    profile_topup_cents: 0,
    partner_topup_cents: 0,
    commission_bps: 300,
    commission_cents: 1,
    profile_gives_value_cents: 64,
    partner_gives_value_cents: 1_000,
    message: 'Fair deal?',
    decline_reason: null,
    counter_profile_topup_cents: null,
    counter_of: null,
    created_at_ms: 1_000,
    expires_at_ms: 50_000,
    settlement: null,
    ...overrides,
  }
}

const incomingOffer = offer()
const outgoingOffer = offer({
  id: 'xoff_000101',
  partner_id: 'bot_collector',
  partner_actor: 'bot_collector',
  model: 'collector',
  initiator: 'profile',
  profile_gives_stacks: [{ sku: 'key-1_stack', qty: 1 }],
  profile_receives_stacks: [],
  profile_receives_instances: [],
  profile_gives_value_cents: 10,
  partner_gives_value_cents: 0,
  message: '',
})
const closedOffer = offer({
  id: 'xoff_000102',
  profile_id: 'p_other',
  partner_id: 'profile_p_me',
  partner_actor: 'p_me',
  model: 'profile',
  initiator: 'profile',
  status: 'accepted',
  profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
  profile_receives_instances: [],
  profile_receives_stacks: [{ sku: 'key-1_stack', qty: 1 }],
  profile_gives_value_cents: 33,
  partner_gives_value_cents: 12,
  settlement: {
    offer_id: 'xoff_000102',
    given_value_cents: 33,
    partner_gives_value_cents: 12,
    commission_cents: 0,
    profile_topup_cents: 0,
    partner_topup_cents: 0,
    realized_pnl_cents: -21,
    cash_income_cents: 0,
    received_cost_basis_cents: 12,
    tape_ids: [1],
    ledger_ids: [],
    settled_at_ms: 1_500,
  },
})

const inventoryItem: InventoryItem = {
  kind: 'instance',
  id: 'inst_1',
  instance_id: 'inst_1',
  stack_id: null,
  sku: 'skin-ak_ft_normal',
  base_id: 'skin-ak',
  name: 'AK-47 | Redline',
  base_name: 'AK-47 | Redline',
  image: 'ak.png',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_classified',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  collection: null,
  collection_name: null,
  qty: 1,
  float_micro: 123_456,
  wear: 'ft',
  wear_name: 'Field-Tested',
  edition: 'normal',
  pattern_label: null,
  pattern_tier: null,
  stickers: [],
  sticker_previews: [],
  locked: false,
  lock_kind: null,
  unlock_at_ms: null,
  escrow_order_id: null,
  status: 'available',
  cost_basis_cents: 900,
  unit_cost_cents: 900,
  value_cents: 1_000,
  unit_value_cents: 1_000,
  pnl_cents: 100,
  acquired_at_ms: 0,
  source: 'vault',
  locker_id: null,
  effective_locker_id: null,
  tags: [],
  provenance_eligible: false,
}

function renderInbox(
  props: Partial<{ initialBox: 'incoming' | 'outgoing' | 'closed'; onCounter: (o: ExchangeOffer) => void }> = {},
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <OfferInbox
          profileId="p_me"
          onCounter={props.onCounter ?? vi.fn()}
          initialBox={props.initialBox}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('OfferInbox partner views', () => {
  beforeEach(() => {
    vi.clearAllMocks()
    hoisted.offers = [incomingOffer, outgoingOffer, closedOffer]
    hoisted.partners = [maraPartner, botPartner, localPartner]
    hoisted.inventory = [inventoryItem]
    hoisted.loading = false
    hoisted.error = null
    hoisted.lookup = new Map([
      [
        'sticker-34_stack',
        {
          name: 'Sticker | Banana',
          image: 'sticker-34.png',
          rarity_name: 'Consumer Grade',
          rarity_color: '#b0c3d9',
        },
      ],
      [
        'key-1_stack',
        {
          name: 'CS20 Case Key',
          image: 'key-1.png',
          rarity_name: 'Base Grade',
          rarity_color: '#b0c3d9',
        },
      ],
    ])
    hoisted.acceptOffer.mockResolvedValue({ ...incomingOffer, status: 'accepted' })
    hoisted.declineOffer.mockResolvedValue({ ...incomingOffer, status: 'declined' })
    hoisted.cancelOffer.mockResolvedValue({ ...outgoingOffer, status: 'cancelled' })
  })

  it('groups contact, bot and local-profile offers with CS.MONEY item tiles and bucket tabs', async () => {
    const user = userEvent.setup()
    renderInbox()
    expect(screen.getByRole('tablist', { name: 'Exchange offer box' })).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: /Incoming/ })).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByRole('tab', { name: /Incoming/ })).toHaveTextContent('1')
    expect(screen.getByRole('tab', { name: /Outgoing/ })).toHaveTextContent('1')
    expect(screen.getByRole('tab', { name: /Closed/ })).toHaveTextContent('1')

    const card = screen.getByTestId('offer-card')
    expect(within(card).getByText('Mara Voss — The Ledger')).toBeInTheDocument()
    expect(within(card).getByText('Incoming')).toBeInTheDocument()
    expect(within(card).getByText('Fair deal?')).toBeInTheDocument()
    expect(within(card).getAllByTestId('offer-item-tile')).toHaveLength(2)
    expect(within(card).getByText('Sticker | Banana')).toBeInTheDocument()
    expect(within(card).getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(within(card).getByRole('button', { name: 'Accept offer' })).toBeInTheDocument()
    expect(within(card).getByRole('button', { name: 'Counter' })).toBeInTheDocument()
    expect(within(card).getByRole('button', { name: 'Decline' })).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: /Outgoing/ }))
    const outgoingCard = screen.getByTestId('offer-card')
    expect(within(outgoingCard).getByText('Collector Fund Bot')).toBeInTheDocument()
    expect(within(outgoingCard).getByText('Outgoing')).toBeInTheDocument()
    expect(within(outgoingCard).getByText('CS20 Case Key')).toBeInTheDocument()
    expect(within(outgoingCard).getByRole('button', { name: 'Cancel offer' })).toBeInTheDocument()
    expect(within(outgoingCard).getByRole('button', { name: 'Counter' })).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: /Closed/ }))
    const closedCard = screen.getByTestId('offer-card')
    expect(within(closedCard).getByText('Nova Trader')).toBeInTheDocument()
    expect(within(closedCard).getByText('Accepted')).toBeInTheDocument()
    expect(within(closedCard).getByText('Settled')).toBeInTheDocument()
    expect(within(closedCard).queryByText(/profile_p_other/)).not.toBeInTheDocument()
  })

  it('accepts, declines with reason, counters and cancels offers after confirmation', async () => {
    const user = userEvent.setup()
    const onCounter = vi.fn()
    renderInbox({ onCounter })
    await user.click(screen.getByRole('button', { name: 'Accept offer' }))
    const acceptDialog = await screen.findByRole('dialog', { name: 'Accept this exchange offer?' })
    await user.click(within(acceptDialog).getByRole('button', { name: 'Accept offer' }))
    await waitFor(() => expect(hoisted.acceptOffer).toHaveBeenCalledWith('xoff_000100'))
    expect(await screen.findByText(/Trade accepted/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Decline' }))
    const declineDialog = await screen.findByRole('dialog', { name: 'Decline this offer?' })
    await user.type(within(declineDialog).getByRole('textbox'), 'Too low')
    await user.click(within(declineDialog).getByRole('button', { name: 'Decline' }))
    await waitFor(() =>
      expect(hoisted.declineOffer).toHaveBeenCalledWith('xoff_000100', 'Too low'),
    )

    await user.click(screen.getByRole('button', { name: 'Counter' }))
    expect(onCounter).toHaveBeenCalledWith(incomingOffer)

    await user.click(screen.getByRole('tab', { name: /Outgoing/ }))
    await user.click(screen.getByRole('button', { name: 'Cancel offer' }))
    const cancelDialog = await screen.findByRole('dialog', { name: 'Cancel your offer?' })
    await user.click(within(cancelDialog).getByRole('button', { name: 'Cancel offer' }))
    await waitFor(() => expect(hoisted.cancelOffer).toHaveBeenCalledWith('xoff_000101'))
  }, 15_000)

  it('windows long offer lists with an accessible load-more control', async () => {
    const user = userEvent.setup()
    hoisted.offers = Array.from({ length: 30 }, (_, index) =>
      offer({ id: `xoff_${String(index + 200).padStart(6, '0')}` }),
    )
    renderInbox()
    expect(screen.getAllByTestId('offer-card')).toHaveLength(12)
    expect(screen.getByText('Showing 12 of 30 offers · 18 remaining')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Show more offers' }))
    expect(screen.getAllByTestId('offer-card')).toHaveLength(24)
    await user.click(screen.getByRole('button', { name: 'Show more offers' }))
    expect(screen.getAllByTestId('offer-card')).toHaveLength(30)
    expect(screen.queryByRole('button', { name: 'Show more offers' })).not.toBeInTheDocument()
  })

  it('renders loading, error/retry and empty inbox states', async () => {
    hoisted.loading = true
    const loading = renderInbox()
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.loading = false
    hoisted.error = new Error('Offer inbox unavailable')
    const errored = renderInbox()
    expect(await screen.findByText('Offer inbox unavailable')).toBeInTheDocument()
    errored.unmount()

    hoisted.error = null
    hoisted.offers = []
    renderInbox()
    expect(await screen.findByText('No incoming offers')).toBeInTheDocument()
  })
})
