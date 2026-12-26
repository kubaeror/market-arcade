import { useId, useMemo, useState } from 'react'
import { useNavigate } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { Store, Tag, Wallet } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  gamesApi,
  type GameOutcomeRef,
  type GameResultSellRequest,
  type GameResultSellResultResponse,
} from '../../api/games'
import { vaultApi } from '../../api/endpoints'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useSellGameResults } from '../../hooks/gamesQueries'
import { centsToInput, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import {
  pendingRequestAfterError,
  resolveGameRequest,
  shouldRetryWithSameKey,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { invalidateVaultCommerce } from '../../lib/invalidation'
import { buildBuybackItems } from '../../lib/sell'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  isLockedForMarket,
  isLockedForNonMarket,
  lockBlockedReason,
} from '../../lib/locks'
import { BulkMarketLinksModal } from '../inventory/BulkMarketLinksModal'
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
}

type DialogState =
  | { kind: 'single' }
  | { kind: 'batch'; mode: 'all' | 'below' }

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

/** Result-screen action bar for case/upgrader/battle outcomes: Keep, single
 * Sell to VAULT via existing buyback, atomic batch Sell all below $X, and the
 * existing Market listing flow. Never silently auto-sells. */
export function GameResultActions({
  outcomes,
  thresholdDefault = null,
  onDone,
  worldTimeMs = 0,
  nameForSku,
}: GameResultActionsProps) {
  const navigate = useNavigate()
  const queryClient = useQueryClient()
  const sellResults = useSellGameResults()
  const thresholdId = useId()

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
  const [reloadNonce, setReloadNonce] = useState(0)
  const [marketLinksOpen, setMarketLinksOpen] = useState(false)

  const singleOutcome = outcomes.length === 1 ? outcomes[0] : null
  const outcomeCounts = useMemo(() => {
    const counts = new Map<string, number>()
    for (const outcome of outcomes) {
      const key = canonicalOutcomeKey(outcome)
      counts.set(key, (counts.get(key) ?? 0) + 1)
    }
    return counts
  }, [outcomes])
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
      outcomes
        .map((outcome) => ({ outcome, reasons: sellBlockReasons(outcome, worldTimeMs) }))
        .filter((entry) => entry.reasons.length > 0),
    [outcomes, worldTimeMs],
  )
  const marketBlocked = useMemo(
    () =>
      outcomes
        .map((outcome) => ({ outcome, reasons: marketBlockReasons(outcome, worldTimeMs) }))
        .filter((entry) => entry.reasons.length > 0),
    [outcomes, worldTimeMs],
  )
  const sellDisabled = outcomes.length === 0 || sellBlocked.length > 0
  const marketDisabled = outcomes.length === 0 || marketBlocked.length > 0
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
    for (const outcome of outcomes) {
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
  }, [blockedReasonByKey, outcomes])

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
    if (dialog?.kind !== 'batch' || dialog.mode !== 'below') {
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

  const batchBody = useMemo<GameResultSellRequest | null>(() => {
    if (dialog?.kind !== 'batch') {
      return null
    }
    const refs: GameResultSellRequest['items'] = []
    const seen = new Set<string>()
    for (const outcome of outcomes) {
      const key = canonicalOutcomeKey(outcome)
      if (seen.has(key)) {
        continue
      }
      seen.add(key)
      const qty = outcome.kind === 'stack' ? (outcomeCounts.get(key) ?? 1) : 1
      refs.push({ kind: outcome.kind, item_id: outcome.item_id, qty })
    }
    if (dialog.mode === 'below') {
      if (thresholdCents == null || Number.isNaN(thresholdCents) || thresholdCents < 1) {
        return null
      }
      return { items: refs, threshold_cents: thresholdCents }
    }
    return { items: refs }
  }, [dialog, outcomes, thresholdCents, outcomeCounts])

  const batchBodyKey = batchBody ? JSON.stringify(batchBody) : ''
  const batchPreviewKey =
    dialog?.kind === 'batch' && batchBody && !batchResult
      ? `${batchBodyKey}:${reloadNonce}`
      : null
  const batchPreview = useKeyedAsync(
    batchPreviewKey,
    batchBody ? () => gamesApi.sellResultsPreview(batchBody) : null,
  )

  const thresholdInvalid =
    dialog?.kind === 'batch' &&
    dialog.mode === 'below' &&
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

  const openBatch = (mode: 'all' | 'below') => {
    if (sellDisabled) {
      return
    }
    setDialog({ kind: 'batch', mode })
    setThresholdInput(mode === 'below' && thresholdDefault != null ? centsToInput(thresholdDefault) : '')
    setBatchPending(null)
    setBatchExecuteError(null)
    setBatchResult(null)
    setReloadNonce(0)
  }

  const closeDialog = () => {
    setDialog(null)
    setSingleExecuteError(null)
    setSingleResult(null)
    setBatchPending(null)
    setBatchExecuteError(null)
    setBatchResult(null)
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

  const listOnMarket = () => {
    if (marketDisabled || outcomes.length === 0) {
      return
    }
    const uniqueSkus = [...new Set(outcomes.map((outcome) => outcome.sku))]
    if (uniqueSkus.length === 1) {
      navigate(`/market/${encodeURIComponent(uniqueSkus[0])}?intent=sell`)
      return
    }
    setMarketLinksOpen(true)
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

  const singleTotal = singlePreview.data?.total_cents
  const batchError = batchPreview.error
  const batchPreviewData = batchPreview.data
  const batchSoldUnits = batchResult?.sold.reduce((sum, line) => sum + line.qty, 0) ?? 0
  const batchCanConfirm = Boolean(
    batchPreviewData?.can_execute && !batchPreview.loading && !batchSubmitting,
  )
  const batchNeedsRetry =
    batchExecuteError != null && shouldRetryWithSameKey(batchExecuteError)

  const failedItemLabel = (() => {
    if (!isApiError(batchExecuteError)) {
      return null
    }
    const itemId = batchExecuteError.extra<string>('item_id')
    const failedOutcome = itemId
      ? outcomes.find((outcome) => outcome.item_id === itemId)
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

  return (
    <section
      aria-label="Game result actions"
      data-testid="game-result-actions"
      className="games-panel games-result-actions min-w-0 space-y-2.5"
    >
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={() => { setKept(true); onDone?.() }}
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
          Sell to VAULT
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
        <Badge tone="outline" data-tone="outline" className="games-chip">
          {outcomes.length} outcome{outcomes.length === 1 ? '' : 's'}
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
        title={dialog?.kind === 'batch' && dialog.mode === 'below' ? 'Sell all below $X' : 'Sell to VAULT'}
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
                    {batchPreviewData.lines.map((line) => (
                      <li
                        key={`${line.kind}:${line.item_id}`}
                        data-testid="game-sell-line"
                        data-item-id={line.item_id}
                        className="rounded-card border border-line/70 bg-bg/30 px-2.5 py-2"
                      >
                        <div className="flex flex-wrap items-start justify-between gap-2">
                          <div className="min-w-0">
                            <p className="truncate font-semibold text-text">
                              {lineName(line)}
                            </p>
                            <p className="num truncate text-[10px] text-text3">
                              qty ×{line.qty}
                            </p>
                          </div>
                          <div className="shrink-0 text-right">
                            {line.selected ? (
                              <Badge tone="profit">Selected</Badge>
                            ) : (
                              <Badge tone="outline">Skipped</Badge>
                            )}
                            {line.current_intrinsic_value_cents != null && (
                              <p className="num mt-1 text-[10px] text-text3">
                                intrinsic {formatUsd(line.current_intrinsic_value_cents)}
                              </p>
                            )}
                            {line.buyback_total_cents != null && (
                              <p className="num text-[11px] font-semibold text-text">
                                Quote {formatUsd(line.buyback_total_cents)}
                              </p>
                            )}
                          </div>
                        </div>
                        {line.skip_reason && (
                          <p className="mt-1 text-[10px] text-text3">
                            Skip reason: <span className="num">{line.skip_reason}</span>
                          </p>
                        )}
                        {line.error && (
                          <p className="mt-1 text-[10px] text-loss">
                            {lineName(line)} · {line.error.code} — {line.error.message}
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

      <BulkMarketLinksModal
        open={marketLinksOpen}
        onClose={() => setMarketLinksOpen(false)}
        entries={[...new Map(outcomes.map((outcome) => [
          outcome.sku,
          { sku: outcome.sku, name: outcomeLabel(outcome) },
        ])).values()]}
        title="List on Market"
        description="Market order tickets are per SKU. Open a ticket for each outcome SKU to choose Limit, Market, Ladder or Iceberg; entries remain normal unlocked inventory items until listed."
      />
    </section>
  )
}
