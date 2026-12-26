import { describe, expect, it } from 'vitest'

import type { QuietLedgerEntry, RewardDef, TapeEntry } from '../api/types'
import { lotTitle } from './actorLabels'
import {
  JOURNAL_CSV_HEADER,
  buildJournalEntries,
  journalEntriesToCsv,
} from './journal'
import { formatPredictionParam } from './predictions'
import { choiceConsequenceHints, formatReward } from './quests'
import { buildReplayEvents } from './replay'
import { cardFromInventoryEntry } from './skinCard'
import { stickerScrapeErrorMessage } from './stickerScrapeErrors'
import { ApiError } from '../api/client'
import { cardFromInventoryItem } from './trade'

const NAMES = new Map<string, string>([
  ['crate-4669_stack', 'CS20 Case'],
  ['sticker-34_stack', 'Sticker | Banana'],
  ['skin-ak47-redline_ft_normal', 'AK-47 | Redline (Field-Tested)'],
])

function tape(overrides: Partial<TapeEntry> = {}): TapeEntry {
  return {
    id: 1,
    world_time_ms: 2_000_000,
    sku: 'crate-4669_stack',
    qty: 2,
    unit_price_cents: 500,
    gross_cents: 1_000,
    venue: 'market',
    buyer_id: 'p_1',
    seller_id: 'bot_1',
    side: 'buy',
    big_print: true,
    fee_cents: 0,
    ...overrides,
  }
}

