import { useState, type ChangeEvent } from 'react'

import { formatApiError } from '../../api/client'
import {
  BULK_CSV_MAX_BYTES,
  buildBulkCsv,
  downloadBulkCsv,
  parseBulkCsv,
  type BulkCsvExportRow,
  type BulkCsvParseResult,
  type BulkCsvRow,
} from '../../lib/bulkCsv'
import type { BasketTemplate, BasketTemplateLeg, BulkPresetKind } from '../../lib/bulkPresets'
import type { SkuNameSource } from '../../lib/itemNames'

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

export function useBulkImportExport({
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

  const toggleRunConfirm = (template: BasketTemplate, confirming: boolean) => {
    setConfirmTemplateId(confirming ? null : template.id)
    setConfirmChecked(false)
    setTemplateActionError(null)
    setRunResult(null)
  }

  const cancelRunConfirm = () => {
    setConfirmTemplateId(null)
    setConfirmChecked(false)
  }

  const showTemplates = templates !== undefined || onSaveTemplate !== undefined
  const shownTemplates = templates ?? []
  const errorText = templateError ? formatApiError(templateError) : null

  return {
    csvText,
    setCsvText,
    parseResult,
    importNotice,
    importError,
    templateName,
    setTemplateName,
    savingTemplate,
    templateActionError,
    confirmTemplateId,
    confirmChecked,
    setConfirmChecked,
    runningTemplateId,
    runResult,
    loadedTemplateName,
    runParse,
    onFileChange,
    exportCsv,
    applyImport,
    saveTemplate,
    deleteTemplate,
    loadTemplate,
    confirmRun,
    toggleRunConfirm,
    cancelRunConfirm,
    showTemplates,
    shownTemplates,
    errorText,
    templateBusy,
    currentTemplateLegs,
    onSaveTemplate,
    onDeleteTemplate,
    onRunTemplate,
  }
}
