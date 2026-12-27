import { useCallback, useEffect, useMemo, useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'

import { errorMessage, isApiError, formatApiError } from '../../api/client'
import { vaultApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import type {
  BuybackPreviewResponse,
  BuybackResultResponse,
  VaultOfferLevel,
} from '../../api/types'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useVaultIntakeForSkus } from '../../hooks/vaultQueries'
import { useToggleWatchlist, useWatchlist } from '../../hooks/queries'
import { useWorldNow } from '../../hooks/useWorldNow'

import {
  filterBySkuFilters,
  sortBulkGroups,
  type BulkPreset,
  type BulkSortDir,
} from '../../lib/bulkPresets'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { isAvailableForNonMarket } from '../../lib/locks'
import { isItemTradable } from '../../lib/tradability'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  buildBuybackItems,
  BUYBACK_BLOCKING_ERROR_CODES,
  sellToVaultCtaLabel,
  type SellCandidate,
} from '../../lib/sell'
import {
  groupSellCandidates,
  selectSellGroupSelection,
  sellCandidateBlockedReason,
  sellCandidateSelectedQty,
  sellGroupAvailableQty,
  sellGroupSelectedQty,
  withSellGroupSelection,
  type SellIntakeMap,
  type SellGroup,
} from '../../lib/sellGroups'
import {
  buybackBlockedReason,
  isBuybackBlocked,
  isLimitedIntake,
} from '../../lib/vault'
import { BulkImportExport } from '../inventory/BulkImportExport'
import { BulkPresetBar, type BulkPresetConfig, type BulkSortOption } from '../inventory/BulkPresetBar'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { useToast } from '../ui/ToastContext'
import { SellCandidateList } from './SellCandidateList'
import { SellPreviewSection } from './SellPreviewSection'
import { SellSuccessView, type SellReceiptLine } from './SellSuccessView'

function parseFilterTerms(text: string): string[] {
  return text
    .split(/[,\n]/)
    .map((value) => value.trim())
    .filter((value) => value.length > 0)
}

function parseQtyCap(text: string): number | null {
  const trimmed = text.trim()
  if (!/^\d+$/.test(trimmed)) {
    return null
  }
  const value = Number(trimmed)
  return Number.isInteger(value) && value >= 1 && value <= 10_000 ? value : null
}

export interface SellToVaultModalProps {
  open: boolean
  onClose: () => void
  candidates: SellCandidate[]
  initialSelection?: Array<{ key: string; qty?: number }>
  tierMultiplierBps?: number | null
  reserveMultiplierBps?: number | null
  bidLevels?: VaultOfferLevel[]
  offerGeneration?: number
  offerExpiresAtMs?: number
  worldTimeMs?: number
}

function buildReceiptLines(
  result: BuybackResultResponse,
  candidates: SellCandidate[],
  preview: BuybackPreviewResponse | null,
): SellReceiptLine[] {
  const nameBySku = new Map<string, string>()
  for (const candidate of candidates) {
    if (candidate.name) {
      nameBySku.set(candidate.sku, candidate.name)
    }
  }
  const previewByInstance = new Map<
    string,
    { sku: string; name: string | null | undefined; totalCents: number }
  >()
  for (const line of preview?.lines ?? []) {
    if (line.display_name) {
      nameBySku.set(line.sku, line.display_name)
    }
    if (line.instance_id) {
      previewByInstance.set(line.instance_id, {
        sku: line.sku,
        name: line.display_name,
        totalCents: line.line_total_cents,
      })
    }
  }
  const entries = new Map<string, { name: string; qty: number; totalCents: number | null }>()
  for (const instanceId of result.sold_instances) {
    const candidate = candidates.find(
      (item) => item.kind === 'instance' && item.id === instanceId,
    )
    const previewLine = previewByInstance.get(instanceId)
    const sku = candidate?.sku ?? previewLine?.sku ?? ''
    if (!sku) {
      continue
    }
    const name =
      previewLine?.name ??
      candidate?.name ??
      nameBySku.get(sku) ??
      itemDisplayName({ sku })
    const existing = entries.get(sku) ?? { name, qty: 0, totalCents: 0 }
    existing.qty += 1
    if (previewLine) {
      existing.totalCents =
        existing.totalCents == null ? null : existing.totalCents + previewLine.totalCents
    } else {
      existing.totalCents = null
    }
    entries.set(sku, existing)
  }
  for (const stack of result.sold_stacks) {
    const name =
      nameBySku.get(stack.sku) ?? itemDisplayName({ sku: stack.sku })
    const existing = entries.get(stack.sku) ?? { name, qty: 0, totalCents: 0 }
    existing.qty += stack.qty
    existing.totalCents =
      existing.totalCents == null ? null : existing.totalCents + stack.total_cents
    entries.set(stack.sku, existing)
  }
  return [...entries.values()].map((entry) => ({
    name: entry.name,
    qty: entry.qty,
    totalCents: entry.totalCents,
  }))
}

