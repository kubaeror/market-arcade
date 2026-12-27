/** Validated bulk CSV export/import for T26 (listings/grouped selections).
 *
 * Export uses catalog names + explicit `sku,name,qty,price_usd` columns and the
 * shared `csvExportCell` formula-injection guard + `parseUsdToCents`/cents
 * helpers. Import is a strict RFC4180 parser with UTF-8/BOM/CRLF support, byte,
 * row and cell caps, per-row errors and catalog/formula validation. It only
 * produces a preview; callers apply filled fields/confirmation separately.
 */

import { centsToPlainDollar, parseUsdToCents } from './format'
import { csvExportCell, exportItemName } from './exportSanitize'
import type { SkuNameSource } from './itemNames'
import { BULK_CSV_MAX_QTY } from './bulkPresets'

export const BULK_CSV_HEADERS = ['sku', 'name', 'qty', 'price_usd'] as const
export const BULK_CSV_MAX_BYTES = 64 * 1024
export const BULK_CSV_MAX_ROWS = 200
export const BULK_CSV_MAX_CELL_CHARS = 256
export const BULK_CSV_MAX_PRICE_CENTS = 1_000_000_000
export { BULK_CSV_MAX_QTY }

const SAFE_SKU = /^[A-Za-z0-9_-]{1,96}$/
const FORMULA_PREFIX = /^[=+\-@]/

export interface BulkCsvExportRow {
  sku: string
  name?: string | null
  qty: number
  priceCents: number
}

export interface BulkCsvRow {
  sku: string
  name: string
  qty: number
  priceCents: number
}

export interface BulkCsvRowError {
  /** 0 for file/header-level errors, otherwise 1-based data row. */
  row: number
  field?: string
  message: string
}

export interface BulkCsvParseResult {
  ok: boolean
  rows: BulkCsvRow[]
  errors: BulkCsvRowError[]
  totalRows: number
  headerError?: string
}

export interface BulkCsvParseOptions {
  knownSkus?: ReadonlySet<string>
  maxRows?: number
  maxBytes?: number
  maxCellChars?: number
}

function cellText(
  value: string | number | null | undefined,
  userText: boolean,
): string {
  return csvExportCell(value, userText)
}

/** Builds a CRLF RFC4180 CSV with guarded cells from selected listing rows. */
export function buildBulkCsv(rows: readonly BulkCsvExportRow[], names?: SkuNameSource): string {
  const lines: string[] = [BULK_CSV_HEADERS.join(',')]
  for (const row of rows) {
    const qty = Math.max(0, Math.floor(Number.isFinite(row.qty) ? row.qty : 0))
    const price = Number.isFinite(row.priceCents) && row.priceCents > 0
      ? centsToPlainDollar(row.priceCents)
      : ''
    const name = exportItemName(row.sku, names, row.name)
    lines.push(
      [
        cellText(row.sku.trim(), true),
        cellText(name, true),
        cellText(qty, false),
        cellText(price, false),
      ].join(','),
    )
  }
  return lines.join('\r\n')
}

function defaultError(message: string, row = 0, field?: string): BulkCsvParseResult {
  return {
    ok: false,
    rows: [],
    errors: [{ row, field, message }],
    totalRows: 0,
  }
}

interface ParsedCsv {
  records: string[][]
  error?: string
}

/**
 * Strict RFC4180 tokenizer: quoted cells, doubled quotes, commas, CRLF/CR/LF,
 * rejects unclosed quotes, stray quotes in unquoted fields and trailing text
 * after a closing quote.
 */
