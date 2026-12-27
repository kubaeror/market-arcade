import { useState, type Ref } from 'react'
import { Calculator, SlidersHorizontal, Wallet } from 'lucide-react'

import type { ShopTradePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  isShopRevalidatable,
  shopCardIssueReason,
  shopChangeText,
  shopGiveLineLabel,
  shopInsufficientFundsWarning,
  shopIssueLabel,
  shopNoPayoutWarning,
  shopReceiveLineLabel,
} from '../../lib/shop'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Countdown } from '../ui/Countdown'
import { InlineError } from '../ui/States'

export interface ShopOfferBarProps {
  barRef?: Ref<HTMLElement>
  vaultBalanceCents: number
  hasTerms: boolean
  hasGive: boolean
  hasReceive: boolean
  giveCount: number
  receiveCount: number
  preview: ShopTradePreview | null
  previewLoading: boolean
  previewError: unknown
  onRetryPreview: () => void
  onRevalidate: () => void
  onClear: () => void
  canSubmit: boolean
  isPending: boolean
  onSubmit: () => void
  worldTimeMs: number
  nameForLine?: (line: { sku: string; instance_id?: string | null }) => string
  nameForSku?: (sku: string) => string | undefined
}

export function ShopOfferBar({
  barRef,
  vaultBalanceCents,
  hasTerms,
  hasGive,
  hasReceive,
  giveCount,
  receiveCount,
  preview,
  previewLoading,
  previewError,
  onRetryPreview,
  onRevalidate,
  onClear,
  canSubmit,
  isPending,
  onSubmit,
  worldTimeMs,
  nameForLine,
  nameForSku,
}: ShopOfferBarProps) {
  const [detailsOpen, setDetailsOpen] = useState(false)
  const yourOffer = preview ? preview.give_value_cents : hasTerms ? null : 0
  const youReceive = preview ? preview.receive_value_cents : hasTerms ? null : 0
  const balanceAfter = preview ? preview.vault_balance_after_cents : vaultBalanceCents
  const noPayout = shopNoPayoutWarning(preview)
  const insufficientFunds = shopInsufficientFundsWarning(preview)
  const unavailable = Boolean(
    preview && (!preview.all_available || preview.receive_lines.some((line) => !line.valid)),
  )
  const changedLines = preview?.changed_lines ?? []
  const issues = preview?.issues ?? []
  const revalidatable = isShopRevalidatable(preview)
  const ready = Boolean(preview?.can_execute) && !previewLoading && previewError == null
  const resolvedLineName = (
    line: { sku: string; instance_id?: string | null },
    fallback: () => string,
  ) =>
    nameForLine?.(line) ??
    (() => {
      const mapped = nameForSku?.(line.sku)
      return mapped ? itemDisplayName({ name: mapped, sku: line.sku }) : fallback()
    })()

  return (
    <section
      ref={barRef}
      aria-label="VAULT730 Shop trade offer bar"
      className="sticky top-[var(--shell-sticky-top)] z-30 max-h-[min(60dvh,460px)] overflow-y-auto rounded-panel border border-line-strong bg-surface/95 px-3 py-2 shadow-card backdrop-blur lg:max-h-none lg:overflow-visible"
      data-testid="shop-offer-bar"
    >
      <div className="mx-auto max-w-5xl">
        <div className="flex flex-wrap items-center justify-center gap-3">
          <div className="flex min-w-0 flex-wrap items-center justify-center gap-x-3 gap-y-1 sm:gap-x-4">
            <div className="min-w-0">
              <p className="text-micro tracking-wide text-text3 uppercase">Your offer</p>
              <p className="num text-sm font-bold text-white sm:text-base" data-testid="shop-your-offer">
                {yourOffer == null ? '…' : formatUsd(yourOffer)}
              </p>
              <p className="num text-micro text-text3">
                {giveCount} item{giveCount === 1 ? '' : 's'}
              </p>
            </div>
            <Calculator className="hidden size-4 text-text3 sm:block" aria-hidden />
            <div className="min-w-0">
              <p className="text-micro tracking-wide text-text3 uppercase">You receive</p>
              <p className="num text-sm font-bold text-mint sm:text-base" data-testid="shop-you-receive">
                {youReceive == null ? '…' : formatUsd(youReceive)}
              </p>
              <p className="num truncate text-micro text-text3">
                {receiveCount} item{receiveCount === 1 ? '' : 's'} · VAULT730 Shop
              </p>
            </div>
            <div className="hidden border-l border-line pl-3 sm:block">
              <p className="flex items-center gap-1 text-micro tracking-wide text-text3 uppercase">
                <Wallet className="size-3" aria-hidden /> Vault balance after
              </p>
              <p className="num text-xs font-semibold text-white sm:text-sm" data-testid="shop-balance-after">
                {formatUsd(balanceAfter)}
              </p>
              {preview && preview.required_topup_cents > 0 && (
                <p className="num text-micro text-text3" data-testid="shop-required-topup">
                  Top-up {formatUsd(preview.required_topup_cents)}
                </p>
              )}
              {preview && preview.promo_savings_cents > 0 && (
                <p className="num text-micro text-mint" data-testid="shop-promo-savings">
                  Promo savings {formatUsd(preview.promo_savings_cents)}
                </p>
              )}
              {preview && preview.shortfall_cents > 0 && (
                <p className="num text-micro font-semibold text-loss" data-testid="shop-shortfall">
                  Shortfall {formatUsd(preview.shortfall_cents)}
                </p>
              )}
            </div>
          </div>

          <div className="flex shrink-0 flex-wrap items-center justify-center gap-1.5">
            <Button
              variant="secondary"
              size="sm"
              className="lg:hidden"
              aria-expanded={detailsOpen}
              aria-controls="shop-offer-details"
              leftIcon={<SlidersHorizontal className="size-3.5" aria-hidden />}
              onClick={() => setDetailsOpen((value) => !value)}
            >
              {detailsOpen ? 'Hide details' : 'Details'}
            </Button>
            <Button
              variant="primary"
              size="md"
              onClick={onSubmit}
              disabled={!canSubmit}
              loading={isPending}
              aria-describedby={!canSubmit ? 'shop-offer-status' : undefined}
              className="min-w-[92px] sm:min-w-[116px]"
            >
              {isPending ? 'Confirming…' : 'Trade with Shop'}
            </Button>
          </div>
        </div>

        <div
          id="shop-offer-status"
          data-testid="shop-offer-status"
          className="mt-1.5 flex flex-wrap items-center justify-center gap-x-3 gap-y-1 border-t border-line/70 pt-1.5 text-center text-micro"
        >
          {!hasTerms && !previewLoading && previewError == null && (
            <span className="text-text3">
              Add VAULT730 Shop items and tradable inventory items to start a trade.
            </span>
          )}
          {hasTerms && !hasGive && previewError == null && (
            <span className="text-warn">Add at least one tradable inventory item to give.</span>
          )}
          {hasTerms && !hasReceive && previewError == null && (
            <span className="text-warn">Add at least one VAULT730 Shop item to receive.</span>
          )}
          {hasTerms && hasGive && hasReceive && !preview && !previewLoading && previewError == null && (
            <span className="text-text3">Waiting for preview…</span>
          )}
          {previewLoading && <span className="text-text3">Previewing shop trade…</span>}
          {preview && (
            <>
              {ready ? (
                <Badge tone="profit">Ready to trade</Badge>
              ) : noPayout ? (
                <Badge tone="loss">No payout</Badge>
              ) : changedLines.length > 0 ? (
                <Badge tone="warn">Review changes</Badge>
              ) : unavailable ? (
                <Badge tone="loss">Unavailable</Badge>
              ) : insufficientFunds ? (
                <Badge tone="loss">Insufficient Vault Balance</Badge>
              ) : (
                <Badge tone="warn">Not ready</Badge>
              )}
              <span className="num text-text3" data-testid="shop-give-total">
                Give {formatUsd(preview.give_value_cents)}
              </span>
              <span className="num text-text3" data-testid="shop-receive-total">
                Receive {formatUsd(preview.receive_value_cents)}
              </span>
              <span className="num text-text3">
                Required top-up {formatUsd(preview.required_topup_cents)}
              </span>
              <span className="num text-text3">
                Vault Balance after {formatUsd(preview.vault_balance_after_cents)}
              </span>
              {preview.promo_savings_cents > 0 && (
                <span className="num text-mint">
                  Promo savings {formatUsd(preview.promo_savings_cents)}
                </span>
              )}
              <span className="text-text3">Market Balance is never used.</span>
            </>
          )}
          {previewError != null && <InlineError error={previewError} onRetry={onRetryPreview} />}
          {noPayout && (
            <p
              role="alert"
              data-testid="shop-no-payout-warning"
              className="mx-auto basis-full max-w-2xl rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-loss"
            >
              {noPayout}
            </p>
          )}
          {insufficientFunds && (
            <p
              role="alert"
              data-testid="shop-insufficient-funds"
              className="mx-auto basis-full max-w-2xl rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-loss"
            >
              {insufficientFunds}
            </p>
          )}
          {unavailable && (
            <p
              role="alert"
              data-testid="shop-unavailable-warning"
              className="mx-auto basis-full max-w-2xl rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-loss"
            >
              Some selected shop items are out of stock, promo allocation changed or unavailable.
            </p>
          )}
          {changedLines.length > 0 && (
            <div
              role="alert"
              data-testid="shop-changed-lines"
              className="mx-auto basis-full max-w-2xl space-y-1 rounded-control border border-warn/35 bg-warn/10 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-warn"
            >
              <p className="font-semibold">Preview quote changed — review before executing.</p>
              <ul className="list-disc space-y-0.5 pl-4">
                {changedLines.map((change, index) => (
                  <li key={`${change.reason}:${change.index}:${change.sku}:${index}`}>
                    {shopChangeText(change, nameForSku)}
                  </li>
                ))}
              </ul>
              {revalidatable && (
                <Button
                  variant="secondary"
                  size="xs"
                  data-testid="shop-revalidate"
                  onClick={onRevalidate}
                >
                  Accept updated prices
                </Button>
              )}
            </div>
          )}
          {issues.length > 0 && (
            <ul
              role="alert"
              aria-label="Shop preview issues"
              data-testid="shop-issues"
              className="mx-auto basis-full max-w-2xl space-y-1 rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-left text-body-lg leading-relaxed text-loss"
            >
              {issues.map((issue, index) => (
                <li
                  key={`${issue.code}:${issue.sku ?? ''}:${issue.instance_id ?? ''}:${index}`}
                  data-issue-code={issue.code}
                >
                  {shopIssueLabel(issue, nameForSku)}
                </li>
              ))}
            </ul>
          )}
        </div>

        <div
          id="shop-offer-details"
          className={cn('mt-2 border-t border-line/70 pt-2', detailsOpen ? 'block' : 'hidden lg:block')}
        >
          {preview ? (
            <div className="space-y-2">
              <div className="grid gap-2 md:grid-cols-2">
                <section aria-label="Give items">
                  <p className="text-micro font-semibold tracking-wide text-text3 uppercase">
                    You give ({formatQty(preview.give_item_count)})
                  </p>
                  <ul className="mt-1 space-y-1 text-micro" data-testid="shop-give-lines">
                    {preview.give_lines.map((line) => (
                      <li
                        key={`${line.index}:${line.instance_id ?? line.sku}`}
                        className="flex items-start justify-between gap-2 rounded-control border border-line bg-bg/40 px-2 py-1.5"
                      >
                        <span className="min-w-0">
                          <span className="block truncate text-text2">
                            {resolvedLineName(line, () => shopGiveLineLabel(line))}
                          </span>
                          <span className="num text-text3">
                            ×{formatQty(line.qty)} · {formatUsd(line.unit_value_cents)} each
                            {line.promo_purchase
                              ? ` · A-1 promo guard cap ${formatUsd(line.promo_guard_cap_cents ?? 0)}`
                              : ''}
                          </span>
                        </span>
                        <span className="num shrink-0 font-semibold text-text">
                          {formatUsd(line.line_value_cents)}
                        </span>
                      </li>
                    ))}
                  </ul>
                </section>

                <section aria-label="Receive shop items">
                  <p className="text-micro font-semibold tracking-wide text-text3 uppercase">
                    You receive ({formatQty(preview.receive_item_count)})
                  </p>
                  <ul className="mt-1 space-y-1 text-micro" data-testid="shop-receive-lines">
                    {preview.receive_lines.map((line) => (
                      <li
                        key={`${line.index}:${line.kind}:${line.instance_id ?? line.sku}`}
                        data-kind={line.kind}
                        data-testid="shop-preview-receive-line"
                        className={cn(
                          'rounded-control border px-2 py-1.5',
                          line.valid
                            ? 'border-line bg-bg/40'
                            : 'border-loss/40 bg-loss/8',
                        )}
                      >
                        <div className="flex items-start justify-between gap-2">
                          <span className="min-w-0">
                            <span className="block truncate text-text2">
                              {resolvedLineName(line, () => shopReceiveLineLabel(line))}
                            </span>
                            <span className="num text-text3">
                              ×{formatQty(line.qty)} · {formatUsd(line.unit_price_cents)} each
                              {line.promo_savings_cents > 0
                                ? ` · promo save ${formatUsd(line.promo_savings_cents)}`
                                : ''}
                            </span>
                            {line.promo_end_at_ms != null && (
                              <span className="num block text-lavender">
                                <Countdown
                                  targetMs={line.promo_end_at_ms}
                                  nowMs={worldTimeMs}
                                  prefix="promo ends"
                                />
                              </span>
                            )}
                            {!line.valid && line.reason && (
                              <span className="block text-warn">
                                {shopCardIssueReason(line.reason)}
                                {line.available === 0 ? ' (0 available)' : ` (${line.available} available)`}
                              </span>
                            )}
                          </span>
                          <span className="num shrink-0 font-semibold text-text">
                            {formatUsd(line.line_total_cents)}
                          </span>
                        </div>
                      </li>
                    ))}
                  </ul>
                </section>
              </div>
              {preview.give_exceeds_receive && (
                <p className="text-micro font-semibold text-loss">
                  Excess give value {formatUsd(preview.excess_give_value_cents)} is never paid out.
                </p>
              )}
            </div>
          ) : (
            <p className="text-micro text-text3">
              Selected items will appear after the server preview responds.
            </p>
          )}
          <div className="mt-2 flex flex-wrap items-center justify-center gap-2">
            <p className="max-w-xl text-center text-micro leading-relaxed text-text3">
              Give-side value uses TradeDesk receive valuation (83% FVM) with the permanent A-1
              promo-purchase guard. Vault Balance covers any top-up; Market Balance is never used
              and excess give value is never paid out.
            </p>
            <Button
              variant="ghost"
              size="sm"
              onClick={onClear}
              disabled={!hasTerms}
              data-testid="shop-clear"
            >
              Clear
            </Button>
          </div>
        </div>
      </div>
    </section>
  )
}
