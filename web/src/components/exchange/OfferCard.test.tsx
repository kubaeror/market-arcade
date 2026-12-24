import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer } from '../../api/types'
import { OfferCard } from './OfferCard'

const incomingLocal: ExchangeOffer = {
  id: 'xoff_000007',
  profile_id: 'p_other',
  partner_id: 'profile_p_me',
  partner_actor: 'profile_p_me',
  model: 'profile',
  initiator: 'profile',
  status: 'pending',
  profile_gives_instances: [],
  profile_gives_stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
  profile_receives_instances: [],
  profile_receives_stacks: [{ sku: 'key-1_stack', qty: 1 }],
  profile_topup_cents: 0,
  partner_topup_cents: 0,
  commission_bps: 300,
  commission_cents: 0,
  profile_gives_value_cents: 1_111,
  partner_gives_value_cents: 2_222,
  message: 'Swap?',
  decline_reason: null,
  counter_profile_topup_cents: null,
  counter_of: null,
  created_at_ms: 1_000,
  expires_at_ms: 50_000,
  settlement: null,
}

describe('OfferCard', () => {
  it('renders an incoming local-profile offer from the viewer perspective and actions', () => {
    const onAccept = vi.fn()
    const onDecline = vi.fn()
    const onCounter = vi.fn()
    render(
      <OfferCard
        offer={incomingLocal}
        profileId="p_me"
        partner={undefined}
        incoming
        worldTimeMs={2_000}
        onAccept={onAccept}
        onDecline={onDecline}
        onCounter={onCounter}
        onCancel={vi.fn()}
      />,
    )
    expect(screen.getByText('Incoming')).toBeInTheDocument()
    expect(screen.getByText('Pending')).toBeInTheDocument()
    expect(screen.getByText('Trader')).toBeInTheDocument()
    expect(screen.queryByText(/Profile p_/)).not.toBeInTheDocument()
    expect(screen.queryByText('p_other')).not.toBeInTheDocument()
    expect(screen.getByText('$22.22')).toBeInTheDocument()
    expect(screen.getByText('$11.11')).toBeInTheDocument()
    expect(screen.getByText('Swap?')).toBeInTheDocument()
    expect(screen.getByText('Sticker #34')).toBeInTheDocument()
    expect(screen.getByText('Key #1')).toBeInTheDocument()
    expect(screen.queryByText('sticker-34_stack')).not.toBeInTheDocument()
    expect(screen.queryByText('key-1_stack')).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Accept offer' }))
    expect(onAccept).toHaveBeenCalledWith(incomingLocal)
    fireEvent.click(screen.getByRole('button', { name: 'Counter' }))
    expect(onCounter).toHaveBeenCalledWith(incomingLocal)
    fireEvent.click(screen.getByRole('button', { name: 'Decline' }))
    expect(onDecline).toHaveBeenCalledWith(incomingLocal)
  })
})
