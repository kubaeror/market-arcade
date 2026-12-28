import { useState, type ChangeEvent } from 'react'
import { Download, FileSpreadsheet, Play, Save, Trash2, Upload } from 'lucide-react'

import { formatApiError } from '../../api/client'
import {
  BULK_CSV_MAX_BYTES,
  BULK_CSV_MAX_ROWS,
  buildBulkCsv,
  downloadBulkCsv,
  parseBulkCsv,
  type BulkCsvExportRow,
  type BulkCsvParseResult,
  type BulkCsvRow,
} from '../../lib/bulkCsv'
import { formatUsd } from '../../lib/format'
import { lookupSkuName, resolveSkuName, type SkuNameSource } from '../../lib/itemNames'
import type { BasketTemplate, BasketTemplateLeg, BulkPresetKind } from '../../lib/bulkPresets'
import { Button } from '../ui/Button'

export interface TemplateRunLegResult {
  sku: string
  status: 'executed' | 'failed' | 'skipped' | string
  message?: string | null
}

export interface TemplateRunSummary {
  executed: number
  failed: number
  skipped: number
  details: TemplateRunLegResult[]
}

export interface BulkImportExportProps {
  mode: BulkPresetKind
  exportRows: readonly BulkCsvExportRow[]
  names?: SkuNameSource
  knownSkus: ReadonlySet<string>
  onApplyImport: (rows: BulkCsvRow[]) => void
  onExportCsv?: (csv: string, filename: string) => void
  templates?: BasketTemplate[]
  currentTemplateLegs?: BasketTemplateLeg[]
  onSaveTemplate?: (name: string) => Promise<void>
  onDeleteTemplate?: (template: BasketTemplate) => Promise<void>
  onLoadTemplate?: (template: BasketTemplate) => void
  onRunTemplate?: (template: BasketTemplate) => Promise<TemplateRunSummary>
  templateBusy?: boolean
  templateError?: unknown
}

async function fileText(file: File): Promise<string> {
  if (typeof file.text === 'function') {
    return file.text()
  }
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => resolve(String(reader.result ?? ''))
    reader.onerror = () => reject(reader.error ?? new Error('Could not read CSV file.'))
    reader.readAsText(file)
  })
}

/** T26 validated CSV export/import + saved guarded basket templates.
 * Import only fills fields after an explicit preview/apply step and templates
 * only run after a second inline confirmation; nothing auto-executes. */
