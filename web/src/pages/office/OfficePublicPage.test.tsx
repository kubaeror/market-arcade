import { render, screen, within } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { OfficePublicView, PublicProfileResponse } from '../../api/types'

const hoisted = vi.hoisted(() => ({
  useOfficePublic: vi.fn(),
  useOffice: vi.fn(),
  useVisitOffice: vi.fn(),
  usePublicProfile: vi.fn(),
  useWorldStatus: vi.fn(),
  useSkuLookup: vi.fn(),
}))

vi.mock('../../hooks/officeQueries', () => ({
  useOfficePublic: hoisted.useOfficePublic,
  useOffice: hoisted.useOffice,
  useVisitOffice: hoisted.useVisitOffice,
}))

vi.mock('../../hooks/queries', () => ({
  usePublicProfile: hoisted.usePublicProfile,
  useWorldStatus: hoisted.useWorldStatus,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: hoisted.useSkuLookup,
}))

import { OfficePublicPage } from './OfficePublicPage'

const view = {
  profile_id: 'p_1',
  name: 'Alice',
  avatar: { initials: 'AL', color: '#806cf5' },
  theme: 'office',
  theme_name: 'Office',
  furniture: {},
  wall: [],
  floor: [],
  trophies: [],
  display_items: [],
  guestbook: [],
  visits: 3,
} as unknown as OfficePublicView

const profile = {
  revision: 1,
  world_time_ms: 1_700_000_000_000,
  profile_id: 'p_1',
  name: 'Alice',
  avatar: { initials: 'AL', color: '#806cf5' },
  difficulty: 'standard',
  created_at_ms: 1,
  titles: [],
  achievements_count: 0,
  net_worth_cents: 100_000,
  realized_profit_cents: 0,
  login_streak_days: 0,
  best_login_streak_days: 0,
  division_id: null,
  division_name: null,
  office_theme: 'office',
  office_visits: 3,
  showcase: [],
  recent_prints: [
    {
      tape_id: 1,
      world_time_ms: 1_700_000_000_000,
      sku: 'sticker-34_stack',
      item_name: 'Sticker | Banana',
      qty: 2,
      unit_price_cents: 1_200,
      gross_cents: 2_400,
      venue: 'vault_retail',
      side: 'buy',
      role: 'buyer',
      related_ids: ['promo_9'],
    },
    {
      tape_id: 2,
      world_time_ms: 1_699_999_000_000,
      sku: 'sticker-35_stack',
      item_name: 'Sticker | Apple',
      qty: 1,
      unit_price_cents: 900,
      gross_cents: 900,
      venue: 'market',
      side: 'sell',
      role: 'seller',
      related_ids: [],
    },
  ],
} as unknown as PublicProfileResponse

describe('OfficePublicPage public print tags', () => {
  beforeEach(() => {
    hoisted.useOfficePublic.mockReturnValue({
      data: view,
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useOffice.mockReturnValue({ data: { office: { catalog: { slots: { display: 12, wall: 4, desk_floor: 4 }, themes: [], furniture: [], decor: [] } } } })
    hoisted.useVisitOffice.mockReturnValue({ isPending: false, mutate: vi.fn() })
    hoisted.usePublicProfile.mockReturnValue({ data: profile })
    hoisted.useWorldStatus.mockReturnValue({ data: { active_profile_id: 'other' } })
    hoisted.useSkuLookup.mockReturnValue(new Map())
  })

  it('shows side and promo badges on recent public office prints', () => {
    render(
      <MemoryRouter initialEntries={['/office/public/p_1']}>
        <Routes>
          <Route path="/office/public/:profileId" element={<OfficePublicPage />} />
        </Routes>
      </MemoryRouter>,
    )
    const showcase = screen.getByTestId('public-profile-showcase')
    expect(within(showcase).getAllByTestId('print-side-badge').map((node) => node.textContent)).toEqual([
      'BUY',
      'SELL',
    ])
    expect(within(showcase).getAllByTestId('print-promo-badge')).toHaveLength(1)
  })
})
