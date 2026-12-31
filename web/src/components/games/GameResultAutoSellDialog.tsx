import { errorMessage } from '../../api/client'
import type { GameResultSellPreviewResponse } from '../../api/games'
import type { KeyedPreviewResult } from '../../hooks/useKeyedPreview'
import { formatUsd, pluralize } from '../../lib/format'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import type { PreviewLineGroup } from './gameResultActionsModel'

export interface GameResultAutoSellDialogProps {
  open: boolean
  onClose: () => void
  onDone: () => void
  autoSaved: boolean
  autoSubmitting: boolean
  autoRetry: boolean
  autoExecuteError: unknown
  autoThresholdId: string
  thresholdInput: string
  onThresholdChange: (value: string) => void
  thresholdInvalid: boolean
  thresholdCents: number | null | undefined
  batchError: unknown
  batchPreview: KeyedPreviewResult<GameResultSellPreviewResponse>
  batchPreviewData: GameResultSellPreviewResponse | null
  previewGroups: PreviewLineGroup[]
  onExecute: () => void
}

export function GameResultAutoSellDialog({
  open,
  onClose,
  onDone,
  autoSaved,
  autoSubmitting,
  autoRetry,
  autoExecuteError,
  autoThresholdId,
  thresholdInput,
  onThresholdChange,
  thresholdInvalid,
  thresholdCents,
  batchError,
  batchPreview,
  batchPreviewData,
  previewGroups,
  onExecute,
}: GameResultAutoSellDialogProps) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Auto-sell groups below $X"
      description="Explicit opt-in: save a threshold so eligible groups strictly below it are sold to VAULT automatically after future results. Protected, promo, locked or non-tradable groups are skipped; leave empty in preferences to turn off."
      size="lg"
      footer={
        autoSaved ? (
          <Button variant="primary" onClick={onDone}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={autoSubmitting}>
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
              onClick={() => void onExecute()}
            >
              {autoRetry ? 'Retry save' : 'Save auto-sell'}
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
                onChange={(event) => onThresholdChange(event.target.value)}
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
  )
}
