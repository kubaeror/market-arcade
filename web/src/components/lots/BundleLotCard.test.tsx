import { render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { LotView } from '../../api/types'
import { BundleLotCard } from './BundleLotCard'

const endedLiveLot = {
  id: 'lot_000001',
  kind: 'bundle_buy_now',
  status: 'live',
  title: 'Ended bundle',
  description: '',
  owner_id: 'p_other',
  owner_profile_id: 'p_other',
  items: [{ kind: 'stack', instance_id: null, sku: 'sticker-34_stack', qty: 1, fvm_cents: 100 }],
  item_count: 1,
  unit_count: 1,
  price_cents: 100,
  start_price_cents: 100,
  current_price_cents: 100,
  min_increment_cents: 1,
  min_next_bid_cents: null,
  highest_bidder_id: null,
  highest_bid_cents: null,
  reserve_price_cents: null,
  buy_now_cents: null,
  bid_count: 0,
  end_at_ms: 1_000,
  created_at_ms: 500,
  watcher_count: 0,
  watching: false,
  extensions: 0,
  preview_locked: false,
  preview_requires_trust: null,
  bid_requires_trust: null,
  can_preview: true,
  source: '',
  reason: null,
  settlement: null,
  closed_at_ms: null,
  bids: [],
} as unknown as LotView

describe('BundleLotCard countdown caption', () => {
  it('shows Ended rather than Ends in for a live lot past its end time', () => {
    render(
      <BundleLotCard
        lot={endedLiveLot}
        profileId="p_me"
        lookup={new Map()}
        nowMs={2_000}
        onOpen={vi.fn()}
        onBuy={vi.fn()}
      />,
    )
    expect(screen.getByText('Ended')).toBeInTheDocument()
    expect(screen.queryByText(/Ends in/)).not.toBeInTheDocument()
    expect(screen.queryByText('Ends in Ended')).not.toBeInTheDocument()
  })
})

