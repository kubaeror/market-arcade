import { errorMessage, isApiError } from '../../api/client'
import type {
  GameResultSellPreviewResponse,
  GameResultSellResultResponse,
  GameResultSkippedGroup,
  GameResultSoldGroup,
} from '../../api/games'
import type { KeyedPreviewResult } from '../../hooks/useKeyedPreview'
import { formatUsd, pluralize } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import type { PreviewLineGroup } from './gameResultActionsModel'

export interface GameResultBatchSellDialogProps {
  open: boolean
  belowMode: boolean
  title: string
  onClose: () => void
  onDone: () => void
  thresholdId: string
  thresholdInput: string
  onThresholdChange: (value: string) => void
  thresholdInvalid: boolean
  thresholdCents: number | null | undefined
  batchResult: GameResultSellResultResponse | null
  batchSubmitting: boolean
  batchCanConfirm: boolean
  batchNeedsRetry: boolean
  batchSoldUnits: number
  soldGroups: GameResultSoldGroup[]
  skippedGroups: GameResultSkippedGroup[]
  fallbackName: (sku: string, displayName?: string | null) => string
  batchError: unknown
  batchPreview: KeyedPreviewResult<GameResultSellPreviewResponse>
  batchPreviewData: GameResultSellPreviewResponse | null
  previewGroups: PreviewLineGroup[]
  batchExecuteError: unknown
  failedItemLabel: string | null
  onExecute: () => void
}

export function GameResultBatchSellDialog({
  open,
  belowMode,
  title,
  onClose,
  onDone,
  thresholdId,
  thresholdInput,
  onThresholdChange,
  thresholdInvalid,
  thresholdCents,
  batchResult,
  batchSubmitting,
  batchCanConfirm,
  batchNeedsRetry,
  batchSoldUnits,
  soldGroups,
  skippedGroups,
  fallbackName,
  batchError,
  batchPreview,
  batchPreviewData,
  previewGroups,
  batchExecuteError,
  failedItemLabel,
  onExecute,
}: GameResultBatchSellDialogProps) {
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
    <Modal
      open={open}
      onClose={onClose}
      title={title}
      description="Atomic all-or-nothing batch through VAULT buyback. Strict threshold selects outcomes with current intrinsic value strictly below the threshold; preview revalidates every item before confirmation."
      size="lg"
      footer={
        batchResult ? (
          <Button variant="primary" onClick={onDone}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={batchSubmitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              loading={batchSubmitting}
              disabled={!batchCanConfirm && !batchNeedsRetry}
              onClick={() => void onExecute()}
            >
              {batchNeedsRetry ? 'Retry sell' : 'Confirm sell'}
            </Button>
          </>
        )
      }
    >
      <div className="space-y-3 text-xs">
        {belowMode && !batchResult && (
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
              onChange={(event) => onThresholdChange(event.target.value)}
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
            {belowMode && thresholdCents === null && (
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
  )
}