/**
 * Shared Sell-to-VAULT730 flow: pick unique instances/stack quantities,
 * preview buyback quotes, intake states and remaining quota, handle FULL /
 * LIMITED states with Market / bundle lot / watchlist alternatives, then
 * execute atomically.
 */
export function SellToVaultModal({
  open,
  onClose,
  candidates,
  initialSelection,
  tierMultiplierBps,
  reserveMultiplierBps,
  bidLevels,
  offerGeneration,
  offerExpiresAtMs,
  worldTimeMs,
}: SellToVaultModalProps) {
  const liveNow = useWorldNow()
  const now = worldTimeMs ?? liveNow
  const queryClient = useQueryClient()
  const toast = useToast()
  const candidateSkus = useMemo(
    () => candidates.map((candidate) => candidate.sku),
    [candidates],
  )
  const intakeQuery = useVaultIntakeForSkus(candidateSkus, open)
  const skuLookup = useSkuLookup(candidateSkus, undefined, open)
  const watchlist = useWatchlist(open)
  const toggleWatch = useToggleWatchlist()

  const [selection, setSelection] = useState<Record<string, number>>({})
  const [search, setSearch] = useState('')
  const [reloadNonce, setReloadNonce] = useState(0)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [success, setSuccess] = useState<BuybackResultResponse | null>(null)
  const [receiptLines, setReceiptLines] = useState<SellReceiptLine[]>([])
  const [selectedBidOfferId, setSelectedBidOfferId] = useState<number | null>(null)
  const [skuFilterText, setSkuFilterText] = useState('')
  const [groupQtyCapText, setGroupQtyCapText] = useState('')
  const [sortBy, setSortBy] = useState<BulkSortOption>('original')
  const [sortDir, setSortDir] = useState<BulkSortDir>('desc')

  useResetOnChange(open, () => {
    if (open) {
      const next: Record<string, number> = {}
      for (const entry of initialSelection ?? []) {
        const candidate = candidates.find((item) => item.key === entry.key)
        if (
          !candidate ||
          !isAvailableForNonMarket(candidate, now) ||
          !isItemTradable(candidate)
        ) {
          continue
        }
        next[candidate.key] =
          candidate.kind === 'stack'
            ? Math.min(candidate.available, Math.max(1, entry.qty ?? candidate.available))
            : 1
      }
      setSelection(next)
      setSearch('')
      setSuccess(null)
      setReceiptLines([])
      setExecuteError(null)
      setSelectedBidOfferId(null)
      setSkuFilterText('')
      setGroupQtyCapText('')
      setSortBy('original')
      setSortDir('desc')
    } else {
      setSuccess(null)
      setReceiptLines([])
      setSelection({})
      setExecuteError(null)
      setSelectedBidOfferId(null)
      setSkuFilterText('')
      setGroupQtyCapText('')
      setSortBy('original')
      setSortDir('desc')
    }
  })

  const intakeBySku = useMemo<SellIntakeMap>(() => {
    const map = new Map<string, { intake_state: string; category_state: string }>()
    for (const item of intakeQuery.data?.items ?? []) {
      map.set(item.sku, { intake_state: item.intake_state, category_state: item.category_state })
    }
    return map
  }, [intakeQuery.data])
  const groupOptions = useMemo(
    () => ({ nowMs: now, intakeBySku }),
    [intakeBySku, now],
  )
  const groups = useMemo(
    () => groupSellCandidates(candidates, groupOptions),
    [candidates, groupOptions],
  )

  const buildSelectionForGroups = (
    targetGroups: SellGroup[],
    cap: number | null,
  ): Record<string, number> => {
    let next: Record<string, number> = {}
    for (const group of targetGroups) {
      const availableQty = sellGroupAvailableQty(group, groupOptions)
      if (availableQty <= 0) {
        continue
      }
      const targetQty = cap == null ? availableQty : Math.min(availableQty, cap)
      next = withSellGroupSelection(
        next,
        group,
        selectSellGroupSelection(group, targetQty, groupOptions),
      )
    }
    return next
  }

  const pruneSelectionToGroups = (
    current: Record<string, number>,
    keepGroups: SellGroup[],
    cap: number | null,
  ): Record<string, number> => {
    let next: Record<string, number> = {}
    for (const group of keepGroups) {
      const selectedQty = sellGroupSelectedQty(group, current, groupOptions)
      if (selectedQty <= 0) {
        continue
      }
      const targetQty = cap == null ? selectedQty : Math.min(selectedQty, cap)
      next = withSellGroupSelection(
        next,
        group,
        selectSellGroupSelection(group, targetQty, groupOptions),
      )
    }
    return next
  }

  const selectedLines = useMemo(
    () =>
      candidates
        .map((candidate) => ({
          candidate,
          qty: sellCandidateSelectedQty(candidate, selection, groupOptions),
        }))
        .filter((line) => line.qty > 0),
    [candidates, groupOptions, selection],
  )
  const selectedUnits = useMemo(
    () => selectedLines.reduce((sum, line) => sum + line.qty, 0),
    [selectedLines],
  )
  const selectedValueCents = useMemo(
    () =>
      selectedLines.reduce(
        (sum, line) => sum + line.qty * line.candidate.unitValueCents,
        0,
      ),
    [selectedLines],
  )

  const selectedBidLevel = useMemo(
    () =>
      selectedBidOfferId == null
        ? null
        : (bidLevels ?? []).find((level) => level.offer_id === selectedBidOfferId) ?? null,
    [bidLevels, selectedBidOfferId],
  )
  const requestItems = useMemo(() => {
    const items = buildBuybackItems(
      selectedLines.map((line) => ({
        kind: line.candidate.kind,
        id: line.candidate.id,
        sku: line.candidate.sku,
        qty: line.qty,
      })),
    )
    if (!selectedBidLevel) {
      return items
    }
    return items.map((item) => ({
      ...item,
      offer_id: selectedBidLevel.offer_id,
      ...(offerGeneration != null ? { expected_generation: offerGeneration } : {}),
      min_price_cents: selectedBidLevel.price_cents,
    }))
  }, [selectedLines, selectedBidLevel, offerGeneration])
  const requestSignature = useMemo(() => JSON.stringify(requestItems), [requestItems])
  const primarySku = selectedLines[0]?.candidate.sku ?? ''
  const quoteQuery = useQuery({
    queryKey: queryKeys.vault.detail(primarySku),
    queryFn: () => vaultApi.detail(primarySku),
    enabled: open && !success && tierMultiplierBps == null && Boolean(primarySku),
    staleTime: 3_000,
  })
  const shownTierMultiplierBps =
    tierMultiplierBps ?? (quoteQuery.data?.quote.tier_multiplier_bps ?? null)
  const shownReserveMultiplierBps =
    reserveMultiplierBps ?? (quoteQuery.data?.quote.reserve_multiplier_bps ?? null)

  const selectedBySku = useMemo(() => {
    const map = new Map<string, SellCandidate>()
    for (const line of selectedLines) {
      if (!map.has(line.candidate.sku)) {
        map.set(line.candidate.sku, line.candidate)
      }
    }
    return map
  }, [selectedLines])

  const intakeBlockReason = useMemo(() => {
    for (const [sku] of selectedBySku) {
      const status = intakeBySku.get(sku)
      if (!status) {
        continue
      }
      if (isBuybackBlocked(status.intake_state, status.category_state)) {
        return buybackBlockedReason(status.intake_state, status.category_state)
      }
    }
    return null
  }, [intakeBySku, selectedBySku])

  const limitedIntake = useMemo(() => {
    for (const [sku] of selectedBySku) {
      const status = intakeBySku.get(sku)
      if (status && isLimitedIntake(status.intake_state, status.category_state)) {
        return true
      }
    }
    return false
  }, [intakeBySku, selectedBySku])

  const previewKey =
    open && !success && selectedLines.length > 0 && intakeBlockReason == null
      ? `${requestSignature}:${reloadNonce}`
      : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<BuybackPreviewResponse>(previewKey, () =>
    vaultApi.buybackPreview({ items: requestItems }),
  )

  const previewBlockingError = useMemo(() => {
    if (previewError && isApiError(previewError) && BUYBACK_BLOCKING_ERROR_CODES.includes(previewError.code)) {
      return previewError
    }
    return null
  }, [previewError])

  const blocked =
    selectedLines.length > 0 &&
    (intakeBlockReason != null || previewBlockingError != null)

  const blockedMessage =
    intakeBlockReason ??
    (previewBlockingError
      ? formatApiError(previewBlockingError)
      : null)

  const visibleGroups = useMemo(() => {
    const presetTerms = parseFilterTerms(skuFilterText)
    let list = presetTerms.length > 0 ? filterBySkuFilters(groups, presetTerms) : groups
    const term = search.trim().toLowerCase()
    if (term) {
      list = list.filter(
        (group) =>
          group.displayName.toLowerCase().includes(term) ||
          group.sku.toLowerCase().includes(term) ||
          group.candidates.some(
            (candidate) =>
              candidate.name.toLowerCase().includes(term) ||
              candidate.sku.toLowerCase().includes(term) ||
              candidate.variantLine.toLowerCase().includes(term),
          ),
      )
    }
    if (sortBy === 'original') {
      return list
    }
    return sortBulkGroups(list, sortBy, sortDir, (group) => ({
      valueCents: group.totalValueCents,
      floatMicro: group.candidates.reduce<number | null>((min, candidate) => {
        if (candidate.floatMicro == null) {
          return min
        }
        return min == null ? candidate.floatMicro : Math.min(min, candidate.floatMicro)
      }, null),
      rarityRank: group.candidates[0]?.rarity ?? null,
      liquidityRank: skuLookup.get(group.sku)?.liquidity_tier ?? null,
    }))
  }, [groups, search, skuFilterText, skuLookup, sortBy, sortDir])
  const selectionFilterActive = search.trim().length > 0 || skuFilterText.trim().length > 0
  const selectTarget = selectionFilterActive ? visibleGroups : groups
  const selectableTargetCount = selectTarget.reduce(
    (sum, group) => sum + sellGroupAvailableQty(group, groupOptions),
    0,
  )

  const toggleGroup = (group: SellGroup) => {
    if (submitting || success) {
      return
    }
    const selectedQty = sellGroupSelectedQty(group, selection, groupOptions)
    if (selectedQty > 0) {
      setSelection((current) => withSellGroupSelection(current, group, {}))
      return
    }
    const availableQty = sellGroupAvailableQty(group, groupOptions)
    if (availableQty <= 0) {
      return
    }
    setSelection((current) =>
      withSellGroupSelection(
        current,
        group,
        selectSellGroupSelection(group, availableQty, groupOptions),
      ),
    )
  }

  const changeGroupQty = (group: SellGroup, qty: number) => {
    if (submitting || success) {
      return
    }
    const availableQty = sellGroupAvailableQty(group, groupOptions)
    const targetQty = Math.max(0, Math.min(availableQty, Math.floor(qty)))
    setSelection((current) =>
      withSellGroupSelection(
        current,
        group,
        selectSellGroupSelection(group, targetQty, groupOptions),
      ),
    )
  }

  const toggleCandidate = (candidate: SellCandidate) => {
    if (
      submitting ||
      success ||
      sellCandidateBlockedReason(candidate, intakeBySku.get(candidate.sku), now) != null
    ) {
      return
    }
    setSelection((current) => {
      const next = { ...current }
      if (sellCandidateSelectedQty(candidate, current, groupOptions) > 0) {
        delete next[candidate.key]
      } else {
        next[candidate.key] =
          candidate.kind === 'stack' ? Math.max(1, Math.floor(candidate.available)) : 1
      }
      return next
    })
  }

  const selectAllAvailable = () => {
    const cap = parseQtyCap(groupQtyCapText)
    let next: Record<string, number> = {}
    for (const group of selectTarget) {
      const availableQty = sellGroupAvailableQty(group, groupOptions)
      if (availableQty <= 0) {
        continue
      }
      const targetQty = cap == null ? availableQty : Math.min(availableQty, cap)
      next = withSellGroupSelection(
        next,
        group,
        selectSellGroupSelection(group, targetQty, groupOptions),
      )
    }
    setSelection(next)
  }

  const presetConfig: BulkPresetConfig = {
    priceOffsetPercent: '',
    skuFilter: skuFilterText,
    groupQtyCapText,
    sortBy,
    sortDir,
  }

  const changePresetConfig = (patch: Partial<BulkPresetConfig>) => {
    const nextFilterText = patch.skuFilter ?? skuFilterText
    const nextCapText = patch.groupQtyCapText ?? groupQtyCapText
    if (patch.skuFilter !== undefined) setSkuFilterText(patch.skuFilter)
    if (patch.groupQtyCapText !== undefined) setGroupQtyCapText(patch.groupQtyCapText)
    if (patch.sortBy !== undefined) setSortBy(patch.sortBy)
    if (patch.sortDir !== undefined) setSortDir(patch.sortDir)
    if (patch.skuFilter !== undefined || patch.groupQtyCapText !== undefined) {
      const terms = parseFilterTerms(nextFilterText)
      const keepGroups = terms.length > 0 ? filterBySkuFilters(groups, terms) : groups
      const cap = parseQtyCap(nextCapText)
      setSelection((current) => pruneSelectionToGroups(current, keepGroups, cap))
    }
    setExecuteError(null)
  }

  const applyPreset = (preset: BulkPreset) => {
    // Rebuilds selection strictly from matching eligible groups only; hidden
    // groups are cleared. Buyback still requires server preview and explicit
    // confirm click.
    setSkuFilterText(preset.sku_filters.join(', '))
    setGroupQtyCapText(String(preset.group_qty_cap))
    setSortBy(preset.sort_by)
    setSortDir(preset.sort_dir)
    const matching = filterBySkuFilters(groups, preset.sku_filters)
    setSelection(buildSelectionForGroups(matching, preset.group_qty_cap))
    setExecuteError(null)
  }

  const csvExportRows = selectedLines
    .map((line) => ({
      sku: line.candidate.sku,
      name: line.candidate.name,
      qty: line.qty,
      priceCents: line.candidate.buybackCents ?? line.candidate.unitValueCents,
    }))
    .filter((row) => row.priceCents > 0)

  const previewQuoteBySku = useMemo(() => {
    const map = new Map<string, number>()
    for (const line of preview?.lines ?? []) {
      map.set(line.sku, (map.get(line.sku) ?? 0) + line.line_total_cents)
    }
    return map
  }, [preview])

  const candidateNames = useMemo(() => {
    const map = new Map<string, string>()
    for (const candidate of candidates) {
      if (candidate.name) {
        map.set(candidate.sku, candidate.name)
        map.set(candidate.id, candidate.name)
      }
    }
    return map
  }, [candidates])

  const primaryCandidate = selectedLines[0]?.candidate ?? null
  const primaryName = primaryCandidate
    ? itemDisplayName({ name: primaryCandidate.name, sku: primaryCandidate.sku })
    : null
  const watchedSkus = useMemo(() => new Set(watchlist.data?.items ?? []), [watchlist.data?.items])
  const primaryWatched = primaryCandidate ? watchedSkus.has(primaryCandidate.sku) : false

  const toggleNotify = () => {
    if (!primaryCandidate || toggleWatch.isPending) {
      return
    }
    const next = !primaryWatched
    toggleWatch.mutate(
      { sku: primaryCandidate.sku, watched: next },
      {
        onSuccess: () =>
          toast.success(
            next
              ? `You'll be alerted when VAULT730 buys ${primaryName} again.`
              : `Removed ${primaryName} from your watchlist.`,
            'Watchlist',
          ),
        onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
      },
    )
  }

  const execute = useCallback(async () => {
    if (
      submitting ||
      !preview ||
      blocked ||
      selectedLines.length === 0 ||
      selectedLines.some((line) => !isItemTradable(line.candidate))
    ) {
      return
    }
    setSubmitting(true)
    setExecuteError(null)
    try {
      const result = await vaultApi.buyback({ items: requestItems })
      setReceiptLines(buildReceiptLines(result, candidates, preview))
      setSuccess(result)
      toast.success(
        result.message || `${formatUsd(result.total_cents)} credited to Vault Balance.`,
        'Sold to VAULT730',
      )
      invalidateVaultCommerce(queryClient)
    } catch (error) {
      setExecuteError(error)
      toast.error(
        formatApiError(error),
        'Buyback rejected',
      )
      setReloadNonce((value) => value + 1)
    } finally {
      setSubmitting(false)
    }
  }, [blocked, candidates, preview, queryClient, requestItems, selectedLines, submitting, toast])

  const canConfirm = Boolean(
    preview && !blocked && !previewLoading && selectedLines.length > 0 && !submitting,
  )

  useEffect(() => {
    if (!open || success != null || submitting) {
      return
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        (event.ctrlKey || event.metaKey) &&
        !event.altKey &&
        event.key === 'Enter' &&
        canConfirm
      ) {
        event.preventDefault()
        void execute()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [canConfirm, execute, open, submitting, success])

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Sale complete'
        ) : (
          <span className="flex items-center gap-2">
            Sell to VAULT730
            <span className="text-[11px] font-normal text-text3">instant Vault Balance credit</span>
          </span>
        )
      }
      description={
        success
          ? undefined
          : 'Pick instances or stack quantities available on Vault/Trade. Quotes, intake and quota are revalidated when you confirm.'
      }
      size="lg"
      footer={
        success ? (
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
              loading={submitting || (previewLoading && selectedLines.length > 0 && !blocked)}
              disabled={!canConfirm}
              aria-keyshortcuts="Control+Enter"
              onClick={() => void execute()}
            >
              {sellToVaultCtaLabel({
                selectedCount: selectedLines.length,
                blocked,
                previewLoading: previewLoading && selectedLines.length > 0,
                previewItemCount: preview?.item_count ?? null,
                previewTotalCents: preview?.total_cents ?? null,
              })}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <SellSuccessView result={success} receiptLines={receiptLines} onClose={onClose} />
      ) : (
        <div className="space-y-4">
          <BulkPresetBar
            kind="vault_sell"
            config={presetConfig}
            onConfigChange={changePresetConfig}
            onApplyPreset={applyPreset}
            disabled={submitting || success != null}
          />
          <BulkImportExport
            mode="vault_sell"
            exportRows={csvExportRows}
            names={new Map(candidates.map((candidate) => [candidate.sku, candidate.name]))}
            knownSkus={new Set(candidates.map((candidate) => candidate.sku))}
            onApplyImport={(importedRows) => {
              let next: Record<string, number> = {}
              for (const row of importedRows) {
                const group = groups.find((entry) => entry.sku === row.sku)
                if (!group) {
                  continue
                }
                const availableQty = sellGroupAvailableQty(group, groupOptions)
                if (availableQty <= 0) {
                  continue
                }
                const targetQty = Math.min(availableQty, row.qty)
                next = withSellGroupSelection(
                  next,
                  group,
                  selectSellGroupSelection(group, targetQty, groupOptions),
                )
              }
              setSelection(next)
              setExecuteError(null)
            }}
          />
          <p className="text-micro text-text3">
            Vault CSV import fills SKU quantities only; imported price_usd is validated, but the
            server buyback quote remains authoritative.
          </p>
          <SellCandidateList
            worldTimeMs={now}
            candidates={candidates}
            groups={visibleGroups}
            selection={selection}
            submitting={submitting}
            search={search}
            setSearch={setSearch}
            onToggleGroup={toggleGroup}
            onGroupQty={changeGroupQty}
            onToggleCandidate={toggleCandidate}
            onClear={() => setSelection({})}
            onSelectAll={selectAllAvailable}
            selectLabel={selectionFilterActive ? 'Select all visible' : 'Select all'}
            selectAllDisabled={selectableTargetCount === 0}
            clearDisabled={selectedLines.length === 0 || submitting}
            intakeBySku={intakeBySku}
            selectedUnits={selectedUnits}
            selectedValueCents={selectedValueCents}
            previewQuoteBySku={previewQuoteBySku}
          />
          {bidLevels && bidLevels.length > 0 && (
            <section
              aria-label="VAULT730 buyback bid depth"
              data-testid="sell-bid-depth"
              className="rounded-card border border-line bg-bg/40 p-2.5"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-micro font-medium text-text2">
                  Buyback bid depth{' '}
                  <span className="font-normal text-text3">
                    · {bidLevels.length} level{bidLevels.length === 1 ? '' : 's'}
                    {offerExpiresAtMs != null ? ` · expires ${new Date(offerExpiresAtMs).toISOString().slice(11, 16)} UTC` : ''}
                  </span>
                </p>
                {selectedBidOfferId != null && (
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => setSelectedBidOfferId(null)}
                  >
                    Clear bid level
                  </Button>
                )}
              </div>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {bidLevels.map((level) => {
                  const selected = selectedBidOfferId === level.offer_id
                  return (
                    <button
                      key={level.offer_id}
                      type="button"
                      disabled={submitting}
                      onClick={() =>
                        setSelectedBidOfferId(selected ? null : level.offer_id)
                      }
                      aria-pressed={selected}
                      aria-label={`Select buyback bid level ${level.level} from ${level.owner_label}: ${formatUsd(level.price_cents)} for up to ${level.qty} units`}
                      data-testid="sell-bid-level"
                      data-offer-id={level.offer_id}
                      className={`num rounded-md border px-2 py-1 text-left text-micro transition-colors ${
                        selected
                          ? 'border-lavender/60 bg-lavender/15 text-lavender'
                          : 'border-line bg-surface/60 text-text2 hover:border-lavender/40'
                      }`}
                    >
                      <span className="block font-semibold text-text">
                        {formatUsd(level.price_cents)}
                      </span>
                      <span className="block text-text3">
                        ×{level.qty} · {level.owner_label} · {level.source}
                      </span>
                    </button>
                  )
                })}
              </div>
              {selectedBidLevel && (
                <p className="mt-1.5 text-micro text-text3" data-testid="sell-bid-selected">
                  Selected level {selectedBidLevel.level} · floor {formatUsd(selectedBidLevel.price_cents)}
                </p>
              )}
            </section>
          )}
          <SellPreviewSection
            intakeError={intakeQuery.isError}
            selectedCount={selectedLines.length}
            preview={preview}
            previewLoading={previewLoading}
            previewError={previewError}
            previewBlockingError={previewBlockingError}
            blocked={blocked}
            blockedMessage={blockedMessage}
            limitedIntake={limitedIntake}
            executeError={executeError}
            primaryCandidate={primaryCandidate}
            primaryWatched={primaryWatched}
            toggleWatchPending={toggleWatch.isPending}
            onToggleNotify={toggleNotify}
            onClose={onClose}
            shownTierMultiplierBps={shownTierMultiplierBps}
            shownReserveMultiplierBps={shownReserveMultiplierBps}
            now={now}
            onRetryPreview={() => setReloadNonce((value) => value + 1)}
            nameForSku={(sku, instanceId) =>
              (instanceId ? candidateNames.get(instanceId) : undefined) ??
              candidateNames.get(sku)
            }
          />
        </div>
      )}
    </Modal>
  )
}