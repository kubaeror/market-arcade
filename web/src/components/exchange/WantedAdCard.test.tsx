import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import type { Contact, WantedAdView } from '../../api/types'
import { WantedAdCard } from './WantedAdCard'

const contact: Contact = {
  id: 'mara_voss',
  name: 'Mara Voss',
  nickname: 'The Ledger',
  role: 'Market maker',
  firm: 'Voss Liquidity',
  bio: '',
  avatar: { initials: 'MV', color: '#2e5d8f', accent: '#7fb2e5' },
  services: ['exchange_partner'],
  voice: null,
  patron_of: ['architect'],
  ally_of: [],
  protected: true,
  unlocked: true,
  level: 2,
  xp: 100,
  next_level_xp: 1_000,
  trust_thresholds: [],
  perks: [],
  active_features: [],
  messages_count: 0,
  unread_count: 0,
}

const ad: WantedAdView = {
  id: 'wanted_000001',
  poster_id: 'contact_mara_voss',
  poster_kind: 'contact',
  poster_profile_id: null,
  title: 'Low float Redline',
  criteria: {
    sku: 'skin-ak47-redline_ft_normal',
    wear: 'ft',
    float_max_micro: 150_000,
  },
  quantity: 4,
  remaining: 3,
  filled_units: 1,
  price_per_unit_cents: 1_250,
  partial_fill: true,
  escrow_remaining_cents: 3_750,
  status: 'open',
  created_at_ms: 1_000,
  expires_at_ms: 10_000_000,
  fills: [],
  match_units: 2,
  for_you: true,
}

describe('WantedAdCard', () => {
  it('renders issuer, criteria chips, progress and fulfills on action', () => {
    const onFulfill = vi.fn()
    const onCancel = vi.fn()
    render(
      <WantedAdCard
        ad={ad}
        profileId="p_me"
        contacts={[contact]}
        nowMs={1_000}
        onFulfill={onFulfill}
        onCancel={onCancel}
      />,
    )
    expect(screen.getByText('Mara Voss')).toBeInTheDocument()
    expect(screen.getByText('Wear: Field-Tested')).toBeInTheDocument()
    expect(screen.getByText('Float: 0.0000–0.1500')).toBeInTheDocument()
    expect(screen.getByText('$12.50')).toBeInTheDocument()
    expect(screen.getAllByText(/1/).length).toBeGreaterThan(0)
    fireEvent.click(screen.getByRole('button', { name: 'Fulfill' }))
    expect(onFulfill).toHaveBeenCalledWith(ad)
    expect(onCancel).not.toHaveBeenCalled()
  })

  it('shows cancel for own open ad and view matches when no inventory matches', () => {
    const onFulfill = vi.fn()
    const onCancel = vi.fn()
    const { rerender } = render(
      <WantedAdCard
        ad={{ ...ad, poster_profile_id: 'p_me', poster_id: 'p_me', match_units: 0, for_you: false }}
        profileId="p_me"
        contacts={[]}
        nowMs={1_000}
        onFulfill={onFulfill}
        onCancel={onCancel}
      />,
    )
    expect(screen.getAllByText('Your ad').length).toBeGreaterThan(0)
    fireEvent.click(screen.getByRole('button', { name: 'Cancel ad' }))
    expect(onCancel).toHaveBeenCalled()
    rerender(
      <WantedAdCard
        ad={{ ...ad, match_units: 0, for_you: false }}
        profileId="p_me"
        contacts={[]}
        nowMs={1_000}
        onFulfill={onFulfill}
        onCancel={onCancel}
      />,
    )
    expect(screen.getByRole('button', { name: 'View matches' })).toBeInTheDocument()
    expect(screen.getByText(/No matching inventory/i)).toBeInTheDocument()
  })

  it('uses resolved catalog names for generated titles and criteria chips', () => {
    render(
      <WantedAdCard
        ad={{
          ...ad,
          title: '',
          criteria: {
            sku: 'crate-4669_stack',
            required_sticker_sku: 'sticker-34_stack',
          },
          sku_display_name: 'CS20 Case',
          required_sticker_display_name: 'Sticker | Banana',
        }}
        profileId="p_me"
        contacts={[contact]}
        nowMs={1_000}
        onFulfill={vi.fn()}
        onCancel={vi.fn()}
      />,
    )
    expect(screen.getByText('CS20 Case wanted')).toBeInTheDocument()
    expect(screen.getByText('SKU: CS20 Case')).toBeInTheDocument()
    expect(screen.getByText('Sticker: Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Sticker #34/)).not.toBeInTheDocument()
    expect(screen.queryByText(/crate-4669_stack/)).not.toBeInTheDocument()
  })

  it('resolves criteria names from a caller name map when payload names are absent', () => {
    render(
      <WantedAdCard
        ad={{
          ...ad,
          title: '',
          criteria: { sku: 'crate-4669_stack' },
        }}
        profileId="p_me"
        contacts={[contact]}
        nowMs={1_000}
        nameForSku={(sku) => (sku === 'crate-4669_stack' ? 'CS20 Case' : undefined)}
        onFulfill={vi.fn()}
        onCancel={vi.fn()}
      />,
    )
    expect(screen.getByText('CS20 Case wanted')).toBeInTheDocument()
    expect(screen.getByText('SKU: CS20 Case')).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
  })

  it('uses safe role fallbacks instead of raw profile ids when names are unavailable', () => {
    render(
      <WantedAdCard
        ad={{
          ...ad,
          id: 'wanted_000002',
          poster_id: 'p_other',
          poster_kind: 'profile',
          poster_profile_id: 'p_other',
        }}
        profileId="p_me"
        contacts={[]}
        nowMs={1_000}
        onFulfill={vi.fn()}
        onCancel={vi.fn()}
      />,
    )
    expect(screen.getAllByText('Trader').length).toBeGreaterThan(0)
    expect(screen.queryByText(/Profile p_/)).not.toBeInTheDocument()
    expect(screen.queryByText('p_other')).not.toBeInTheDocument()
  })
})
