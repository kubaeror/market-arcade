import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer, PartnerInfo } from '../../api/types'
import { TradeBuilder } from './TradeBuilder'

const partner: PartnerInfo = {
  id: 'trade_desk',
  actor_id: 'house_trade_desk',
  kind: 'trade_desk',
  model: 'trade_desk',
  contact: null,
  profile_id: null,
  unlocked: true,
  name: 'VAULT730 Trade Desk',
  margin_bps: 100,
  counter_max_shortfall_bps: 2_500,
  vault_balance_cents: 1_000_000,
  inventory_positions: 4,
}

const irisPartner: PartnerInfo = {
  ...partner,
  id: 'contact_iris',
  actor_id: 'contact_iris',
  kind: 'contact',
  model: 'collector',
  contact: 'iris_chen',
  name: 'Iris Chen',
  inventory_positions: 2,
  vault_balance_cents: 500_000,
}

vi.mock('../../hooks/venueQueries', () => ({
  useExchangePartners: () => ({
    data: { items: [partner, irisPartner] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  usePartnerDetail: () => ({
    data: { partner, inventory: [] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/queries', () => ({
  useContacts: () => ({ data: { items: [] } }),
}))

vi.mock('../../hooks/inventoryQueries', () => ({
  useInventoryList: () => ({ data: { items: [] } }),
}))

function renderBuilder(
  overrides: Partial<{
    initialPartnerId: string
    draft: { offer: ExchangeOffer; counterId: string } | null
  }> = {},
) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <TradeBuilder
        profileId="p_me"
        vaultBalanceCents={50_000}
        draft={overrides.draft ?? null}
        initialPartnerId={overrides.initialPartnerId}
        onDraftConsumed={vi.fn()}
        onCreated={vi.fn()}
      />
    </QueryClientProvider>,
  )
}

describe('TradeBuilder layout', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('places the partner selector above exactly three trade columns: give, summary, receive', () => {
    renderBuilder()
    const columns = screen.getByTestId('trade-builder-columns')
    expect(columns).toHaveClass('grid')
    expect(columns).toHaveClass('grid-cols-1')
    expect(columns).toHaveClass('xl:grid-cols-[minmax(0,1fr)_350px_minmax(0,1fr)]')
    expect(columns.children).toHaveLength(3)

    const order = Array.from(columns.children).map((child) => {
      const heading = within(child as HTMLElement).getByRole('heading', { level: 2 })
      return heading.textContent?.trim()
    })
    expect(order).toEqual(['You give', 'Deal summary', 'You receive'])

    const selectorHeading = screen.getByText('Choose a partner')
    expect(columns.contains(selectorHeading)).toBe(false)
    expect(selectorHeading.compareDocumentPosition(columns) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
  })

  it('keeps a draft-prefilled partner when initialPartnerId is stale and the fallback exists', () => {
    const offer = {
      id: 'offer_1',
      profile_id: 'p_me',
      partner_id: 'contact_iris',
      profile_gives_instances: ['inst_1'],
      profile_gives_stacks: [],
      profile_receives_instances: [],
      profile_receives_stacks: [],
      profile_topup_cents: 0,
      partner_topup_cents: 0,
      message: '',
    } as unknown as ExchangeOffer
    renderBuilder({
      initialPartnerId: 'stale_partner',
      draft: { offer, counterId: 'offer_1' },
    })
    expect(screen.getByRole('button', { name: /Iris Chen/ })).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByRole('button', { name: /VAULT730 Trade Desk/ })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
  })
})
