import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { LotView } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { MyLotsPanel } from './MyLotsPanel'

const endedLiveLot = {
  id: 'lot_000001',
  kind: 'bundle_buy_now',
  status: 'live',
  title: 'Ended bundle',
  item_count: 1,
  unit_count: 1,
  price_cents: 100,
  start_price_cents: 100,
  current_price_cents: 100,
  highest_bid_cents: null,
  bid_count: 0,
  watcher_count: 0,
  end_at_ms: 1_000,
  created_at_ms: 500,
  watching: true,
  closed_at_ms: null,
  reason: null,
  settlement: null,
} as unknown as LotView

vi.mock('../../hooks/venueQueries', () => ({
  useMyLots: () => ({
    data: { lots: [], bids: [], watching: [endedLiveLot] },
    isLoading: false,
    isError: false,
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 2_000,
}))

describe('MyLotsPanel countdown captions', () => {
  it('shows Ended rather than Ends in 00:00 for a watched lot past its end time', async () => {
    const user = userEvent.setup()
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    render(
      <QueryClientProvider client={client}>
        <ToastProvider>
          <MemoryRouter>
            <MyLotsPanel profileId="p_me" onOpenLot={vi.fn()} />
          </MemoryRouter>
        </ToastProvider>
      </QueryClientProvider>,
    )
    await user.click(screen.getByRole('tab', { name: /Watching/ }))
    const row = screen.getByRole('button', { name: 'Unwatch' }).closest('div.card-surface') as HTMLElement
    expect(within(row).getByText('Ended')).toBeInTheDocument()
    expect(within(row).queryByText(/Ends in/)).not.toBeInTheDocument()
    expect(within(row).queryByText('00:00')).not.toBeInTheDocument()
  })
})
