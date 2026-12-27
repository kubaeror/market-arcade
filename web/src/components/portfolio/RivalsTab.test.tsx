import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { makeRival, makeRivalProfile } from '../../test/agentFixtures'

const hoisted = vi.hoisted(() => ({
  useRivals: vi.fn(),
  useRivalProfile: vi.fn(),
  useOfferChallenge: vi.fn(),
  useChallengeAction: vi.fn(),
  useWorldNow: vi.fn(),
  useCatalogNames: vi.fn(),
  useSkuLookup: vi.fn(),
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
    warning: vi.fn(),
    push: vi.fn(),
  },
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useRivals: hoisted.useRivals,
  useRivalProfile: hoisted.useRivalProfile,
  useOfferChallenge: hoisted.useOfferChallenge,
  useChallengeAction: hoisted.useChallengeAction,
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: hoisted.useWorldNow,
}))

vi.mock('../../hooks/useCatalogNames', () => ({
  useCatalogNames: hoisted.useCatalogNames,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: hoisted.useSkuLookup,
}))

vi.mock('../ui/ToastContext', () => ({
  useToast: () => hoisted.toast,
}))

import { RivalCard } from './rivals/RivalCard'
import { RivalProfileModal } from './rivals/RivalProfileModal'
import { RivalsTab } from './RivalsTab'

const mutation = {
  mutate: vi.fn(),
  isPending: false,
}

const rivalsResponse = {
  profile_id: 'p_me',
  path: 'syndicate',
  tier: 2,
  rivals: [
    makeRival(),
    makeRival({
      firm_id: 'firm_retired',
      name: 'Daybreak Archive',
      initials: 'DA',
      status: 'retired',
      public_prints: 0,
      public_volume_cents: 0,
      net_worth_cents: 0,
      realized_pnl_cents: 0,
      unrealized_pnl_cents: 0,
      fees_cents: 0,
      weekly_budget_cents: 0,
      messages: [],
      ledger: {
        ...makeRival().ledger,
        rival_id: 'firm_retired',
        shared_skus: [],
        rivalry_score: 0,
        rivalry_label: 'Neutral',
        first_shared_move: 'none',
        challenges_played: 0,
        challenges_won: 0,
        rival_public_pnl_cents: 0,
        profile_public_pnl_cents: 0,
        profile_volume_cents: 0,
        rival_volume_cents: 0,
      },
    }),
  ],
  challenges: [],
  templates: [],
  inbox: [],
  npc_rivalries: [
    {
      key: 'firm_0001:firm_retired',
      firm_a: 'firm_0001',
      firm_b: 'firm_retired',
      firm_a_name: 'Aurora Capital',
      firm_b_name: 'Daybreak Archive',
      shared_skus: ['crate-4090_stack'],
      shared_sku_names: ['CS20 Case'],
      top_sku: 'crate-4090_stack',
      top_sku_name: 'CS20 Case',
      a_fills: 6,
      b_fills: 4,
      a_volume_cents: 300_000,
      b_volume_cents: 250_000,
      a_liquidity_share_bps: 5454,
      b_liquidity_share_bps: 4546,
      price_war_bps: 120,
      competition_score: 2200,
      intensity_bps: 6200,
      status: 'active',
      first_seen_ms: 1_700_000_000_000,
      last_updated_ms: 1_700_090_000_000,
      history_points: 4,
    },
  ],
  npc_rivalry_stats: {
    total_pairs: 1,
    active_pairs: 1,
    archived_pairs: 0,
    max_intensity_bps: 6200,
    tracked_shared_skus: 1,
  },
  revision: 4,
  world_time_ms: 1_700_100_000_000,
}

