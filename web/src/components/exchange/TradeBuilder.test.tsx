import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { PartnerInfo } from '../../api/types'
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

vi.mock('../../hooks/venueQueries', () => ({
  useExchangePartners: () => ({
    data: { items: [partner] },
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

function renderBuilder() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <TradeBuilder
        profileId="p_me"
        vaultBalanceCents={50_000}
        draft={null}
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
})
