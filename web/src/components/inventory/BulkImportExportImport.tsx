import type { ChangeEvent } from 'react'
import { Download, FileSpreadsheet, Upload } from 'lucide-react'

import {
  BULK_CSV_MAX_BYTES,
  BULK_CSV_MAX_ROWS,
  type BulkCsvExportRow,
  type BulkCsvParseResult,
} from '../../lib/bulkCsv'
import { formatUsd } from '../../lib/format'
import { lookupSkuName, resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import { Button } from '../ui/Button'

export function BulkImportExportImport({
  exportRows,
  names,
  csvText,
  onCsvTextChange,
  parseResult,
  importError,
  importNotice,
  onFileChange,
  onPreview,
  onExport,
  onApplyImport,
}: {
  exportRows: readonly BulkCsvExportRow[]
  names?: SkuNameSource
  csvText: string
  onCsvTextChange: (value: string) => void
  parseResult: BulkCsvParseResult | null
  importError: string | null
  importNotice: string | null
  onFileChange: (event: ChangeEvent<HTMLInputElement>) => void
  onPreview: () => void
  onExport: () => void
  onApplyImport: () => void
}) {
  return (
    <div className="space-y-2">
      <h3 className="flex items-center gap-1.5 font-semibold text-text2">
        <FileSpreadsheet className="size-3.5 text-lavender" aria-hidden /> CSV transfer
      </h3>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="xs"
          disabled={exportRows.length === 0}
          onClick={onExport}
          leftIcon={<Download className="size-3" aria-hidden />}
        >
          Export selected CSV
        </Button>
        <label className="inline-flex items-center gap-1.5 text-text3">
          <Upload className="size-3" aria-hidden />
          <span>Import CSV file</span>
          <input
            type="file"
            accept=".csv,text/csv"
            aria-label="Import CSV file"
            onChange={(event) => void onFileChange(event)}
            className="max-w-[190px] text-[11px] text-text2 file:mr-1.5 file:rounded file:border file:border-line file:bg-raised file:px-1.5 file:py-0.5 file:text-[11px] file:text-text2"
          />
        </label>
      </div>
      <label className="block">
        <span className="mb-1 block text-[11px] font-medium text-text2">
          Or paste CSV text (preview first)
        </span>
        <textarea
          aria-label="CSV text"
          value={csvText}
          onChange={(event) => onCsvTextChange(event.target.value)}
          rows={2}
          placeholder={`${'sku,name,qty,price_usd'}\n`}
          className="w-full rounded-control border border-line bg-bg/70 px-2 py-1.5 font-mono text-[11px] text-text outline-none focus:border-purple/60"
        />
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="xs"
          disabled={csvText.trim().length === 0}
          onClick={onPreview}
        >
          Preview import
        </Button>
        <span className="text-text3">
          UTF-8/BOM/CRLF · max {BULK_CSV_MAX_ROWS} rows · {Math.round(BULK_CSV_MAX_BYTES / 1024)} KiB · import never executes.
        </span>
      </div>
      {importError && (
        <p role="alert" className="text-loss">
          {importError}
        </p>
      )}
      {parseResult && (
        <div className="space-y-1.5" data-testid="bulk-csv-preview">
          {parseResult.errors.length > 0 && (
            <div
              role="alert"
              data-testid="bulk-csv-errors"
              className="rounded-control border border-loss/30 bg-loss/8 px-2 py-1.5 text-loss"
            >
              <p className="font-semibold">
                CSV has {parseResult.errors.length} validation error
                {parseResult.errors.length === 1 ? '' : 's'} — fix the file and preview again.
              </p>
              <ul className="mt-1 list-disc space-y-0.5 pl-4">
                {parseResult.errors.map((error, index) => (
                  <li key={`${error.row}:${error.field ?? ''}:${index}`}>
                    {error.row > 0 ? `Row ${error.row}` : 'File'}
                    {error.field ? ` (${error.field})` : ''}: {error.message}
                  </li>
                ))}
              </ul>
            </div>
          )}
          {parseResult.ok && parseResult.rows.length > 0 && (
            <div className="space-y-1.5">
              <div className="overflow-x-auto rounded-control border border-line">
                <table className="w-full text-left text-[11px]">
                  <thead className="bg-raised/60 text-text3">
                    <tr>
                      <th className="px-2 py-1 font-medium">Item</th>
                      <th className="px-2 py-1 font-medium">Qty</th>
                      <th className="px-2 py-1 text-right font-medium">Price</th>
                    </tr>
                  </thead>
                  <tbody>
                    {parseResult.rows.map((row) => (
                      <tr key={row.sku} className="border-t border-line/70">
                        <td className="px-2 py-1 text-text">
                          {lookupSkuName(names, row.sku) ??
                            (row.name.trim() || resolveSkuName(row.sku, names))}
                        </td>
                        <td className="num px-2 py-1 text-text2">{row.qty}</td>
                        <td className="num px-2 py-1 text-right text-profit">
                          {formatUsd(row.priceCents)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
              <Button variant="primary" size="xs" onClick={onApplyImport}>
                Apply {parseResult.rows.length} valid row
                {parseResult.rows.length === 1 ? '' : 's'} to fields
              </Button>
            </div>
          )}
          {!parseResult.ok && parseResult.errors.length === 0 && (
            <p role="alert" className="text-loss">
              CSV could not be imported.
            </p>
          )}
          {importNotice && (
            <p role="status" data-testid="bulk-csv-import-note" className="text-profit">
              {importNotice}
            </p>
          )}
        </div>
      )}
    </div>
  )
}
