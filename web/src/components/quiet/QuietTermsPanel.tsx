import { AlertTriangle, Lock, ShieldAlert } from 'lucide-react'

import type {
  QuietCounterpartyInventory,
  QuietDeal,
  QuietIndication,
  QuietQuotePreview,
} from '../../api/types'
import { cn } from '../../lib/cn'
import { quietArchetypeLabel } from '../../lib/quiet'
import { Pill } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { InlineError } from '../ui/States'
import { QuietQuoteSummary } from './QuietQuoteSummary'

export interface QuietTermsPanelProps {
  mode: 'general' | 'indication' | 'counter'
  counterpartyLabel: string
  archetypeKey: string | null
  counterparties: QuietCounterpartyInventory[]
  counterpartiesLoading: boolean
  counterpartyId: string
  onSelectCounterparty: (id: string) => void
  counterDeal: QuietDeal | null
  lockedForIndication: boolean
  givePct: string
  onGivePctChange: (value: string) => void
  givePctError: boolean
  receivePct: string
  onReceivePctChange: (value: string) => void
  receivePctError: boolean
  pctError: string | null
  coolingOff: boolean
  topupError: string | null
  hasTerms: boolean
  indication: QuietIndication | null
  preview: QuietQuotePreview | null
  previewError: unknown
  previewLoading: boolean
  onRetryPreview: () => void
  onApplyCounterTopup: (cents: number) => void
  message: string
  onMessageChange: (value: string) => void
  submitError: unknown
  canSubmit: boolean
  isPending: boolean
  onSubmit: () => void
}

export function QuietTermsPanel({
  mode,
  counterpartyLabel,
  archetypeKey,
  counterparties,
  counterpartiesLoading,
  counterpartyId,
  onSelectCounterparty,
  counterDeal,
  lockedForIndication,
  givePct,
  onGivePctChange,
  givePctError,
  receivePct,
  onReceivePctChange,
  receivePctError,
  pctError,
  coolingOff,
  topupError,
  hasTerms,
  indication,
  preview,
  previewError,
  previewLoading,
  onRetryPreview,
  onApplyCounterTopup,
  message,
  onMessageChange,
  submitError,
  canSubmit,
  isPending,
  onSubmit,
}: QuietTermsPanelProps) {
  return (
    <Panel
      title="Quiet deal"
      subtitle={`${counterpartyLabel}${archetypeKey ? ` · ${quietArchetypeLabel(archetypeKey)}` : ''}`}
      icon={<ShieldAlert className="size-4" />}
      tone="lavender"
      className="xl:sticky xl:top-[var(--shell-sticky-top)]"
    >
      <div className="space-y-3">
        {mode === 'general' && (
          <div className="space-y-2">
            <p className="micro-label text-text3">Counterparty</p>
            {counterpartiesLoading ? (
              <p className="text-xs text-text3">Loading private books…</p>
            ) : (
              <div className="flex flex-wrap gap-1.5">
                {counterparties.map((cp) => (
                  <Pill
                    key={cp.id}
                    active={cp.id === counterpartyId}
                    onClick={() => {
                      onSelectCounterparty(cp.id)
                    }}
                  >
                    {cp.label}
                    <span className="ml-1 text-micro opacity-70">{quietArchetypeLabel(cp.archetype)}</span>
                  </Pill>
                ))}
              </div>
            )}
          </div>
        )}
        {mode === 'counter' && counterDeal && (
          <div className="rounded-control border border-lavender/30 bg-lavender/8 px-3 py-2 text-body-lg text-lavender">
            Countering {counterDeal.id} from {counterDeal.label}. Sending replaces the existing offer terms.
          </div>
        )}

        {!lockedForIndication && (
          <div className="grid grid-cols-2 gap-2">
            <label className="space-y-1">
              <span className="micro-label text-text3">Your items % FVM</span>
              <input
                value={givePct}
                onChange={(event) => onGivePctChange(event.target.value)}
                inputMode="decimal"
                placeholder="Default"
                className={cn(
                  'num h-8 w-full rounded-control border bg-bg/70 px-2 text-xs text-text outline-none',
                  givePctError ? 'border-loss/60' : 'border-line focus:border-lavender/50',
                )}
              />
            </label>
            <label className="space-y-1">
              <span className="micro-label text-text3">Receive % FVM</span>
              <input
                value={receivePct}
                onChange={(event) => onReceivePctChange(event.target.value)}
                inputMode="decimal"
                placeholder="Default"
                className={cn(
                  'num h-8 w-full rounded-control border bg-bg/70 px-2 text-xs text-text outline-none',
                  receivePctError ? 'border-loss/60' : 'border-line focus:border-lavender/50',
                )}
              />
            </label>
            {pctError && <p className="text-body-lg text-loss sm:col-span-2">{pctError}</p>}
            <p className="text-micro leading-relaxed text-text3 sm:col-span-2">
              Leave blank to use the archetype’s default percentage of FVM. The counterparty evaluates the
              agreed values and may accept, counter with a top-up, or decline.
            </p>
          </div>
        )}

        {coolingOff && (
          <div className="flex items-start gap-2 rounded-control border border-loss/35 bg-loss/10 px-3 py-2 text-body-lg text-loss">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            Cooling-off is active. Cipher is not accepting new Quiet deals until Exposure decays below the
            resume threshold.
          </div>
        )}

        {topupError && <p className="text-body-lg text-loss">{topupError}</p>}

        {mode === 'indication' && !hasTerms ? (
          <p className="text-xs text-text3">
            {indication?.side === 'bid'
              ? 'Select the exact units required for this bid to see the quote.'
              : 'Set a quantity to quote this indication.'}
          </p>
        ) : !hasTerms ? (
          <p className="rounded-card border border-dashed border-line-strong px-3 py-6 text-center text-xs leading-relaxed text-text3">
            Add items or a Vault top-up on either side to quote the deal: values, Cipher’s cut, required Vault
            Balance, Exposure delta and leak risk.
          </p>
        ) : topupError || pctError ? null : previewError ? (
          <InlineError error={previewError} onRetry={onRetryPreview} />
        ) : previewLoading && !preview ? (
          <p className="text-xs text-text3">Quoting counterparty and exposure…</p>
        ) : preview ? (
          <QuietQuoteSummary
            preview={preview}
            onApplyCounterTopup={onApplyCounterTopup}
          />
        ) : null}

        {!lockedForIndication && (
          <label className="block space-y-1">
            <span className="micro-label text-text3">Private message (optional)</span>
            <textarea
              value={message}
              onChange={(event) => onMessageChange(event.target.value.slice(0, 240))}
              rows={2}
              placeholder="Note for the counterparty via Cipher…"
              className="w-full resize-none rounded-control border border-line bg-bg/70 px-3 py-2 text-xs text-text outline-none focus:border-lavender/50"
            />
          </label>
        )}

        {submitError != null && <InlineError error={submitError} />}

        <Button
          fullWidth
          variant="primary"
          loading={isPending}
          disabled={!canSubmit}
          leftIcon={<Lock className="size-4" />}
          onClick={onSubmit}
        >
          {mode === 'counter'
            ? 'Send counter offer'
            : mode === 'indication'
              ? 'Confirm Quiet deal'
              : 'Send Quiet offer'}
        </Button>
        <p className="text-center text-micro leading-relaxed text-text3">
          Quiet deals settle privately with a 30-minute Market lock (available on Vault/Trade immediately) and zero public tape impact. Accepted terms may
          increase Exposure and risk a leak.
        </p>
      </div>
    </Panel>
  )
}
