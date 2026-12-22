import { MemoryRouter } from 'react-router-dom'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  MeResponse,
  NewsDetailResponse,
  OfflineReport,
  OfficeCatalogView,
  OfficeLayout,
  PredictionsResponse,
  TapeResponse,
  TradeJournalListResponse,
  VaultIntakeResponse,
  WorldStatusResponse,
} from '../api/types'
import type { ConsensusListResponse, MarketItemsResponse } from '../api/types'
import { BasketProvider } from '../context/BasketContext'
import { OfflineReportModal } from '../components/layout/OfflineReportModal'
import { NewsArticleModal } from '../components/news/NewsArticleModal'
import { OfficeScene } from '../components/office/OfficeScene'
import { JournalPage } from './journal/JournalPage'
import { PredictionsPage } from './predictions/PredictionsPage'
import { ScreenerPage } from './screener/ScreenerPage'

const NOW = 1_800_000_000_000

const meFixture: MeResponse = {
  id: 'p_1',
  name: 'Alice',
  avatar: { initials: 'A', color: '#2e5d8f' },
  difficulty: 'standard',
  created_at_ms: NOW - 10_000,
  last_played_at_ms: NOW,
  retired: false,
  balances: { market_cents: 35_000, vault_cents: 35_000 },
  escrow: { market_cents: 0, vault_cents: 0 },
  net_worth_cents: 70_000,
  external_inflow_cents: 70_000,
  inventory_fvm_cents: 0,
  inventory_cost_basis_cents: 0,
  unrealized_pnl_cents: 0,
  realized_profit_cents: 0,
  debt_cents: 0,
  settings: {},
  flags: [],
  titles: [],
  achievements: [],
  lockers: [],
  auto_file_rules: [],
  lock_rules: {
    purchase_lock_ms: 1_800_000,
    reward_lock_ms: 21_600_000,
    offer_expiry_ms: 43_200_000,
    trade_lock_multiplier_default_bps: 10_000,
  },
  contacts: {},
  recent_notifications: [],
  recent_journal: [],
}

const statusFixture = {
  world_time_ms: NOW,
  revision: 10,
  server_time_ms: NOW,
  active_session: {
    session_id: 's_1',
    profile_id: 'p_1',
    profile_name: 'Alice',
    speed: 1,
    started_at_ms: NOW,
    last_heartbeat_ms: NOW,
    catching_up: false,
  },
  active_profile_id: 'p_1',
  active_profile_name: 'Alice',
  speed: 1,
  session_ended_at_ms: null,
  catching_up: false,
  ticks_processed: 1,
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  last_catchup: null,
  week_index: 1,
  day_index: 1,
  active_event_kinds: [],
  active_events: [],
  macro_state: {
    external_demand_multiplier_bps: 10_000,
    supply_multiplier_bps: 10_000,
    trade_lock_multiplier_bps: 10_000,
    market_fee_cut_bps: 0,
    exchange_fee_cut_bps: 0,
    intake_quota_multiplier_bps: 10_000,
    bot_quote_multiplier_bps: 10_000,
    sentiment_shift_bps: 0,
    liquidity_condition: 'normal',
    season: 'standard',
    active_macro_ids: [],
  },
  macro_modifiers: {},
  catchup_progress: null,
  regime: 'calm',
  regime_probabilities_bps: {},
  index_summary: {
    index_value_micros: 1_000_000_000,
    change_24h_bps: 0,
    change_7d_bps: 0,
    breadth_bps: 5000,
    volume_gross_cents: 0,
    regime: 'calm',
  },
} as unknown as WorldStatusResponse

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderWithQuery(ui: React.ReactNode, initialEntry = '/') {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <QueryClientProvider client={client}>
        <BasketProvider profileId="p_1">{ui}</BasketProvider>
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

function stubApi(handler: (url: string, init?: RequestInit) => Response | undefined) {
  const fn = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = String(input)
    return handler(url, init) ?? jsonResponse({ error: { code: 'not_found', message: `unmocked ${url}` } }, 404)
  })
  vi.stubGlobal('fetch', fn)
  return fn
}

beforeEach(() => {
  window.localStorage.clear()
  window.sessionStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
  window.localStorage.clear()
  window.sessionStorage.clear()
})

