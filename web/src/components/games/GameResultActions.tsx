import { Store, Tag, Wallet } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { formatFloatMicro, formatUsd, pluralize } from '../../lib/format'
import { shouldRetryWithSameKey } from '../../lib/gameRequests'
import { sellBlockReasons } from '../../lib/outcomes'
import { BulkListMarketModal } from '../market/BulkListMarketModal'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { canonicalOutcomeKey } from './gameResultActionsModel'
import {
  useGameResultActions,
  type GameResultActionsProps,
} from './useGameResultActions'

export type { GameResultActionsProps }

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
  const {
    kept,
    setKept,
    dialog,
    thresholdInput,
    setThresholdInput,
    singleSubmitting,
    singleExecuteError,
    singleResult,
    setBatchPending,
    batchSubmitting,
    batchExecuteError,
    setBatchExecuteError,
    batchResult,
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
    singlePreview,
    thresholdCents,
    batchPreview,
    thresholdInvalid,
    singleTotal,
    batchError,
    batchPreviewData,
    batchSoldUnits,
    batchCanConfirm,
    batchNeedsRetry,
    previewGroups,
    fallbackName,
    soldGroups,
    skippedGroups,
    failedItemLabel,
    batchDialogTitle,
    thresholdId,
    autoThresholdId,
    openSingle,
    openBatch,
    openAuto,
    closeDialog,
    finish,
    executeSingle,
    executeBatch,
    executeAutoSave,
    listOnMarket,
  } = useGameResultActions({
    outcomes,
    thresholdDefault,
    onDone,
    worldTimeMs,
    nameForSku,
    autoSell,
  })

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
              onRetry={singlePreview.reload}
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
                  onRetry={batchPreview.reload}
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
                  onRetry={batchPreview.reload}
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
