import type { ExchangePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { offerPartnerBalanceAfter, offerPreviewBlockers, exchangePreviewDecisionMeta } from '../../lib/exchange'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { DecisionBadge } from '../ui/StatusBadge'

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
  title?: string
  description?: string
  confirmLabel?: string
  /** Show the server decision (Exchange builder keeps the proposer warning). */
  decision?: string | null
  /** Explicit warning when the partner is predicted to decline. */
  declineWarning?: boolean
  message?: string
  /** Optional screen-level name resolver when preview lines lack names. */
  nameForSku?: (sku: string) => string | undefined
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
  title,
  description,
  confirmLabel = 'Confirm trade',
  decision,
  declineWarning = false,
  message,
  nameForSku,
}: TradeConfirmDialogProps) {
  const decisionMeta = decision ? exchangePreviewDecisionMeta(decision) : null
  const previewBlockers = offerPreviewBlockers(preview)
  const lineName = (line: { sku: string; display_name?: string | null }) =>
    itemDisplayName({
      display_name: line.display_name,
      name: nameForSku?.(line.sku),
      sku: line.sku,
    })
  return (
    <ConfirmDialog
      open={open && preview != null}
      onClose={() => {
        if (!loading) {
          onClose()
        }
      }}
      title={title ?? `Confirm trade with ${partnerName}?`}
      description={description ?? 'Accepted trades settle immediately and atomically.'}
      confirmLabel={confirmLabel}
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
          <SummaryRow
            label="Partner Vault after"
            value={formatUsd(offerPartnerBalanceAfter(preview))}
          />
          {preview.give_lines.length > 0 && (
            <div className="space-y-0.5 text-micro text-text2" data-testid="trade-confirm-give-lines">
              <p className="micro-label text-text3">You give</p>
              {preview.give_lines.map((line, index) => (
                <p key={`give:${index}:${line.instance_id ?? line.sku}`}>
                  {lineName(line)} ×{line.qty}
                </p>
              ))}
            </div>
          )}
          {preview.receive_lines.length > 0 && (
            <div className="space-y-0.5 text-micro text-text2" data-testid="trade-confirm-receive-lines">
              <p className="micro-label text-text3">You receive</p>
              {preview.receive_lines.map((line, index) => (
                <p key={`receive:${index}:${line.instance_id ?? line.sku}`}>
                  {lineName(line)} ×{line.qty}
                </p>
              ))}
            </div>
          )}
          {message && (
            <p className="rounded-control border border-line bg-bg/50 px-3 py-2 text-body-lg leading-relaxed text-text2">
              Message: {message}
            </p>
          )}
          {decisionMeta && <DecisionBadge decision={decision ?? 'manual'} block />}
          {declineWarning && (
            <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg text-loss">
              The partner is expected to decline these terms — you can still send the offer, or cancel and
              improve it.
            </p>
          )}
          {previewBlockers.length > 0 && (
            <ul
              role="alert"
              aria-label="Offer blockers"
              className="space-y-1 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg leading-relaxed text-loss"
            >
              {previewBlockers.map((blocker) => (
                <li key={blocker}>{blocker}</li>
              ))}
            </ul>
          )}
          {submitError != null && <InlineError error={submitError} />}
        </div>
      )}
    </ConfirmDialog>
  )
}
