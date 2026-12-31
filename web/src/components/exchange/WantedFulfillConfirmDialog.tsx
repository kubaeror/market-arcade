import type { ItemSelection } from '../../lib/items'
import { formatUsd } from '../../lib/format'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'

interface WantedFulfillConfirmDialogProps {
  open: boolean
  pending: boolean
  onClose: () => void
  onConfirm: (selection: ItemSelection) => void
  selection: ItemSelection
  selectedUnits: number
  estimatedPayoutCents: number
  pricePerUnitCents: number
  submitError: unknown
}

export function WantedFulfillConfirmDialog({
  open,
  pending,
  onClose,
  onConfirm,
  selection,
  selectedUnits,
  estimatedPayoutCents,
  pricePerUnitCents,
  submitError,
}: WantedFulfillConfirmDialogProps) {
  return (
    <ConfirmDialog
      open={open}
      onClose={() => {
        if (!pending) {
          onClose()
        }
      }}
      title={`Deliver ${selectedUnits} unit${selectedUnits === 1 ? '' : 's'} to fulfill this ad?`}
      description="Delivery is atomic: matching items leave your inventory, the buyer receives them with a 30-minute Market lock, and escrow pays your Vault Balance."
      confirmLabel={`Fulfill for ${formatUsd(estimatedPayoutCents)}`}
      variant="primary"
      loading={pending}
      onConfirm={() => onConfirm(selection)}
    >
      <div className="space-y-1 text-xs text-text2">
        <div className="flex justify-between">
          <span>Units delivered</span>
          <span className="num text-text">{selectedUnits}</span>
        </div>
        <div className="flex justify-between">
          <span>Price per unit</span>
          <span className="num text-text">{formatUsd(pricePerUnitCents)}</span>
        </div>
        <div className="flex justify-between border-t border-line pt-1">
          <span>Escrow payout to Vault Balance</span>
          <span className="num font-semibold text-lavender">{formatUsd(estimatedPayoutCents)}</span>
        </div>
        {submitError != null && <InlineError error={submitError} />}
      </div>
    </ConfirmDialog>
  )
}
