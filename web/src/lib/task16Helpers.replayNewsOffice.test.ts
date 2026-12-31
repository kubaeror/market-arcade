import { describe, expect, it } from 'vitest'

import type {
  MarketItemSummary,
  NewsArticle,
  OfficeLayout,
  OrderView,
  TapeEntry,
} from '../api/types'
import { splitPlainTextParagraphs, tapeTimeRangeFromMs, topMovers } from './news'
import {
  applyThemeToLayout,
  clearSlot,
  placeDecorAt,
  placeDisplayAt,
  placeFurniture,
} from './office'
import {
  INITIAL_REPLAY_STATE,
  buildReplayEvents,
  replayReducer,
  replaySnapshot,
  replayTimelineBounds,
} from './replay'

describe('replay helpers', () => {
  const tape: TapeEntry[] = [
    {
      id: 1,
      world_time_ms: 1_000,
      sku: 'sku_a',
      qty: 1,
      unit_price_cents: 100,
      gross_cents: 100,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot',
      side: 'buy',
      big_print: false,
    },
    {
      id: 2,
      world_time_ms: 2_000,
      sku: 'sku_a',
      qty: 10,
      unit_price_cents: 150,
      gross_cents: 1500,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot',
      side: 'buy',
      big_print: true,
    },
  ]
  const news: NewsArticle[] = [
    {
      id: 'news_1',
      category: 'quiet_desk',
      channel: 'newsroom_headlines',
      section: null,
      headline: 'Quiet leak hits',
      lead: '',
      body: '',
      author: 'Desk',
      author_initials: 'D',
      author_color: '#fff',
      world_time_ms: 3_000,
      related_skus: ['sku_a'],
      event_id: null,
      rumor_id: null,
      credibility: null,
      credibility_bps: null,
      featured_items: [],
      wire_id: null,
      gazette_issue: null,
      is_rumor: false,
      tone: 'calm',
    },
  ]

  it('discovers replay events and builds a reducer timeline', () => {
    const events = buildReplayEvents({
      tape,
      ownTape: tape,
      news,
      profileId: 'p_1',
    })
    const kinds = events.map((event) => event.kind)
    expect(kinds).toContain('big_print')
    expect(kinds).toContain('quiet_leak')
    expect(kinds).toContain('own_trade')
    expect(new Set(events.map((event) => event.id)).size).toBe(events.length)

    const event = events.find((item) => item.kind === 'big_print')!
    let state = replayReducer(INITIAL_REPLAY_STATE, {
      type: 'select_event',
      event,
      window: { startMs: 0, endMs: 2_500 },
    })
    expect(state.cursorMs).toBe(2_000)
    state = replayReducer(state, { type: 'scrub', cursorMs: -50 })
    expect(state.cursorMs).toBe(0)
    state = replayReducer(state, { type: 'play' })
    state = replayReducer(state, { type: 'set_speed', speed: 4 })
    state = replayReducer(state, { type: 'tick', deltaMs: 200 })
    expect(state.cursorMs).toBe(800)
    state = replayReducer(state, { type: 'tick', deltaMs: 10_000 })
    expect(state.cursorMs).toBe(2_500)
    expect(state.playing).toBe(false)
    state = replayReducer(state, { type: 'reset' })
    expect(state).toEqual(INITIAL_REPLAY_STATE)
  })

  it('formats big print, auction and own-fill labels with readable item names', () => {
    const rawSku = 'skin-ak47-redline_ft_normal'
    const baseTape: TapeEntry = {
      id: 31,
      world_time_ms: 5_000,
      sku: rawSku,
      qty: 1,
      unit_price_cents: 1_500,
      gross_cents: 1_500,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot_1',
      side: 'buy',
      big_print: true,
    }
    const events = buildReplayEvents({
      tape: [
        { ...baseTape, id: 31, big_print: true },
        { ...baseTape, id: 32, big_print: false, venue: 'auction' },
      ],
      ownTape: [{ ...baseTape, id: 33, big_print: false }],
      profileId: 'p_1',
    })
    expect(events.find((event) => event.kind === 'big_print')?.label).toBe(
      'Big print · AK-47 | Redline (Field-Tested)',
    )
    expect(events.find((event) => event.kind === 'auction')?.label).toBe(
      'Lot settlement · AK-47 | Redline (Field-Tested)',
    )
    expect(events.find((event) => event.kind === 'own_trade')?.label).toBe(
      'Your fill · AK-47 | Redline (Field-Tested)',
    )
    expect(events.map((event) => event.label).join(' ')).not.toContain('skin-ak47')
  })

  it('projects stored history up to the cursor and computes bounds', () => {
    const state = {
      ...INITIAL_REPLAY_STATE,
      eventId: 'big-2',
      sku: 'sku_a',
      atMs: 2_000,
      windowStartMs: 0,
      windowEndMs: 2_500,
      cursorMs: 2_000,
    }
    const order = {
      id: 'ord_1',
      owner_id: 'p_1',
      sku: 'sku_a',
      side: 'buy',
      kind: 'limit',
      price_cents: 100,
      qty: 1,
      filled_qty: 0,
      remaining_qty: 1,
      status: 'open',
      created_at_ms: 1_500,
      updated_at_ms: 1_500,
      ladder_id: null,
      iceberg_id: null,
      escrow_cash_cents: 100,
      escrow_units: 0,
      filled_notional_cents: 0,
      average_fill_price_cents: null,
    } as OrderView
    const snapshot = replaySnapshot(state, {
      prints: tape,
      headlines: news,
      orders: [order],
      candles: [
        {
          tick: 1,
          start_ms: 500,
          open_cents: 100,
          high_cents: 110,
          low_cents: 90,
          close_cents: 105,
          volume_qty: 1,
          volume_gross_cents: 100,
          trades: 1,
        },
        {
          tick: 2,
          start_ms: 2_100,
          open_cents: 105,
          high_cents: 120,
          low_cents: 100,
          close_cents: 115,
          volume_qty: 1,
          volume_gross_cents: 110,
          trades: 1,
        },
      ],
    })
    expect(snapshot.prints.map((entry) => entry.id)).toEqual([2, 1])
    expect(snapshot.headlines).toHaveLength(0)
    expect(snapshot.orders).toHaveLength(1)
    expect(snapshot.candles).toHaveLength(1)
    expect(snapshot.progressBps).toBe(8_000)

    const bounds = replayTimelineBounds(
      [
        {
          tick: 1,
          start_ms: 1_000_000,
          open_cents: 100,
          high_cents: 110,
          low_cents: 90,
          close_cents: 105,
          volume_qty: 1,
          volume_gross_cents: 100,
          trades: 1,
        },
        {
          tick: 2,
          start_ms: 2_000_000,
          open_cents: 105,
          high_cents: 120,
          low_cents: 100,
          close_cents: 115,
          volume_qty: 1,
          volume_gross_cents: 110,
          trades: 1,
        },
      ],
      3_000_000,
    )
    expect(bounds.endMs).toBe(2_300_000)
    expect(bounds.startMs).toBeLessThan(2_000_000)
  })
})