function tokenizeCsv(input: string): ParsedCsv {
  const records: string[][] = []
  let row: string[] = []
  let cell = ''
  let inQuotes = false
  let quotedCell = false
  let afterClosingQuote = false
  let index = 0
  const pushCell = () => {
    row.push(cell)
    cell = ''
    quotedCell = false
    afterClosingQuote = false
  }
  const pushRow = () => {
    pushCell()
    records.push(row)
    row = []
  }
  while (index < input.length) {
    const char = input[index]!
    if (inQuotes) {
      if (char === '"') {
        if (input[index + 1] === '"') {
          cell += '"'
          index += 2
          continue
        }
        inQuotes = false
        afterClosingQuote = true
        index += 1
        continue
      }
      cell += char
      index += 1
      continue
    }
    if (afterClosingQuote) {
      if (char === ',') {
        pushCell()
        index += 1
        continue
      }
      if (char === '\r') {
        if (input[index + 1] === '\n') {
          index += 2
        } else {
          index += 1
        }
        pushRow()
        continue
      }
      if (char === '\n') {
        index += 1
        pushRow()
        continue
      }
      return { records: [], error: 'Unexpected character after closing quote.' }
    }
    if (char === '"') {
      if (cell.length > 0) {
        return { records: [], error: 'Quote inside an unquoted cell.' }
      }
      inQuotes = true
      quotedCell = true
      index += 1
      continue
    }
    if (char === ',') {
      pushCell()
      index += 1
      continue
    }
    if (char === '\r' || char === '\n') {
      if (char === '\r' && input[index + 1] === '\n') {
        index += 2
      } else {
        index += 1
      }
      pushRow()
      continue
    }
    if (char.charCodeAt(0) === 0) {
      return { records: [], error: 'CSV contains a NUL character.' }
    }
    cell += char
    index += 1
  }
  if (inQuotes) {
    return { records: [], error: 'Unclosed quoted cell.' }
  }
  if (cell.length > 0 || quotedCell || row.length > 0 || afterClosingQuote) {
    pushRow()
  }
  // A trailing line ending does not add an empty data row.
  while (records.length > 0) {
    const last = records[records.length - 1]!
    if (last.length === 1 && last[0] === '') {
      records.pop()
    } else {
      break
    }
  }
  return { records }
}

function decodeCell(value: string, field: string, maxCellChars: number, row: number): BulkCsvRowError | null {
  if (value.length > maxCellChars) {
    return {
      row,
      field,
      message: `Cell in "${field}" exceeds ${maxCellChars} characters.`,
    }
  }
  for (const char of value) {
    const code = char.charCodeAt(0)
    if ((code < 32 && code !== 9 && code !== 10 && code !== 13) || code === 127) {
      return { row, field, message: `Cell in "${field}" contains control characters.` }
    }
  }
  return null
}

