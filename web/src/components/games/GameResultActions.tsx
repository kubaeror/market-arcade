import { useId, useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { Store, Tag, Wallet } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  gamesApi,
  type GameAutoSellResult,
  type GameOutcomeRef,
  type GamePreferencesPatch,
  type GameResultItemRef,
  type GameResultSellRequest,
  type GameResultSellResultResponse,
  type GameResultSkippedGroup,
  type GameResultSoldGroup,
} from '../../api/games'
import { vaultApi } from '../../api/endpoints'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useSellGameResults, useUpdateGamePreferences } from '../../hooks/gamesQueries'
import { centsToInput, formatFloatMicro, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import {
  pendingRequestAfterError,
  resolveGameRequest,
  shouldRetryWithSameKey,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import {
  groupGameOutcomes,
  remainingOutcomesAfterAutoSell,
} from '../../lib/gameOutcomeGroups'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import { listingEntriesFromGameOutcomes } from '../../lib/outcomes'
import { buildBuybackItems } from '../../lib/sell'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  isLockedForMarket,
  isLockedForNonMarket,
  lockBlockedReason,
} from '../../lib/locks'
import { BulkListMarketModal } from '../market/BulkListMarketModal'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'

const MAX_THRESHOLD_CENTS = 1_000_000_000

export interface GameResultActionsProps {
  outcomes: GameOutcomeRef[]
  thresholdDefault?: number | null
  onDone?: () => void
  /** World time used to treat expired cached locks as inert. */
  worldTimeMs?: number
  /** Optional screen-level catalog name resolver for SKU fallbacks. */
  nameForSku?: (sku: string) => string | undefined
  /** Server-authoritative auto-sell summary; sold refs are removed from actions. */
  autoSell?: GameAutoSellResult | null
}

type DialogState =
  | { kind: 'single' }
  | { kind: 'batch'; mode: 'all' | 'below'; scopeSku?: string }
  | { kind: 'auto' }

function outcomeName(
  outcome: GameOutcomeRef,
  nameForSku?: (sku: string) => string | undefined,
): string {
  return itemDisplayName({
    display_name: outcome.display_name,
    name: nameForSku?.(outcome.sku),
    sku: outcome.sku,
  })
}

function canonicalOutcomeKey(outcome: Pick<GameOutcomeRef, 'kind' | 'item_id'>): string {
  return `${outcome.kind}:${outcome.item_id}`
}

/** Dedupes exact server refs: repeated canonical stack ids carry summed qty;
 * unique instances remain individual qty-1 refs. */
function outcomeRefsFor(outcomes: GameOutcomeRef[]): GameResultItemRef[] {
  const refs = new Map<string, GameResultItemRef>()
  for (const outcome of outcomes) {
    const key = canonicalOutcomeKey(outcome)
    const existing = refs.get(key)
    if (existing) {
      if (outcome.kind === 'stack') {
        existing.qty = (existing.qty ?? 1) + 1
      }
      continue
    }
    refs.set(key, {
      kind: outcome.kind,
      item_id: outcome.item_id,
      qty: 1,
    })
  }
  return [...refs.values()]
}

function commonBlockReasons(outcome: GameOutcomeRef): string[] {
  const reasons: string[] = []
  if (outcome.promo) {
    reasons.push('Promo purchase cannot be sold through game result actions')
  }
  if (outcome.available === false) {
    reasons.push(outcome.unavailable_reason || 'Unavailable result item')
  }
  if (!outcome.sku?.trim()) {
    reasons.push('Missing SKU')
  }
  return reasons
}

/** Vault sell / batch sell is Platform 2: only Vault/Trade locks block it. */
function sellBlockReasons(outcome: GameOutcomeRef, nowMs?: number | null): string[] {
  const reasons = commonBlockReasons(outcome)
  if (isLockedForNonMarket(outcome, nowMs)) {
    reasons.push(lockBlockedReason(outcome, 'non_market', nowMs) ?? 'Locked on Vault/Trade')
  }
  return reasons
}

/** Market listing is Platform 1: only Market locks block it. */
function marketBlockReasons(outcome: GameOutcomeRef, nowMs?: number | null): string[] {
  const reasons = commonBlockReasons(outcome)
  if (isLockedForMarket(outcome, nowMs)) {
    reasons.push(lockBlockedReason(outcome, 'market', nowMs) ?? 'Locked on Market')
  }
  return reasons
}

interface PreviewLineGroup {
  sku: string
  name: string
  itemIds: string[]
  qty: number
  selectedQty: number
  skippedQty: number
  quoteCents: number
  intrinsicMinCents: number | null
  intrinsicMaxCents: number | null
  skipReasons: string[]
  errors: string[]
}

/** Result-screen action bar for case/upgrader/battle outcomes: grouped summary
 * before actions, Keep, per-group Sell all ×N, batch Sell all / Sell all below
 * $X, explicit opt-in Auto-sell groups below $X preference confirmation, and
 * the shared Market listing flow. Sell actions are always explicit; server
 * auto-sell runs only when the saved opt-in threshold preference is set. */
export function GameResultActions({
  outcomes,
  thresholdDefault = null,
  onDone,
  worldTimeMs = 0,
  nameForSku,
  autoSell = null,
}: GameResultActionsProps) {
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
  const [reloadNonce, setReloadNonce] = useState(0)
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
      ? `${singleRequestKey}:${reloadNonce}`
      : null
  const singlePreview = useKeyedAsync(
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
      ? `${batchBodyKey}:${reloadNonce}`
      : null
  const batchPreview = useKeyedAsync(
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
    setReloadNonce(0)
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
    setReloadNonce(0)
  }

  const openAuto = () => {
    setDialog({ kind: 'auto' })
    setThresholdInput(thresholdDefault != null ? centsToInput(thresholdDefault) : '')
    setAutoPending(null)
    setAutoExecuteError(null)
    setAutoSaved(false)
    setReloadNonce(0)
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

  if (kept) {
    return (
      <div
        data-testid="game-results-kept"
        className="games-panel rounded-card border border-line bg-bg/40 px-3 py-2 text-xs text-text2"
      >
        Results kept in inventory. Manage them from Inventory or result actions later.
      </div>
    )
  }

  if (activeOutcomes.length === 0 && outcomes.length > 0) {
    return (
      <div
        data-testid="game-result-actions-empty"
        className="games-panel rounded-card border border-line bg-bg/40 px-3 py-2 text-xs text-text2"
      >
        All {outcomes.length} outcome{outcomes.length === 1 ? ' was' : 's were'} auto-sold
        to VAULT by the saved opt-in preference. Review the auto-sell summary above;
        manage remaining items from Inventory.
      </div>
    )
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

  const previewGroups: PreviewLineGroup[] = []
  if (batchPreviewData) {
    const bySku = new Map<string, PreviewLineGroup>()
    for (const line of batchPreviewData.lines) {
      const key = line.sku || line.item_id
      let group = bySku.get(key)
      if (!group) {
        group = {
          sku: key,
          name: lineName({
            kind: line.kind,
            item_id: line.item_id,
            sku: line.sku,
            display_name: line.display_name,
          }),
          itemIds: [],
          qty: 0,
          selectedQty: 0,
          skippedQty: 0,
          quoteCents: 0,
          intrinsicMinCents: null,
          intrinsicMaxCents: null,
          skipReasons: [],
          errors: [],
        }
        bySku.set(key, group)
        previewGroups.push(group)
      }
      group.itemIds.push(line.item_id)
      group.qty += line.qty
      if (line.current_intrinsic_value_cents != null) {
        group.intrinsicMinCents =
          group.intrinsicMinCents == null
            ? line.current_intrinsic_value_cents
            : Math.min(group.intrinsicMinCents, line.current_intrinsic_value_cents)
        group.intrinsicMaxCents =
          group.intrinsicMaxCents == null
            ? line.current_intrinsic_value_cents
            : Math.max(group.intrinsicMaxCents, line.current_intrinsic_value_cents)
      }
      if (line.selected) {
        group.selectedQty += line.qty
        group.quoteCents += line.buyback_total_cents ?? 0
      } else {
        group.skippedQty += line.qty
      }
      if (line.skip_reason && !group.skipReasons.includes(line.skip_reason)) {
        group.skipReasons.push(line.skip_reason)
      }
      if (line.error) {
        group.errors.push(
          `${lineName({
            kind: line.kind,
            item_id: line.item_id,
            sku: line.sku,
            display_name: line.display_name,
          })} · ${line.error.code} — ${line.error.message}`,
        )
      }
    }
  }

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

  let soldGroups: GameResultSoldGroup[] = []
  let skippedGroups: GameResultSkippedGroup[] = []
  if (batchResult) {
    if (batchResult.sold_groups && batchResult.sold_groups.length > 0) {
      soldGroups = batchResult.sold_groups
    } else {
      const bySku = new Map<string, GameResultSoldGroup>()
      for (const line of batchResult.sold) {
        const existing = bySku.get(line.sku)
        if (existing) {
          existing.qty += line.qty
          existing.proceeds_cents += line.proceeds_cents
        } else {
          bySku.set(line.sku, {
            sku: line.sku,
            display_name: fallbackName(line.sku),
            qty: line.qty,
            proceeds_cents: line.proceeds_cents,
          })
        }
      }
      soldGroups = [...bySku.values()]
    }
    if (batchResult.skipped_groups && batchResult.skipped_groups.length > 0) {
      skippedGroups = batchResult.skipped_groups
    } else {
      const byKey = new Map<string, GameResultSkippedGroup>()
      for (const line of batchResult.skipped) {
        const reason = line.skip_reason ?? 'skipped'
        const key = `${line.sku}:${reason}`
        const existing = byKey.get(key)
        if (existing) {
          existing.qty += line.qty
        } else {
          byKey.set(key, {
            sku: line.sku,
            display_name:
              line.display_name ?? fallbackName(line.sku),
            qty: line.qty,
            reason,
          })
        }
      }
      skippedGroups = [...byKey.values()]
    }
  }

  const failedItemLabel = (() => {
    if (!isApiError(batchExecuteError)) {
      return null
    }
    const itemId = batchExecuteError.extra<string>('item_id')
    const failedOutcome = itemId
      ? activeOutcomes.find((outcome) => outcome.item_id === itemId)
      : undefined
    return failedOutcome ? outcomeLabel(failedOutcome) : itemId ? 'Item' : null
  })()
  const executeErrorAlert = batchExecuteError != null && (
    <div role="alert" className="space-y-1 rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss">
      <p>{errorMessage(batchExecuteError)}</p>
      {isApiError(batchExecuteError) &&
        (failedItemLabel || batchExecuteError.extra<string>('item_code')) && (
          <p className="num text-[11px]">
            {failedItemLabel ?? 'Item'} · {batchExecuteError.extra<string>('item_code') ?? '—'}
          </p>
        )}
    </div>
  )

  const scopedGroup =
    dialog?.kind === 'batch' && dialog.scopeSku
      ? groups.find((group) => group.sku === dialog.scopeSku)
      : null
  const batchDialogTitle =
    dialog?.kind === 'batch' && dialog.mode === 'below'
      ? 'Sell all below $X'
      : scopedGroup
        ? `Sell all ${scopedGroup.displayName} ×${scopedGroup.qty}`
        : 'Sell all'

  return (
    <section
      aria-label="Game result actions"
      data-testid="game-result-actions"
      className="games-panel games-result-actions min-w-0 space-y-2.5"
    >
      {autoSoldCount > 0 && (
        <p
          data-testid="game-result-auto-sold-state"
          className="rounded-card border border-profit/25 bg-profit/8 px-3 py-2 text-[11px] text-text2"
        >
          {autoSoldCount} outcome{autoSoldCount === 1 ? '' : 's'} already auto-sold to
          VAULT via the saved opt-in preference — actions below target remaining outcomes
          only.
        </p>
      )}

      {activeOutcomes.length > 1 && (
        <ul data-testid="game-result-groups" className="space-y-1.5">
          {groups.map((group) => {
            const groupBlocked = group.outcomes.some(
              (outcome) => sellBlockReasons(outcome, worldTimeMs).length > 0,
            )
            const floatText = group.floatRangeMicro
              ? ` · float ${formatFloatMicro(group.floatRangeMicro.minMicro)}–${formatFloatMicro(group.floatRangeMicro.maxMicro)}`
              : ''
            return (
              <li
                key={group.sku}
                data-testid="game-result-group"
                data-sku={group.sku}
                className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/70 bg-bg/35 px-2.5 py-2 text-xs"
              >
                <div className="min-w-0">
                  <p className="truncate font-semibold text-text">
                    {group.displayName} ×{group.qty}
                  </p>
                  <p className="num mt-0.5 truncate text-[10px] text-text3">
                    {group.hasUnique ? 'Unique' : 'Stack'}
                    {floatText} · est. {formatUsd(group.totalEstimatedValueCents)}
                  </p>
                </div>
                <Button
                  variant="secondary"
                  size="xs"
                  className="games-secondary shrink-0"
                  disabled={groupBlocked}
                  onClick={() => openBatch('all', group.sku)}
                >
                  Sell all ×{group.qty}
                </Button>
              </li>
            )
          })}
        </ul>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={() => {
            setKept(true)
            onDone?.()
          }}
        >
          Keep
        </Button>
        <Button
          variant="primary"
          size="sm"
          className="games-cta-cool"
          disabled={sellDisabled}
          onClick={() => {
            if (singleOutcome) {
              openSingle()
            } else {
              openBatch('all')
            }
          }}
          leftIcon={<Wallet className="size-3.5" aria-hidden />}
        >
          {singleOutcome ? 'Sell to VAULT' : 'Sell all'}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          disabled={marketDisabled}
          onClick={listOnMarket}
          leftIcon={<Store className="size-3.5" aria-hidden />}
        >
          List on Market
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          disabled={sellDisabled}
          onClick={() => openBatch('below')}
          leftIcon={<Tag className="size-3.5" aria-hidden />}
        >
          Sell all below $X
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={openAuto}
        >
          Auto-sell groups below $X
        </Button>
        <Badge tone="outline" data-tone="outline" className="games-chip">
          {activeOutcomes.length} outcome{activeOutcomes.length === 1 ? '' : 's'}
        </Badge>
      </div>

      {blocked.length > 0 && (
        <ul className="space-y-1 text-[11px] text-warn">
          {blocked.map(({ outcome, reasons }, index) => (
            <li key={`${canonicalOutcomeKey(outcome)}:${index}`}>
              {outcomeLabel(outcome)}: {reasons.join('; ')}
            </li>
          ))}
        </ul>
      )}

      <Modal
        open={dialog?.kind === 'single'}
        onClose={closeDialog}
        title="Sell to VAULT"
        description="Preview the existing VAULT buyback quote, then confirm. Items locked on Vault/Trade, promo or unavailable items are rejected by the server."
        size="md"
        footer={
          singleResult ? (
            <Button variant="primary" onClick={finish}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={closeDialog} disabled={singleSubmitting}>
                Cancel
              </Button>
              <Button
                variant="primary"
                loading={singleSubmitting || (singlePreview.loading && !singlePreview.data)}
                disabled={!singlePreview.data || singlePreview.loading || singleSubmitting}
                onClick={() => void executeSingle()}
              >
                {singleExecuteError != null && shouldRetryWithSameKey(singleExecuteError)
                  ? 'Retry sell'
                  : 'Confirm sell'}
              </Button>
            </>
          )
        }
      >
        <div className="space-y-3 text-xs">
          {singleOutcome && (
            <p className="text-text2" data-sku={singleOutcome.sku}>
              {outcomeLabel(singleOutcome)}
            </p>
          )}
          {singleResult ? (
            <div className="space-y-2 text-center" data-testid="game-single-sell-success">
              <p className="font-display text-base font-semibold text-profit">Sale complete</p>
              <p className="num text-sm font-bold text-text">
                {formatUsd(singleResult.total_cents)} credited to Vault
              </p>
              <p className="text-[11px] text-text3">{singleResult.message}</p>
            </div>
          ) : singlePreview.loading && !singlePreview.data ? (
            <p className="text-text3">Loading Vault buyback preview…</p>
          ) : singlePreview.error ? (
            <InlineError
              error={singlePreview.error}
              onRetry={() => setReloadNonce((value) => value + 1)}
            />
          ) : singlePreview.data ? (
            <div className="space-y-2 rounded-card border border-line bg-bg/40 p-3">
              <p className="text-text3">
                Vault buyback quote · {pluralize(singlePreview.data.item_count, 'item')}
              </p>
              <p className="num text-base font-bold text-text" data-testid="game-single-sell-total">
                {singleTotal != null ? formatUsd(singleTotal) : '—'}
              </p>
              {singlePreview.data.lines.map((line) => (
                <p
                  key={`${line.instance_id ?? line.sku}:${line.index}`}
                  className="text-[11px] text-text2"
                  data-line-sku={line.sku}
                >
                  {lineName({
                    kind: line.kind,
                    item_id: line.instance_id ?? line.sku,
                    sku: line.sku,
                    display_name: line.display_name,
                  })}{' '}
                  · qty {line.qty} · {line.intake_state}
                </p>
              ))}
            </div>
          ) : null}
          {singleExecuteError != null && (
            <div role="alert" className="rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-loss">
              {errorMessage(singleExecuteError)}
            </div>
          )}
        </div>
      </Modal>

      <Modal
        open={dialog?.kind === 'batch'}
        onClose={closeDialog}
        title={batchDialogTitle}
        description="Atomic all-or-nothing batch through VAULT buyback. Strict threshold selects outcomes with current intrinsic value strictly below the threshold; preview revalidates every item before confirmation."
        size="lg"
        footer={
          batchResult ? (
            <Button variant="primary" onClick={finish}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={closeDialog} disabled={batchSubmitting}>
                Cancel
              </Button>
              <Button
                variant="primary"
                loading={batchSubmitting}
                disabled={!batchCanConfirm && !batchNeedsRetry}
                onClick={() => void executeBatch()}
              >
                {batchNeedsRetry ? 'Retry sell' : 'Confirm sell'}
              </Button>
            </>
          )
        }
      >
        <div className="space-y-3 text-xs">
          {dialog?.kind === 'batch' && dialog.mode === 'below' && !batchResult && (
            <div className="space-y-1">
              <label htmlFor={thresholdId} className="text-[11px] font-semibold text-text2">
                Threshold ($)
              </label>
              <input
                id={thresholdId}
                type="text"
                inputMode="decimal"
                data-autofocus
                value={thresholdInput}
                onChange={(event) => {
                  setThresholdInput(event.target.value)
                  setBatchPending(null)
                  setBatchExecuteError(null)
                }}
                placeholder="e.g. 50.00"
                className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
              />
              <p className="text-[10px] text-text3">
                Strict comparator: server selects outcome intrinsic value &lt; threshold (integer cents).
              </p>
              {thresholdInvalid && (
                <p role="alert" className="text-[11px] text-warn">
                  Enter a valid dollar threshold.
                </p>
              )}
            </div>
          )}

          {batchResult ? (
            <div className="space-y-2" data-testid="game-result-sell-success">
              <p className="font-display text-base font-semibold text-profit">Batch sale complete</p>
              <p className="num text-sm font-bold text-text">
                Total proceeds {formatUsd(batchResult.total_proceeds_cents)}
              </p>
              <p className="num text-[11px] text-text2">
                Sold {batchResult.sold.length} · Skipped {batchResult.skipped.length}
                {batchSoldUnits > batchResult.sold.length
                  ? ` · ${batchSoldUnits} units sold`
                  : ''}
              </p>
              <p className="num text-[11px] text-text3">
                Vault balance after {formatUsd(batchResult.wallet_vault_after_cents)}
              </p>
              {soldGroups.length > 0 && (
                <ul className="space-y-1">
                  {soldGroups.map((group) => (
                    <li
                      key={`sold:${group.sku}`}
                      data-testid="game-result-sold-group"
                      data-sku={group.sku}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-profit/25 bg-profit/8 px-2.5 py-1.5"
                    >
                      <span className="min-w-0 truncate font-semibold text-text">
                        {fallbackName(group.sku, group.display_name)} ×{group.qty}
                      </span>
                      <span className="num shrink-0 font-semibold text-profit">
                        +{formatUsd(group.proceeds_cents)}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
              {skippedGroups.length > 0 && (
                <ul className="space-y-1">
                  {skippedGroups.map((group) => (
                    <li
                      key={`skipped:${group.sku}:${group.reason}`}
                      data-testid="game-result-skipped-group"
                      data-sku={group.sku}
                      data-reason={group.reason}
                      className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-warn/25 bg-warn/8 px-2.5 py-1.5"
                    >
                      <span className="min-w-0 truncate text-text2">
                        {fallbackName(group.sku, group.display_name)} ×{group.qty}
                      </span>
                      <span className="num shrink-0 text-[10px] text-warn">{group.reason}</span>
                    </li>
                  ))}
                </ul>
              )}
            </div>
          ) : (
            <>
              {dialog?.kind === 'batch' && dialog.mode === 'below' && thresholdCents === null && (
                <p className="text-[11px] text-text3">Enter a threshold in dollars to preview.</p>
              )}
              {batchError != null ? (
                <InlineError
                  error={batchError}
                  onRetry={() => setReloadNonce((value) => value + 1)}
                />
              ) : batchPreview.loading && !batchPreviewData ? (
                <p className="text-text3">Loading batch preview…</p>
              ) : batchPreviewData ? (
                <div className="space-y-2">
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2">
                    <span className="text-text3">
                      {batchPreviewData.selected_count} selected of{' '}
                      {pluralize(batchPreviewData.lines.length, 'item')}
                    </span>
                    <span className="num font-bold text-text" data-testid="game-batch-sell-total">
                      Total proceeds {formatUsd(batchPreviewData.total_proceeds_cents)}
                    </span>
                  </div>
                  <ul className="max-h-64 space-y-1.5 overflow-y-auto">
                    {previewGroups.map((group) => (
                      <li
                        key={group.sku}
                        data-testid="game-sell-line"
                        data-item-id={group.itemIds[0]}
                        data-sku={group.sku}
                        data-qty={group.qty}
                        className="rounded-card border border-line/70 bg-bg/30 px-2.5 py-2"
                      >
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div className="min-w-0">
                            <p className="truncate font-semibold text-text">
                              {group.name} ×{group.qty}
                            </p>
                            <p className="num truncate text-[10px] text-text3">
                              qty ×{group.qty}
                            </p>
                          </div>
                          <div className="shrink-0 text-right">
                            {group.selectedQty > 0 && group.skippedQty === 0 ? (
                              <Badge tone="profit">Selected</Badge>
                            ) : group.selectedQty > 0 ? (
                              <Badge tone="info">Partial</Badge>
                            ) : (
                              <Badge tone="outline">Skipped</Badge>
                            )}
                            {group.intrinsicMinCents != null && (
                              <p className="num mt-1 text-[10px] text-text3">
                                intrinsic {formatUsd(group.intrinsicMinCents)}
                                {group.intrinsicMaxCents != null &&
                                group.intrinsicMaxCents !== group.intrinsicMinCents
                                  ? `–${formatUsd(group.intrinsicMaxCents)}`
                                  : ''}
                              </p>
                            )}
                            {group.quoteCents > 0 && (
                              <p className="num text-[11px] font-semibold text-text">
                                Quote {formatUsd(group.quoteCents)}
                              </p>
                            )}
                          </div>
                        </div>
                        {group.skipReasons.length > 0 && (
                          <p className="mt-1 text-[10px] text-text3">
                            Skip reason:{' '}
                            <span className="num">{group.skipReasons.join(', ')}</span>
                          </p>
                        )}
                        {group.errors.length > 0 && (
                          <p className="mt-1 text-[10px] text-loss">
                            {group.errors.join(' · ')}
                          </p>
                        )}
                      </li>
                    ))}
                  </ul>
                  {!batchPreviewData.can_execute && !batchError && (
                    <p className="text-[11px] text-warn">
                      Preview cannot execute: fix or deselect invalid/skipped items first.
                    </p>
                  )}
                </div>
              ) : null}
              {executeErrorAlert}
            </>
          )}
        </div>
      </Modal>

      <Modal
        open={dialog?.kind === 'auto'}
        onClose={closeDialog}
        title="Auto-sell groups below $X"
        description="Explicit opt-in: save a threshold so eligible groups strictly below it are sold to VAULT automatically after future results. Protected, promo, locked or non-tradable groups are skipped; leave empty in preferences to turn off."
        size="lg"
        footer={
          autoSaved ? (
            <Button variant="primary" onClick={finish}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={closeDialog} disabled={autoSubmitting}>
                Cancel
              </Button>
              <Button
                variant="primary"
                loading={autoSubmitting}
                disabled={
                  thresholdCents == null ||
                  Number.isNaN(thresholdCents) ||
                  thresholdCents < 1 ||
                  autoSubmitting
                }
                onClick={() => void executeAutoSave()}
              >
                {autoExecuteError != null && shouldRetryWithSameKey(autoExecuteError)
                  ? 'Retry save'
                  : 'Save auto-sell'}
              </Button>
            </>
          )
        }
      >
        <div className="space-y-3 text-xs">
          {autoSaved ? (
            <p className="font-semibold text-profit" data-testid="game-auto-sell-saved">
              Auto-sell preference saved for future results.
            </p>
          ) : (
            <>
              <div className="space-y-1">
                <label htmlFor={autoThresholdId} className="text-[11px] font-semibold text-text2">
                  Threshold ($)
                </label>
                <input
                  id={autoThresholdId}
                  type="text"
                  inputMode="decimal"
                  data-autofocus
                  value={thresholdInput}
                  onChange={(event) => {
                    setThresholdInput(event.target.value)
                    setAutoPending(null)
                    setAutoExecuteError(null)
                  }}
                  placeholder="e.g. 5.00"
                  className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
                />
                <p className="text-[10px] text-text3">
                  Opt-in: this saved preference triggers server-authoritative atomic auto-sell for
                  eligible groups below the threshold after future results; default off.
                </p>
                {thresholdInvalid && (
                  <p role="alert" className="text-[11px] text-warn">
                    Enter a valid dollar threshold.
                  </p>
                )}
              </div>
              {thresholdCents === null && (
                <p className="text-[11px] text-text3">
                  Enter a threshold in dollars to preview eligible groups.
                </p>
              )}
              {batchError != null ? (
                <InlineError
                  error={batchError}
                  onRetry={() => setReloadNonce((value) => value + 1)}
                />
              ) : thresholdCents != null && !Number.isNaN(thresholdCents) ? (
                batchPreview.loading && !batchPreviewData ? (
                  <p className="text-text3">Loading grouped preview…</p>
                ) : batchPreviewData ? (
                  <div className="space-y-2">
                    <div className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2">
                      <span className="text-text3">
                        {batchPreviewData.selected_count} eligible of{' '}
                        {pluralize(batchPreviewData.lines.length, 'item')}
                      </span>
                      <span className="num font-bold text-text">
                        Estimated proceeds {formatUsd(batchPreviewData.total_proceeds_cents)}
                      </span>
                    </div>
                    <ul className="space-y-1.5">
                      {previewGroups.map((group) => (
                        <li
                          key={`auto:${group.sku}`}
                          data-testid="game-sell-line"
                          data-item-id={group.itemIds[0]}
                          data-sku={group.sku}
                          className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/70 bg-bg/30 px-2.5 py-1.5"
                        >
                          <span className="min-w-0 truncate font-semibold text-text">
                            {group.name} ×{group.qty}
                          </span>
                          <span className="num shrink-0 text-[11px] text-text2">
                            {group.selectedQty > 0
                              ? `est. +${formatUsd(group.quoteCents)}`
                              : group.skipReasons.join(', ') || 'skipped'}
                          </span>
                        </li>
                      ))}
                    </ul>
                  </div>
                ) : null
              ) : null}
              {autoExecuteError != null && (
                <div
                  role="alert"
                  className="rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-loss"
                >
                  {errorMessage(autoExecuteError)}
                </div>
              )}
            </>
          )}
        </div>
      </Modal>

      {marketListOpen && (
        <BulkListMarketModal
          open
          onClose={() => setMarketListOpen(false)}
          entries={marketListEntries}
          worldTimeMs={worldTimeMs > 0 ? worldTimeMs : undefined}
        />
      )}
    </section>
  )
}
