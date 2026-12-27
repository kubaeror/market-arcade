import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

// Rival cards link to the generated-agent directory route.

import type { InventoryItem, RivalView } from '../api/types'
import { RivalCard } from './portfolio/rivals/RivalCard'
import { ScreenerAlertsBanner } from './screener/ScreenerAlertsBanner'
import { StickerDots } from './inventory/InventoryTileParts'
import { QuietGivePanel } from './quiet/QuietGivePanel'
import { ReplayPricePanels } from './replay/ReplayPricePanels'
import { OfflineReportDetails } from './layout/offlineReport/OfflineReportDetails'
import { NewsDailyRecapCard } from './news/NewsDailyRecapCard'
import { buildOfficeDisplayItems } from './office/officePageHelpers'
import { BasketResultPanel } from './layout/BasketSummaryPanels'

vi.mock('../hooks/useCatalogNames', () => ({
  useCatalogNames: (skus: string[]) => {
    const map = new Map<string, string>()
    for (const sku of skus) {
      if (sku === 'crate-4669_stack') map.set(sku, 'CS20 Case')
      if (sku === 'sticker-34_stack') map.set(sku, 'Sticker | Banana')
      if (sku === 'fresh-leak-sku') map.set(sku, 'AK-47 | Redline (Field-Tested)')
    }
    return map
  },
}))

