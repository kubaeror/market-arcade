import { useCallback, useEffect, useMemo, useState } from 'react'
import { AlertTriangle, ListChecks, RefreshCw, Store } from 'lucide-react'
import { useQueries, useQueryClient } from '@tanstack/react-query'

import { formatApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type {
  BasketExecuteResponse,
  BasketLegPreview,
  BasketPreviewResponse,
  BasketRequest,
  EngineErrorInfo,
  InventoryItem,
  OrderView,
  TradeView,
} from '../../api/types'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useProfilePreferencesState, useUpdateProfilePreferences } from '../../hooks/profilePreferences'
import { useWorldNow } from '../../hooks/useWorldNow'
import {
  applyPriceOffsetCents,
  capGroupQty,
  createPreferenceId,
  filterBySkuFilters,
  formatPriceOffsetPercent,
  parsePriceOffsetPercent,
  sortBulkGroups,
  validateProfilePreferences,
  type BasketTemplate,
  type BasketTemplateLeg,
  type BulkPreset,
  type BulkSortDir,
} from '../../lib/bulkPresets'
import { centsToInput, formatQty, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import { invalidateItemSystems } from '../../lib/invalidation'
import { orderStatusLabel } from '../../lib/enumLabels'
import {
  MAX_BULK_LIST_LEGS,
  buildBulkListingLeg,
  buildBulkListingModel,
  bulkListingProceedsCents,
  chunkBulkListing,
  describeExcludedBulkListing,
  type BulkListingRow,
} from '../../lib/marketListing'
import { BulkImportExport, type TemplateRunSummary } from '../inventory/BulkImportExport'
import { BulkPresetBar, type BulkPresetConfig, type BulkSortOption } from '../inventory/BulkPresetBar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

export interface BulkListMarketModalProps {
  open: boolean
  onClose: () => void
  entries: InventoryItem[]
  worldTimeMs?: number
}

interface BulkListPreviewResult {
  chunks: BasketPreviewResponse[]
  legsBySku: Map<string, BasketLegPreview>
  totalProceedsCents: number
  totalFeesCents: number
  failureCount: number
}

interface BulkRowResult {
  status: string
  error: EngineErrorInfo | null
  order: OrderView | null
  trades: TradeView[]
}

function mergePreviewResponses(
  chunks: BasketPreviewResponse[],
  requests: Array<{ request: BasketRequest }>,
): BulkListPreviewResult {
  const legsBySku = new Map<string, BasketLegPreview>()
  let totalProceedsCents = 0
  let totalFeesCents = 0
  let failureCount = 0
  chunks.forEach((response, chunkIndex) => {
    const requestLegs = requests[chunkIndex]?.request.legs ?? []
    response.legs.forEach((leg, index) => {
      const sku = leg.sku ?? requestLegs[index]?.sku ?? ''
      if (sku) {
        legsBySku.set(sku, leg)
      }
    })
    totalProceedsCents += response.total_estimated_proceeds_cents
    totalFeesCents += response.total_fees_cents
    failureCount += response.failure_count
  })
  return { chunks, legsBySku, totalProceedsCents, totalFeesCents, failureCount }
}

/**
 * Inventory → Market bulk listing modal (§7.1). Groups the selected inventory
 * subset by SKU (one limit sell leg per group), prefills each row from the
 * live best bid/reference, previews via the server basket endpoint (split into
 * sequential <=10-leg batches when needed) and executes sequentially with
 * per-row results. Server validation remains authoritative for prices, fees,
 * locks and fills.
 */
export function BulkListMarketModal({
  open,
  onClose,
  entries,
  worldTimeMs,
}: BulkListMarketModalProps) {
  const liveNow = useWorldNow()
  const now = worldTimeMs ?? liveNow
  const queryClient = useQueryClient()
  const toast = useToast()
  const [prices, setPrices] = useState<Record<string, string>>({})
  const [reloadNonce, setReloadNonce] = useState(0)
  const [results, setResults] = useState<Record<string, BulkRowResult>>({})
  const [submitting, setSubmitting] = useState(false)
  const [submitted, setSubmitted] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [priceOffsetPercent, setPriceOffsetPercent] = useState('')
  const [skuFilterText, setSkuFilterText] = useState('')
  const [groupQtyCapText, setGroupQtyCapText] = useState('')
  const [sortBy, setSortBy] = useState<BulkSortOption>('original')
  const [sortDir, setSortDir] = useState<BulkSortDir>('desc')
  const [rowQtyOverrides, setRowQtyOverrides] = useState<Record<string, number>>({})
  const { preferences, usable: preferencesUsable } = useProfilePreferencesState(open)
  const updatePreferences = useUpdateProfilePreferences()

  const model = useMemo(() => buildBulkListingModel(entries, now), [entries, now])
  const rows = model.rows
  const rowSignature = rows
    .map((row) => `${row.sku}:${row.qty}:${row.instanceIds.join(',')}`)
    .join('|')

  useResetOnChange(`${open}:${rowSignature}`, () => {
    setPrices({})
    setReloadNonce(0)
    setResults({})
    setSubmitting(false)
    setSubmitted(false)
    setExecuteError(null)
    setPriceOffsetPercent('')
    setSkuFilterText('')
    setGroupQtyCapText('')
    setSortBy('original')
    setSortDir('desc')
    setRowQtyOverrides({})
  })

  const detailQueries = useQueries({
    queries: rows.map((row) => ({
      queryKey: queryKeys.market.detail(row.sku),
      queryFn: () => marketApi.detail(row.sku),
      enabled: open && rows.length > 0,
      staleTime: 5_000,
    })),
  })

  const offsetBps = parsePriceOffsetPercent(priceOffsetPercent)
  const offsetInvalid = offsetBps == null
  const capTextTrimmed = groupQtyCapText.trim()
  const parsedCap =
    capTextTrimmed === '' ? null : Number(capTextTrimmed)
  const capInvalid =
    capTextTrimmed !== '' &&
    (!/^\d+$/.test(capTextTrimmed) ||
      !Number.isInteger(parsedCap) ||
      parsedCap == null ||
      parsedCap < 1 ||
      parsedCap > 10_000)
  const qtyCap = capInvalid ? null : parsedCap

  const pricingAll = rows.map((row, index) => {
    const query = detailQueries[index]
    const detail = query?.data
    const rawDefaultCents =
      detail?.best_bid_cents ?? detail?.reference_price_cents ?? detail?.fvm_cents ?? null
    const defaultCents =
      rawDefaultCents != null && rawDefaultCents > 0 && offsetBps != null
        ? applyPriceOffsetCents(rawDefaultCents, offsetBps)
        : null
    const hasEditedPrice = prices[row.sku] !== undefined
    const input = hasEditedPrice
      ? (prices[row.sku] ?? '')
      : defaultCents != null && defaultCents > 0
        ? centsToInput(defaultCents)
        : ''
    const parsed = input.trim() === '' ? null : parseUsdToCents(input)
    let priceError: string | null = null
    if (input.trim() === '') {
      if (hasEditedPrice) {
        priceError = 'Enter a limit price greater than $0.00 (max 2 decimals).'
      } else if (query?.isError) {
        priceError = 'Could not load a market reference price — enter a limit price.'
      } else if (!query?.isLoading && detail != null) {
        priceError = 'Enter a limit price greater than $0.00 (max 2 decimals).'
      }
    } else if (parsed == null) {
      priceError = 'Enter a limit price greater than $0.00 (max 2 decimals).'
    }
    const override = rowQtyOverrides[row.sku]
    const effectiveQty = capGroupQty(
      override != null && Number.isFinite(override) ? override : row.qty,
      Math.min(row.qty, qtyCap ?? row.qty),
    )
    const effectiveRow: BulkListingRow = {
      ...row,
      qty: effectiveQty,
      instanceIds: row.kind === 'instance' ? row.instanceIds.slice(0, effectiveQty) : row.instanceIds,
    }
    return {
      row,
      effectiveRow,
      effectiveQty,
      detail,
      detailLoading: Boolean(query?.isLoading),
      detailError: query?.error ?? null,
      input,
      priceCents: priceError == null ? parsed : null,
      priceError,
      bestBidCents: detail?.best_bid_cents ?? null,
      referenceCents: detail?.reference_price_cents ?? null,
    }
  })

  const presetFilters = skuFilterText
    .split(/[,\n]/)
    .map((value) => value.trim())
    .filter((value) => value.length > 0)
  const filteredPricing = filterBySkuFilters(
    pricingAll.map((entry) => ({
      ...entry,
      sku: entry.row.sku,
      name: entry.row.displayName,
    })),
    presetFilters,
  )
  const pricing =
    sortBy === 'original'
      ? filteredPricing
      : sortBulkGroups(filteredPricing, sortBy, sortDir, (entry) => ({
          valueCents: entry.row.entries.reduce((sum, item) => sum + item.value_cents, 0),
          floatMicro:
            entry.row.entries.reduce<number | null>((min, item) => {
              if (item.float_micro == null) {
                return min
              }
              return min == null ? item.float_micro : Math.min(min, item.float_micro)
            }, null),
          rarityRank: entry.row.entries[0]?.rarity ?? null,
          liquidityRank: entry.detail?.liquidity_tier ?? null,
        }))

  const allPricesValid =
    !offsetInvalid &&
    !capInvalid &&
    pricing.length > 0 &&
    pricing.every((row) => row.priceCents != null && row.priceError == null)
  const requests = useMemo(() => {
    if (!allPricesValid) {
      return []
    }
    return chunkBulkListing(pricing, MAX_BULK_LIST_LEGS).map((chunk) => ({
      request: {
        stop_on_failure: false,
        legs: chunk.map((entry) =>
          buildBulkListingLeg(entry.effectiveRow, entry.priceCents ?? 0),
        ),
      } satisfies BasketRequest,
    }))
  }, [allPricesValid, pricing])
  const requestSignature = requests.length > 0 ? JSON.stringify(requests.map((entry) => entry.request)) : ''
  const previewKey =
    open && !submitted && requests.length > 0 ? `${requestSignature}:${reloadNonce}` : null
  const {
    data: previewData,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<BulkListPreviewResult>(
    previewKey,
    requestSignature !== ''
      ? async () => {
          const chunks: BasketPreviewResponse[] = []
          for (const entry of requests) {
            chunks.push(await marketApi.previewBasket(entry.request))
          }
          return mergePreviewResponses(chunks, requests)
        }
      : null,
    120,
  )

  const activePreview = previewKey != null ? previewData : null
  const validPreviewLegs = activePreview
    ? [...activePreview.legsBySku.values()].filter((leg) => leg.ok).length
    : 0
  const canExecute =
    open &&
    !submitting &&
    !submitted &&
    allPricesValid &&
    activePreview != null &&
    validPreviewLegs > 0 &&
    rows.length > 0

  const execute = useCallback(async () => {
    if (!canExecute || !activePreview) {
      return
    }
    setSubmitting(true)
    setExecuteError(null)
    const collected: Record<string, BulkRowResult> = {}
    let executed = 0
    let failed = 0
    let skipped = 0
    for (const entry of requests) {
      try {
        const response: BasketExecuteResponse = await marketApi.executeBasket(entry.request)
        response.legs.forEach((leg, index) => {
          const sku = leg.sku ?? entry.request.legs[index]?.sku ?? ''
          if (!sku) {
            return
          }
          collected[sku] = {
            status: leg.status,
            error: leg.error,
            order: leg.order,
            trades: leg.trades,
          }
          if (leg.status === 'executed') {
            executed += 1
          } else if (leg.status === 'failed') {
            failed += 1
          } else {
            skipped += 1
          }
        })
      } catch (error) {
        setExecuteError(error)
        const message = formatApiError(error)
        entry.request.legs.forEach((leg) => {
          const sku = leg.sku ?? ''
          if (!sku) {
            return
          }
          collected[sku] = {
            status: 'failed',
            error: { code: 'request_failed', message },
            order: null,
            trades: [],
          }
          failed += 1
        })
      }
      setResults({ ...collected })
    }
    setSubmitting(false)
    setSubmitted(true)
    invalidateItemSystems(queryClient)
    void queryClient.invalidateQueries({ queryKey: queryKeys.games.all })
    void queryClient.invalidateQueries({ queryKey: queryKeys.bootstrap })
    if (failed > 0) {
      toast.warning(
        `${pluralize(executed, 'order')} listed · ${pluralize(failed, 'order')} failed${
          skipped > 0 ? ` · ${skipped} skipped` : ''
        }.`,
        'Market listing finished with issues',
      )
    } else {
      toast.success(
        `${pluralize(executed, 'order')} listed${skipped > 0 ? ` · ${skipped} skipped` : ''}.`,
        'Listed on Market',
      )
    }
  }, [activePreview, canExecute, queryClient, requests, toast])

  useEffect(() => {
    if (!open || submitted || submitting) {
      return
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        event.key === 'Enter' &&
        canExecute
      ) {
        event.preventDefault()
        void execute()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [canExecute, execute, open, submitted, submitting])

  const presetConfig: BulkPresetConfig = {
    priceOffsetPercent,
    skuFilter: skuFilterText,
    groupQtyCapText,
    sortBy,
    sortDir,
  }

  const changePresetConfig = (patch: Partial<BulkPresetConfig>) => {
    if (patch.priceOffsetPercent !== undefined) setPriceOffsetPercent(patch.priceOffsetPercent)
    if (patch.skuFilter !== undefined) setSkuFilterText(patch.skuFilter)
    if (patch.groupQtyCapText !== undefined) setGroupQtyCapText(patch.groupQtyCapText)
    if (patch.sortBy !== undefined) setSortBy(patch.sortBy)
    if (patch.sortDir !== undefined) setSortDir(patch.sortDir)
  }

  const applyPreset = (preset: BulkPreset) => {
    // Fills modal fields only; preview runs automatically but execution still
    // requires the explicit primary confirm button.
    setPriceOffsetPercent(formatPriceOffsetPercent(preset.price_offset_bps))
    setSkuFilterText(preset.sku_filters.join(', '))
    setGroupQtyCapText(String(preset.group_qty_cap))
    setSortBy(preset.sort_by)
    setSortDir(preset.sort_dir)
    setRowQtyOverrides({})
    setResults({})
    setSubmitted(false)
    setExecuteError(null)
  }

  const currentTemplateLegs: BasketTemplateLeg[] = pricing
    .filter((entry) => entry.priceCents != null && entry.priceError == null && entry.effectiveQty > 0)
    .map((entry) => ({
      sku: entry.row.sku,
      qty: entry.effectiveQty,
      price_cents: entry.priceCents ?? 0,
    }))

  const saveTemplate = async (name: string) => {
    const trimmed = name.trim()
    if (trimmed.length === 0) {
      throw new Error('Enter a template name.')
    }
    if (currentTemplateLegs.length === 0) {
      throw new Error('Enter at least one valid limit price before saving a template.')
    }
    const templates = preferences.basket_templates
    const existing = templates.find(
      (template) => template.name.toLowerCase() === trimmed.toLowerCase(),
    )
    if (!existing && templates.length >= 10) {
      throw new Error('At most 10 basket templates can be saved. Delete one first.')
    }
    const candidate: BasketTemplate = {
      id: existing?.id ?? createPreferenceId('template'),
      name: trimmed,
      legs: currentTemplateLegs,
    }
    const next = existing
      ? templates.map((template) => (template.id === existing.id ? candidate : template))
      : [...templates, candidate]
    const validated = validateProfilePreferences({
      schema_version: 1,
      bulk_presets: preferences.bulk_presets,
      basket_templates: next,
    })
    if (!validated.ok) {
      throw new Error(validated.error)
    }
    await updatePreferences.mutateAsync({
      patch: { schema_version: 1, basket_templates: next },
    })
  }

  const deleteTemplate = async (template: BasketTemplate) => {
    const next = preferences.basket_templates.filter((entry) => entry.id !== template.id)
    await updatePreferences.mutateAsync({
      patch: { schema_version: 1, basket_templates: next },
    })
  }

  const loadTemplate = (template: BasketTemplate) => {
    // Fills existing row price/qty fields only; no preview/execute call here.
    setPrices((current) => {
      const next = { ...current }
      for (const leg of template.legs) {
        if (rows.some((row) => row.sku === leg.sku)) {
          next[leg.sku] = centsToInput(leg.price_cents)
        }
      }
      return next
    })
    const overrides: Record<string, number> = {}
    for (const leg of template.legs) {
      overrides[leg.sku] = leg.qty
    }
    setRowQtyOverrides(overrides)
    setPriceOffsetPercent('')
    setSkuFilterText('')
    setGroupQtyCapText('')
    setResults({})
    setSubmitted(false)
    setExecuteError(null)
  }

  const runTemplate = async (template: BasketTemplate): Promise<TemplateRunSummary> => {
    const details: TemplateRunSummary['details'] = []
    let executed = 0
    let failed = 0
    let skipped = 0
    for (let index = 0; index < template.legs.length; index += 1) {
      const leg = template.legs[index]!
      const request: BasketRequest = {
        stop_on_failure: false,
        legs: [
          {
            kind: 'limit',
            side: 'sell',
            sku: leg.sku,
            price_cents: leg.price_cents,
            qty: leg.qty,
          },
        ],
      }
      let failure: string | null = null
      try {
        const preview = await marketApi.previewBasket(request)
        const previewLeg = preview.legs[0]
        if (!previewLeg?.ok) {
          failure = previewLeg?.error?.message ?? 'Preview rejected.'
        } else {
          const execution = await marketApi.executeBasket(request)
          const resultLeg = execution.legs[0]
          if (!resultLeg || resultLeg.status !== 'executed') {
            failure = resultLeg?.error?.message ?? 'Execution did not complete.'
          } else {
            executed += 1
            details.push({ sku: leg.sku, status: 'executed' })
            continue
          }
        }
      } catch (error) {
        failure = formatApiError(error)
      }
      failed += 1
      details.push({ sku: leg.sku, status: 'failed', message: failure })
      for (let rest = index + 1; rest < template.legs.length; rest += 1) {
        skipped += 1
        details.push({
          sku: template.legs[rest]!.sku,
          status: 'skipped',
          message: 'Stopped after earlier leg failed.',
        })
      }
      break
    }
    invalidateItemSystems(queryClient)
    void queryClient.invalidateQueries({ queryKey: queryKeys.games.all })
    void queryClient.invalidateQueries({ queryKey: queryKeys.bootstrap })
    if (failed > 0) {
      toast.warning(
        `${pluralize(executed, 'leg')} executed · ${pluralize(failed, 'leg')} failed${skipped > 0 ? ` · ${skipped} skipped` : ''}.`,
        'Template run stopped with issues',
      )
    } else {
      toast.success(
        `${pluralize(executed, 'template leg')} executed sequentially.`,
        'Template run complete',
      )
    }
    return { executed, failed, skipped, details }
  }

  const excludedNote = describeExcludedBulkListing(model.excluded)
  const totalBatches = requests.length
  const modalDescription =
    'One limit sell order per SKU group, previewed and executed sequentially. Not atomic across SKUs — each row reports its own result.'

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Store className="size-4 text-lavender-dim" aria-hidden /> List on Market
        </span>
      }
      description={modalDescription}
      size="lg"
      footer={
        submitted ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => void execute()}
              loading={submitting || (previewLoading && rows.length > 0)}
              disabled={!canExecute}
              aria-keyshortcuts="Control+Enter"
              leftIcon={<ListChecks className="size-4" />}
            >
              {pricing.length === 0
                ? 'List on Market'
                : `List ${pluralize(pricing.length, 'order')}`}
            </Button>
          </>
        )
      }
    >
      <div className="space-y-3">
        {excludedNote && (
          <p
            data-testid="bulk-list-excluded"
            role="status"
            className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.06] px-3 py-2 text-xs leading-relaxed text-warn"
          >
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            <span>{excludedNote}</span>
          </p>
        )}

        <BulkPresetBar
          kind="listing"
          config={presetConfig}
          onConfigChange={changePresetConfig}
          onApplyPreset={applyPreset}
          priceOffsetEnabled
          disabled={submitting || submitted}
        />
        {(offsetInvalid || capInvalid) && (
          <p
            role="alert"
            data-testid="bulk-list-field-error"
            className="rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-micro text-loss"
          >
            {offsetInvalid
              ? 'Price offset must be between -50% and +50% with at most 2 decimals.'
              : 'Group quantity cap must be a whole number between 1 and 10,000.'}
          </p>
        )}
        <BulkImportExport
          mode="listing"
          exportRows={pricing
            .filter((entry) => entry.priceCents != null && entry.priceError == null)
            .map((entry) => ({
              sku: entry.row.sku,
              name: entry.row.displayName,
              qty: entry.effectiveQty,
              priceCents: entry.priceCents ?? 0,
            }))}
          names={new Map(rows.map((row) => [row.sku, row.displayName]))}
          knownSkus={new Set(rows.map((row) => row.sku))}
          onApplyImport={(importedRows) => {
            setPrices((current) => {
              const next = { ...current }
              for (const row of importedRows) {
                if (rows.some((entry) => entry.sku === row.sku)) {
                  next[row.sku] = centsToInput(row.priceCents)
                }
              }
              return next
            })
            setRowQtyOverrides((current) => {
              const next = { ...current }
              for (const row of importedRows) {
                if (rows.some((entry) => entry.sku === row.sku)) {
                  next[row.sku] = row.qty
                }
              }
              return next
            })
            setResults({})
            setSubmitted(false)
            setExecuteError(null)
          }}
          templates={preferencesUsable ? preferences.basket_templates : undefined}
          currentTemplateLegs={preferencesUsable ? currentTemplateLegs : undefined}
          onSaveTemplate={preferencesUsable ? saveTemplate : undefined}
          onDeleteTemplate={preferencesUsable ? deleteTemplate : undefined}
          onLoadTemplate={loadTemplate}
          onRunTemplate={runTemplate}
          templateBusy={submitting || submitted}
        />
        {rows.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-4 py-6 text-center text-xs text-text3">
            No tradable, Market-available items in this selection.
          </p>
        ) : (
          <>
            {totalBatches > 1 && (
              <p
                data-testid="bulk-list-batches"
                className="rounded-card border border-line bg-bg/40 px-3 py-2 text-micro text-text2"
              >
                {formatQty(rows.length)} orders exceed the {MAX_BULK_LIST_LEGS}-leg basket limit —
                they will preview and execute in {totalBatches} sequential batches.
              </p>
            )}

            <div className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-micro">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
                <span data-testid="bulk-list-total" className="num text-text2">
                  Estimated net proceeds{' '}
                  <span className="text-sm font-semibold text-profit">
                    {formatUsd(activePreview?.totalProceedsCents ?? 0)}
                  </span>
                </span>
                <span data-testid="bulk-list-fees" className="num text-text3">
                  Immediate fees {formatUsd(activePreview?.totalFeesCents ?? 0)}
                </span>
                {activePreview && activePreview.failureCount > 0 && (
                  <Badge tone="warn">
                    {pluralize(activePreview.failureCount, 'row')} need attention
                  </Badge>
                )}
              </div>
              <span className="text-text3">
                {previewLoading
                  ? 'Fetching server preview…'
                  : activePreview
                    ? 'Server preview ready'
                    : 'Waiting for valid prices…'}
              </span>
            </div>

            {previewError != null && (
              <div className="space-y-2">
                <InlineError error={previewError} />
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={() => setReloadNonce((value) => value + 1)}
                  leftIcon={<RefreshCw className="size-3.5" />}
                >
                  Retry preview
                </Button>
              </div>
            )}
            {executeError != null && (
              <p
                role="alert"
                className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
              >
                {formatApiError(executeError)}
              </p>
            )}

            <div className="space-y-2">
              {pricing.length === 0 && (
                <p className="rounded-card border border-dashed border-line px-4 py-4 text-center text-xs text-text3">
                  No SKU groups match the preset filter.
                </p>
              )}
              {pricing.map((entry) => {
                const { row } = entry
                const legPreview = activePreview?.legsBySku.get(row.sku)
                const previewOrder = legPreview?.order_preview ?? null
                const proceedsCents = bulkListingProceedsCents(previewOrder)
                const previewIssue =
                  legPreview && !legPreview.ok
                    ? (legPreview.error?.message ?? 'Preview rejected.')
                    : null
                const result = results[row.sku]
                const statusTone =
                  result?.status === 'executed'
                    ? 'profit'
                    : result?.status === 'failed'
                      ? 'loss'
                      : result?.status === 'skipped'
                        ? 'neutral'
                        : 'info'
                const statusLabel =
                  result?.status === 'executed'
                    ? 'Listed'
                    : result?.status === 'failed'
                      ? 'Failed'
                      : result?.status === 'skipped'
                        ? 'Skipped'
                        : result
                          ? 'Pending'
                          : null
                return (
                  <div
                    key={row.sku}
                    data-testid="bulk-list-row"
                    data-sku={row.sku}
                    className="rounded-card border border-line bg-bg/40 p-2.5"
                  >
                    <div className="flex items-start gap-2.5">
                      <span
                        className="size-11 shrink-0 overflow-hidden rounded-lg border border-line bg-bg"
                        style={{
                          background: `radial-gradient(100% 100% at 50% 0%, ${row.rarityColor}2c, var(--color-hero-to) 72%)`,
                        }}
                      >
                        <img
                          src={`/images/${encodeURIComponent(row.image)}`}
                          alt=""
                          className="size-full object-contain p-1"
                        />
                      </span>
                      <div className="min-w-0 flex-1 space-y-1.5">
                        <div className="flex flex-wrap items-center justify-between gap-2">
                          <p
                            className="min-w-0 truncate text-xs font-semibold text-text"
                            title={row.displayName}
                          >
                            {row.displayName}{' '}
                            <span className="num text-lavender">×{formatQty(row.qty)}</span>
                          </p>
                          <div className="flex items-center gap-1.5">
                            {statusLabel && (
                              <Badge tone={statusTone}>{statusLabel}</Badge>
                            )}
                            {!result && previewIssue && (
                              <Badge tone="loss">Preview issue</Badge>
                            )}
                          </div>
                        </div>
                        <p className="text-micro text-text3">
                          {row.kind === 'stack'
                            ? `${formatQty(row.qty)} units in stack`
                            : pluralize(row.qty, 'unique instance')}
                          {' · '}
                          {pluralize(row.count, 'entry')}
                          {entry.effectiveQty !== row.qty
                            ? ` · listing ${formatQty(entry.effectiveQty)} now`
                            : ''}
                        </p>
                        <div className="flex flex-wrap items-end gap-2">
                          <label className="block min-w-[140px] flex-1">
                            <span className="mb-1 block text-[11px] font-medium text-text2">
                              Limit price
                            </span>
                            <div className="relative">
                              <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">
                                $
                              </span>
                              <input
                                type="text"
                                inputMode="decimal"
                                aria-label="Limit price"
                                aria-invalid={Boolean(entry.priceError)}
                                value={entry.input}
                                disabled={submitting || submitted}
                                onChange={(event) => {
                                  const value = event.target.value
                                  setPrices((current) => ({ ...current, [row.sku]: value }))
                                }}
                                className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2.5 pl-6 text-xs text-text outline-none focus:border-purple/60 disabled:opacity-50"
                              />
                            </div>
                          </label>
                          <div className="min-w-[150px] text-right text-micro">
                            {proceedsCents != null && previewOrder ? (
                              <>
                                <p
                                  data-testid="bulk-list-proceeds"
                                  className="num font-semibold text-profit"
                                >
                                  Est. net proceeds {formatUsd(proceedsCents)}
                                </p>
                                <p className="num text-text3">
                                  {previewOrder.immediate_fill_qty > 0
                                    ? `immediate after ${formatUsd(previewOrder.fee_cents)} fee`
                                    : `no immediate fill · ${formatUsd(previewOrder.fee_cents)} fee`}
                                </p>
                              </>
                            ) : (
                              <p className="text-text3">
                                {entry.detailLoading ? 'Loading price…' : '—'}
                              </p>
                            )}
                          </div>
                        </div>
                        {previewOrder && previewOrder.resting_qty > 0 && (
                          <p
                            data-testid="bulk-list-resting"
                            className="num rounded-control border border-line/70 bg-bg/40 px-2 py-1 text-micro text-text2"
                          >
                            Resting {formatQty(previewOrder.resting_qty)} @ limit ·{' '}
                            {formatUsd(previewOrder.resting_notional_cents)} gross notional
                            (future seller fees apply)
                          </p>
                        )}
                        <p className="text-micro text-text3">
                          {entry.bestBidCents != null
                            ? `Best bid ${formatUsd(entry.bestBidCents)}`
                            : entry.referenceCents != null
                              ? `Reference ${formatUsd(entry.referenceCents)}`
                              : entry.detailError
                                ? 'Market reference unavailable'
                                : 'Loading market reference…'}
                        </p>
                        {entry.priceError && (
                          <p role="alert" className="text-micro text-loss">
                            {entry.priceError}
                          </p>
                        )}
                        {previewIssue && !result && (
                          <p role="alert" className="text-micro text-loss">
                            {previewIssue}
                          </p>
                        )}
                        {result && (
                          <div className="space-y-1 rounded-control border border-line/80 bg-bg/50 px-2 py-1.5 text-micro">
                            <p className="flex flex-wrap items-center gap-1.5 text-text2">
                              {result.order && (
                                <span>{orderStatusLabel(result.order.status)}</span>
                              )}
                              {result.trades.length > 0 && (
                                <span className="num">
                                  {pluralize(result.trades.length, 'fill')} ·{' '}
                                  {formatUsd(
                                    result.trades.reduce((sum, trade) => sum + trade.gross_cents, 0),
                                  )}{' '}
                                  gross
                                </span>
                              )}
                              {result.order &&
                                result.trades.length === 0 &&
                                result.status === 'executed' && (
                                  <span>
                                    {formatQty(result.order.remaining_qty)} resting @{' '}
                                    {formatUsd(result.order.price_cents ?? entry.priceCents ?? 0)}
                                  </span>
                                )}
                            </p>
                            {result.error && (
                              <p className="text-loss">{result.error.message}</p>
                            )}
                          </div>
                        )}
                      </div>
                    </div>
                  </div>
                )
              })}
            </div>

            <p className="text-micro text-text3">
              Net proceeds reflect server-simulated immediate fills after fees; resting quantity is
              shown as gross notional before future seller fees. Locks, escrow and non-tradable
              rules are revalidated by the server on preview and execution. Filled trades are
              final.
            </p>
          </>
        )}
      </div>
    </Modal>
  )
}
