import { Link } from 'react-router-dom'
import { ArrowRight, Calculator, Wallet } from 'lucide-react'

import type { ExchangePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { exchangePreviewDecisionMeta } from '../../lib/exchange'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'

export interface TradeOfferBarProps {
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
  lastOfferMessage?: string | null
}

export function TradeOfferBar({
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
  lastOfferMessage,
}: TradeOfferBarProps) {
  const yourOffer = preview ? preview.profile_gives_value_cents : hasTerms ? null : 0
  const youReceive = preview ? preview.partner_gives_value_cents : hasTerms ? null : 0
  const balanceAfter = preview
    ? preview.profile_vault_balance_cents - preview.profile_required_vault_cents
    : vaultBalanceCents
  const decisionMeta = preview ? exchangePreviewDecisionMeta(preview.decision) : null
  const counterCents =
    preview?.decision === 'counter' ? (preview.counter_profile_topup_cents ?? null) : null
  const diff =
    preview && preview.profile_gives_value_cents !== preview.partner_gives_value_cents
      ? preview.profile_gives_value_cents - preview.partner_gives_value_cents
      : null
  const topupError = profileTopupError ?? partnerTopupError

  return (
    <section
      aria-label="Trade offer bar"
      className="sticky top-[100px] z-30 rounded-panel border border-line-strong bg-surface/95 px-3 py-2.5 shadow-card backdrop-blur"
      data-testid="trade-offer-bar"
    >
      <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
        <div className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1">
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">Your offer</p>
            <p className="num text-base font-bold text-white" data-testid="offer-your-offer">
              {yourOffer == null ? '…' : formatUsd(yourOffer)}
            </p>
            <p className="num text-[10px] text-text3">
              {giveCount} item{giveCount === 1 ? '' : 's'}
            </p>
          </div>
          <ArrowRight className="hidden size-4 text-text3 sm:block" aria-hidden />
          <div>
            <p className="text-[10px] tracking-wide text-text3 uppercase">You receive</p>
            <p className="num text-base font-bold text-mint" data-testid="offer-you-receive">
              {youReceive == null ? '…' : formatUsd(youReceive)}
            </p>
            <p className="num text-[10px] text-text3">
              {receiveCount} item{receiveCount === 1 ? '' : 's'} · {partnerName}
            </p>
          </div>
          <div className="hidden border-l border-line pl-3 sm:block">
            <p className="flex items-center gap-1 text-[10px] tracking-wide text-text3 uppercase">
              <Wallet className="size-3" aria-hidden /> Vault balance after
            </p>
            <p className="num text-sm font-semibold text-white" data-testid="offer-balance-after">
              {formatUsd(balanceAfter)}
            </p>
            {diff != null && (
              <p className="num text-[10px] text-text3">
                Difference {formatSignedUsd(diff)}
              </p>
            )}
          </div>
        </div>

        <div className="flex min-w-0 flex-1 flex-wrap items-end justify-end gap-2">
          <label className="w-[132px] shrink-0">
            <span className="mb-0.5 block text-[10px] tracking-wide text-text3 uppercase">
              Your Vault top-up
            </span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-[11px] text-text3">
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
          </label>
          <label className="w-[132px] shrink-0">
            <span className="mb-0.5 block text-[10px] tracking-wide text-text3 uppercase">
              Partner top-up
            </span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-2 -translate-y-1/2 text-[11px] text-text3">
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
          </label>

          <button
            type="button"
            aria-pressed={autoCover}
            onClick={() => onToggleAutoCover(!autoCover)}
            className={cn(
              'h-8 rounded-control border px-2.5 text-[11px] font-medium transition-colors',
              autoCover
                ? 'border-purple/60 bg-purple/20 text-lavender'
                : 'border-line bg-bg/55 text-text2 hover:border-line-strong hover:text-text',
            )}
          >
            Auto-cover from Vault balance
          </button>
          {counterCents != null && counterCents > 0 && (
            <button
              type="button"
              onClick={() => onCoverCounter(counterCents)}
              className="inline-flex h-8 items-center gap-1 rounded-control border border-mint/35 bg-mint/10 px-2.5 text-[11px] font-semibold text-mint transition-colors hover:bg-mint/20"
            >
              <Calculator className="size-3.5" aria-hidden /> Cover {formatUsd(counterCents)}
            </button>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-2">
          <Button variant="ghost" size="sm" onClick={onClear} disabled={!hasTerms && !profileTopup && !partnerTopup}>
            Clear
          </Button>
          <Link
            to="/exchange?tab=offers"
            className="hidden text-[11px] font-medium text-text2 hover:text-lavender sm:inline"
          >
            View offers
          </Link>
          <Button
            variant="primary"
            size="md"
            onClick={onSubmit}
            disabled={!canSubmit}
            loading={isPending}
            className="min-w-[92px]"
          >
            Trade
          </Button>
        </div>
      </div>

      {(decisionMeta || previewLoading || previewError != null || topupError) && (
        <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-line/70 pt-1.5 text-[11px]">
          {previewLoading && <span className="text-text3">Previewing offer…</span>}
          {decisionMeta && (
            <span
              className={cn(
                'font-semibold',
                decisionMeta.tone === 'profit'
                  ? 'text-mint'
                  : decisionMeta.tone === 'gold'
                    ? 'text-warn'
                    : decisionMeta.tone === 'loss'
                      ? 'text-loss'
                      : 'text-lavender',
              )}
            >
              {decisionMeta.label}
            </span>
          )}
          {preview && (
            <span className="num text-text3">
              Commission {formatUsd(preview.commission_cents)} · Vault required{' '}
              {formatUsd(preview.profile_required_vault_cents)}
            </span>
          )}
          {preview?.reason && <span className="text-text2">{preview.reason}</span>}
          {topupError && <span className="text-loss">{topupError}</span>}
          {previewError != null && (
            <InlineError error={previewError} onRetry={onRetryPreview} />
          )}
          {lastOfferMessage && <span className="text-mint">{lastOfferMessage}</span>}
        </div>
      )}
    </section>
  )
}
