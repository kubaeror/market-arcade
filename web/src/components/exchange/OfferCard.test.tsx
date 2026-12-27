import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { ExchangeOffer, InventoryItem, MarketItemSummary } from '../../api/types'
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
    expect(screen.getAllByText(/Exchange commission/)).toHaveLength(1)
    expect(screen.queryByText(/^Commission\s/)).not.toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Accept offer' }))
    expect(onAccept).toHaveBeenCalledWith(incomingLocal)
    fireEvent.click(screen.getByRole('button', { name: 'Counter' }))
    expect(onCounter).toHaveBeenCalledWith(incomingLocal)
    fireEvent.click(screen.getByRole('button', { name: 'Decline' }))
    expect(onDecline).toHaveBeenCalledWith(incomingLocal)
  })

  it('renders CS.MONEY item tiles with catalog lookup metadata and variant quantities', () => {
    const lookups = {
      skuLookup: new Map<string, MarketItemSummary>([
        [
          'sticker-34_stack',
          {
            sku: 'sticker-34_stack',
            name: 'Sticker | Banana',
            base_name: 'Sticker | Banana',
            image: 'sticker-34.png',
            rarity_name: 'Consumer Grade',
            rarity_color: '#b0c3d9',
          } as MarketItemSummary,
        ],
      ]),
      inventoryById: new Map<string, InventoryItem>([
        [
          'inst_9',
          {
            kind: 'instance',
            id: 'inst_9',
            instance_id: 'inst_9',
            sku: 'skin-ak_ft_normal',
            name: 'AK-47 | Redline',
            base_name: 'AK-47 | Redline',
            image: 'ak.png',
            rarity_name: 'Classified',
            rarity_color: '#d32ce6',
            wear: 'ft',
            edition: 'normal',
            float_micro: 123_456,
          } as InventoryItem,
        ],
      ]),
    }
    const offerWithInstance: ExchangeOffer = {
      ...incomingLocal,
      profile_receives_instances: ['inst_9'],
      profile_receives_stacks: [{ sku: 'sticker-34_stack', qty: 3 }],
    }
    render(
      <OfferCard
        offer={offerWithInstance}
        profileId="p_me"
        partner={undefined}
        incoming
        worldTimeMs={2_000}
        lookups={lookups}
      />,
    )
    const tiles = screen.getAllByTestId('offer-item-tile')
    expect(tiles).toHaveLength(3)
    expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(screen.getAllByText('Sticker | Banana').length).toBeGreaterThan(0)
    expect(document.querySelector('img[src="/images/ak.png"]')).toBeTruthy()
    expect(document.querySelector('img[src="/images/sticker-34.png"]')).toBeTruthy()
    expect(screen.getAllByText('×3')).toHaveLength(1)
  })

  it('renders partner unique instances from additive offer instance_details', () => {
    const offerWithPartnerInstance: ExchangeOffer = {
      ...incomingLocal,
      profile_receives_instances: ['inst_partner_9'],
      profile_receives_stacks: [],
      instance_details: [
        {
          instance_id: 'inst_partner_9',
          sku: 'skin-24736fc09703_fn_normal',
          display_name: 'AK-47 | Black Laminate (Factory New)',
          image: 'skin-24736fc09703.webp',
          rarity_name: 'Rare',
          rarity_color: '#4b69ff',
          float_micro: 123_456,
          wear: 'fn',
          edition: 'normal',
          pattern_tier: 'blue_gem',
        },
      ],
    }
    render(
      <OfferCard
        offer={offerWithPartnerInstance}
        profileId="p_me"
        partner={undefined}
        incoming
        worldTimeMs={2_000}
      />,
    )
    expect(screen.getByText('AK-47 | Black Laminate (Factory New)')).toBeInTheDocument()
    expect(document.querySelector('img[src="/images/skin-24736fc09703.webp"]')).toBeTruthy()
    expect(screen.queryByText(/Instance #/)).not.toBeInTheDocument()
    expect(screen.queryByText(/inst_partner_9/)).not.toBeInTheDocument()
  })

  it('shows counterparty balance change and recipient credit on a settled top-up receipt', () => {
    const settledWithTopup: ExchangeOffer = {
      ...incomingLocal,
      status: 'accepted',
      profile_topup_cents: 500,
      commission_cents: 25,
      settlement: {
        offer_id: incomingLocal.id,
        given_value_cents: 1_111,
        partner_gives_value_cents: 2_222,
        commission_cents: 25,
        profile_topup_cents: 500,
        partner_topup_cents: 0,
        realized_pnl_cents: 1_011,
        cash_income_cents: 0,
        received_cost_basis_cents: 500,
        tape_ids: [1],
        ledger_ids: [2, 3],
        profile_label: 'You',
        counterparty_label: 'VAULT730 Trade Desk',
        profile_balance_delta_cents: -525,
        counterparty_balance_delta_cents: 500,
        settled_at_ms: 2_000,
      },
    }
    render(
      <OfferCard
        offer={settledWithTopup}
        profileId="p_me"
        partner={undefined}
        incoming
        worldTimeMs={2_000}
      />,
    )
    expect(screen.getByTestId('exchange-settlement-profile-delta')).toHaveTextContent('Your Vault -$5.25')
    const counterparty = screen.getByTestId('exchange-settlement-counterparty')
    expect(counterparty).toHaveTextContent('VAULT730 Trade Desk Vault +$5.00')
    expect(counterparty).not.toHaveTextContent(/cents/i)
  })
})