describe('PredictionsPage smoke', () => {
  it('renders markets, rules explainer and trade links', async () => {
    const predictions: PredictionsResponse = {
      revision: 5,
      world_time_ms: NOW,
      total: 1,
      config: {
        fee_bps: 100,
        price_min_cents: 1,
        price_max_cents: 99,
        void_payout_cents: 50,
        max_market_payout_cents: 5_000_000,
        max_profile_position_cents: 500_000,
        profile_self_market_cap_bps: 5000,
      },
      prediction_tape: [],
      items: [
        {
          market: {
            id: 'pred_1',
            serial: 1,
            template_id: 'tpl',
            resolve_kind: 'category_intake_state',
            question: 'Will the heavy category hit FULL intake?',
            description: 'Resolves YES if the heavy category reaches FULL intake.',
            rules: 'Observed on every tick before close.',
            category: 'vault_intake',
            created_at_ms: NOW - 1000,
            close_at_ms: NOW + 3_600_000,
            resolve_at_ms: NOW + 7_200_000,
            status: 'open',
            fee_bps: 100,
            yes_reserve_micro: 50_000_000_000,
            no_reserve_micro: 50_000_000_000,
            pool_cash_cents: 100_000,
            house_bankroll_cents: 4_000_000,
            price_yes_cents: 62,
            last_price_cents: 50,
            total_volume_cents: 5_000,
            total_fees_cents: 50,
            trade_count: 3,
            params: {},
            observed_yes: false,
            saw_full: false,
            resolved_outcome: null,
            resolved_at_ms: null,
            resolution_detail: '',
            total_payout_cents: 0,
            price_history: [],
          },
          market_id: 'pred_1',
          question: 'Will the heavy category hit FULL intake?',
          status: 'open',
          category: 'vault_intake',
          price_yes_cents: 62,
          price_no_cents: 38,
          close_at_ms: NOW + 3_600_000,
          resolve_at_ms: NOW + 7_200_000,
          total_volume_cents: 5_000,
          my_position: null,
          my_position_value_cents: 0,
        },
      ],
    }
    stubApi((url) => {
      if (url.startsWith('/api/predictions/positions')) {
        return jsonResponse({ revision: 5, world_time_ms: NOW, items: [], total: 0, total_value_cents: 0 })
      }
      if (url.startsWith('/api/predictions')) return jsonResponse(predictions)
      if (url.startsWith('/api/me')) return jsonResponse(meFixture)
      if (url.startsWith('/api/world/status')) return jsonResponse(statusFixture)
      return undefined
    })
    renderWithQuery(<PredictionsPage />, '/predictions')
    expect(await screen.findByText('Will the heavy category hit FULL intake?')).toBeInTheDocument()
    expect(screen.getByText('How Vault Predictions work')).toBeInTheDocument()
    expect(screen.getByText('62%')).toBeInTheDocument()
    expect(screen.getByText('38%')).toBeInTheDocument()
    const tradeLinks = screen.getAllByRole('link', { name: /Trade market/i })
    expect(tradeLinks[0]).toHaveAttribute('href', '/predictions/pred_1')
  })
})

describe('OfficeScene accessibility fallback', () => {
  it('selects slots by click without drag and renders real showcase images', () => {
    const catalog: OfficeCatalogView = {
      slots: { display: 12, wall: 4, desk_floor: 4 },
      themes: [
        {
          id: 'theme_default',
          name: 'Default',
          description: 'Default theme',
          wall: { style: 'brick', primary: '#3d3229', accent: '#c9a227' },
          floor: { style: 'oak_planks', color: '#5a4432' },
          unlock_kind: 'default',
          unlock_description: 'Default',
          unlocked: true,
        },
      ],
      furniture: [
        { id: 'desk_steel', name: 'Steel Desk', description: '', slot: 'desk', color: '#6c7480', unlock_kind: 'default', unlock_description: '', unlocked: true },
        { id: 'window_city', name: 'City Window', description: '', slot: 'window', color: '#2e5d8f', unlock_kind: 'default', unlock_description: '', unlocked: true },
      ],
      decor: [
        { id: 'wall_first_print', name: 'First Print Frame', description: '', slot: 'wall', color: '#c9a227', unlock_kind: 'default', unlock_description: '', unlocked: true },
      ],
    }
    const layout: OfficeLayout = {
      theme: 'theme_default',
      furniture: { desk: 'desk_steel', window: 'window_city' },
      wall: ['wall_first_print', null, null, null],
      floor: [null, null, null, null],
      trophies: [null, null, null, null, null, null, null, null, null, null, null, null],
      display: [null, null, null, null, null, null, null, null, null, null, null, null],
    }
    const onSelectSlot = vi.fn()
    render(
      <OfficeScene
        layout={layout}
        catalog={catalog}
        displayItems={[
          { slot_index: 0, kind: 'instance', id: 'inst_1', sku: 'sku_a', name: 'AK Redline', category: 'rifles', stickers: 1 },
        ]}
        resolveDisplayImage={() => 'placeholder-item.svg'}
        editable
        onSelectSlot={onSelectSlot}
      />,
    )
    fireEvent.click(screen.getByRole('button', { name: /Wall slot 1: First Print Frame/i }))
    expect(onSelectSlot).toHaveBeenCalledWith({ kind: 'wall', index: 0 })
    fireEvent.click(screen.getByRole('button', { name: /Display slot 1: AK Redline/i }))
    expect(onSelectSlot).toHaveBeenCalledWith({ kind: 'display', index: 0 })
    fireEvent.click(screen.getByRole('button', { name: /Desk: Steel Desk/i }))
    expect(onSelectSlot).toHaveBeenCalledWith({ kind: 'furniture', slot: 'desk' })
    expect(screen.getByRole('button', { name: /Window: City Window/i })).toBeInTheDocument()
  })
})