describe('P1 naming component surfaces', () => {
  it('shows catalog names in screener alert buttons', () => {
    render(
      <ScreenerAlertsBanner
        alerts={[{ screenId: 'screen_1', screenName: 'Case snipes', newSkus: ['crate-4669_stack'] }]}
        onDismiss={vi.fn()}
        onSelectSku={vi.fn()}
      />,
    )
    expect(screen.getByRole('button', { name: 'CS20 Case' })).toBeInTheDocument()
    expect(screen.queryByText('Container #4669')).not.toBeInTheDocument()
  })

  it('resolves rival shared SKUs through the supplied name map', () => {
    const rival = {
      firm_id: 'firm_1',
      name: 'Daybreak Flips',
      spokesperson: 'Daybreak',
      archetype: 'flipper',
      archetype_label: 'Flipper',
      initials: 'DF',
      avatar_color: '#888888',
      tagline: 'Fast flips',
      bio: 'Bio',
      home_categories: [],
      risk_profile: 'balanced',
      capital_tier: 1,
      capital_condition: 'healthy',
      public_volume_cents: 100,
      public_prints: 2,
      assigned_at_ms: 1,
      path: 'trader',
      ledger: {
        rival_id: 'firm_1',
        shared_skus: ['crate-4669_stack'],
        profile_volume_cents: 50,
        rival_volume_cents: 50,
        profile_public_pnl_cents: 0,
        rival_public_pnl_cents: 0,
        profile_auction_wins: 0,
        rival_auction_wins: 0,
        profile_wanted_posts: 0,
        rival_wanted_posts: 0,
        first_shared_move: 'none',
        rivalry_score: 1,
        rivalry_label: 'Rivals',
        challenges_played: 0,
        challenges_won: 0,
      },
      challenges: [],
      messages: [],
    } as unknown as RivalView
    render(
      <MemoryRouter>
        <RivalCard
          rival={rival}
          onViewProfile={vi.fn()}
          onChallenge={vi.fn()}
          hasActiveChallenge={false}
          names={new Map([['crate-4669_stack', 'CS20 Case']])}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.queryByText('Container #4669')).not.toBeInTheDocument()
  })

  it('uses sticker preview names in sticker dots', () => {
    const entry = {
      kind: 'instance',
      category: 'rifles',
      sticker_slots: 5,
      stickers: [{ slot: 0, sticker_sku: 'sticker-34_stack', cost_basis_cents: 50 }],
      sticker_previews: [{ slot: 0, sticker_sku: 'sticker-34_stack', name: 'Sticker | Banana', image: '' }],
    } as unknown as InventoryItem
    render(<StickerDots entry={entry} />)
    expect(screen.getByTitle('Slot 1: Sticker | Banana')).toBeInTheDocument()
    expect(screen.queryByTitle(/Sticker #34/)).not.toBeInTheDocument()
  })

  it('resolves replay price panel and chart aria labels via catalog names', () => {
    render(
      <MemoryRouter>
        <ReplayPricePanels
          activeSku="crate-4669_stack"
          candleCount={3}
          chartData={[
            { t: 1_700_000_000_000, v: 100 },
            { t: 1_700_000_300_000, v: 110 },
          ]}
          cursor={1_700_000_000_000}
          candlesLoading={false}
          candlesFailed={false}
          candlesError={null}
          onRetryCandles={vi.fn()}
          names={new Map([['crate-4669_stack', 'CS20 Case']])}
        />
      </MemoryRouter>,
    )
    expect(screen.getByText(/CS20 Case · 3 candles up to the cursor/)).toBeInTheDocument()
    expect(screen.getByLabelText(/Replay price chart for CS20 Case/)).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
  })

  it('uses indication display names in the quiet builder panel', () => {
    render(
      <QuietGivePanel
        mode="indication"
        indication={{
          id: 'qind_1',
          counterparty_id: 'qc_1',
          label: 'Q-A1',
          side: 'bid',
          sku: 'crate-4669_stack',
          display_name: 'CS20 Case',
          stackable: true,
          qty_total: 2,
          qty_remaining: 2,
          pct_bps: 9_500,
          created_at_ms: 1,
          expires_at_ms: 2,
        }}
        indicationQty={1}
        onIndicationQtyChange={vi.fn()}
        lockedForIndication={false}
        onClear={vi.fn()}
        profileTopup=""
        onProfileTopupChange={vi.fn()}
        profileTopupError={null}
        bidQty={0}
        inventory={[]}
        indicationInventory={[]}
        give={{ instances: [], stacks: [] }}
        onGiveChange={vi.fn()}
      />,
    )
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.queryByText('Container #4669')).not.toBeInTheDocument()
  })

  it('uses readable fallbacks instead of raw ids in daily recap, office showcase and basket legs', () => {
    render(
      <NewsDailyRecapCard
        recap={{
          day_index: 1,
          world_time_ms: 1,
          regime: 'calm',
          index_value_micros: 1_000_000_000,
          change_24h_bps: 0,
          volume_gross_cents: 100,
          active_events: [],
          active_boom_kinds: [],
          top_mover_sku: 'crate-4669_stack',
          top_mover_name: null,
          top_mover_change_bps: 50,
          headline: 'Recap',
        }}
      />,
    )
    expect(screen.getByText('Container #4669')).toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()

    const officeItems = buildOfficeDisplayItems(
      {
        theme: 'theme_default',
        furniture: [],
        wall: [],
        floor: [],
        trophies: [],
        display: [{ kind: 'instance', id: 'inst_missing', sku: 'sticker-34_stack' }],
      } as never,
      new Map(),
      new Map(),
    )
    expect(officeItems[0].name).toBe('Sticker #34')
    expect(officeItems[0].name).not.toBe('sticker-34_stack')

    render(
      <BasketResultPanel
        result={
          {
            executed: 0,
            failed: 0,
            skipped: 1,
            revision: 1,
            legs: [{ index: 0, kind: 'limit', sku: 'crate-4669_stack', status: 'skipped', trades: [] }],
          } as never
        }
        resultMeta={[]}
      />,
    )
    expect(screen.getAllByText('Container #4669').length).toBeGreaterThan(0)
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
  })

  it('resolves offline report fill and leak item names', () => {
    render(
      <MemoryRouter>
        <OfflineReportDetails
          names={
            new Map([
              ['crate-4669_stack', 'CS20 Case'],
              ['fresh-leak-sku', 'AK-47 | Redline (Field-Tested)'],
            ])
          }
          report={
            {
              fills: [
                {
                  tape_id: 1,
                  at_ms: 1_700_000_000_000,
                  sku: 'crate-4669_stack',
                  qty: 1,
                  unit_price_cents: 100,
                  gross_cents: 100,
                  venue: 'market',
                  side: 'buy',
                  role: 'buyer',
                  fee_cents: 0,
                  big_print: false,
                },
              ],
              quiet_leaks: [
                {
                  id: 'leak_1',
                  tier: 'rumor',
                  headline: 'Leak',
                  sku: 'fresh-leak-sku',
                  at_ms: 1_700_000_000_000,
                },
              ],
            } as never
          }
        />
      </MemoryRouter>,
    )
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.getByText(/AK-47 \| Redline \(Field-Tested\)/)).toBeInTheDocument()
    expect(screen.queryByText('Container #4669')).not.toBeInTheDocument()
  })
})