describe('news / office helpers', () => {
  it('splits plain text into paragraphs without HTML parsing', () => {
    expect(splitPlainTextParagraphs('Lead line.\n\nSecond <b>plain</b> paragraph.\nThird')).toEqual([
      'Lead line.',
      'Second <b>plain</b> paragraph.',
      'Third',
    ])
  })

  it('computes time range cutoffs', () => {
    expect(tapeTimeRangeFromMs('all', 10_000_000)).toBeUndefined()
    expect(tapeTimeRangeFromMs('1h', 10_000_000)).toBe(10_000_000 - 3_600_000)
  })

  it('splits top movers into gainers and losers', () => {
    const items = [
      { sku: 'a', change_24h_bps: 500 },
      { sku: 'b', change_24h_bps: -300 },
      { sku: 'c', change_24h_bps: null },
      { sku: 'd', change_24h_bps: 100 },
    ] as MarketItemSummary[]
    const movers = topMovers(items, 5)
    expect(movers.gainers.map((item) => item.sku)).toEqual(['a', 'd'])
    expect(movers.losers.map((item) => item.sku)).toEqual(['b'])
  })

  it('places and clears office layout pieces', () => {
    let layout: OfficeLayout = {
      theme: 'theme_default',
      furniture: {},
      wall: [null, null, null, null],
      floor: [null, null, null, null],
      trophies: Array.from({ length: 12 }, () => null),
      display: Array.from({ length: 12 }, () => null),
    }
    layout = applyThemeToLayout(layout, 'theme_curator')
    expect(layout.theme).toBe('theme_curator')
    layout = placeFurniture(layout, { id: 'desk_oak', slot: 'desk' })
    expect(layout.furniture.desk).toBe('desk_oak')
    layout = placeDecorAt(layout, 'wall', 1, 'wall_path_banner')
    expect(layout.wall[1]).toBe('wall_path_banner')
    layout = placeDisplayAt(layout, 0, { kind: 'instance', id: 'inst_1', sku: 'sku_a' })
    expect(layout.display[0]?.id).toBe('inst_1')
    layout = clearSlot(layout, { kind: 'furniture', slot: 'desk' })
    expect(layout.furniture.desk).toBeUndefined()
    layout = clearSlot(layout, { kind: 'display', index: 0 })
    expect(layout.display[0]).toBeNull()
  })
})