describe('NewsArticleModal smoke', () => {
  it('renders plain-text paragraphs, related SKUs, replay link and marks article read', async () => {
    const detail: NewsDetailResponse = {
      id: 'news_1',
      category: 'market',
      channel: 'newsroom_headlines',
      section: null,
      headline: 'AK-47 Redline jumps on whale bid',
      lead: 'A whale absorbed tracked float.',
      body: 'First paragraph of the story.\n\nSecond paragraph with <b>plain</b> text.',
      author: 'VAULT730 Desk',
      author_initials: 'V7',
      author_color: '#c9a227',
      world_time_ms: NOW,
      related_skus: ['sku_a'],
      event_id: null,
      rumor_id: null,
      credibility: null,
      credibility_bps: null,
      featured_items: [],
      wire_id: null,
      gazette_issue: null,
      is_rumor: false,
      tone: 'bull',
      revision: 1,
    }
    const fetchMock = stubApi((url, init) => {
      if (url.startsWith('/api/news/news_1/read') && init?.method === 'POST') {
        return jsonResponse({ revision: 2, world_time_ms: NOW, id: 'news_1', profile_id: 'p_1', channel: 'newsroom_headlines', rumor: false, read: true })
      }
      if (url.startsWith('/api/news/news_1')) return jsonResponse(detail)
      return undefined
    })
    renderWithQuery(<NewsArticleModal articleId="news_1" onClose={() => undefined} />)
    expect(await screen.findByText('AK-47 Redline jumps on whale bid')).toBeInTheDocument()
    expect(screen.getByText('First paragraph of the story.')).toBeInTheDocument()
    expect(screen.getByText('Second paragraph with <b>plain</b> text.')).toBeInTheDocument()
    const replay = screen.getByRole('link', { name: /Watch replay/i })
    expect(replay).toHaveAttribute(
      'href',
      `/replay?sku=sku_a&at=${NOW}&article=news_1`,
    )
    await waitFor(() => {
      expect(
        fetchMock.mock.calls.some(
          ([url, init]) => String(url).includes('/api/news/news_1/read') && init?.method === 'POST',
        ),
      ).toBe(true)
    })
  })
})

