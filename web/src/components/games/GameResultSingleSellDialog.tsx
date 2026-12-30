import { errorMessage } from '../../api/client'
import type { GameOutcomeRef } from '../../api/games'
import type { BuybackPreviewResponse, BuybackResultResponse } from '../../api/types'
import type { KeyedPreviewResult } from '../../hooks/useKeyedPreview'
import { formatUsd, pluralize } from '../../lib/format'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'

export interface GameResultSingleSellDialogProps {
  open: boolean
  onClose: () => void
  onDone: () => void
  singleOutcome: GameOutcomeRef | null
  outcomeLabel: (outcome: GameOutcomeRef) => string
  lineName: (line: {
    kind: string
    item_id: string
    sku: string
    display_name?: string | null
  }) => string
  singleResult: BuybackResultResponse | null
  singlePreview: KeyedPreviewResult<BuybackPreviewResponse>
  singleTotal: number | undefined
  singleSubmitting: boolean
  singleRetry: boolean
  singleExecuteError: unknown
  onExecute: () => void
}

export function GameResultSingleSellDialog({
  open,
  onClose,
  onDone,
  singleOutcome,
  outcomeLabel,
  lineName,
  singleResult,
  singlePreview,
  singleTotal,
  singleSubmitting,
  singleRetry,
  singleExecuteError,
  onExecute,
}: GameResultSingleSellDialogProps) {
  return (
    <Modal
      open={open}
      onClose={onClose}
      title="Sell to VAULT"
      description="Preview the existing VAULT buyback quote, then confirm. Items locked on Vault/Trade, promo or unavailable items are rejected by the server."
      size="md"
      footer={
        singleResult ? (
          <Button variant="primary" onClick={onDone}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={singleSubmitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              loading={singleSubmitting || (singlePreview.loading && !singlePreview.data)}
              disabled={!singlePreview.data || singlePreview.loading || singleSubmitting}
              onClick={() => void onExecute()}
            >
              {singleRetry ? 'Retry sell' : 'Confirm sell'}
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
  )
}
