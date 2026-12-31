import { useCallback, useMemo, useState } from 'react'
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
  MarketItemDetail,
  OrderView,
  TradeView,
} from '../../api/types'
import { useBulkPresetController } from '../../hooks/useBulkPresetController'
import { useCtrlEnterConfirm } from '../../hooks/useCtrlEnterConfirm'
import { useKeyedPreview } from '../../hooks/useKeyedPreview'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useProfilePreferencesState, useUpdateProfilePreferences } from '../../hooks/profilePreferences'
import { useWorldNow } from '../../hooks/useWorldNow'
import type { BulkCsvRow } from '../../lib/bulkCsv'
import {
  applyPriceOffsetCents,
  capGroupQty,
  createPreferenceId,
  filterBySkuFilters,
  parseFilterTerms,
  parsePriceOffsetPercent,
  parseQtyCap,
  sortBulkGroups,
  validateProfilePreferences,
  type BasketTemplate,
  type BasketTemplateLeg,
  type BulkPreset,
  type ProfilePreferences,
} from '../../lib/bulkPresets'
import { centsToInput, parseUsdToCents, pluralize } from '../../lib/format'
import { invalidateItemSystems } from '../../lib/invalidation'
import {
  MAX_BULK_LIST_LEGS,
  buildBulkListingLeg,
  buildBulkListingModel,
  chunkBulkListing,
  describeExcludedBulkListing,
  type BulkListingRow,
} from '../../lib/marketListing'
import { type TemplateRunSummary } from '../inventory/BulkImportExport'
import { type BulkPresetConfig } from '../inventory/BulkPresetBar'
import { useToast } from '../ui/ToastContext'

export interface UseBulkListMarketModalOptions {
  open: boolean
  entries: InventoryItem[]
  worldTimeMs?: number
}

export interface BulkListPreviewResult {
  chunks: BasketPreviewResponse[]
  legsBySku: Map<string, BasketLegPreview>
  totalProceedsCents: number
  totalFeesCents: number
  failureCount: number
}

export interface BulkRowResult {
  status: string
  error: EngineErrorInfo | null
  order: OrderView | null
  trades: TradeView[]
}

export interface BulkListPricingEntry {
  row: BulkListingRow
  effectiveRow: BulkListingRow
  effectiveQty: number
  detail: MarketItemDetail | undefined
  detailLoading: boolean
  detailError: unknown
  input: string
  priceCents: number | null
  priceError: string | null
  bestBidCents: number | null
  referenceCents: number | null
  sku: string
  name: string
}

