import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { LeaderboardItem, RivalProfileResponse, TapeEntry } from '../../api/types'

const hoisted = vi.hoisted(() => ({
  useRivalProfile: vi.fn(),
  useSkuLookup: vi.fn(),
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useRivalProfile: hoisted.useRivalProfile,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: hoisted.useSkuLookup,
}))

import { ProfilePreviewModal } from './leaderboard/ProfilePreviewModal'
import { RivalProfileModal } from './rivals/RivalProfileModal'

const print = (overrides: Partial<TapeEntry> = {}): TapeEntry => ({
  id: 1,
  world_time_ms: 1_700_000_000_000,
  sku: 'sticker-34_stack',
  qty: 2,
  unit_price_cents: 1_200,
  gross_cents: 2_400,
  venue: 'vault_retail',
  buyer_id: 'house',
  seller_id: 'firm_1',
  side: 'sell',
  related_ids: ['promo_7'],
  big_print: false,
  ...overrides,
})

const rivalProfile = {
  firm: {
    firm_id: 'firm_1',
    name: 'Rival Capital',
    spokesperson: 'Rae Rival',
    tagline: 'Trading against you',
    initials: 'RC',
    avatar_color: '#806cf5',
    archetype: 'collector',
    archetype_label: 'Collector',
    capital_condition: 'stable',
    risk_profile: 'medium',
    path: 'opportunist',
    bio: 'A rival firm.',
    home_categories: ['rifles'],
    public_prints: 2,
    public_volume_cents: 10_000,
    ledger: {
      profile_public_pnl_cents: 100,
      rival_public_pnl_cents: 200,
      challenges_won: 1,
      challenges_played: 2,
      rivalry_label: 'Neutral',
    },
    messages: [],
  },
  recent_public_prints: [
    print(),
    print({ id: 2, side: 'buy', related_ids: [] }),
  ],
  ledger_with_profiles: [],
  revision: 1,
  world_time_ms: 1_700_000_000_000,
} as unknown as RivalProfileResponse

const selected = {
  participant_type: 'bot',
  participant_id: 'firm_1',
  initials: 'RC',
  avatar_color: '#806cf5',
  name: 'Rival Capital',
  rank: 3,
  net_worth_cents: 500_000,
  change_7d_cents: 1_000,
  titles: [],
  difficulty: 'standard',
  archetype: 'collector',
} as unknown as LeaderboardItem

describe('public print tag surfaces', () => {
  it('renders side and promo badges in the rival profile modal recent prints', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: rivalProfile,
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useSkuLookup.mockReturnValue(
      new Map([['sticker-34_stack', { name: 'Sticker | Banana', image: 'sticker-34.png' }]]),
    )
    render(
      <MemoryRouter>
        <RivalProfileModal firmId="firm_1" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    const dialog = screen.getByRole('dialog')
    expect(
      within(dialog)
        .getAllByTestId('print-side-badge')
        .map((node) => node.textContent),
    ).toEqual(['SELL', 'BUY'])
    expect(within(dialog).getAllByTestId('print-promo-badge')).toHaveLength(1)
  })

  it('renders side and promo badges in the leaderboard profile preview prints', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: rivalProfile,
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useSkuLookup.mockReturnValue(
      new Map([['sticker-34_stack', { name: 'Sticker | Banana', image: 'sticker-34.png' }]]),
    )
    render(
      <MemoryRouter>
        <ProfilePreviewModal selected={selected} onClose={vi.fn()} divisionName="Gold" />
      </MemoryRouter>,
    )
    const dialog = screen.getByRole('dialog')
    expect(
      within(dialog)
        .getAllByTestId('print-side-badge')
        .map((node) => node.textContent),
    ).toEqual(['SELL', 'BUY'])
    expect(within(dialog).getAllByTestId('print-promo-badge')).toHaveLength(1)
  })
})
