import type { ExchangePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'

function SummaryRow({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="flex items-center justify-between gap-4 text-xs">
      <span className="text-text3">{label}</span>
      <span className={cn('num font-medium text-text', strong && 'font-bold text-white')}>{value}</span>
    </div>
  )
}

export interface TradeConfirmDialogProps {
  open: boolean
  partnerName: string
  preview: ExchangePreview | null
  submitError: unknown
  loading: boolean
  canSubmit: boolean
  onClose: () => void
  onConfirm: () => void
}

export function TradeConfirmDialog({
  open,
  partnerName,
  preview,
  submitError,
  loading,
  canSubmit,
  onClose,
  onConfirm,
}: TradeConfirmDialogProps) {
  return (
    <ConfirmDialog
      open={open && preview != null}
      onClose={() => {
        if (!loading) {
          onClose()
        }
      }}
      title={`Confirm trade with ${partnerName}?`}
      description="Accepted trades settle immediately and atomically."
      confirmLabel="Confirm trade"
      variant="primary"
      loading={loading}
      disabled={!canSubmit}
      onConfirm={onConfirm}
    >
      {preview && (
        <div className="space-y-2">
          <SummaryRow label="Your offer (partner value)" value={formatUsd(preview.profile_gives_value_cents)} />
          <SummaryRow label="You receive (partner value)" value={formatUsd(preview.partner_gives_value_cents)} />
          <SummaryRow label="Exchange commission" value={formatUsd(preview.commission_cents)} />
          <SummaryRow label="Your Vault top-up" value={formatUsd(preview.profile_topup_cents)} />
          <SummaryRow label="Partner Vault top-up" value={formatUsd(preview.partner_topup_cents)} />
          <SummaryRow label="Vault required" value={formatUsd(preview.profile_required_vault_cents)} />
          <SummaryRow
            label="Vault Balance after"
            value={formatUsd(preview.profile_vault_balance_cents - preview.profile_required_vault_cents)}
            strong
          />
          {!preview.items_valid && (
            <p className="text-body-lg text-loss">One or more selected items are no longer available.</p>
          )}
          {submitError != null && <InlineError error={submitError} />}
        </div>
      )}
    </ConfirmDialog>
  )
}
