import { render, screen, within } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer } from '../../api/types'
import { HistoryPanel } from './HistoryPanel'

const incomingLocalClosed: ExchangeOffer = {
  id: 'xoff_000010',
  profile_id: 'p_other',
  partner_id: 'profile_p_me',
  partner_actor: 'profile_p_me',
  model: 'profile',
  initiator: 'profile',
  status: 'accepted',
  profile_gives_instances: [],
  profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 1 }],
  profile_receives_instances: [],
  profile_receives_stacks: [{ sku: 'key-1_stack', qty: 1 }],
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  commission_bps: 300,
  commission_cents: 0,
  profile_gives_value_cents: 1_111,
  partner_gives_value_cents: 2_222,
  message: '',
  decline_reason: null,
  counter_profile_topup_cents: null,
  counter_of: null,
  created_at_ms: 1_000,
  expires_at_ms: 50_000,
  settlement: null,
}

vi.mock('../../hooks/venueQueries', () => ({
  useExchangeOffers: () => ({
    data: { items: [incomingLocalClosed] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useExchangePartners: () => ({
    data: { items: [] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
  useMyWantedAds: () => ({
    data: { items: [] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 2_000,
}))

describe('HistoryPanel closed offers', () => {
  it('swaps incoming local-profile offers to the viewer perspective and resolves the other profile', () => {
    render(<HistoryPanel profileId="p_me" onOpenTab={vi.fn()} />)
    const table = screen.getByRole('table')
    expect(within(table).getByText('Trader')).toBeInTheDocument()
    expect(within(table).getByText('Incoming')).toBeInTheDocument()
    expect(within(table).getByText('Accepted')).toBeInTheDocument()
    expect(within(table).getByText('$22.22 → $11.11')).toBeInTheDocument()
    expect(within(table).queryByText('$11.11 → $22.22')).not.toBeInTheDocument()
    expect(within(table).queryByText('You')).not.toBeInTheDocument()
    expect(within(table).getByText(/Local profile/)).toBeInTheDocument()
  })
})
