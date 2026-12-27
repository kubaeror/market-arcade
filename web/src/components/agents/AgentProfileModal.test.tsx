import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { formatDateTime, formatWorldTime } from '../../lib/format'
import { makeAgent, makeRival, makeRivalProfile } from '../../test/agentFixtures'

const hoisted = vi.hoisted(() => ({
  useAgentProfile: vi.fn(),
  useRivalProfile: vi.fn(),
  useCatalogNames: vi.fn(),
}))

vi.mock('../../hooks/directoryQueries', () => ({
  useAgentProfile: hoisted.useAgentProfile,
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useRivalProfile: hoisted.useRivalProfile,
}))

vi.mock('../../hooks/useCatalogNames', () => ({
  useCatalogNames: hoisted.useCatalogNames,
}))

import { AgentProfileModal } from './AgentProfileModal'

function renderModal(agentId: string | null = 'firm_0001') {
  return render(
    <MemoryRouter>
      <AgentProfileModal agentId={agentId} onClose={vi.fn()} />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  hoisted.useAgentProfile.mockReturnValue({
    data: { ...makeAgent(), revision: 4, world_time_ms: 1_700_100_000_000 },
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
  hoisted.useCatalogNames.mockReturnValue(
    new Map([
      ['crate-4090_stack', 'CS20 Case'],
      ['sticker-34_stack', 'Sticker | Banana'],
    ]),
  )
})

describe('AgentProfileModal', () => {
  it('renders generated identity, traits, tenure, public stats and recent prints', () => {
    renderModal()
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('Aurora Capital')).toBeInTheDocument()
    expect(within(dialog).getByRole('img', { name: 'Aurora Capital avatar' })).toHaveTextContent('AC')
    expect(within(dialog).getByText('Flipper')).toBeInTheDocument()
    expect(within(dialog).getByText('Active')).toBeInTheDocument()
    expect(within(dialog).getByText(/Fast flips, clean exits/)).toBeInTheDocument()
    expect(within(dialog).getByText(/generated firm competing/)).toBeInTheDocument()
    expect(within(dialog).getByText('Patient')).toBeInTheDocument()
    expect(within(dialog).getByText('Spread aware')).toBeInTheDocument()
    expect(within(dialog).getByText('Rifles')).toBeInTheDocument()
    expect(within(dialog).getByText('Cases')).toBeInTheDocument()
    expect(within(dialog).getByText(/Balanced/)).toBeInTheDocument()
    expect(within(dialog).getByText('Tier 2')).toBeInTheDocument()
    expect(within(dialog).getByText('12')).toBeInTheDocument()
    expect(within(dialog).getByText('$12,345.67')).toBeInTheDocument()
    expect(within(dialog).getAllByText('CS20 Case').length).toBeGreaterThan(0)
    expect(within(dialog).getByText('VAULT730 Store')).toBeInTheDocument()
    expect(within(dialog).getByText('Buyer')).toBeInTheDocument()
    const lastPrintStat = within(dialog).getByText('Last public print').parentElement
    expect(lastPrintStat).not.toBeNull()
    expect(
      within(lastPrintStat as HTMLElement).getByText(formatWorldTime(1_700_086_400_000)),
    ).toBeInTheDocument()
    expect(within(dialog).queryByText(formatDateTime(1_700_086_400_000))).not.toBeInTheDocument()
    expect(within(dialog).getByText('$24,500.00')).toBeInTheDocument()
    expect(within(dialog).getByText('+$1,450.00')).toBeInTheDocument()
    expect(within(dialog).getAllByText('2').length).toBeGreaterThan(0)
    expect(
      within(dialog).getByText('+$850.00 public P/L · $7,654.32 public volume'),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText('2 challenges played · 1 won by firm · 2 wanted posts'),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('Public traded SKUs')).toBeInTheDocument()
    expect(within(dialog).getAllByText('Sticker | Banana').length).toBeGreaterThan(0)
    expect(within(dialog).queryByText('firm_0001')).not.toBeInTheDocument()
  })

  it('renders T32 personality, career, reputation, aliases and NPC rivalry metadata', () => {
    hoisted.useAgentProfile.mockReturnValue({
      data: {
        ...makeAgent({
          strategy_style: 'liquidity',
          risk_tolerance_bps: 4_200,
          horizon_ticks: 288,
          career_tier: 3,
          promotions: 2,
          demotions: 1,
          reputation: 240,
          trust_bps: 7_200,
          parent_firm_id: 'firm_parent',
          lineage_root_id: 'firm_parent',
          aliases: ['Old Aurora Name', 'old-aurora'],
          rebrand_history: [
            {
              at_ms: 1_700_010_000_000,
              old_name: 'Old Aurora Name',
              old_slug: 'old-aurora',
              new_name: 'Aurora Capital',
              new_slug: 'aurora-capital',
            },
          ],
          faction_id: 'faction_obsidian',
          faction_name: 'Obsidian Cartel',
          npc_rivalries: [
            {
              key: 'firm_0001|firm_0002',
              firm_a: 'firm_0001',
              firm_b: 'firm_0002',
              firm_a_name: 'Aurora Capital',
              firm_b_name: 'Boreal Capital',
              shared_skus: ['crate-4090_stack'],
              shared_sku_names: ['CS20 Case'],
              top_sku: 'crate-4090_stack',
              top_sku_name: 'CS20 Case',
              a_fills: 2,
              b_fills: 1,
              a_volume_cents: 10_000,
              b_volume_cents: 5_000,
              a_liquidity_share_bps: 6_667,
              b_liquidity_share_bps: 3_333,
              price_war_bps: 400,
              competition_score: 300,
              intensity_bps: 2_500,
              status: 'active',
              first_seen_ms: 1_700_000_000_000,
              last_updated_ms: 1_700_086_400_000,
              history_points: 2,
            },
          ],
          npc_challenges: [
            {
              id: 'npc_chal_1',
              key: 'firm_0001|firm_0002',
              firm_a: 'firm_0001',
              firm_b: 'firm_0002',
              firm_a_name: 'Aurora Capital',
              firm_b_name: 'Boreal Capital',
              challenger: 'firm_0001',
              challenged: 'firm_0002',
              challenger_name: 'Aurora Capital',
              challenged_name: 'Boreal Capital',
              kind: 'liquidity_share',
              status: 'active',
              target_bps: 3_334,
              challenger_value_bps: 6_667,
              challenged_value_bps: 3_333,
              created_at_ms: 1_700_080_000_000,
              resolved_at_ms: null,
              updated_at_ms: 1_700_086_400_000,
              resolution: '',
            },
          ],
        }),
        revision: 4,
        world_time_ms: 1_700_100_000_000,
      },
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    renderModal()
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('Liquidity')).toBeInTheDocument()
    expect(within(dialog).getByText('42%')).toBeInTheDocument()
    expect(within(dialog).getByText('288 ticks')).toBeInTheDocument()
    expect(within(dialog).getByText('Tier 3 · 2 up / 1 down')).toBeInTheDocument()
    expect(within(dialog).getByText('240')).toBeInTheDocument()
    expect(within(dialog).getByText('72.0%')).toBeInTheDocument()
    expect(within(dialog).getByText('Spin-off of firm_parent')).toBeInTheDocument()
    expect(within(dialog).getByText('Formerly Old Aurora Name')).toBeInTheDocument()
    expect(within(dialog).getByText('Faction Obsidian Cartel')).toBeInTheDocument()
    expect(within(dialog).getAllByText('Aurora Capital vs Boreal Capital').length).toBeGreaterThan(0)
    expect(within(dialog).getByText(/NPC challenges/)).toBeInTheDocument()
  })

  it('renders real zero values for a legitimate zero-activity firm without fake rivalry data', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: makeRivalProfile({
        firm: makeRival({
          public_prints: 0,
          public_volume_cents: 0,
          net_worth_cents: 0,
          realized_pnl_cents: 0,
          fees_cents: 0,
          messages: [],
        }),
        recent_public_prints: [],
      }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    renderModal()
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('$0.00 public P/L · $0.00 public volume')).toBeInTheDocument()
    expect(
      within(dialog).getByText('No recorded challenges yet · 0 wanted posts'),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('No public traded SKUs recorded.')).toBeInTheDocument()
    expect(within(dialog).queryByText(/Neutral · 0/)).not.toBeInTheDocument()
  })

  it('shows archived state copy for a retired firm with no public activity', () => {
    hoisted.useRivalProfile.mockReturnValue({
      data: makeRivalProfile({
        firm: makeRival({
          public_prints: 0,
          public_volume_cents: 0,
          net_worth_cents: 0,
          realized_pnl_cents: 0,
          fees_cents: 0,
          messages: [],
        }),
        recent_public_prints: [],
      }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useAgentProfile.mockReturnValue({
      data: {
        ...makeAgent({
          status: 'retired',
          is_former: true,
          became_former_at_ms: 1_700_090_000_000,
          public_stats: {
            prints: 0,
            volume_cents: 0,
            buy_cents: 0,
            sell_cents: 0,
            last_print_ms: null,
            skus: [],
          },
          recent_prints: [],
        }),
        revision: 4,
        world_time_ms: 1_700_100_000_000,
      },
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    renderModal()
    const dialog = screen.getByRole('dialog')
    expect(within(dialog).getByText('Retired')).toBeInTheDocument()
    expect(within(dialog).getAllByText('No public activity recorded before this firm became inactive.').length).toBeGreaterThan(0)
    expect(within(dialog).queryByText('No public activity yet.')).not.toBeInTheDocument()
    expect(within(dialog).getByText('No recorded challenges · 0 wanted posts')).toBeInTheDocument()
    expect(within(dialog).queryByText(/No recorded challenges yet/)).not.toBeInTheDocument()
  })

  it('shows explicit active no-activity copy and handles loading/error', () => {
    hoisted.useAgentProfile.mockReturnValue({
      data: {
        ...makeAgent({
          public_stats: {
            prints: 0,
            volume_cents: 0,
            buy_cents: 0,
            sell_cents: 0,
            last_print_ms: null,
            skus: [],
          },
          recent_prints: [],
        }),
        revision: 4,
        world_time_ms: 1_700_100_000_000,
      },
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    const { rerender } = renderModal()
    expect(screen.getAllByText('No public activity yet.').length).toBeGreaterThan(0)

    hoisted.useAgentProfile.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter>
        <AgentProfileModal agentId="firm_0001" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.getByRole('status')).toHaveTextContent('Loading agent profile…')

    hoisted.useAgentProfile.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('Unknown agent'),
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter>
        <AgentProfileModal agentId="firm_missing" onClose={vi.fn()} />
      </MemoryRouter>,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('Agent profile unavailable')
  })
})
