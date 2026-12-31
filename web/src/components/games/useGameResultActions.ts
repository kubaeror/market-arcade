import { useId, useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'

import {
  gamesApi,
  type GameOutcomeRef,
  type GamePreferencesPatch,
  type GameResultSellRequest,
  type GameResultSellResultResponse,
} from '../../api/games'
import { vaultApi } from '../../api/endpoints'
import { useKeyedPreview } from '../../hooks/useKeyedPreview'
import { useSellGameResults, useUpdateGamePreferences } from '../../hooks/gamesQueries'
import { centsToInput, parseUsdToCents } from '../../lib/format'
import {
  pendingRequestAfterError,
  resolveGameRequest,
  shouldRetryWithSameKey,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { groupGameOutcomes, remainingOutcomesAfterAutoSell } from '../../lib/gameOutcomeGroups'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import {
  listingEntriesFromGameOutcomes,
  marketBlockReasons,
  outcomeRefsFor,
  sellBlockReasons,
} from '../../lib/outcomes'
import { buildBuybackItems } from '../../lib/sell'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  batchDialogTitleFor,
  buildPreviewLineGroups,
  buildSkippedGroups,
  buildSoldGroups,
  canonicalOutcomeKey,
  failedBatchItemLabel,
  MAX_THRESHOLD_CENTS,
  outcomeName,
  type DialogState,
  type GameResultActionsModel,
  type GameResultActionsProps,
} from './gameResultActionsModel'

export type { GameResultActionsProps }

/** Owns all GameResultActions state, previews, handlers and derived view-model
 * values. Pure extraction of the logic previously inline in the component. */
export function useGameResultActions({
  outcomes,
  thresholdDefault = null,
  onDone,
  worldTimeMs = 0,
  nameForSku,
  autoSell = null,
}: GameResultActionsProps): GameResultActionsModel {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const sellResults = useSellGameResults()
  const updatePreferences = useUpdateGamePreferences()
  const thresholdId = useId()
  const autoThresholdId = useId()

  const [kept, setKept] = useState(false)
  const [dialog, setDialog] = useState<DialogState | null>(null)
  const [thresholdInput, setThresholdInput] = useState('')
  const [singleSubmitting, setSingleSubmitting] = useState(false)
  const [singleExecuteError, setSingleExecuteError] = useState<unknown>(null)
  const [singleResult, setSingleResult] = useState<
    Awaited<ReturnType<typeof vaultApi.buyback>> | null
  >(null)
  const [batchPending, setBatchPending] = useState<PendingGameRequest<GameResultSellRequest> | null>(
    null,
  )
  const [batchSubmitting, setBatchSubmitting] = useState(false)
  const [batchExecuteError, setBatchExecuteError] = useState<unknown>(null)
  const [batchResult, setBatchResult] = useState<GameResultSellResultResponse | null>(null)
  const [autoPending, setAutoPending] = useState<PendingGameRequest<GamePreferencesPatch> | null>(
    null,
  )
  const [autoSubmitting, setAutoSubmitting] = useState(false)
  const [autoExecuteError, setAutoExecuteError] = useState<unknown>(null)
  const [autoSaved, setAutoSaved] = useState(false)
  const [marketListOpen, setMarketListOpen] = useState(false)

  const activeOutcomes = useMemo(
    () => remainingOutcomesAfterAutoSell(outcomes, autoSell),
    [autoSell, outcomes],
  )
  const autoSoldCount = outcomes.length - activeOutcomes.length
  const singleOutcome = activeOutcomes.length === 1 ? activeOutcomes[0] : null
  const groups = useMemo(
    () => groupGameOutcomes(activeOutcomes, { nameForSku }),
    [activeOutcomes, nameForSku],
  )
  const marketListEntries = useMemo(
    () =>
      listingEntriesFromGameOutcomes(activeOutcomes, {
        nameForSku,
        nowMs: worldTimeMs,
      }),
    [activeOutcomes, nameForSku, worldTimeMs],
  )
  const outcomeCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const outcome of activeOutcomes) {
      const key = canonicalOutcomeKey(outcome)
      counts.set(key, (counts.get(key) ?? 0) + 1)
    }
    return counts
  }, [activeOutcomes])
  const outcomeLabel = (outcome: GameOutcomeRef): string => {
    const name = outcomeName(outcome, nameForSku)
    const qty = outcomeCounts.get(canonicalOutcomeKey(outcome)) ?? 1
    return qty > 1 ? `${name} ×${qty}` : name
  }
  const lineName = (line: {
    kind: string
    item_id: string
    sku: string
    display_name?: string | null
  }): string => {
    if (line.display_name) {
      return itemDisplayName({ display_name: line.display_name, sku: line.sku })
    }
    if (line.sku) {
      const mapped = nameForSku?.(line.sku)
      if (mapped) {
        return itemDisplayName({ name: mapped, sku: line.sku })
      }
    }
    const matching = outcomes.find(
      (outcome) => outcome.item_id === line.item_id && outcome.kind === line.kind,
    )
    if (matching) {
      return outcomeName(matching, nameForSku)
    }
    return itemDisplayName({ sku: line.sku })
  }
  const sellBlocked = useMemo(
    () =>
      activeOutcomes
        .map((outcome) => ({ outcome, reasons: sellBlockReasons(outcome, worldTimeMs) }))
        .filter((entry) => entry.reasons.length > 0),
    [activeOutcomes, worldTimeMs],
  )
  const marketBlocked = useMemo(
    () =>
      activeOutcomes
        .map((outcome) => ({ outcome, reasons: marketBlockReasons(outcome, worldTimeMs) }))
        .filter((entry) => entry.reasons.length > 0),
    [activeOutcomes, worldTimeMs],
  )
  const sellDisabled = activeOutcomes.length === 0 || sellBlocked.length > 0
  const marketDisabled = activeOutcomes.length === 0 || marketBlocked.length > 0
  const blockedReasonByKey = useMemo(() => {
    const map = new Map<string, string[]>()
    for (const { outcome, reasons } of [...sellBlocked, ...marketBlocked]) {
      const key = `${outcome.kind}:${outcome.item_id}`
      const existing = map.get(key) ?? []
      for (const reason of reasons) {
        if (!existing.includes(reason)) {
          existing.push(reason)
        }
      }
      map.set(key, existing)
    }
    return map
  }, [marketBlocked, sellBlocked])
  const blocked = useMemo(() => {
    const seen = new Set<string>()
    const entries: Array<{ outcome: GameOutcomeRef; reasons: string[] }> = []
    for (const outcome of activeOutcomes) {
      const key = canonicalOutcomeKey(outcome)
      if (seen.has(key)) {
        continue
      }
      const reasons = blockedReasonByKey.get(key) ?? []
      if (reasons.length > 0) {
        seen.add(key)
        entries.push({ outcome, reasons })
      }
    }
    return entries
  }, [activeOutcomes, blockedReasonByKey])

  const singleRequest = useMemo(
    () =>
      singleOutcome && singleOutcome.sku
        ? buildBuybackItems([
            {
              kind: singleOutcome.kind,
              id: singleOutcome.item_id,
              sku: singleOutcome.sku,
              qty: 1,
            },
          ])
        : [],
    [singleOutcome],
  )
  const singleRequestKey = useMemo(() => JSON.stringify(singleRequest), [singleRequest])

  const singlePreviewKey =
    dialog?.kind === 'single' && !singleResult && singleRequest.length > 0
      ? singleRequestKey
      : null
  const singlePreview = useKeyedPreview(
    singlePreviewKey,
    singleRequest.length > 0
      ? () => vaultApi.buybackPreview({ items: singleRequest })
      : null,
  )

  const thresholdCents = useMemo(() => {
    const thresholdMode =
      dialog?.kind === 'auto' ||
      (dialog?.kind === 'batch' && dialog.mode === 'below')
    if (!thresholdMode) {
      return undefined
    }
    const raw = thresholdInput.trim()
    if (!raw) {
      return null
    }
    const parsed = parseUsdToCents(raw)
    if (parsed == null || parsed > MAX_THRESHOLD_CENTS) {
      return Number.NaN
    }
    return parsed
  }, [dialog, thresholdInput])

  const scopedOutcomes = useMemo(() => {
    if (dialog?.kind === 'batch' && dialog.scopeSku) {
      return activeOutcomes.filter((outcome) => outcome.sku === dialog.scopeSku)
    }
    return activeOutcomes
  }, [activeOutcomes, dialog])

  const batchBody = useMemo<GameResultSellRequest | null>(() => {
    if (dialog?.kind !== 'batch' && dialog?.kind !== 'auto') {
      return null
    }
    const refs = outcomeRefsFor(scopedOutcomes)
    const thresholdMode =
      dialog.kind === 'auto' || (dialog.kind === 'batch' && dialog.mode === 'below')
    if (thresholdMode) {
      if (thresholdCents == null || Number.isNaN(thresholdCents) || thresholdCents < 1) {
        return null
      }
      return { items: refs, threshold_cents: thresholdCents }
    }
    return { items: refs }
  }, [dialog, scopedOutcomes, thresholdCents])

  const batchBodyKey = batchBody ? JSON.stringify(batchBody) : ''
  const batchPreviewKey =
    (dialog?.kind === 'batch' || dialog?.kind === 'auto') &&
    batchBody &&
    !(dialog.kind === 'batch' && batchResult)
      ? batchBodyKey
      : null
  const batchPreview = useKeyedPreview(
    batchPreviewKey,
    batchBody ? () => gamesApi.sellResultsPreview(batchBody) : null,
  )

  const thresholdInvalid =
    (dialog?.kind === 'auto' ||
      (dialog?.kind === 'batch' && dialog.mode === 'below')) &&
    thresholdInput.trim() !== '' &&
    (thresholdCents == null || Number.isNaN(thresholdCents))

  const openSingle = () => {
    if (sellDisabled || !singleOutcome) {
      return
    }
    setDialog({ kind: 'single' })
    setSingleExecuteError(null)
    setSingleResult(null)
    singlePreview.resetReload()
    batchPreview.resetReload()
  }

  const openBatch = (mode: 'all' | 'below', scopeSku?: string) => {
    if (sellDisabled && !scopeSku) {
      return
    }
    if (scopeSku) {
      const scoped = activeOutcomes.filter((outcome) => outcome.sku === scopeSku)
      if (
        scoped.length === 0 ||
        scoped.some((outcome) => sellBlockReasons(outcome, worldTimeMs).length > 0)
      ) {
        return
      }
    }
    setDialog({ kind: 'batch', mode, scopeSku })
    setThresholdInput(mode === 'below' && thresholdDefault != null ? centsToInput(thresholdDefault) : '')
    setBatchPending(null)
    setBatchExecuteError(null)
    setBatchResult(null)
    singlePreview.resetReload()
    batchPreview.resetReload()
  }

  const openAuto = () => {
    setDialog({ kind: 'auto' })
    setThresholdInput(thresholdDefault != null ? centsToInput(thresholdDefault) : '')
    setAutoPending(null)
    setAutoExecuteError(null)
    setAutoSaved(false)
    singlePreview.resetReload()
    batchPreview.resetReload()
  }

  const closeDialog = () => {
    setDialog(null)
    setSingleExecuteError(null)
    setSingleResult(null)
    setBatchPending(null)
    setBatchExecuteError(null)
    setBatchResult(null)
    setAutoPending(null)
    setAutoExecuteError(null)
    setAutoSaved(false)
    setThresholdInput('')
  }

  const finish = () => {
    closeDialog()
    onDone?.()
  }

  const executeSingle = async () => {
    if (singleSubmitting || singleRequest.length === 0 || singleResult) {
      return
    }
    setSingleSubmitting(true)
    setSingleExecuteError(null)
    try {
      const result = await vaultApi.buyback({ items: singleRequest })
      setSingleResult(result)
      invalidateVaultCommerce(queryClient)
    } catch (error) {
      setSingleExecuteError(error)
    } finally {
      setSingleSubmitting(false)
    }
  }

  const executeBatch = async () => {
    if (!batchBody || batchSubmitting || batchResult || !batchPreview.data?.can_execute) {
      return
    }
    const request = resolveGameRequest(batchPending, batchBody)
    setBatchPending(request)
    setBatchExecuteError(null)
    setBatchSubmitting(true)
    try {
      const result = await sellResults.mutateAsync({
        body: request.body,
        idempotencyKey: request.key,
      })
      setBatchResult(result)
      setBatchPending(null)
    } catch (error) {
      setBatchExecuteError(error)
      setBatchPending(pendingRequestAfterError(request, error))
    } finally {
      setBatchSubmitting(false)
    }
  }

  const executeAutoSave = async () => {
    if (
      autoSubmitting ||
      autoSaved ||
      thresholdCents == null ||
      Number.isNaN(thresholdCents) ||
      thresholdCents < 1
    ) {
      return
    }
    const body: GamePreferencesPatch = { auto_sell_threshold_cents: thresholdCents }
    const request = resolveGameRequest(autoPending, body)
    setAutoPending(request)
    setAutoExecuteError(null)
    setAutoSubmitting(true)
    try {
      await updatePreferences.mutateAsync({
        body: request.body,
        idempotencyKey: request.key,
      })
      setAutoPending(null)
      setAutoSaved(true)
    } catch (error) {
      setAutoExecuteError(error)
      setAutoPending(pendingRequestAfterError(request, error))
    } finally {
      setAutoSubmitting(false)
    }
  }

  const listOnMarket = () => {
    if (marketDisabled || activeOutcomes.length === 0) {
      return
    }
    const uniqueSkus = [...new Set(activeOutcomes.map((outcome) => outcome.sku))]
    if (uniqueSkus.length === 1) {
      navigate(`/market/${encodeURIComponent(uniqueSkus[0])}?intent=sell`)
      return
    }
    setMarketListOpen(true)
  }

  const singleTotal = singlePreview.data?.total_cents
  const batchError = batchPreview.error
  const batchPreviewData = batchPreview.data
  const batchSoldUnits = batchResult?.sold.reduce((sum, line) => sum + line.qty, 0) ?? 0
  const batchCanConfirm = Boolean(
    batchPreviewData?.can_execute && !batchPreview.loading && !batchSubmitting,
  )
  const batchNeedsRetry =
    batchExecuteError != null && shouldRetryWithSameKey(batchExecuteError)
  const singleRetry =
    singleExecuteError != null && shouldRetryWithSameKey(singleExecuteError)
  const autoRetry =
    autoExecuteError != null && shouldRetryWithSameKey(autoExecuteError)

  const previewGroups = batchPreviewData
    ? buildPreviewLineGroups(batchPreviewData.lines, lineName)
    : []

  const fallbackName = (sku: string, displayName?: string | null): string => {
    if (displayName) {
      return itemDisplayName({ display_name: displayName, sku })
    }
    const matching = outcomes.find((outcome) => outcome.sku === sku)
    if (matching) {
      return outcomeName(matching, nameForSku)
    }
    return itemDisplayName({ name: nameForSku?.(sku), sku })
  }

  const soldGroups = batchResult ? buildSoldGroups(batchResult, fallbackName) : []
  const skippedGroups = batchResult ? buildSkippedGroups(batchResult, fallbackName) : []

  const failedItemLabel = failedBatchItemLabel(
    batchExecuteError,
    activeOutcomes,
    outcomeLabel,
  )

  const batchDialogTitle = batchDialogTitleFor(dialog, groups)

  const changeBatchThreshold = (value: string) => {
    setThresholdInput(value)
    setBatchPending(null)
    setBatchExecuteError(null)
  }

  const changeAutoThreshold = (value: string) => {
    setThresholdInput(value)
    setAutoPending(null)
    setAutoExecuteError(null)
  }

  return {
    kept,
    setKept,
    dialog,
    thresholdInput,
    setThresholdInput,
    singleSubmitting,
    singleExecuteError,
    singleResult,
    batchPending,
    setBatchPending,
    batchSubmitting,
    batchExecuteError,
    setBatchExecuteError,
    batchResult,
    autoPending,
    setAutoPending,
    autoSubmitting,
    autoExecuteError,
    setAutoExecuteError,
    autoSaved,
    marketListOpen,
    setMarketListOpen,
    activeOutcomes,
    autoSoldCount,
    singleOutcome,
    groups,
    marketListEntries,
    outcomeLabel,
    lineName,
    sellDisabled,
    marketDisabled,
    blocked,
    singleRequest,
    singleRequestKey,
    singlePreview,
    thresholdCents,
    scopedOutcomes,
    batchBody,
    batchBodyKey,
    batchPreview,
    thresholdInvalid,
    singleTotal,
    batchError,
    batchPreviewData,
    batchSoldUnits,
    batchCanConfirm,
    batchNeedsRetry,
    singleRetry,
    autoRetry,
    previewGroups,
    fallbackName,
    soldGroups,
    skippedGroups,
    failedItemLabel,
    batchDialogTitle,
    thresholdId,
    autoThresholdId,
    singleOpen: dialog?.kind === 'single',
    batchOpen: dialog?.kind === 'batch',
    autoOpen: dialog?.kind === 'auto',
    batchBelowMode: dialog?.kind === 'batch' && dialog.mode === 'below',
    openSingle,
    openBatch,
    openAuto,
    closeDialog,
    finish,
    executeSingle,
    executeBatch,
    executeAutoSave,
    listOnMarket,
    changeBatchThreshold,
    changeAutoThreshold,
  }
}