export function BulkImportExport({
  mode,
  exportRows,
  names,
  knownSkus,
  onApplyImport,
  onExportCsv,
  templates,
  currentTemplateLegs,
  onSaveTemplate,
  onDeleteTemplate,
  onLoadTemplate,
  onRunTemplate,
  templateBusy = false,
  templateError = null,
}: BulkImportExportProps) {
  const [csvText, setCsvText] = useState('')
  const [parseResult, setParseResult] = useState<BulkCsvParseResult | null>(null)
  const [importNotice, setImportNotice] = useState<string | null>(null)
  const [importError, setImportError] = useState<string | null>(null)
  const [templateName, setTemplateName] = useState('')
  const [savingTemplate, setSavingTemplate] = useState(false)
  const [templateActionError, setTemplateActionError] = useState<string | null>(null)
  const [confirmTemplateId, setConfirmTemplateId] = useState<string | null>(null)
  const [confirmChecked, setConfirmChecked] = useState(false)
  const [runningTemplateId, setRunningTemplateId] = useState<string | null>(null)
  const [runResult, setRunResult] = useState<{
    template: BasketTemplate
    summary: TemplateRunSummary
  } | null>(null)
  const [loadedTemplateName, setLoadedTemplateName] = useState<string | null>(null)

  const runParse = (text: string) => {
    const result = parseBulkCsv(text, { knownSkus })
    setParseResult(result)
    setImportNotice(null)
    setImportError(null)
  }

  const onFileChange = async (event: ChangeEvent<HTMLInputElement>) => {
    const file = event.target.files?.[0]
    if (!file) {
      return
    }
    if (file.size > BULK_CSV_MAX_BYTES) {
      setCsvText('')
      setImportNotice(null)
      setImportError(null)
      setParseResult({
        ok: false,
        rows: [],
        errors: [
          {
            row: 0,
            message: `CSV file is too large (${file.size} bytes, max ${BULK_CSV_MAX_BYTES}).`,
          },
        ],
        totalRows: 0,
      })
      event.target.value = ''
      return
    }
    try {
      const text = await fileText(file)
      setCsvText(text)
      runParse(text)
    } catch (error) {
      setImportError(formatApiError(error))
    } finally {
      event.target.value = ''
    }
  }

  const exportCsv = () => {
    if (exportRows.length === 0) {
      return
    }
    const csv = buildBulkCsv(exportRows, names)
    const filename = `vault-bulk-${mode === 'listing' ? 'listings' : 'vault-sell'}.csv`
    if (onExportCsv) {
      onExportCsv(csv, filename)
    } else {
      downloadBulkCsv(filename, csv)
    }
  }

  const applyImport = () => {
    if (!parseResult?.ok || parseResult.rows.length === 0) {
      return
    }
    onApplyImport(parseResult.rows)
    setImportNotice(
      `Applied ${parseResult.rows.length} imported row${parseResult.rows.length === 1 ? '' : 's'} to modal fields. Review them and confirm the action — nothing was executed.`,
    )
  }

  const saveTemplate = async () => {
    const name = templateName.trim()
    if (!name || !onSaveTemplate || savingTemplate || !currentTemplateLegs?.length) {
      return
    }
    setSavingTemplate(true)
    setTemplateActionError(null)
    setRunResult(null)
    try {
      await onSaveTemplate(name)
      setTemplateName('')
    } catch (error) {
      setTemplateActionError(formatApiError(error))
    } finally {
      setSavingTemplate(false)
    }
  }

  const deleteTemplate = async (template: BasketTemplate) => {
    if (!onDeleteTemplate) {
      return
    }
    setTemplateActionError(null)
    setRunResult(null)
    try {
      await onDeleteTemplate(template)
      if (confirmTemplateId === template.id) {
        setConfirmTemplateId(null)
        setConfirmChecked(false)
      }
    } catch (error) {
      setTemplateActionError(formatApiError(error))
    }
  }

  const loadTemplate = (template: BasketTemplate) => {
    onLoadTemplate?.(template)
    setLoadedTemplateName(template.name)
    setRunResult(null)
  }

  const confirmRun = async (template: BasketTemplate) => {
    if (!onRunTemplate || !confirmChecked || runningTemplateId != null) {
      return
    }
    setRunningTemplateId(template.id)
    setTemplateActionError(null)
    setRunResult(null)
    try {
      const summary = await onRunTemplate(template)
      setRunResult({ template, summary })
      setConfirmTemplateId(null)
      setConfirmChecked(false)
    } catch (error) {
      setTemplateActionError(formatApiError(error))
    } finally {
      setRunningTemplateId(null)
    }
  }

  const showTemplates = templates !== undefined || onSaveTemplate !== undefined
  const shownTemplates = templates ?? []
  const errorText = templateError ? formatApiError(templateError) : null

  return (
    <section
      aria-label="Bulk CSV transfer and basket templates"
      data-testid="bulk-import-export"
      className="space-y-3 rounded-card border border-line bg-bg/40 p-2.5 text-micro"
    >
      <div className="space-y-2">
        <h3 className="flex items-center gap-1.5 font-semibold text-text2">
          <FileSpreadsheet className="size-3.5 text-lavender" aria-hidden /> CSV transfer
        </h3>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            variant="secondary"
            size="xs"
            disabled={exportRows.length === 0}
            onClick={exportCsv}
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
            onChange={(event) => setCsvText(event.target.value)}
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
            onClick={() => runParse(csvText)}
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
                <Button variant="primary" size="xs" onClick={applyImport}>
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

      {showTemplates && (
        <div
          className="space-y-2 border-t border-line/70 pt-2"
          data-testid="basket-templates"
        >
          <h3 className="font-semibold text-text2">Basket templates</h3>
          <p className="text-text3">
            Templates save guarded Market limit-sell legs. Loading only fills modal fields; running previews then executes sequentially only after you confirm, stopping on the first failed leg.
          </p>
          {currentTemplateLegs && currentTemplateLegs.length > 0 && onSaveTemplate && (
            <div className="flex flex-wrap items-end gap-2">
              <label className="block min-w-[180px] flex-1">
                <span className="mb-1 block text-[11px] font-medium text-text2">
                  Template name
                </span>
                <input
                  type="text"
                  aria-label="Basket template name"
                  value={templateName}
                  maxLength={48}
                  disabled={savingTemplate || templateBusy}
                  onChange={(event) => setTemplateName(event.target.value)}
                  placeholder="e.g. Evening case listing"
                  className="h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
                />
              </label>
              <Button
                variant="secondary"
                size="xs"
                disabled={
                  !templateName.trim() ||
                  savingTemplate ||
                  templateBusy ||
                  currentTemplateLegs.length === 0
                }
                loading={savingTemplate}
                onClick={() => void saveTemplate()}
                leftIcon={<Save className="size-3" aria-hidden />}
              >
                Save template
              </Button>
              <span className="num text-text3">
                {currentTemplateLegs.length}/10 legs staged
              </span>
            </div>
          )}
          {(errorText || templateActionError) && (
            <p role="alert" className="text-loss">
              {errorText ?? templateActionError}
            </p>
          )}
          {loadedTemplateName && (
            <p role="status" data-testid="template-loaded-note" className="text-text2">
              Loaded “{loadedTemplateName}” into fields — review and confirm the modal action.
            </p>
          )}
          {shownTemplates.length === 0 ? (
            <p className="rounded-control border border-dashed border-line px-2 py-2 text-text3">
              No saved basket templates yet.
            </p>
          ) : (
            <ul className="space-y-1.5">
              {shownTemplates.map((template) => {
                const confirming = confirmTemplateId === template.id
                const running = runningTemplateId === template.id
                return (
                  <li
                    key={template.id}
                    data-testid="basket-template"
                    className="rounded-control border border-line bg-bg/50 p-2"
                  >
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <div className="min-w-0">
                        <p className="truncate font-semibold text-text">{template.name}</p>
                        <p className="num text-text3">
                          {template.legs.length} leg{template.legs.length === 1 ? '' : 's'} ·{' '}
                          {template.legs
                            .slice(0, 3)
                            .map(
                              (leg) =>
                                `${resolveSkuName(leg.sku, names)} ×${leg.qty} @ ${formatUsd(leg.price_cents)}`,
                            )
                            .join(' · ')}
                          {template.legs.length > 3 ? ' …' : ''}
                        </p>
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        <Button
                          variant="secondary"
                          size="xs"
                          disabled={templateBusy || running}
                          onClick={() => loadTemplate(template)}
                        >
                          Load template
                        </Button>
                        <Button
                          variant="secondary"
                          size="xs"
                          disabled={!onRunTemplate || templateBusy || running}
                          onClick={() => {
                            setConfirmTemplateId(confirming ? null : template.id)
                            setConfirmChecked(false)
                            setTemplateActionError(null)
                            setRunResult(null)
                          }}
                          leftIcon={<Play className="size-3" aria-hidden />}
                        >
                          Run template
                        </Button>
                        {onDeleteTemplate && (
                          <Button
                            variant="ghost"
                            size="xs"
                            aria-label={`Delete template ${template.name}`}
                            disabled={templateBusy || running}
                            onClick={() => void deleteTemplate(template)}
                            leftIcon={<Trash2 className="size-3" aria-hidden />}
                          >
                            Delete
                          </Button>
                        )}
                      </div>
                    </div>
                    {confirming && (
                      <div
                        data-testid="template-confirm"
                        className="mt-2 space-y-1.5 rounded-control border border-warn/30 bg-warn/[0.06] p-2"
                      >
                        <p className="text-warn">
                          Run “{template.name}” sequentially? Each of {template.legs.length} leg
                          {template.legs.length === 1 ? '' : 's'} is previewed and then submitted as a live Market limit sell order; execution stops at the first failure and reports per-leg results.
                        </p>
                        <label className="flex items-center gap-1.5 text-text2">
                          <input
                            type="checkbox"
                            checked={confirmChecked}
                            onChange={(event) => setConfirmChecked(event.target.checked)}
                            className="size-3.5 accent-lavender"
                          />
                          I reviewed the template and confirm sequential execution.
                        </label>
                        <div className="flex flex-wrap items-center gap-1.5">
                          <Button
                            variant="primary"
                            size="xs"
                            disabled={!confirmChecked || running || templateBusy}
                            loading={running}
                            onClick={() => void confirmRun(template)}
                          >
                            Confirm run template
                          </Button>
                          <Button
                            variant="ghost"
                            size="xs"
                            disabled={running}
                            onClick={() => {
                              setConfirmTemplateId(null)
                              setConfirmChecked(false)
                            }}
                          >
                            Cancel run
                          </Button>
                        </div>
                      </div>
                    )}
                  </li>
                )
              })}
            </ul>
          )}
          {runResult && (
            <div
              role="status"
              data-testid="template-run-result"
              className="rounded-control border border-line bg-bg/50 p-2"
            >
              <p className="font-semibold text-text">
                Template “{runResult.template.name}”: executed {runResult.summary.executed} · failed{' '}
                {runResult.summary.failed} · skipped {runResult.summary.skipped}
              </p>
              <ul className="mt-1 space-y-0.5">
                {runResult.summary.details.map((detail, index) => (
                  <li key={`${detail.sku}:${index}`} className="text-text2">
                    <span>{resolveSkuName(detail.sku, names)}</span> · {detail.status}
                    {detail.message ? ` — ${detail.message}` : ''}
                  </li>
                ))}
              </ul>
            </div>
          )}
        </div>
      )}
    </section>
  )
}
