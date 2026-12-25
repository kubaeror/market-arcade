import { useState, type Ref } from 'react'
import { Link } from 'react-router-dom'
import { ArrowRight, Calculator, SlidersHorizontal, Wallet } from 'lucide-react'

import type { ExchangePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { offerPartnerBalanceAfter, offerPreviewBlockers } from '../../lib/exchange'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'
import { FilterField } from '../ui/Filters'
import { InlineError } from '../ui/States'
import { DecisionBadge } from '../ui/StatusBadge'

export interface TradeOfferBarProps {
  barRef?: Ref<HTMLElement>
  vaultBalanceCents: number
  hasTerms: boolean
  giveCount: number
  receiveCount: number
  profileTopup: string
  partnerTopup: string
  onProfileTopupChange: (value: string) => void
  onPartnerTopupChange: (value: string) => void
  profileTopupError: string | null
  partnerTopupError: string | null
  preview: ExchangePreview | null
  previewLoading: boolean
  previewError: unknown
  onRetryPreview: () => void
  autoCover: boolean
  onToggleAutoCover: (next: boolean) => void
  onCoverCounter: (cents: number) => void
  onClear: () => void
  canSubmit: boolean
  isPending: boolean
  onSubmit: () => void
  partnerName: string
  partnerVaultBalanceCents?: number | null
  submitLabel?: string
  message?: string
  onMessageChange?: (value: string) => void
  messageMaxLength?: number
}

export function TradeOfferBar({
  barRef,
  vaultBalanceCents,
  hasTerms,
  giveCount,
  receiveCount,
  profileTopup,
  partnerTopup,
  onProfileTopupChange,
  onPartnerTopupChange,
  profileTopupError,
  partnerTopupError,
  preview,
  previewLoading,
  previewError,
  onRetryPreview,
  autoCover,
  onToggleAutoCover,
  onCoverCounter,
  onClear,
  canSubmit,
  isPending,
  onSubmit,
  partnerName,
  partnerVaultBalanceCents,
  submitLabel = 'Trade',
  message,
  onMessageChange,
  messageMaxLength = 240,
}: TradeOfferBarProps) {
  const [termsOpen, setTermsOpen] = useState(false)
  const yourOffer = preview ? preview.profile_gives_value_cents : hasTerms ? null : 0
  const youReceive = preview ? preview.partner_gives_value_cents : hasTerms ? null : 0
  const balanceAfter = preview
    ? preview.profile_vault_balance_cents - preview.profile_required_vault_cents
    : vaultBalanceCents
  const partnerBalanceAfter = preview ? offerPartnerBalanceAfter(preview) : null
  const counterCents =
    preview?.decision === 'counter' ? (preview.counter_profile_topup_cents ?? null) : null
  const diff =
    preview && preview.profile_gives_value_cents !== preview.partner_gives_value_cents
      ? preview.profile_gives_value_cents - preview.partner_gives_value_cents
      : null
  const topupError = profileTopupError ?? partnerTopupError
  const previewBlockers = offerPreviewBlockers(preview)

  return (
    <section
      ref={barRef}
      aria-label="Trade offer bar"
      className="sticky top-[var(--shell-sticky-top)] z-30 max-h-[min(60dvh,420px)] overflow-y-auto rounded-panel border border-line-strong bg-surface/95 px-3 py-2 shadow-card backdrop-blur lg:max-h-none lg:overflow-visible"
      data-testid="trade-offer-bar"
    >
      <div className="mx-auto max-w-5xl">
        <div className="flex flex-wrap items-center justify-center gap-3">
          <div className="flex min-w-0 flex-wrap items-center justify-center gap-x-3 gap-y-1 sm:gap-x-4">
            <div className="min-w-0">
              <p className="text-micro tracking-wide text-text3 uppercase">Your offer</p>
              <p className="num text-sm font-bold text-white sm:text-base" data-testid="offer-your-offer">
                {yourOffer == null ? '…' : formatUsd(yourOffer)}
              </p>
              <p className="num text-micro text-text3">
                {giveCount} item{giveCount === 1 ? '' : 's'}
              </p>
            </div>
            <ArrowRight className="hidden size-4 text-text3 sm:block" aria-hidden />
            <div className="min-w-0">
              <p className="text-micro tracking-wide text-text3 uppercase">You receive</p>
              <p className="num text-sm font-bold text-mint sm:text-base" data-testid="offer-you-receive">
                {youReceive == null ? '…' : formatUsd(youReceive)}
              </p>
              <p className="num truncate text-micro text-text3">
                {receiveCount} item{receiveCount === 1 ? '' : 's'} · {partnerName}
              </p>
            </div>
            <div className="hidden border-l border-line pl-3 sm:block">
              <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
                <Wallet className="size-3" aria-hidden /> Vault balance after
              </p>
              <p className="num text-xs font-semibold text-white sm:text-sm" data-testid="offer-balance-after">
                {formatUsd(balanceAfter)}
              </p>
              {diff != null && (
                <p className="num text-micro text-text3">Difference {formatSignedUsd(diff)}</p>
              )}
            </div>
          </div>

          <div className="flex shrink-0 flex-wrap items-center justify-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              className="lg:hidden"
              aria-expanded={termsOpen}
              aria-controls="trade-offer-terms"
              leftIcon={<SlidersHorizontal className="size-3.5" aria-hidden />}
              onClick={() => setTermsOpen((value) => !value)}
            >
              {termsOpen ? 'Hide terms' : 'Terms'}
            </Button>
            <Button
              variant="primary"
              size="md"
              onClick={onSubmit}
              disabled={!canSubmit}
              loading={isPending}
              aria-describedby={!canSubmit ? 'trade-offer-status' : undefined}
              className="min-w-[76px] sm:min-w-[92px]"
            >
              {submitLabel}
            </Button>
          </div>
        </div>

        <div
          id="trade-offer-status"
          data-testid="trade-offer-status"
          className="mt-1.5 flex flex-wrap items-center justify-center gap-x-3 gap-y-1 border-t border-line/70 pt-1.5 text-center text-micro"
        >
          {!preview && !previewLoading && previewError == null && !topupError && !hasTerms && (
            <span className="text-text3">Add items or a Vault top-up to start an offer.</span>
          )}
          {!preview && !previewLoading && previewError == null && !topupError && hasTerms && (
            <span className="text-text3">Waiting for preview…</span>
          )}
          {previewLoading && <span className="text-text3">Previewing offer…</span>}
          {preview && <DecisionBadge decision={preview.decision} />}
          {preview && (
            <span className="num text-text3">
              Commission {formatUsd(preview.commission_cents)} · Vault required{' '}
              {formatUsd(preview.profile_required_vault_cents)}
            </span>
          )}
          {preview && partnerBalanceAfter != null && (
            <span
              data-testid="offer-partner-balance-after"
              className={cn(
                'num',
                partnerBalanceAfter < 0 ? 'font-semibold text-loss' : 'text-text3',
              )}
            >
              Partner Vault after {formatUsd(partnerBalanceAfter)}
            </span>
          )}
          {preview?.reason && <span className="text-text2">{preview.reason}</span>}
          {topupError && <span className="text-loss">{topupError}</span>}
          {previewError != null && <InlineError error={previewError} onRetry={onRetryPreview} />}
          {previewBlockers.length > 0 && (
            <ul
              id="trade-offer-blockers"
              data-testid="trade-offer-blockers"
              role="alert"
              className="mx-auto basis-full max-w-2xl space-y-1 rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-loss"
            >
              {previewBlockers.map((issue) => (
                <li key={issue}>{issue}</li>
              ))}
            </ul>
          )}
        </div>

        <div
          id="trade-offer-terms"
          className={cn('mt-2 border-t border-line/70 pt-2', termsOpen ? 'block' : 'hidden lg:block')}
        >
          <div className="flex flex-wrap items-end justify-center gap-2">
            <div className="w-[136px] shrink-0">
              <FilterField label="Your Vault top-up">
                <div className="relative">
                  <span className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-micro text-text3">
                    $
                  </span>
                  <input
                    value={profileTopup}
                    onChange={(event) => onProfileTopupChange(event.target.value)}
                    inputMode="decimal"
                    placeholder="0.00"
                    aria-label="Your Vault top-up"
                    className={cn(
                      'num h-8 w-full rounded-control border bg-bg/80 pr-2 pl-5 text-xs text-text outline-none',
                      profileTopupError ? 'border-loss/60' : 'border-line focus:border-purple/60',
                    )}
                  />
                </div>
              </FilterField>
            </div>
            <div className="w-[136px] shrink-0">
              <FilterField
                label="Partner top-up"
                hint={
                  partnerVaultBalanceCents != null
                    ? `Partner has ${formatUsd(partnerVaultBalanceCents)}`
                    : undefined
                }
              >
                <div className="relative">
                  <span className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-micro text-text3">
                    $
                  </span>
                  <input
                    value={partnerTopup}
                    onChange={(event) => onPartnerTopupChange(event.target.value)}
                    inputMode="decimal"
                    placeholder="0.00"
                    aria-label="Partner top-up"
                    className={cn(
                      'num h-8 w-full rounded-control border bg-bg/80 pr-2 pl-5 text-xs text-text outline-none',
                      partnerTopupError ? 'border-loss/60' : 'border-line focus:border-purple/60',
                    )}
                  />
                </div>
              </FilterField>
            </div>
            {onMessageChange && (
              <div className="min-w-[160px] flex-1 basis-[200px]">
                <FilterField label="Message (optional)">
                  <input
                    value={message ?? ''}
                    onChange={(event) =>
                      onMessageChange(event.target.value.slice(0, messageMaxLength))
                    }
                    maxLength={messageMaxLength}
                    placeholder="Add a short note for the partner…"
                    aria-label="Offer message"
                    className="h-8 w-full min-w-0 rounded-control border border-line bg-bg/80 px-2 text-xs text-text outline-none focus:border-purple/60"
                  />
                </FilterField>
              </div>
            )}
            <Button
              variant={autoCover ? 'active' : 'secondary'}
              size="sm"
              aria-pressed={autoCover}
              onClick={() => onToggleAutoCover(!autoCover)}
            >
              Auto-cover from Vault balance
            </Button>
            {counterCents != null && counterCents > 0 && (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => onCoverCounter(counterCents)}
                leftIcon={<Calculator className="size-3.5" aria-hidden />}
              >
                Cover {formatUsd(counterCents)}
              </Button>
            )}
            <div className="flex items-center gap-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={onClear}
                disabled={!hasTerms && !profileTopup && !partnerTopup}
              >
                Clear
              </Button>
              <Link
                to="/exchange?tab=offers"
                className="hidden text-micro font-medium text-text2 hover:text-lavender sm:inline"
              >
                View offers
              </Link>
            </div>
          </div>
        </div>
      </div>
    </section>
  )
}
