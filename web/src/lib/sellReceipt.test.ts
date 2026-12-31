import { describe, expect, it } from 'vitest'

import type {
  BuybackLineQuote,
  BuybackPreviewResponse,
  BuybackResultResponse,
} from '../api/types'
import type { SellCandidate } from './sell'
import { buildReceiptLines } from './sellReceipt'

function candidate(
  overrides: Partial<SellCandidate> & {
    key: string
    kind: 'instance' | 'stack'
    id: string
    sku: string
  },
): SellCandidate {
  return {
    name: '',
    variantLine: '',
    image: '',
    rarityColor: '',
    available: 1,
    locked: false,
    status: 'available',
    unitValueCents: 0,
    ...overrides,
  }
}

function previewLine(overrides: Partial<BuybackLineQuote> = {}): BuybackLineQuote {
  return {
    index: 0,
    kind: 'instance',
    instance_id: 'inst_1',
    sku: 'skin-a',
    display_name: 'Skin A',
    qty: 1,
    unit_price_cents: 100,
    line_total_cents: 100,
    retail_sale_cents: 150,
    intake_state: 'open',
    category_state: 'open',
    ...overrides,
  }
}

function preview(lines: BuybackLineQuote[]): BuybackPreviewResponse {
  return {
    revision: 1,
    world_time_ms: 0,
    lines,
    total_cents: 0,
    item_count: lines.length,
    quota: {} as BuybackPreviewResponse['quota'],
    reserve_cents: 0,
    reserve_after_cents: 0,
    balance_cents: 0,
    quota_reset_at_ms: null,
  }
}

function result(overrides: Partial<BuybackResultResponse> = {}): BuybackResultResponse {
  return {
    revision: 1,
    world_time_ms: 0,
    sold_instances: [],
    sold_stacks: [],
    total_cents: 0,
    balance_after_cents: 0,
    reserve_after_cents: 0,
    ledger_entry_id: 1,
    quota: {} as BuybackResultResponse['quota'],
    message: 'Sold',
    ...overrides,
  }
}

describe('buildReceiptLines', () => {
  it('aggregates sold instances and stacks with preview display names and totals', () => {
    const lines = buildReceiptLines(
      result({
        sold_instances: ['inst_1', 'inst_2'],
        sold_stacks: [
          { sku: 'case-b', qty: 3, unit_price_cents: 10, total_cents: 30 },
        ],
      }),
      [
        candidate({ key: 'instance:inst_1', kind: 'instance', id: 'inst_1', sku: 'skin-a', name: 'Skin A' }),
        candidate({ key: 'instance:inst_2', kind: 'instance', id: 'inst_2', sku: 'skin-a', name: 'Skin A' }),
        candidate({ key: 'stack:stk_1', kind: 'stack', id: 'stk_1', sku: 'case-b', name: 'Case B' }),
      ],
      preview([
        previewLine({ instance_id: 'inst_1', display_name: 'Skin A (FN)', line_total_cents: 150 }),
        previewLine({ index: 1, instance_id: 'inst_2', display_name: 'Skin A (FN)', line_total_cents: 170 }),
      ]),
    )

    expect(lines).toEqual([
      { name: 'Skin A (FN)', qty: 2, totalCents: 320 },
      { name: 'Case B', qty: 3, totalCents: 30 },
    ])
  })

  it('leaves totals null when preview is null and falls back to candidate names', () => {
    const lines = buildReceiptLines(
      result({
        sold_instances: ['inst_1'],
        sold_stacks: [
          { sku: 'skin-a', qty: 2, unit_price_cents: 10, total_cents: 20 },
          { sku: 'case-b', qty: 4, unit_price_cents: 5, total_cents: 20 },
        ],
      }),
      [
        candidate({ key: 'instance:inst_1', kind: 'instance', id: 'inst_1', sku: 'skin-a', name: 'Skin A' }),
        candidate({ key: 'stack:stk_1', kind: 'stack', id: 'stk_1', sku: 'case-b', name: 'Case B' }),
      ],
      null,
    )

    expect(lines).toEqual([
      { name: 'Skin A', qty: 3, totalCents: null },
      { name: 'Case B', qty: 4, totalCents: 20 },
    ])
  })

  it('uses preview data for unknown instances and skips unresolvable refs', () => {
    const lines = buildReceiptLines(
      result({ sold_instances: ['inst_x', 'inst_unknown'] }),
      [],
      preview([
        previewLine({
          instance_id: 'inst_x',
          sku: 'skin-z',
          display_name: 'Preview Skin',
          line_total_cents: 99,
        }),
      ]),
    )

    expect(lines).toEqual([{ name: 'Preview Skin', qty: 1, totalCents: 99 }])
  })
})