describe('JournalPage smoke + annotation persistence flow', () => {
  it('shows trade entries, handles locked Quiet history and saves tags/notes via API', async () => {
    const tape: TapeResponse = {
      items: [
        {
          id: 11,
          world_time_ms: NOW,
          sku: 'sku_a',
          qty: 2,
          unit_price_cents: 500,
          gross_cents: 1000,
          venue: 'market',
          buyer_id: 'p_1',
          seller_id: 'bot_1',
          side: 'buy',
          big_print: false,
          fee_cents: 0,
        },
      ],
      total: 1,
      next_cursor: null,
      revision: 3,
      world_time_ms: NOW,
    }
    const emptyJournal: TradeJournalListResponse = {
      revision: 3,
      world_time_ms: NOW,
      profile_id: 'p_1',
      items: [],
      total: 0,
    }
    const fetchMock = stubApi((url, init) => {
      if (url.startsWith('/api/me')) return jsonResponse(meFixture)
      if (url.startsWith('/api/tape')) return jsonResponse(tape)
      if (url.startsWith('/api/quiet/history')) {
        return jsonResponse(
          { error: { code: 'contact_locked', message: 'contact cipher_nowak is locked' } },
          403,
        )
      }
      if (url.startsWith('/api/trade-journal/tape-11') && init?.method === 'PUT') {
        return jsonResponse({
          revision: 4,
          world_time_ms: NOW,
          note: {
            entry_id: 'tape-11',
            tags: ['Flip'],
            note: 'Bought the dip',
            thesis: '',
            updated_at_ms: 123,
          },
        })
      }
      if (url.startsWith('/api/trade-journal')) return jsonResponse(emptyJournal)
      return undefined
    })
    renderWithQuery(<JournalPage />, '/journal')
    expect(await screen.findByText('Sku A')).toBeInTheDocument()
    expect(screen.getByText(/Quiet Desk history locked/i)).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /^Edit$/ }))
    expect(await screen.findByText('Journal entry')).toBeInTheDocument()
    expect(screen.getByText(/Bought 2 × Sku A on market/)).toBeInTheDocument()
    expect(screen.queryByText(/× sku_a/)).not.toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('New strategy tag'), { target: { value: 'Flip' } })
    fireEvent.click(screen.getByRole('button', { name: /Add tag/i }))
    fireEvent.change(screen.getByPlaceholderText(/What happened on this trade/i), {
      target: { value: 'Bought the dip' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Save annotation/i }))
    await waitFor(() => {
      const call = fetchMock.mock.calls.find(
        ([url, init]) =>
          String(url).includes('/api/trade-journal/tape-11') && init?.method === 'PUT',
      )
      expect(call).toBeTruthy()
      const body = JSON.parse(String(call?.[1]?.body ?? '{}'))
      expect(body.tags).toEqual(['Flip'])
      expect(body.note).toBe('Bought the dip')
    })
  })
})

describe('ScreenerPage smoke', () => {
  it('loads rows, applies conditions and saves a named screen locally', async () => {
    const marketItems: MarketItemsResponse = {
      items: [
        {
          sku: 'sku_a',
          base_id: 'base_a',
          name: 'AK Redline',
          base_name: 'AK Redline',
          category: 'rifles',
          category_name: 'Rifles',
          rarity: 'rare',
          rarity_name: 'Rare',
          rarity_color: '#4b69ff',
          collection: null,
          collection_name: null,
          wear: null,
          wear_name: null,
          edition: null,
          kind: 'unique',
          stackable: false,
          image: 'a.png',
          liquidity_tier: 'high',
          tags: [],
          provenance_class: 'none',
          provenance_eligible: false,
          min_float_micro: null,
          max_float_micro: null,
          seed_price_cents: 1000,
          reference_price_cents: 1000,
          fvm_cents: 990,
          confidence_bps: 8000,
          last_price_cents: null,
          best_bid_cents: 900,
          best_ask_cents: 800,
          mid_cents: 850,
          spread_bps: 1000,
          change_24h_bps: 300,
          change_7d_bps: null,
          volume_24h_qty: 3,
          volume_24h_gross_cents: 2400,
          sparkline: [],
          discount_vs_reference_bps: 2000,
          demand: { score_bps: 12_000, label: 'heating' },
        },
      ],
      total: 1,
      total_pages: 1,
      page: 1,
      per_page: 100,
      revision: 3,
      world_time_ms: NOW,
    }
    const consensus: ConsensusListResponse = {
      items: [
        {
          sku: 'sku_a',
          day: 1,
          current_price_cents: 1000,
          median_target_cents: 1200,
          low_target_cents: 900,
          high_target_cents: 1400,
          expected_change_bps: 2000,
          bullish_bps: 6200,
          bearish_bps: 2300,
          neutral_bps: 1500,
          confidence_bps: 5500,
          analyst_count: 6,
          estimates: [],
          updated_at_ms: 0,
        },
      ],
      total: 1,
      page: 1,
      per_page: 500,
      total_pages: 1,
      day: 1,
      analysts: [],
      revision: 3,
      world_time_ms: NOW,
    }
    const intake: VaultIntakeResponse = {
      categories: [],
      items: [
        {
          sku: 'sku_a',
          category: 'rifles',
          stock_units: 2,
          target_units_micro: 1_000_000,
          soft_cap_units: 4,
          hard_cap_units: 6,
          intake_state: 'open',
          category_state: 'open',
          demand_score_bps: 12_000,
          demand_label: 'heating',
          days_of_supply: 1,
        },
      ],
      total: 1,
      page: 1,
      per_page: 100,
      total_pages: 1,
      user_quota: null,
      quota_reset_at_ms: null,
      window_ms: 86_400_000,
      revision: 3,
      world_time_ms: NOW,
    }
    stubApi((url) => {
      if (url.startsWith('/api/me')) return jsonResponse(meFixture)
      if (url.startsWith('/api/market/items')) return jsonResponse(marketItems)
      if (url.startsWith('/api/analyst/consensus')) return jsonResponse(consensus)
      if (url.startsWith('/api/vault/intake')) return jsonResponse(intake)
      return undefined
    })
    renderWithQuery(<ScreenerPage />, '/screener')
    expect(await screen.findByText('AK Redline')).toBeInTheDocument()
    expect(screen.getByText(/Matches:/)).toBeInTheDocument()
    fireEvent.change(screen.getByLabelText('New saved screen name'), {
      target: { value: 'Vault Open Discounts' },
    })
    fireEvent.click(screen.getByRole('button', { name: /Save screen/i }))
    await waitFor(() => {
      expect(screen.getByText('Vault Open Discounts')).toBeInTheDocument()
      const stored = JSON.parse(
        window.localStorage.getItem('vault_screener_screens_p_1') ?? '[]',
      ) as Array<{ name: string }>
      expect(stored.some((screen) => screen.name === 'Vault Open Discounts')).toBe(true)
    })
    const rowCheckbox = screen.getByLabelText('Select AK Redline')
    fireEvent.click(rowCheckbox)
    expect(screen.getByText('1 selected')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Add to basket/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Create ladder/i })).toBeInTheDocument()
  })
})

