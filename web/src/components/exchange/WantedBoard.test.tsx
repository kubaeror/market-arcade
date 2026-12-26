import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { WantedAdView } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { WantedBoard } from './WantedBoard'

const ads: WantedAdView[] = [
  {
    id: 'wanted_000099',
    poster_id: 'p_other',
    poster_kind: 'bot',
    poster_profile_id: null,
    title: '',
    criteria: {
      sku: 'crate-4669_stack',
      required_sticker_sku: 'sticker-34_stack',
    },
    quantity: 1,
    remaining: 1,
    filled_units: 0,
    price_per_unit_cents: 500,
    partial_fill: true,
    escrow_remaining_cents: 500,
    status: 'open',
    created_at_ms: 1_000,
    expires_at_ms: 50_000,
    fills: [],
    sku_display_name: 'CS20 Case',
    required_sticker_display_name: 'Sticker | Banana',
    match_units: 0,
    for_you: false,
  },
]

vi.mock('../../hooks/venueQueries', () => ({
  useWantedAds: () => ({
    data: { items: ads },
    isLoading: false,
    isError: false,
    isFetching: false,
    error: null,
    refetch: vi.fn(),
  }),
  useMyWantedAds: () => ({
    data: { items: [] },
    isLoading: false,
    isError: false,
    isFetching: false,
    error: null,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/queries', () => ({
  useContacts: () => ({ data: { items: [] } }),
  useMe: () => ({ data: { id: 'p_me', balances: { vault_cents: 0 } } }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 2_000,
}))

vi.mock('../../hooks/useCatalogNames', () => ({
  useCatalogNames: () =>
    new Map([
      ['crate-4669_stack', 'CS20 Case'],
      ['sticker-34_stack', 'Sticker | Banana'],
    ]),
}))

vi.mock('../../hooks/useActorDirectory', () => ({
  useActorDirectory: () => ({
    label: (_id: string | null | undefined, fallback?: string) => fallback ?? 'Trader',
    title: () => undefined,
    names: new Map(),
    isLoading: false,
  }),
}))

vi.mock('./WantedCreateModal', () => ({ WantedCreateModal: () => null }))
vi.mock('./WantedFulfillModal', () => ({ WantedFulfillModal: () => null }))

describe('WantedBoard', () => {
  it('renders wanted cards with catalog names for generated titles and criteria chips', () => {
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <WantedBoard />
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByText('CS20 Case wanted')).toBeInTheDocument()
    expect(screen.getByText('SKU: CS20 Case')).toBeInTheDocument()
    expect(screen.getByText('Sticker: Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
  })
})
