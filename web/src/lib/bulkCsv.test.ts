import { describe, expect, it } from 'vitest'

import {
  BULK_CSV_HEADERS,
  BULK_CSV_MAX_BYTES,
  BULK_CSV_MAX_CELL_CHARS,
  BULK_CSV_MAX_QTY,
  BULK_CSV_MAX_ROWS,
  buildBulkCsv,
  parseBulkCsv,
} from './bulkCsv'

const names = new Map([
  ['crate-4669_stack', 'CS20 Case'],
  ['skin-ak-redline_ft_normal', 'AK-47 | Redline, "Redline"'],
])

describe('bulkCsv export', () => {
  it('exports exact sku/name/qty/price_usd columns with catalog names, CRLF and formula guard', () => {
    const csv = buildBulkCsv(
      [
        { sku: 'crate-4669_stack', qty: 4, priceCents: 150 },
        { sku: 'skin-ak-redline_ft_normal', name: '=HYPERLINK("http://evil")', qty: 2, priceCents: 1_200 },
      ],
      names,
    )
    const lines = csv.split('\r\n')
    expect(lines[0]).toBe(BULK_CSV_HEADERS.join(','))
    expect(lines[1]).toBe('crate-4669_stack,CS20 Case,4,1.50')
    // Formula-leading user text is guarded with a leading apostrophe and quoted.
    expect(lines[2]).toContain("'=HYPERLINK")
    expect(lines[2]).toContain(',2,12.00')
  })

  it('round-trips a valid export through the strict parser with BOM, CRLF and quoted cells', () => {
    const csv = buildBulkCsv(
      [
        { sku: 'crate-4669_stack', qty: 4, priceCents: 150 },
        { sku: 'skin-ak-redline_ft_normal', qty: 2, priceCents: 1_200 },
      ],
      names,
    )
    const parsed = parseBulkCsv(`\uFEFF${csv}`, {
      knownSkus: new Set(['crate-4669_stack', 'skin-ak-redline_ft_normal']),
    })
    expect(parsed.errors).toEqual([])
    expect(parsed.ok).toBe(true)
    expect(parsed.rows).toEqual([
      { sku: 'crate-4669_stack', name: 'CS20 Case', qty: 4, priceCents: 150 },
      {
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline, "Redline"',
        qty: 2,
        priceCents: 1_200,
      },
    ])
  })
})

describe('bulkCsv import validation', () => {
  const header = BULK_CSV_HEADERS.join(',')

  it('reports per-row errors for zero/negative/overflow/unsafe prices, qty and duplicate SKUs', () => {
    const csv = [
      header,
      'crate-4669_stack,CS20 Case,4,0.00',
      'skin-b,Case B,2,-5.00',
      'skin-c,Case C,0,1.00',
      `skin-d,Case D,${BULK_CSV_MAX_QTY + 1},1.00`,
      'skin-e,Case E,999999999999999999999,1.00',
      'skin-f,Case F,1,1.999',
      'crate-4669_stack,CS20 Case,4,1.50',
      'crate-4669_stack,CS20 Case again,4,1.50',
      'skin-g,=CMD|calc,1,1.00',
      'skin-h,Price Overflow,1,10000000.01',
    ].join('\r\n')
    const result = parseBulkCsv(csv)
    expect(result.ok).toBe(false)
    expect(result.rows).toEqual([])
    const errorRows = [...new Set(result.errors.map((error) => error.row))]
    expect(errorRows).toEqual([1, 2, 3, 4, 5, 6, 7, 8, 9, 10])
    expect(result.errors.some((error) => /price/i.test(error.message))).toBe(true)
    expect(result.errors.some((error) => /quantity|qty/i.test(error.message))).toBe(true)
    expect(result.errors.some((error) => /duplicate/i.test(error.message))).toBe(true)
    expect(result.errors.some((error) => /formula|spreadsheet/i.test(error.message))).toBe(true)
  })

  it('tracks duplicate SKUs even when the first row failed another field', () => {
    const csv = [
      header,
      'crate-4669_stack,CS20 Case,2,0.00',
      'crate-4669_stack,CS20 Case,2,1.50',
    ].join('\r\n')
    const result = parseBulkCsv(csv)
    expect(result.ok).toBe(false)
    expect(result.errors.some((error) => error.row === 1 && /price/i.test(error.message))).toBe(
      true,
    )
    expect(result.errors.some((error) => error.row === 2 && /duplicate/i.test(error.message))).toBe(
      true,
    )
  })

  it('rejects unknown catalog SKUs when knownSkus is supplied and otherwise rejects malformed SKU cells', () => {
    const csv = [
      header,
      'skin-unknown_ft_normal,Unknown,1,1.00',
      'bad sku!,Bad,1,1.00',
      '=EVIL,Formula sku,1,1.00',
    ].join('\r\n')
    const result = parseBulkCsv(csv, { knownSkus: new Set(['crate-4669_stack']) })
    expect(result.ok).toBe(false)
    expect(result.errors).toHaveLength(3)
    // Known SKU passes validation; unknown/malformed/formula SKUs error.
    const unknownOnly = parseBulkCsv(`${header}\r\nskin-unknown_ft_normal,Unknown,1,1.00`, {
      knownSkus: new Set(['crate-4669_stack']),
    })
    expect(unknownOnly.errors[0]?.message).toMatch(/catalog|unknown/i)
    const malformedOnly = parseBulkCsv(`${header}\r\nbad sku!,Bad,1,1.00`)
    expect(malformedOnly.errors[0]?.message).toMatch(/SKU/i)
  })

  it('handles quoted cells with commas, quotes, newlines and strict RFC4180 errors', () => {
    const valid = `${header}\r\ncrate-4669_stack,"CS20 Case, ""Deluxe""",2,1.50`
    const ok = parseBulkCsv(valid)
    expect(ok.ok).toBe(true)
    expect(ok.rows[0]?.name).toBe('CS20 Case, "Deluxe"')

    const unclosed = `${header}\r\ncrate-4669_stack,"CS20 Case,2,1.50`
    expect(parseBulkCsv(unclosed).ok).toBe(false)
    const badHeader = 'sku,qty,price_usd\r\ncrate-4669_stack,2,1.50'
    expect(parseBulkCsv(badHeader).ok).toBe(false)
    const extraCells = `${header}\r\ncrate-4669_stack,CS20 Case,2,1.50,EXTRA`
    expect(parseBulkCsv(extraCells).ok).toBe(false)
  })

  it('enforces file byte, row and cell caps', () => {
    const huge = `\uFEFF${header}\r\n${'x'.repeat(BULK_CSV_MAX_BYTES)}`
    const hugeResult = parseBulkCsv(huge)
    expect(hugeResult.ok).toBe(false)
    expect(hugeResult.errors[0]?.row).toBe(0)

    const tooManyRows = [
      header,
      ...Array.from({ length: BULK_CSV_MAX_ROWS + 1 }, (_, index) => `sku-${index},Item ${index},1,1.00`),
    ].join('\r\n')
    const rowsResult = parseBulkCsv(tooManyRows)
    expect(rowsResult.ok).toBe(false)
    expect(rowsResult.errors.some((error) => /row|rows/i.test(error.message))).toBe(true)

    const longName = `${header}\r\ncrate-4669_stack,${'n'.repeat(BULK_CSV_MAX_CELL_CHARS + 1)},1,1.00`
    const cellResult = parseBulkCsv(longName)
    expect(cellResult.ok).toBe(false)
    expect(cellResult.errors[0]?.message).toMatch(/cell|length|characters/i)
  })
})
