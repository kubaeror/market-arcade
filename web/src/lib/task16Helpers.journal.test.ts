import { describe, expect, it } from 'vitest'

import type {
  QuietLedgerEntry,
  TapeEntry,
  TradeJournalAnnotation,
} from '../api/types'
import {
  annotateEntries,
  annotationsById,
  buildJournalEntries,
  computeJournalStats,
  filterJournalEntries,
  journalEntriesToCsv,
} from './journal'

describe('journal helpers', () => {
  const tape: TapeEntry[] = [
    {
      id: 11,
      world_time_ms: 1_000_000,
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
    {
      id: 12,
      world_time_ms: 2_000_000,
      sku: 'sku_b',
      qty: 1,
      unit_price_cents: 700,
      gross_cents: 700,
      venue: 'vault_retail',
      buyer_id: 'p_1',
      seller_id: 'vault',
      side: 'buy',
      big_print: false,
    },
    {
      id: 13,
      world_time_ms: 2_500_000,
      sku: 'sku_c',
      qty: 4,
      unit_price_cents: 100,
      gross_cents: 400,
      venue: 'market',
      buyer_id: 'bot_2',
      seller_id: 'p_2',
      side: 'buy',
      big_print: false,
    },
  ]
  const quiet: QuietLedgerEntry[] = [
    {
      id: 'qled_000001',
      deal_id: 'qdeal_1',
      profile_id: 'p_1',
      counterparty_id: 'bot_q',
      label: 'Collector',
      archetype: 'discreet_collector',
      initiator: 'profile',
      give_instances: [],
      give_stacks: [{ sku: 'sku_a', qty: 1 }],
      receive_instances: [],
      receive_stacks: [{ sku: 'sku_b', qty: 1 }],
      give_fvm_cents: 1000,
      receive_fvm_cents: 1300,
      give_value_cents: 1000,
      receive_value_cents: 1300,
      give_pct_bps: 10_000,
      receive_pct_bps: 10_000,
      cut_bps: 300,
      cut_cents: 30,
      profile_topup_cents: 0,
      counterparty_topup_cents: 0,
      realized_pnl_cents: 300,
      cash_income_cents: 300,
      received_cost_basis_cents: 1000,
      exposure_before: 0,
      exposure_after: 1,
      leaked: false,
      leak_tier: null,
      leaked_at_ms: null,
      at_ms: 3_000_000,
    },
  ]
  const annotations: TradeJournalAnnotation[] = [
    {
      entry_id: 'quiet-qled_000001',
      tags: ['Flip', 'Quiet exit'],
      note: 'Clean exit, "no leak"',
      thesis: 'Thin float',
      updated_at_ms: 1,
    },
    {
      entry_id: 'tape-11',
      tags: ['Flip'],
      note: '',
      thesis: '',
      updated_at_ms: 1,
    },
  ]

  it('builds entries from involved tape prints and quiet deals', () => {
    const entries = buildJournalEntries('p_1', tape, quiet)
    expect(entries.map((entry) => entry.id)).toEqual([
      'quiet-qled_000001',
      'tape-12',
      'tape-11',
    ])
    const view = annotateEntries(entries, annotationsById(annotations))
    expect(view[0].tags).toEqual(['Flip', 'Quiet exit'])
    expect(view[2].tags).toEqual(['Flip'])
  })

  it('filters by tag, venue, search and date range', () => {
    const view = annotateEntries(
      buildJournalEntries('p_1', tape, quiet),
      annotationsById(annotations),
    )
    expect(filterJournalEntries(view, { tag: 'flip' }).map((e) => e.id)).toEqual([
      'quiet-qled_000001',
      'tape-11',
    ])
    expect(filterJournalEntries(view, { tag: 'untagged' }).map((e) => e.id)).toEqual(['tape-12'])
    expect(filterJournalEntries(view, { venue: 'quiet' })).toHaveLength(1)
    expect(filterJournalEntries(view, { search: 'supreme' })).toHaveLength(0)
    expect(filterJournalEntries(view, { range: '24h', nowMs: 3_000_000 })).toHaveLength(3)
    expect(filterJournalEntries(view, { range: '24h', nowMs: 90_000_000 })).toHaveLength(0)
  })

  it('computes per-tag stats and CSV export', () => {
    const view = annotateEntries(
      buildJournalEntries('p_1', tape, quiet),
      annotationsById(annotations),
    )
    const stats = computeJournalStats(view)
    expect(stats.overall.count).toBe(3)
    expect(stats.overall.resolvedCount).toBe(1)
    expect(stats.overall.winRateBps).toBe(10_000)
    expect(stats.overall.pnlCents).toBe(300)
    expect(stats.overall.roiBps).toBe(3_000)
    const flip = stats.byTag.find((tag) => tag.tag.toLowerCase() === 'flip')
    expect(flip?.count).toBe(2)
    expect(flip?.pnlCents).toBe(300)
    expect(stats.byTag.some((tag) => tag.tag === 'untagged' && tag.count === 1)).toBe(true)

    const csv = journalEntriesToCsv(view)
    const lines = csv.split('\r\n')
    expect(lines[0]).toContain('entry_id,venue,item_name,sku,side')
    expect(lines[1]).toContain('quiet-qled_000001')
    expect(lines[1]).toContain('"Clean exit, ""no leak"""')
    expect(lines[1]).toContain('5.00')
    expect(lines[1]).toContain('3.00')
  })

  it('formats journal summaries with readable item names instead of raw SKU slugs', () => {
    const entries = buildJournalEntries(
      'p_1',
      [
        {
          id: 21,
          world_time_ms: 4_000_000,
          sku: 'skin-ak47-redline_ft_normal',
          qty: 1,
          unit_price_cents: 1_500,
          gross_cents: 1_500,
          venue: 'market',
          buyer_id: 'p_1',
          seller_id: 'bot_1',
          side: 'buy',
          big_print: false,
        },
      ],
      [],
    )
    expect(entries).toHaveLength(1)
    expect(entries[0].summary).toBe('Bought 1 × AK-47 | Redline (Field-Tested) on market')
    expect(entries[0].summary).not.toContain('skin-ak47')
  })

  it('exports exact plain-dollar cents in CSV cells', () => {
    const csv = journalEntriesToCsv([
      {
        id: 'j1',
        atMs: 1000,
        venue: 'market',
        sku: 'sku-x',
        itemName: 'Catalog Item X',
        side: 'buy',
        qty: 2,
        priceCents: 123_450,
        valueCents: 246_900,
        feeCents: 5,
        pnlCents: -50,
        costCents: 246_900,
        summary: 's',
        isPrivate: false,
        tags: [],
        note: '',
        thesis: '',
      },
    ])
    const lines = csv.split('\r\n')
    expect(lines[0]).toBe(
      'world_or_event_time_ms,entry_id,venue,item_name,sku,side,qty,price_usd,value_usd,fee_usd,pnl_usd,tags,note,thesis',
    )
    expect(lines[1]).toBe('1000,j1,market,Catalog Item X,sku-x,buy,2,1234.50,2469.00,0.05,-0.50,,,')
  })

  it('guards user-entered CSV cells against formula injection', () => {
    const entries = annotateEntries(
      buildJournalEntries('p_1', [], [
        {
          ...quiet[0],
          id: 'qled_000002',
          label: '=HYPERLINK("http://evil")',
          realized_pnl_cents: -50,
          at_ms: 3_100_000,
        },
      ]),
      new Map([
        [
          'quiet-qled_000002',
          {
            entry_id: 'quiet-qled_000002',
            tags: ['+cmd', '-flip'],
            note: '=SUM(A1:A2)',
            thesis: '@import',
            updated_at_ms: 1,
          },
        ],
      ]),
    )
    const csv = journalEntriesToCsv(entries)
    const dataLine = csv.split('\r\n')[1]
    expect(dataLine).toContain("'+cmd; -flip")
    expect(dataLine).toContain("'=SUM(A1:A2)")
    expect(dataLine).toContain("'@import")
    expect(dataLine).not.toMatch(/(^|,)=SUM/)
  })

  it('guards leading minus cells in CSV export', () => {
    const entries = annotateEntries(
      buildJournalEntries('p_1', [], [
        {
          ...quiet[0],
          id: 'qled_000003',
          label: 'profit',
          at_ms: 3_200_000,
        },
      ]),
      new Map([
        [
          'quiet-qled_000003',
          {
            entry_id: 'quiet-qled_000003',
            tags: ['-cmd'],
            note: '-2+3',
            thesis: '-thesis',
            updated_at_ms: 2,
          },
        ],
      ]),
    )
    const csv = journalEntriesToCsv(entries)
    const dataLine = csv.split('\r\n')[1]
    expect(dataLine).toContain("'-cmd")
    expect(dataLine).toContain("'-2+3")
    expect(dataLine).toContain("'-thesis")
    expect(dataLine).not.toMatch(/,-2\+3/)
    expect(dataLine).not.toMatch(/,-thesis/)
  })
})