describe('OfflineReportModal smoke', () => {
  it('shows summary, expands details and acknowledges on close', () => {
    const report: OfflineReport = {
      profile_id: 'p_1',
      generated_at_ms: NOW,
      elapsed_real_ms: 3_600_000,
      elapsed_game_ms: 3_600_000,
      ticks: 12,
      start_world_ms: NOW - 3_600_000,
      end_world_ms: NOW,
      balances_before: { market_cents: 35_000, vault_cents: 35_000 },
      balances_after: { market_cents: 36_000, vault_cents: 35_000 },
      net_worth_before_cents: 70_000,
      net_worth_after_cents: 71_000,
      external_inflow_delta_cents: 0,
      realized_pnl_delta_cents: 500,
      unrealized_pnl_delta_cents: 500,
      fees_paid_cents: 25,
      fills: [
        {
          tape_id: 9,
          at_ms: NOW - 1000,
          sku: 'sku_a',
          qty: 1,
          unit_price_cents: 1000,
          gross_cents: 1000,
          venue: 'market',
          side: 'buy',
          role: 'buyer',
          fee_cents: 0,
          big_print: false,
        },
      ],
      ledger_summary: {},
      expired_offers: ['offer_1'],
      expired_wanted: [],
      ended_lots: [],
      headlines: [
        { id: 'news_1', category: 'market', channel: 'newsroom_headlines', headline: 'Catch-up headline', world_time_ms: NOW, gazette_issue: null },
      ],
      watchlist_alerts: [
        { id: 1, at_ms: NOW, world_time_ms: NOW, kind: 'watchlist_price', title: 'Watchlist alert', message: 'Price moved' },
      ],
      promos: [],
      index_history: [],
      regime_changes: ['calm → bull'],
      gazette_issues: [3],
      armory_events: [],
      liquidation_events: [],
      margin_events: [],
      quiet_leaks: [],
      locker_events: ['Moved 1 item to Cases'],
      notifications: [{ id: 1, at_ms: NOW, world_time_ms: NOW, kind: 'fill', title: 'Fill', message: 'Order filled' }],
      acknowledged: false,
    }
    const onAck = vi.fn()
    const onClose = vi.fn()
    render(
      <MemoryRouter>
        <OfflineReportModal
          open
          onClose={onClose}
          report={report}
          loading={false}
          error={null}
          onRetry={() => undefined}
          onAck={onAck}
          acking={false}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('While you were away')).toBeInTheDocument()
    expect(screen.getByText('Catch-up headline')).toBeInTheDocument()
    expect(screen.getByText('New Gazette #3')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: /View details/i }))
    expect(screen.getByText('Fills during catch-up')).toBeInTheDocument()
    expect(screen.getByText('Moved 1 item to Cases')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Go to Tape/i })).toHaveAttribute('href', '/news?tab=tape')
    const closeButton = screen
      .getAllByRole('button', { name: /Close/i })
      .find((button) => button.textContent?.trim() === 'Close')
    expect(closeButton).toBeTruthy()
    fireEvent.click(closeButton as HTMLElement)
    expect(onAck).toHaveBeenCalled()
    expect(onClose).toHaveBeenCalled()
  })
})