describe('P1 naming helpers', () => {
  it('builds replay event labels with catalog names when provided', () => {
    const events = buildReplayEvents({
      tape: [tape({ id: 1, big_print: true, sku: 'crate-4669_stack' })],
      ownTape: [tape({ id: 2, big_print: false, sku: 'sticker-34_stack' })],
      profileId: 'p_1',
      names: NAMES,
    })
    expect(events.find((event) => event.kind === 'big_print')?.label).toBe(
      'Big print · CS20 Case',
    )
    expect(events.find((event) => event.kind === 'own_trade')?.label).toBe(
      'Your fill · Sticker | Banana',
    )
    expect(events.map((event) => event.label).join(' ')).not.toContain('Container #4669')
  })

  it('resolves lot titles through a name map or catalog lookup', () => {
    const base = {
      id: 'bundle_bot_0001',
      kind: 'bundle_buy_now' as const,
      title: '',
      item_count: 2,
      created_at_ms: 1,
    }
    const withNames = lotTitle(
      {
        ...base,
        items: [
          { sku: 'crate-4669_stack', qty: 1, fvm_cents: 500 },
          { sku: 'sticker-34_stack', qty: 1, fvm_cents: 50 },
        ],
      },
      NAMES,
    )
    expect(withNames).toBe('CS20 Case bundle')
    const withLookup = lotTitle(
      {
        ...base,
        item_count: 1,
        items: [{ sku: 'crate-4669_stack', qty: 1, fvm_cents: 500 }],
      },
      { lookup: new Map([['crate-4669_stack', { name: 'CS20 Case' } as never]]) },
    )
    expect(withLookup).toBe('CS20 Case')
    const unknown = lotTitle({
      ...base,
      items: [{ sku: 'crate-999999_stack', qty: 1, fvm_cents: 500 }],
    })
    expect(unknown).toBe('Container #999999 bundle')
  })

  it('formats prediction resolver SKU params with catalog names', () => {
    expect(formatPredictionParam('sku', 'crate-4669_stack', NAMES)).toBe('CS20 Case')
    expect(formatPredictionParam('sku', 'crate-4669_stack')).toBe('Container #4669')
    expect(formatPredictionParam('category', 'cases_capsules', NAMES)).toBe('Cases & Capsules')
  })

  it('formats quest loot rewards with loot_name or catalog names and never raw slugs', () => {
    const withLootName = {
      kind: 'loot',
      loot: {
        sku: 'crate-4669_stack',
        quantity: 1,
        loot_name: 'CS20 Case',
        note: 'Weekly crate.',
      },
    } satisfies RewardDef
    expect(formatReward(withLootName, {}).label).toBe('1× CS20 Case')
    expect(formatReward(withLootName, {}).detail).toBe('Weekly crate.')

    const lookupReward: RewardDef = {
      kind: 'loot',
      loot: { sku: 'sticker-34_stack', quantity: 2 },
    }
    expect(formatReward(lookupReward, {}, NAMES).label).toBe('2× Sticker | Banana')

    const fallback = formatReward(lookupReward, {})
    expect(fallback.label).not.toContain('sticker-34')
    expect(fallback.label).not.toContain('sticker 34')
    expect(fallback.label).toContain('Sticker #34')

    const hints = choiceConsequenceHints(
      {
        id: 'c1',
        prompt: 'Pick',
        journal: 'Picked.',
        effects: [{ kind: 'reward', reward: withLootName }],
      },
      {},
      NAMES,
    )
    expect(hints[0]).toContain('1× CS20 Case')
  })

  it('puts catalog item names in journal summaries and CSV rows with a technical sku column', () => {
    const entries = buildJournalEntries(
      'p_1',
      [tape({ sku: 'crate-4669_stack' })],
      [],
      NAMES,
    )
    expect(entries).toHaveLength(1)
    expect(entries[0].summary).toBe('Bought 2 × CS20 Case on market')
    expect(entries[0].summary).not.toContain('Container #4669')

    expect(JOURNAL_CSV_HEADER).toContain('item_name')
    expect(JOURNAL_CSV_HEADER).toContain('sku')
    const csv = journalEntriesToCsv([{ ...entries[0], tags: [], note: '', thesis: '' }])
    const [header, row] = csv.split('\r\n')
    const columns = header.split(',')
    const cells = row.split(',')
    expect(cells[columns.indexOf('item_name')]).toBe('CS20 Case')
    expect(cells[columns.indexOf('sku')]).toBe('crate-4669_stack')
  })

  it('accepts explicit sticker names in scrape error copy', () => {
    const text = stickerScrapeErrorMessage(
      new ApiError(500, 'unknown_code', 'failed'),
      {
        entry: {
          name: 'AK-47 | Redline',
          base_name: 'AK-47 | Redline',
          sku: 'skin-ak47-redline_ft_normal',
          base_id: 'skin-ak47-redline',
        },
        stickerSku: 'sticker-34_stack',
        stickerName: 'Sticker | Banana',
        slot: 0,
      },
    )
    expect(text).toBe(
      'Could not scrape Sticker | Banana from slot 1 of AK-47 | Redline. Refresh the item and try again.',
    )
  })

  it('does not copy raw sticker SKU ids into card sticker fallbacks', () => {
    const item = {
      kind: 'instance',
      id: 'inst_1',
      instance_id: 'inst_1',
      sku: 'skin-ak47-redline_ft_normal',
      base_id: 'skin-ak47-redline',
      name: 'AK-47 | Redline',
      base_name: 'AK-47 | Redline',
      image: '',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rarity_classified',
      rarity_name: 'Classified',
      rarity_color: '#d32ce6',
      collection: 'collection_1',
      collection_name: 'Collection',
      qty: 1,
      float_micro: 100,
      wear: 'ft',
      wear_name: 'Field-Tested',
      edition: 'normal',
      pattern_label: null,
      pattern_tier: null,
      stickers: [{ slot: 0, sticker_sku: 'sticker-34_stack', cost_basis_cents: 50, applied_at_ms: 1 }],
      locked: false,
      lock_kind: null,
      unlock_at_ms: null,
      escrow_order_id: null,
      status: 'available',
      cost_basis_cents: 500,
      unit_cost_cents: 500,
      value_cents: 600,
      unit_value_cents: 600,
      pnl_cents: 100,
      acquired_at_ms: 1,
      source: 'vault',
      locker_id: null,
      effective_locker_id: null,
      tags: [],
      provenance_eligible: false,
    } as unknown as Parameters<typeof cardFromInventoryEntry>[0]
    expect(cardFromInventoryEntry(item).stickers[0].name).not.toBe('sticker-34_stack')
    expect(cardFromInventoryEntry(item).stickers[0].name).toContain('Sticker')
    expect(cardFromInventoryItem(item).stickers[0].name).not.toBe('sticker-34_stack')
  })

  it('uses resolved summary rows for quiet history line names', async () => {
    const { quietInstanceLineLabels } = await import('./quiet')
    const entry = {
      give_instance_summaries: [
        {
          instance_id: 'inst_1',
          sku: 'skin-ak47-redline_ft_normal',
          display_name: 'AK-47 | Redline (Field-Tested)',
          qty: 1,
        },
      ],
      receive_instance_summaries: [],
    } as unknown as QuietLedgerEntry
    expect(quietInstanceLineLabels(entry, 'give', NAMES)).toEqual([
      'AK-47 | Redline (Field-Tested) ×1',
    ])
  })
})
