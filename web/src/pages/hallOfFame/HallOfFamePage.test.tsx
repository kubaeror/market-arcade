import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { HallOfFameResponse, HallOwner } from '../../api/types'
import { HallOfFamePage } from './HallOfFamePage'

const profileOwner: HallOwner = {
  kind: 'profile',
  handle: 'Alice',
  profile_id: 'p_1',
  avatar_initials: 'AL',
  avatar_color: '#2e5d8f',
  archetype: null,
}

const botOwner: HallOwner = {
  kind: 'bot',
  handle: 'Collector Fund Bot',
  profile_id: null,
  avatar_initials: null,
  avatar_color: null,
  archetype: 'collector_fund',
}

const fixture: HallOfFameResponse = {
  float_museum: [
    {
      rank: 1,
      instance_id: 'inst_1',
      sku: 'skin-awp',
      name: 'AWP | Man-o-war (Minimal Wear)',
      base_name: 'AWP | Man-o-war',
      image: 'awp.webp',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
      rarity_color: '#eb4b4b',
      rarity_tier: 6,
      collection: 'collection-set-community-6',
      collection_name: 'The Community 6 Collection',
      wear: 'mw',
      wear_name: 'Minimal Wear',
      edition: 'stattrak',
      float_micro: 43,
      min_float_micro: 0,
      max_float_micro: 850_000,
      float_percentile_bps: 1,
      float_tier: 'top_0_01_pct',
      pattern_label: 'Blue Gem',
      pattern_tier: 'blue_gem',
      sticker_count: 1,
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-49_stack',
          name: 'Sticker | 3DMAX (Holo) | Katowice 2014',
          image: 'sticker.webp',
          value_cents: 12_345,
        },
      ],
      display_value_cents: 12_345,
      badges: ['top_0_01_pct'],
      owner: profileOwner,
    },
    {
      rank: 2,
      instance_id: 'inst_2',
      sku: 'skin-ak',
      name: 'AK-47 | Asiimov (Factory New)',
      base_name: 'AK-47 | Asiimov',
      image: 'ak.webp',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
      rarity_color: '#eb4b4b',
      rarity_tier: 6,
      collection: null,
      collection_name: null,
      wear: 'fn',
      wear_name: 'Factory New',
      edition: 'normal',
      float_micro: 60_009,
      min_float_micro: 60_000,
      max_float_micro: 200_000,
      float_percentile_bps: 1,
      float_tier: 'top_0_01_pct',
      pattern_label: null,
      pattern_tier: null,
      sticker_count: 0,
      stickers: [],
      display_value_cents: 9_900,
      badges: ['top_0_01_pct'],
      owner: botOwner,
    },
  ],
  top_crafts: [
    {
      rank: 1,
      instance_id: 'inst_3',
      sku: 'skin-craft',
      name: 'M4A1-S | Printstream (Factory New)',
      base_name: 'M4A1-S | Printstream',
      image: 'm4.webp',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_ancient_weapon',
      rarity_name: 'Covert',
      rarity_color: '#eb4b4b',
      wear: 'fn',
      wear_name: 'Factory New',
      edition: 'normal',
      floatless: false,
      float_micro: 12_345,
      pattern_label: 'Phase 2',
      pattern_tier: 'phase_2',
      sticker_count: 5,
      sticker_slots_total: 5,
      full_set_bonus: true,
      four_sticker_combo: true,
      sticker_total_value_cents: 45_000,
      sticker_uplift_cents: 36_000,
      sticker_premium_bps: 1_500,
      stickers: [
        {
          slot: 0,
          sticker_sku: 'sticker-15_stack',
          name: 'Sticker | Aces High (Holo)',
          image: 'ace.webp',
          value_cents: 10_000,
        },
        {
          slot: 1,
          sticker_sku: 'sticker-15_stack',
          name: 'Sticker | Aces High (Holo)',
          image: 'ace.webp',
          value_cents: 10_000,
        },
      ],
      display_value_cents: 240_000,
      owner: profileOwner,
    },
  ],
  top_collectors: [
    {
      rank: 1,
      profile_id: 'p_2',
      name: 'Bob',
      avatar: { initials: 'BO', color: '#5b3f8f' },
      difficulty: 'standard',
      collector_score: 14,
      owned_instances: 2,
      distinct_skus: 2,
      stack_units: 3,
      started_collections: 2,
      completed_collections: 1,
      titles: [{ id: 'title_whale', name: 'Whale', kind: 'achievement' }],
      division_id: 'silver',
      division_name: 'Silver',
    },
    {
      rank: 2,
      profile_id: 'p_1',
      name: 'Alice',
      avatar: { initials: 'AL', color: '#2e5d8f' },
      difficulty: 'casual',
      collector_score: 5,
      owned_instances: 2,
      distinct_skus: 3,
      stack_units: 5,
      started_collections: 1,
      completed_collections: 0,
      titles: [],
      division_id: null,
      division_name: null,
    },
  ],
  stats: {
    public_instances: 12,
    public_stacks: 4,
    public_owners: 5,
    public_profiles: 3,
    public_collectors: 2,
    sticker_instances: 3,
    best_float_percentile_bps: 1,
    best_float_micro: 43,
    top_value_cents: 240_000,
  },
  viewer: {
    profile_id: 'p_1',
    name: 'Alice',
    avatar: { initials: 'AL', color: '#2e5d8f' },
    collector_score: 5,
    owned_instances: 2,
    distinct_skus: 3,
    stack_units: 5,
    completed_collections: 0,
    rank: 2,
    listed: true,
  },
  revision: 42,
  world_time_ms: 1_800_000_000_000,
}

