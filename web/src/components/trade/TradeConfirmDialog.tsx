import type { ExchangeLineQuote, ExchangePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { offerPartnerBalanceAfter, offerPreviewBlockers, exchangePreviewDecisionMeta } from '../../lib/exchange'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { DecisionBadge } from '../ui/StatusBadge'

function SummaryRow({ label, value, strong }: { label: string; value: string; strong?: boolean }) {
  return (
    <div className="flex min-w-0 items-center justify-between gap-2 text-xs">
      <span className="min-w-0 truncate text-text3">{label}</span>
      <span
        className={cn(
          'num shrink-0 text-right font-medium whitespace-nowrap text-text',
          strong && 'font-bold text-white',
        )}
      >
        {value}
      </span>
    </div>
  )
}

interface AggregatedExchangeLine {
  sku: string
  name: string
  qty: number
}

/** Collapses lines sharing a SKU into one real-name row summing quantity. */
function aggregateExchangeLines(
  lines: ExchangeLineQuote[],
  nameForSku?: (sku: string) => string | undefined,
): AggregatedExchangeLine[] {
  const grouped = new Map<string, ExchangeLineQuote[]>()
  for (const line of lines) {
    const existing = grouped.get(line.sku)
    if (existing) {
      existing.push(line)
    } else {
      grouped.set(line.sku, [line])
    }
  }
  const aggregated: AggregatedExchangeLine[] = []
  for (const [sku, skuLines] of grouped.entries()) {
    const qty = skuLines.reduce((sum, line) => sum + line.qty, 0)
    const explicitName =
      skuLines.find((line) => line.display_name?.trim())?.display_name?.trim() ?? null
    const fallbackName = nameForSku?.(sku)?.trim() || null
    const name = itemDisplayName({
      display_name: explicitName,
      name: fallbackName ?? undefined,
      sku,
    })
    aggregated.push({ sku, name, qty })
  }
  return aggregated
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
  const giveLines = preview ? aggregateExchangeLines(preview.give_lines, nameForSku) : []
  const receiveLines = preview ? aggregateExchangeLines(preview.receive_lines, nameForSku) : []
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
        <div className="min-w-0 space-y-3">
          <div
            data-testid="trade-confirm-totals"
            className="sticky top-0 z-10 grid min-w-0 grid-cols-1 gap-x-4 gap-y-1.5 rounded-card border border-line bg-surface/95 p-3 backdrop-blur-sm sm:grid-cols-2"
          >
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
          </div>

          {(giveLines.length > 0 || receiveLines.length > 0) && (
            <div
              data-testid="trade-confirm-lines-scroll"
              role="region"
              aria-label="Trade item lines"
              tabIndex={0}
              className="min-w-0 max-h-[40vh] space-y-2 overflow-y-auto overscroll-contain rounded-card border border-line bg-bg/30 p-3 focus-visible:outline-2 focus-visible:outline-lavender sm:max-h-64"
            >
              {giveLines.length > 0 && (
                <div
                  className="min-w-0 space-y-1 text-micro text-text2"
                  data-testid="trade-confirm-give-lines"
                  aria-label="You give items"
                >
                  <p className="micro-label text-text3">You give</p>
                  {giveLines.map((line) => (
                    <p
                      key={`give:${line.sku}`}
                      data-testid="trade-confirm-line"
                      className="min-w-0 break-words"
                    >
                      {line.name} ×{line.qty}
                    </p>
                  ))}
                </div>
              )}
              {receiveLines.length > 0 && (
                <div
                  className="min-w-0 space-y-1 text-micro text-text2"
                  data-testid="trade-confirm-receive-lines"
                  aria-label="You receive items"
                >
                  <p className="micro-label text-text3">You receive</p>
                  {receiveLines.map((line) => (
                    <p
                      key={`receive:${line.sku}`}
                      data-testid="trade-confirm-line"
                      className="min-w-0 break-words"
                    >
                      {line.name} ×{line.qty}
                    </p>
                  ))}
                </div>
              )}
            </div>
          )}

          {message && (
            <p className="break-words rounded-control border border-line bg-bg/50 px-3 py-2 text-body-lg leading-relaxed text-text2">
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