/** Parses/validates imported CSV rows; never executes or mutates anything. */
export function parseBulkCsv(
  rawText: string,
  options: BulkCsvParseOptions = {},
): BulkCsvParseResult {
  const maxRows = options.maxRows ?? BULK_CSV_MAX_ROWS
  const maxBytes = options.maxBytes ?? BULK_CSV_MAX_BYTES
  const maxCellChars = options.maxCellChars ?? BULK_CSV_MAX_CELL_CHARS
  if (typeof rawText !== 'string') {
    return defaultError('CSV input must be text.')
  }
  const text = rawText.replace(/^\uFEFF/, '')
  const byteLength = new TextEncoder().encode(rawText).length
  if (byteLength > maxBytes) {
    return defaultError(`CSV file is too large (${byteLength} bytes, max ${maxBytes}).`)
  }
  if (text.trim().length === 0) {
    return defaultError('CSV file is empty.')
  }
  const tokenized = tokenizeCsv(text)
  if (tokenized.error) {
    return defaultError(tokenized.error)
  }
  const records = tokenized.records
  if (records.length === 0) {
    return defaultError('CSV file is empty.')
  }
  const header = records[0]!.map((value) => value.trim().toLowerCase())
  if (
    header.length !== BULK_CSV_HEADERS.length ||
    header.some((value, index) => value !== BULK_CSV_HEADERS[index])
  ) {
    return {
      ...defaultError(
        `CSV header must be exactly ${BULK_CSV_HEADERS.join(',')}.`,
        0,
        'header',
      ),
      headerError: `CSV header must be exactly ${BULK_CSV_HEADERS.join(',')}.`,
    }
  }
  const dataRecords = records.slice(1).filter((record) => !(record.length === 1 && record[0] === ''))
  const totalRows = dataRecords.length
  if (totalRows > maxRows) {
    return {
      ok: false,
      rows: [],
      errors: [
        {
          row: 0,
          message: `CSV contains ${totalRows} rows, max ${maxRows}.`,
        },
      ],
      totalRows,
    }
  }
  const rows: BulkCsvRow[] = []
  const errors: BulkCsvRowError[] = []
  const seenSkus = new Set<string>()
  let validRows = 0
  dataRecords.forEach((record, index) => {
    const rowNumber = index + 1
    if (record.length !== BULK_CSV_HEADERS.length) {
      errors.push({
        row: rowNumber,
        message: `Row must contain exactly ${BULK_CSV_HEADERS.length} cells.`,
      })
      return
    }
    const rowErrors: BulkCsvRowError[] = []
    BULK_CSV_HEADERS.forEach((field, fieldIndex) => {
      const cellError = decodeCell(record[fieldIndex] ?? '', field, maxCellChars, rowNumber)
      if (cellError) {
        rowErrors.push(cellError)
      }
    })
    const skuRaw = record[0] ?? ''
    const nameRaw = record[1] ?? ''
    const qtyRaw = record[2] ?? ''
    const priceRaw = record[3] ?? ''
    const sku = skuRaw.trim()
    const name = nameRaw.trim()
    if (!SAFE_SKU.test(sku)) {
      rowErrors.push({
        row: rowNumber,
        field: 'sku',
        message: 'SKU is empty or malformed (allowed letters, digits, "_" and "-").',
      })
    } else if (FORMULA_PREFIX.test(sku)) {
      rowErrors.push({
        row: rowNumber,
        field: 'sku',
        message: 'SKU starts with a spreadsheet formula character.',
      })
    }
    if (name && FORMULA_PREFIX.test(name)) {
      rowErrors.push({
        row: rowNumber,
        field: 'name',
        message: 'Name starts with a spreadsheet formula character and was rejected.',
      })
    }
    const validSkuShape = SAFE_SKU.test(sku)
    if (sku && seenSkus.has(sku)) {
      rowErrors.push({
        row: rowNumber,
        field: 'sku',
        message: `Duplicate SKU row "${sku}".`,
      })
    }
    if (sku && validSkuShape) {
      seenSkus.add(sku)
    }
    if (options.knownSkus && sku && validSkuShape && !options.knownSkus.has(sku)) {
      rowErrors.push({
        row: rowNumber,
        field: 'sku',
        message: `SKU "${sku}" is not in the catalog/current selection.`,
      })
    }
    const qtyTrimmed = qtyRaw.trim()
    let qty: number | null = null
    if (!/^\d+$/.test(qtyTrimmed)) {
      rowErrors.push({
        row: rowNumber,
        field: 'qty',
        message: 'Quantity must be a positive whole number.',
      })
    } else {
      const parsedQty = Number(qtyTrimmed)
      if (
        !Number.isSafeInteger(parsedQty) ||
        parsedQty < 1 ||
        parsedQty > BULK_CSV_MAX_QTY
      ) {
        rowErrors.push({
          row: rowNumber,
          field: 'qty',
          message: `Quantity must be between 1 and ${BULK_CSV_MAX_QTY}.`,
        })
      } else {
        qty = parsedQty
      }
    }
    let priceCents: number | null = null
    const priceTrimmed = priceRaw.trim()
    if (FORMULA_PREFIX.test(priceTrimmed) && !priceTrimmed.startsWith('-')) {
      rowErrors.push({
        row: rowNumber,
        field: 'price_usd',
        message: 'Price starts with a spreadsheet formula character.',
      })
    } else {
      const parsedPrice = parseUsdToCents(priceTrimmed)
      if (parsedPrice == null || parsedPrice > BULK_CSV_MAX_PRICE_CENTS) {
        rowErrors.push({
          row: rowNumber,
          field: 'price_usd',
          message:
            'Price must be a positive USD amount up to $10,000,000.00 with at most 2 decimals.',
        })
      } else {
        priceCents = parsedPrice
      }
    }
    if (rowErrors.length > 0) {
      errors.push(...rowErrors)
      return
    }
    if (sku && qty != null && priceCents != null) {
      rows.push({ sku, name, qty, priceCents })
      validRows += 1
    }
  })
  if (errors.length > 0) {
    return {
      ok: false,
      rows: [],
      errors,
      totalRows,
    }
  }
  return {
    ok: validRows === totalRows && totalRows > 0,
    rows,
    errors,
    totalRows,
  }
}

/** Triggers a browser download for generated CSV text (no-op outside DOM). */
export function downloadBulkCsv(filename: string, csv: string): void {
  if (typeof document === 'undefined' || typeof URL === 'undefined') {
    return
  }
  const blob = new Blob([csv], { type: 'text/csv;charset=utf-8' })
  const url = URL.createObjectURL(blob)
  const link = document.createElement('a')
  link.href = url
  link.download = filename
  link.style.display = 'none'
  document.body.appendChild(link)
  link.click()
  link.remove()
  URL.revokeObjectURL(url)
}