const emptyFixture: HallOfFameResponse = {
  ...fixture,
  float_museum: [],
  top_crafts: [],
  top_collectors: [],
  stats: {
    public_instances: 0,
    public_stacks: 0,
    public_owners: 0,
    public_profiles: 0,
    public_collectors: 0,
    sticker_instances: 0,
    best_float_percentile_bps: null,
    best_float_micro: null,
    top_value_cents: null,
  },
  viewer: null,
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })
  render(
    <QueryClientProvider client={client}>
      <MemoryRouter initialEntries={['/hall-of-fame']}>
        <HallOfFamePage />
      </MemoryRouter>
    </QueryClientProvider>,
  )
  return client
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('HallOfFamePage', () => {
  it('renders the Float Museum, Top Crafts and Top Collectors with public links only', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        if (String(input).startsWith('/api/hall-of-fame')) {
          return jsonResponse(fixture)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
    const user = userEvent.setup()
    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'The rarest floats, crafts and collectors' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('hall-stats')).toBeInTheDocument()
    expect(screen.getByTestId('hall-viewer')).toHaveTextContent('Your public standing')
    expect(screen.getByTestId('hall-viewer')).toHaveTextContent('#2 collector')
    expect(screen.getByTestId('hall-viewer')).toHaveTextContent('Score 5')

    const floatCards = screen.getAllByTestId('hall-float-card')
    expect(floatCards).toHaveLength(2)
    const firstFloat = within(floatCards[0])
    const floatMediaLink = firstFloat.getByRole('link', {
      name: 'View AWP | Man-o-war (Minimal Wear) on the Market',
    })
    expect(floatMediaLink.className).toContain('focus-visible:outline-offset-[-2px]')
    expect(floatMediaLink.className).toContain('rounded-card')
    floatMediaLink.focus()
    expect(floatMediaLink).toHaveFocus()
    expect(firstFloat.getByText('AWP | Man-o-war (Minimal Wear)')).toBeInTheDocument()
    expect(firstFloat.getByText('#1')).toBeInTheDocument()
    expect(firstFloat.getByTestId('hall-float-badges')).toHaveTextContent('Top 0.01% of range')
    expect(firstFloat.getByText('Variant position (of range)')).toBeInTheDocument()
    expect(firstFloat.getAllByText('Top 0.01% of range').length).toBeGreaterThanOrEqual(2)
    expect(firstFloat.getByText('0.000043')).toBeInTheDocument()
    expect(firstFloat.getByText('0.000000 – 0.850000')).toBeInTheDocument()
    expect(firstFloat.getByTestId('hall-instance-ref')).toHaveTextContent('Ref inst_1')
    expect(firstFloat.getByText('Blue Gem')).toBeInTheDocument()
    expect(firstFloat.getByText('Sticker | 3DMAX (Holo) | Katowice 2014')).toBeInTheDocument()
    expect(firstFloat.getByRole('link', { name: 'Alice' })).toHaveAttribute(
      'href',
      '/office/public/p_1',
    )
    expect(firstFloat.getByRole('link', { name: /Inspect on Market/ })).toHaveAttribute(
      'href',
      '/market/skin-awp',
    )
    const secondFloat = within(floatCards[1])
    expect(secondFloat.getByText('Collector Fund Bot')).toBeInTheDocument()
    expect(secondFloat.queryByRole('link', { name: 'Collector Fund Bot' })).toBeNull()
    expect(secondFloat.getByText('Bot · Collector fund')).toBeInTheDocument()
    expect(secondFloat.getByText('0.060009')).toBeInTheDocument()
    expect(screen.getAllByText('0.000043').length).toBeGreaterThanOrEqual(2)
    expect(screen.getByTestId('hall-stats')).toHaveTextContent('0.000043')
    expect(screen.getByTestId('hall-stats')).toHaveTextContent('Variant position: Top 0.01% of range')

    await user.click(screen.getByRole('tab', { name: /Top Crafts/ }))
    const craftCards = screen.getAllByTestId('hall-craft-card')
    expect(craftCards).toHaveLength(1)
    const craft = within(craftCards[0])
    const craftMediaLink = craft.getByRole('link', {
      name: 'View M4A1-S | Printstream (Factory New) on the Market',
    })
    expect(craftMediaLink.className).toContain('focus-visible:outline-offset-[-2px]')
    expect(craftMediaLink.className).toContain('rounded-card')
    expect(craft.getByText('M4A1-S | Printstream (Factory New)')).toBeInTheDocument()
    expect(craft.getByTestId('hall-craft-instance-ref')).toHaveTextContent('Ref inst_3')
    expect(craft.getByTestId('hall-craft-instance-ref')).toHaveAttribute('tabIndex', '0')
    expect(craft.getByTestId('hall-craft-instance-ref')).toHaveAttribute(
      'aria-label',
      'M4A1-S | Printstream (Factory New) instance reference inst_3',
    )
    expect(craft.getByText('4-sticker combo')).toBeInTheDocument()
    expect(craft.getByText('Full-set bonus')).toBeInTheDocument()
    expect(craft.getByText('5 / 5')).toBeInTheDocument()
    expect(craft.getByText('$360.00')).toBeInTheDocument()
    expect(craft.getAllByText('Sticker | Aces High (Holo)').length).toBeGreaterThan(0)
    expect(craft.getByRole('link', { name: 'Alice' })).toHaveAttribute('href', '/office/public/p_1')

    await user.click(screen.getByRole('tab', { name: /Top Collectors/ }))
    const collectorCards = screen.getAllByTestId('hall-collector-card')
    expect(collectorCards).toHaveLength(2)
    const collector = within(collectorCards[0])
    expect(collector.getByText('Bob')).toBeInTheDocument()
    expect(collector.getByText('Whale')).toBeInTheDocument()
    expect(collector.getByText('Silver')).toBeInTheDocument()
    expect(collector.getByRole('link', { name: 'Bob' })).toHaveAttribute(
      'href',
      '/office/public/p_2',
    )
    expect(collector.getByRole('link', { name: /Public profile/ })).toHaveAttribute(
      'href',
      '/office/public/p_2',
    )
  })

  it('never renders private balance, net-worth or cost-basis fields from the payload', async () => {
    const withPrivateFields = {
      ...fixture,
      top_collectors: [
        {
          ...fixture.top_collectors[0],
          net_worth_cents: 777_777,
          balances: { market_cents: 888_888, vault_cents: 999_999 },
          cost_basis_cents: 555_555,
        },
      ],
    } as unknown as HallOfFameResponse
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(withPrivateFields)),
    )
    const user = userEvent.setup()
    renderPage()

    await screen.findByTestId('hall-float-grid')
    await user.click(screen.getByRole('tab', { name: /Top Collectors/ }))
    expect(await screen.findAllByTestId('hall-collector-card')).toHaveLength(1)
    const text = document.body.textContent ?? ''
    for (const privateValue of ['777777', '777,777', '7,777.77', '888888', '888,888', '8,888.88', '555555', '5,555.55']) {
      expect(text).not.toContain(privateValue)
    }
  })

  it('shows distinct short instance refs for duplicate-float instances', async () => {
    const duplicateFixture: HallOfFameResponse = {
      ...fixture,
      float_museum: [
        {
          ...fixture.float_museum[0],
          instance_id: 'inst_000000000042',
        },
        {
          ...fixture.float_museum[1],
          instance_id: 'inst_000000000043',
          float_micro: 43,
        },
      ],
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(duplicateFixture)),
    )
    renderPage()

    const cards = await screen.findAllByTestId('hall-float-card')
    expect(cards).toHaveLength(2)
    const first = within(cards[0])
    const second = within(cards[1])
    expect(first.getByText('0.000043')).toBeInTheDocument()
    expect(second.getByText('0.000043')).toBeInTheDocument()
    expect(cards[0]).toHaveAttribute('data-instance-id', 'inst_000000000042')
    expect(cards[1]).toHaveAttribute('data-instance-id', 'inst_000000000043')
    expect(first.getByTestId('hall-instance-ref')).toHaveTextContent('Ref …00000042')
    expect(second.getByTestId('hall-instance-ref')).toHaveTextContent('Ref …00000043')
    expect(first.getByTestId('hall-instance-ref')).toHaveAttribute('title', 'inst_000000000042')
    expect(second.getByTestId('hall-instance-ref')).toHaveAttribute('title', 'inst_000000000043')
    expect(first.getByTestId('hall-instance-ref')).toHaveAttribute('tabIndex', '0')
    expect(first.getByTestId('hall-instance-ref')).toHaveAttribute(
      'aria-label',
      'AWP | Man-o-war (Minimal Wear) instance reference …00000042',
    )
    expect(second.getByTestId('hall-instance-ref')).toHaveAccessibleName(
      'AK-47 | Asiimov (Factory New) instance reference …00000043',
    )
  })

  it('suppresses float, badges and percentiles for floatless/absent-bound rows', async () => {
    const floatlessFixture: HallOfFameResponse = {
      ...fixture,
      float_museum: [
        {
          ...fixture.float_museum[0],
          floatless: true,
          float_micro: null,
          min_float_micro: null,
          max_float_micro: null,
          float_percentile_bps: null,
          float_tier: null,
          badges: [],
        },
      ] as unknown as HallOfFameResponse['float_museum'],
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(floatlessFixture)),
    )
    renderPage()

    const card = within((await screen.findAllByTestId('hall-float-card'))[0])
    expect(card.queryByTestId('hall-float-badges')).toBeNull()
    expect(card.queryByText(/Top .* of range/)).toBeNull()
    expect(card.queryByText('0.000000')).toBeNull()
    expect(card.getAllByText('—').length).toBeGreaterThanOrEqual(3)
  })

  it('suppresses craft float and pattern metadata for floatless craft entries', async () => {
    const floatlessCraft: HallOfFameResponse = {
      ...fixture,
      top_crafts: [
        {
          ...fixture.top_crafts[0],
          floatless: true,
          float_micro: null,
          pattern_label: null,
          pattern_tier: null,
        },
      ],
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(floatlessCraft)),
    )
    const user = userEvent.setup()
    renderPage()
    await screen.findByTestId('hall-float-grid')
    await user.click(screen.getByRole('tab', { name: /Top Crafts/ }))
    const card = within((await screen.findAllByTestId('hall-craft-card'))[0])
    expect(card.queryByText('0.000000')).toBeNull()
    expect(card.getByText('—')).toBeInTheDocument()
    expect(card.queryByText('Phase 2')).toBeNull()
  })

  it('shows a loading skeleton, then the loaded boards', async () => {
    let resolveFetch: ((response: Response) => void) | undefined
    vi.stubGlobal(
      'fetch',
      vi.fn(
        () =>
          new Promise<Response>((resolve) => {
            resolveFetch = resolve
          }),
      ),
    )
    renderPage()

    expect(screen.getByTestId('hall-of-fame-skeleton')).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'The rarest floats, crafts and collectors' })).toBeInTheDocument()
    await act(async () => {
      resolveFetch?.(jsonResponse(fixture))
    })
    expect(await screen.findByTestId('hall-float-grid')).toBeInTheDocument()
    expect(screen.queryByTestId('hall-of-fame-skeleton')).toBeNull()
  })

  it('shows an error state and retries into the loaded boards', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(
        jsonResponse({ error: { code: 'internal_error', message: 'museum unavailable' } }, 500),
      )
      .mockResolvedValueOnce(jsonResponse(fixture))
    vi.stubGlobal('fetch', fetchMock)
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByText('Could not load the Hall of Fame')).toBeInTheDocument()
    expect(screen.getByText('museum unavailable')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Try again/i }))
    expect(await screen.findByTestId('hall-float-grid')).toBeInTheDocument()
    expect(fetchMock).toHaveBeenCalledTimes(2)
  })

  it('renders per-board empty states when no public holdings exist', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(emptyFixture)),
    )
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByText('No public floats on display yet')).toBeInTheDocument()
    expect(screen.getByText('0 public owners')).toBeInTheDocument()
    expect(screen.queryByTestId('hall-viewer')).toBeNull()

    await user.click(screen.getByRole('tab', { name: /Top Crafts/ }))
    expect(await screen.findByText('No public sticker crafts yet')).toBeInTheDocument()
    await user.click(screen.getByRole('tab', { name: /Top Collectors/ }))
    expect(await screen.findByText('No public collectors ranked yet')).toBeInTheDocument()
  })
})
