import { Lock, ShieldAlert } from 'lucide-react'

import type { GameCaseCard as GameCaseCardModel } from '../../api/games'
import { isApiError } from '../../api/client'
import { gameUnavailableReasonLabel } from '../../lib/gameFilters'
import { formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'
import { QuantityStepper } from '../ui/QuantityControls'
import { InlineError } from '../ui/States'

const PRESETS = [1, 5, 10, 25, 50, 100]
const MAX_QTY = 100

export interface GameCaseOpenPanelProps {
  card: GameCaseCardModel
  qty: number
  onQtyChange: (qty: number) => void
  vaultCents: number | null
  submitting: boolean
  onOpen: () => void
  error: unknown
  onRetry?: (() => void) | null
  maxQty?: number
}

/** Bulk quantity picker, live cost, Vault balance gate and open action. */
export function GameCaseOpenPanel({
  card,
  qty,
  onQtyChange,
  vaultCents,
  submitting,
  onOpen,
  error,
  onRetry,
  maxQty = MAX_QTY,
}: GameCaseOpenPanelProps) {
  const totalCostCents = qty * card.price_cents
  const insufficientFunds = vaultCents != null && totalCostCents > vaultCents
  const unavailable = !card.available
  const disabled = unavailable || insufficientFunds || submitting || qty < 1
  const lockLabel = gameUnavailableReasonLabel(card.unavailable_reason)
  const apiError = isApiError(error) ? error : null

  return (
    <section
      aria-label="Open game case"
      data-testid="game-case-open-panel"
      className="games-panel games-panel-glow min-w-0 space-y-4 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <div>
        <p className="games-open-eyebrow text-[10px] font-semibold tracking-wide text-text3 uppercase">
          Open quantity
        </p>
        <QuantityStepper
          value={qty}
          min={1}
          max={maxQty}
          onChange={onQtyChange}
          label="Open quantity"
          presets={PRESETS}
          quickMax={false}
          disabled={submitting || unavailable}
          className="mt-1.5"
        />
      </div>

      <dl className="grid grid-cols-2 gap-2 text-xs">
        <div className="games-open-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Price per open</dt>
          <dd className="num mt-0.5 font-semibold text-text">{formatUsd(card.price_cents)}</dd>
        </div>
        <div className="games-open-tile rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Total cost</dt>
          <dd
            className="games-open-total num mt-0.5 font-semibold text-lavender"
            data-testid="game-total-cost"
          >
            {formatUsd(totalCostCents)}
          </dd>
        </div>
        <div className="games-open-tile col-span-2 flex items-center justify-between gap-2 rounded-card border border-line bg-bg/40 p-2.5">
          <dt className="text-[10px] tracking-wide text-text3 uppercase">Vault balance</dt>
          <dd className="num text-xs font-semibold text-text">
            {vaultCents == null ? '—' : formatUsd(vaultCents)}
          </dd>
        </div>
      </dl>

      {unavailable && (
        <p
          role="status"
          className="games-open-alert-warn flex items-start gap-2 rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-xs text-warn"
        >
          <Lock className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          {lockLabel || 'This case is currently unavailable.'}
          {card.event_tag ? ` · ${card.event_tag}` : ''}
        </p>
      )}
      {insufficientFunds && !unavailable && (
        <p
          role="status"
          className="games-open-alert-loss flex items-start gap-2 rounded-card border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
        >
          <ShieldAlert className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          Insufficient Vault balance — {formatUsd(totalCostCents - (vaultCents ?? 0))} short.
        </p>
      )}

      {error != null && (
        <div className="space-y-1">
          <InlineError error={error} onRetry={onRetry ?? undefined} />
          {apiError?.code && (
            <p className="num text-[10px] text-text3">Error code: {apiError.code}</p>
          )}
        </div>
      )}

      <Button
        variant="primary"
        size="lg"
        className="games-cta"
        fullWidth
        loading={submitting}
        disabled={disabled}
        onClick={onOpen}
      >
        {submitting
          ? 'Opening…'
          : unavailable
            ? 'Open case (unavailable)'
            : insufficientFunds
              ? 'Open case (insufficient funds)'
              : `Open case · ${formatUsd(totalCostCents)}`}
      </Button>
      <p className="text-center text-[10px] leading-relaxed text-text3">
        Every open is an independent draw from the explicit server drop table. Prizes are
        normal unlocked inventory items.
      </p>
    </section>
  )
}