beforeEach(() => {
  vi.clearAllMocks()
  hoisted.useRivals.mockReturnValue({
    data: rivalsResponse,
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
  hoisted.useRivalProfile.mockReturnValue({
    data: makeRivalProfile({ firm: makeRival() }),
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
  hoisted.useOfferChallenge.mockReturnValue(mutation)
  hoisted.useChallengeAction.mockReturnValue(mutation)
  hoisted.useWorldNow.mockReturnValue(1_700_100_000_000)
  hoisted.useCatalogNames.mockReturnValue(new Map([['crate-4090_stack', 'CS20 Case']]))
  hoisted.useSkuLookup.mockReturnValue(
    new Map([['crate-4090_stack', { name: 'CS20 Case', image: '' }]]),
  )
})

function renderTab() {
  return render(
    <MemoryRouter>
      <RivalsTab />
    </MemoryRouter>,
  )
}

describe('generated-firm rivals integration', () => {
  it('renders generated status, real stats, counterparty links and archived copy', () => {
    renderTab()
    expect(screen.getByText('1 active rival firm · 1 former')).toBeInTheDocument()
    expect(screen.getAllByText('Aurora Capital').length).toBeGreaterThan(0)
    expect(screen.getByText('$7,654.32')).toBeInTheDocument()
    expect(screen.getByText('$24,500.00')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Aurora Capital' })).toHaveAttribute(
      'href',
      '/directory/firm_0001',
    )
    expect(
      screen.getByRole('link', { name: 'Open agent profile for Aurora Capital' }),
    ).toHaveAttribute('href', '/directory/firm_0001')
    expect(screen.getAllByText('Retired').length).toBeGreaterThan(0)
    expect(
      screen.getAllByText('No public activity recorded before this firm became inactive.').length,
    ).toBeGreaterThan(0)
    expect(screen.getByText('No shared tape activity on record.')).toBeInTheDocument()
    expect(screen.getByText('Archived firm — no recent public moves.')).toBeInTheDocument()
    expect(screen.queryByText('firm_0001')).not.toBeInTheDocument()
    expect(screen.queryByText('firm_retired')).not.toBeInTheDocument()
  })

  it('disables challenges for inactive firms and renders real NPC rivalry stats with links', () => {
    renderTab()
    const retiredHeading = screen.getByRole('heading', { name: 'Daybreak Archive' })
    const retiredCard = retiredHeading.closest('article')
    expect(retiredCard).not.toBeNull()
    const challenge = within(retiredCard as HTMLElement).getByRole('button', { name: 'Challenge' })
    expect(challenge).toBeDisabled()
    expect(screen.getByText(/6 fills · 4 fills/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Daybreak Archive' })).toHaveAttribute(
      'href',
      '/directory/firm_retired',
    )
  })

  it('renders rival card copy for active firms with activity', () => {
    render(
      <MemoryRouter>
        <RivalCard
          rival={makeRival()}
          onViewProfile={vi.fn()}
          onChallenge={vi.fn()}
          hasActiveChallenge={false}
          names={new Map([['crate-4090_stack', 'CS20 Case']])}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('Active')).toBeInTheDocument()
    expect(screen.getByText('Bought 4 cases')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Aurora Capital' })).toHaveAttribute(
      'href',
      '/directory/firm_0001',
    )
  })

  it('renders direction-aware recent-move copy for real first_shared_move enum values', () => {
    const renderCard = (first_shared_move: 'profile' | 'rival' | 'none', extra = {}) => {
      const view = render(
        <MemoryRouter>
          <RivalCard
            rival={makeRival({
              messages: [],
              public_prints: 4,
              ledger: {
                ...makeRival().ledger,
                first_shared_move,
              },
              ...extra,
            })}
            onViewProfile={vi.fn()}
            onChallenge={vi.fn()}
            hasActiveChallenge={false}
            names={new Map([['crate-4090_stack', 'CS20 Case']])}
          />
        </MemoryRouter>,
      )
      expect(screen.queryByText(/First shared tape move/)).not.toBeInTheDocument()
      expect(screen.queryByText('None')).not.toBeInTheDocument()
      expect(screen.queryByText(/^Profile$/)).not.toBeInTheDocument()
      expect(screen.queryByText(/^Rival$/)).not.toBeInTheDocument()
      expect(screen.queryByText('crate-4090_stack')).not.toBeInTheDocument()
      return view
    }

    const profileView = renderCard('profile')
    expect(screen.getByText('You moved first on a shared SKU.')).toBeInTheDocument()
    profileView.unmount()

    const rivalView = renderCard('rival')
    expect(screen.getByText('Rival moved first on a shared SKU.')).toBeInTheDocument()
    rivalView.unmount()

    const noneActiveView = renderCard('none')
    expect(screen.getByText('Recent public activity on the tape.')).toBeInTheDocument()
    noneActiveView.unmount()

    const noneQuietView = renderCard('none', { public_prints: 0 })
    expect(screen.getByText('No public activity yet.')).toBeInTheDocument()
    noneQuietView.unmount()

    const noneRetiredView = renderCard('none', { status: 'retired', public_prints: 0 })
    expect(screen.getByText('Archived firm — no recent public moves.')).toBeInTheDocument()
    noneRetiredView.unmount()
  })

  it('links challenge and inbox rival names to directory profiles', () => {
    hoisted.useRivals.mockReturnValue({
      data: {
        ...rivalsResponse,
        challenges: [
          {
            id: 'ch_1',
            rival_id: 'firm_0001',
            template_id: 'tpl',
            name: 'Profit race',
            description: 'Out-earn your rival.',
            status: 'offered',
            objective_kind: 'realized_profit',
            target_count: 1,
            current_value: 0,
            required_value: 1,
            rival_progress_value: 0,
            sponsor: 'House',
            rewards: [],
            created_at_ms: 1_700_000_000_000,
            accepted_at_ms: null,
            ends_at_ms: null,
            can_accept: true,
            can_claim: false,
            progress_bps: 0,
          },
        ],
        inbox: [
          {
            id: 1,
            rival_id: 'firm_0001',
            subject: 'Challenge accepted',
            body: 'Let us trade.',
            at_ms: 1_700_000_000_000,
            read: false,
          },
        ],
      },
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    renderTab()
    const profileLinks = screen.getAllByRole('link', {
      name: 'Open agent profile for Aurora Capital',
    })
    expect(profileLinks).toHaveLength(3)
    for (const link of profileLinks) {
      expect(link).toHaveAttribute('href', '/directory/firm_0001')
    }
  })

  it('renders rival profile modal with real server-derived public ledger values and links', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: makeRivalProfile({
        firm: makeRival({ status: 'former' }),
        recent_public_prints: [],
      }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    render(
      <MemoryRouter>
        <RivalProfileModal firmId="firm_0001" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('Former')).toBeInTheDocument()
    expect(within(dialog).getByText(/Former firm — public record preserved/)).toBeInTheDocument()
    expect(within(dialog).getAllByText('$24,500.00').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('+$1,450.00').length).toBeGreaterThan(0)
    expect(within(dialog).getByText('$7,654.32')).toBeInTheDocument()
    expect(within(dialog).getByText('+$850.00')).toBeInTheDocument()
    expect(
      within(dialog).getByText('1W / 2 challenges · 2 wanted posts'),
    ).toBeInTheDocument()
    expect(within(dialog).getAllByText('CS20 Case').length).toBeGreaterThan(0)
    expect(
      within(dialog).getByText('No public activity recorded before this firm became inactive.'),
    ).toBeInTheDocument()
    expect(within(dialog).getByRole('link', { name: /Open agent directory profile/ })).toHaveAttribute(
      'href',
      '/directory/firm_0001',
    )
    expect(within(dialog).queryByText(/No public activity recorded before this firm retired/)).not.toBeInTheDocument()
  })

  it('renders zero public ledger values for a legitimate zero-activity firm', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: makeRivalProfile({
        firm: makeRival({
          public_prints: 0,
          public_volume_cents: 0,
          net_worth_cents: 0,
          realized_pnl_cents: 0,
          fees_cents: 0,
          weekly_budget_cents: 0,
        }),
        recent_public_prints: [],
      }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    render(
      <MemoryRouter>
        <RivalProfileModal firmId="firm_0001" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('Public prints')).toBeInTheDocument()
    expect(within(dialog).getAllByText('$0.00').length).toBeGreaterThan(0)
    expect(within(dialog).getByText('0W / 0 challenges · 0 wanted posts')).toBeInTheDocument()
    expect(within(dialog).getByText('No public traded SKUs recorded.')).toBeInTheDocument()
    expect(within(dialog).getByText('No public prints yet.')).toBeInTheDocument()
  })

  it('does not render the directory profile link while loading or errored', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    const { rerender } = render(
      <MemoryRouter>
        <RivalProfileModal firmId="firm_0001" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.queryByRole('link', { name: /Open agent directory profile/ })).not.toBeInTheDocument()
    hoisted.useRivalProfile.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('missing'),
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter>
        <RivalProfileModal firmId="firm_missing" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.queryByRole('link', { name: /Open agent directory profile/ })).not.toBeInTheDocument()
  })
})