export interface BulkListMarketModalModel {
  presetConfig: BulkPresetConfig
  changePresetConfig: (patch: Partial<BulkPresetConfig>) => void
  applyPreset: (preset: BulkPreset) => void
  preferences: ProfilePreferences
  preferencesUsable: boolean
  rows: BulkListingRow[]
  pricing: BulkListPricingEntry[]
  results: Record<string, BulkRowResult>
  submitting: boolean
  submitted: boolean
  executeError: unknown
  offsetInvalid: boolean
  capInvalid: boolean
  excludedNote: string
  totalBatches: number
  activePreview: BulkListPreviewResult | null
  previewError: unknown
  previewLoading: boolean
  reloadPreview: () => void
  canExecute: boolean
  currentTemplateLegs: BasketTemplateLeg[]
  templateBusy: boolean
  changeRowPrice: (sku: string, value: string) => void
  applyCsvImport: (importedRows: BulkCsvRow[]) => void
  saveTemplate: (name: string) => Promise<void>
  deleteTemplate: (template: BasketTemplate) => Promise<void>
  loadTemplate: (template: BasketTemplate) => void
  runTemplate: (template: BasketTemplate) => Promise<TemplateRunSummary>
  execute: () => Promise<void>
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
 * Owns all BulkListMarketModal state, pricing/filtering, preview requests,
 * sequential execution, presets, CSV import and templates. Pure extraction of
 * the logic previously inline in BulkListMarketModal.
 */
export function useBulkListMarketModal({
  open,
  entries,
  worldTimeMs,
}: UseBulkListMarketModalOptions): BulkListMarketModalModel {
  const liveNow = useWorldNow()
  const now = worldTimeMs ?? liveNow
  const queryClient = useQueryClient()
  const toast = useToast()
  const [prices, setPrices] = useState<Record<string, string>>({})
  const [results, setResults] = useState<Record<string, BulkRowResult>>({})
  const [submitting, setSubmitting] = useState(false)
  const [submitted, setSubmitted] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [rowQtyOverrides, setRowQtyOverrides] = useState<Record<string, number>>({})
  const {
    presetConfig,
    changePresetConfig,
    applyPreset,
    resetPresetConfig,
  } = useBulkPresetController({
    includePriceOffset: true,
    onApplyPreset: () => {
      setRowQtyOverrides({})
      setResults({})
      setSubmitted(false)
      setExecuteError(null)
    },
  })
  const { preferences, usable: preferencesUsable } = useProfilePreferencesState(open)
  const updatePreferences = useUpdateProfilePreferences()

  const model = useMemo(() => buildBulkListingModel(entries, now), [entries, now])
  const rows = model.rows
  const rowSignature = rows
    .map((row) => `${row.sku}:${row.qty}:${row.instanceIds.join(',')}`)
    .join('|')

  const detailQueries = useQueries({
    queries: rows.map((row) => ({
      queryKey: queryKeys.market.detail(row.sku),
      queryFn: () => marketApi.detail(row.sku),
      enabled: open && rows.length > 0,
      staleTime: 5_000,
    })),
  })

  const offsetBps = parsePriceOffsetPercent(presetConfig.priceOffsetPercent)
  const offsetInvalid = offsetBps == null
  const parsedCap = parseQtyCap(presetConfig.groupQtyCapText)
  const capInvalid = presetConfig.groupQtyCapText.trim() !== '' && parsedCap == null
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

  const presetFilters = parseFilterTerms(presetConfig.skuFilter)
  const filteredPricing = filterBySkuFilters(
    pricingAll.map((entry) => ({
      ...entry,
      sku: entry.row.sku,
      name: entry.row.displayName,
    })),
    presetFilters,
  )
  const pricing =
    presetConfig.sortBy === 'original'
      ? filteredPricing
      : sortBulkGroups(filteredPricing, presetConfig.sortBy, presetConfig.sortDir, (entry) => ({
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
    open && !submitted && requests.length > 0 ? requestSignature : null
  const {
    data: previewData,
    error: previewError,
    loading: previewLoading,
    reload: reloadPreview,
    resetReload: resetPreviewReload,
  } = useKeyedPreview<BulkListPreviewResult>(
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
    { delayMs: 120 },
  )

  useResetOnChange(`${open}:${rowSignature}`, () => {
    setPrices({})
    resetPreviewReload()
    setResults({})
    setSubmitting(false)
    setSubmitted(false)
    setExecuteError(null)
    resetPresetConfig()
    setRowQtyOverrides({})
  })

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

  useCtrlEnterConfirm(open && !submitted && !submitting && canExecute, execute)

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
    changePresetConfig({ priceOffsetPercent: '', skuFilter: '', groupQtyCapText: '' })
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

  const changeRowPrice = (sku: string, value: string) => {
    setPrices((current) => ({ ...current, [sku]: value }))
  }

  const applyCsvImport = (importedRows: BulkCsvRow[]) => {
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
  }

  return {
    presetConfig,
    changePresetConfig,
    applyPreset,
    preferences,
    preferencesUsable,
    rows,
    pricing,
    results,
    submitting,
    submitted,
    executeError,
    offsetInvalid,
    capInvalid,
    excludedNote,
    totalBatches,
    activePreview,
    previewError,
    previewLoading,
    reloadPreview,
    canExecute,
    currentTemplateLegs,
    templateBusy: submitting || submitted,
    changeRowPrice,
    applyCsvImport,
    saveTemplate,
    deleteTemplate,
    loadTemplate,
    runTemplate,
    execute,
  }
}
