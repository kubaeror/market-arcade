import { ShieldAlert } from 'lucide-react'

import type { QuietQuotePreview } from '../../api/types'
import { formatPercentBps } from '../../lib/format'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { InlineError } from '../ui/States'
import { QuietQuoteSummary } from './QuietQuoteSummary'

/** Final confirmation modal for sending/countering/executing a Quiet deal. */
export function QuietDealConfirmDialog({
  open,
  mode,
  preview,
  canSubmit,
  isPending,
  submitError,
  onClose,
  onConfirm,
}: {
  open: boolean
  mode: 'general' | 'indication' | 'counter'
  preview: QuietQuotePreview | null
  canSubmit: boolean
  isPending: boolean
  submitError: unknown
  onClose: () => void
  onConfirm: () => void
}) {
  return (
    <ConfirmDialog
      open={open && preview != null}
      onClose={onClose}
      title={
        mode === 'counter'
          ? 'Send Quiet counter offer?'
          : mode === 'indication'
            ? 'Confirm Quiet deal?'
            : 'Send Quiet offer?'
      }
      description="This is a private, financial transaction. Once accepted it settles atomically and cannot be reversed."
      confirmLabel={
        mode === 'counter'
          ? 'Send counter offer'
          : mode === 'indication'
            ? 'Confirm Quiet deal'
            : 'Send Quiet offer'
      }
      variant="primary"
      loading={isPending}
      disabled={!canSubmit}
      onConfirm={onConfirm}
    >
      {preview && (
        <div className="space-y-3">
          <QuietQuoteSummary preview={preview} />
          <div className="flex items-start gap-2 rounded-card border border-warn/35 bg-warn/8 px-3 py-2.5 text-body-lg leading-relaxed text-warn">
            <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
            <div>
              <p className="font-semibold">Explicit quiet-trade warning</p>
              <p className="text-text2">
                No public print, tape entry, FVM move or SSE event is emitted. Cipher’s cut is charged
                from your Vault Balance. Exposure rises by{' '}
                <span className="num">{preview.exposure_after - preview.exposure_before}</span> to{' '}
                <span className="num">{preview.exposure_after}</span>/100, with an estimated leak
                chance of{' '}
                <span className="num">
                  {formatPercentBps(preview.leak_chance_bps, { signed: false, decimals: 2 })}
                </span>
                . A
                leak can surface a Rumor, Whale Watch or named Exposé and move markets later. Received
                items are locked on Market for 30 game minutes (available on Vault/Trade immediately).
              </p>
            </div>
          </div>
          {submitError != null && <InlineError error={submitError} />}
        </div>
      )}
    </ConfirmDialog>
  )
}
