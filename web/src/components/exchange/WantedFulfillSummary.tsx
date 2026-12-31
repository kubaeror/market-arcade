import { formatUsd } from '../../lib/format'
import { InlineError } from '../ui/States'

interface WantedFulfillSummaryProps {
  pricePerUnitCents: number
  selectedUnits: number
  requiredUnits: number
  fullFillValid: boolean
  estimatedPayoutCents: number
  submitError: unknown
}

export function WantedFulfillSummary({
  pricePerUnitCents,
  selectedUnits,
  requiredUnits,
  fullFillValid,
  estimatedPayoutCents,
  submitError,
}: WantedFulfillSummaryProps) {
  return (
    <>
      <div className="rounded-card border border-line bg-bg/50 p-3 text-xs">
        <div className="flex items-center justify-between">
          <span className="text-text3">Estimated payout (server finalizes)</span>
          <span className="num font-semibold text-lavender">{formatUsd(estimatedPayoutCents)}</span>
        </div>
        <div className="mt-1 flex items-center justify-between text-body-lg text-text3">
          <span>Deposit: your Vault Balance · no seller commission in v1</span>
          <span className="num">
            {selectedUnits} × {formatUsd(pricePerUnitCents)}
          </span>
        </div>
      </div>

      {!fullFillValid && selectedUnits > 0 && (
        <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
          This ad requires a full fill of {requiredUnits} unit{requiredUnits === 1 ? '' : 's'}. Select{' '}
          {requiredUnits - selectedUnits} more or deselect items.
        </p>
      )}
      {selectedUnits > requiredUnits && (
        <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg text-loss">
          Only {requiredUnits} unit{requiredUnits === 1 ? '' : 's'} remain on this ad.
        </p>
      )}
      {submitError != null && <InlineError error={submitError} />}
    </>
  )
}
