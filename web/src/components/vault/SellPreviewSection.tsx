import { AlertTriangle, Bell, BellRing, ExternalLink, ShieldCheck } from 'lucide-react'
import { Link } from 'react-router-dom'

import { formatApiError } from '../../api/client'
import type { BuybackPreviewResponse } from '../../api/types'
import { intakeStateLabel } from '../../lib/enumLabels'
import { formatCountdown, formatPercentBps, formatUsd } from '../../lib/format'
import type { SellCandidate } from '../../lib/sell'
import { itemDisplayName } from '../../lib/skuDisplay'
import { quotaRemainingUnits, quotaRemainingValueCents } from '../../lib/vault'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function SellPreviewSection({
  intakeError,
  selectedCount,
  preview,
  previewLoading,
  previewError,
  previewBlockingError,
  blocked,
  blockedMessage,
  limitedIntake,
  executeError,
  primaryCandidate,
  primaryWatched,
  toggleWatchPending,
  onToggleNotify,
  onClose,
  shownTierMultiplierBps,
  shownReserveMultiplierBps,
  now,
  onRetryPreview,
  nameForSku,
}: {
  intakeError: boolean
  selectedCount: number
  preview: BuybackPreviewResponse | null
  previewLoading: boolean
  previewError: unknown
  previewBlockingError: { code: string } | null
  blocked: boolean
  blockedMessage: string | null
  limitedIntake: boolean
  executeError: unknown
  primaryCandidate: SellCandidate | null
  primaryWatched: boolean
  toggleWatchPending: boolean
  onToggleNotify: () => void
  onClose: () => void
  shownTierMultiplierBps: number | null
  shownReserveMultiplierBps: number | null
  now: number
  onRetryPreview: () => void
  nameForSku?: (sku: string, instanceId?: string | null) => string | undefined
}) {
  const previewQuota = preview?.quota
  const primaryName = primaryCandidate
    ? itemDisplayName({ name: primaryCandidate.name, sku: primaryCandidate.sku })
    : null
  const resetAt = preview?.quota_reset_at_ms ?? previewQuota?.reset_at_ms ?? null
  const toggleWatch = { isPending: toggleWatchPending }
  const toggleNotify = onToggleNotify
  return (
    <>

          {intakeError && (
            <p className="text-micro text-text3">
              Intake board unavailable — the server will still validate buyback on confirm.
            </p>
          )}

          {selectedCount > 0 && (
            <div className="space-y-3">
              {previewLoading && !preview && !blocked && (
                <p className="rounded-card border border-line bg-bg/45 p-3 text-xs text-text3">
                  Fetching buyback quote…
                </p>
              )}

              {blocked && (
                <div
                  className="space-y-3 rounded-card border border-loss/30 bg-loss/[0.05] p-3"
                  data-testid="sell-blocked"
                >
                  <div className="flex items-start gap-2 text-xs text-loss">
                    <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
                    <div>
                      <p className="font-semibold">Vault is not buying right now</p>
                      <p className="mt-0.5 text-micro">{blockedMessage}</p>
                    </div>
                  </div>
                  <p className="text-micro text-text2">
                    Alternatives for{' '}
                    <span className="font-medium text-text" title={primaryName ?? undefined}>
                      {primaryName ?? 'this item'}
                    </span>
                    :
                  </p>
                  <div className="flex flex-wrap gap-2">
                    {primaryCandidate && (
                      <Link
                        to={`/market/${encodeURIComponent(primaryCandidate.sku)}?intent=sell`}
                        onClick={onClose}
                        className="inline-flex h-8 items-center gap-1.5 rounded-card border border-purple/40 bg-purple/8 px-3 text-xs font-medium text-lavender-dim hover:bg-purple/12"
                      >
                        <ExternalLink className="size-3.5" aria-hidden /> Sell on Market
                      </Link>
                    )}
                    <Link
                      to="/exchange?tab=lot-house"
                      onClick={onClose}
                      className="inline-flex h-8 items-center gap-1.5 rounded-card border border-line bg-raised px-3 text-xs font-medium text-text2 hover:border-lavender/40 hover:text-lavender"
                    >
                      Create bundle lot
                    </Link>
                    <Button
                      variant="secondary"
                      size="sm"
                      loading={toggleWatch.isPending}
                      disabled={!primaryCandidate || toggleWatch.isPending}
                      onClick={toggleNotify}
                      leftIcon={
                        primaryWatched ? (
                          <BellRing className="size-3.5 text-lavender" aria-hidden />
                        ) : (
                          <Bell className="size-3.5" aria-hidden />
                        )
                      }
                    >
                      {primaryWatched
                        ? 'Watching — notify when Vault buys again'
                        : 'Notify me when Vault buys again'}
                    </Button>
                  </div>
                </div>
              )}

              {previewError != null && !previewBlockingError && (
                <InlineError error={previewError} onRetry={() => onRetryPreview()} />
              )}
              {previewBlockingError != null && (
                <p className="text-micro text-text3">
                  Server check: {formatApiError(previewBlockingError)} — adjust your
                  selection or use an alternative above.
                </p>
              )}
              {executeError != null && (
                <p
                  role="alert"
                  className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
                >
                  {formatApiError(executeError)}
                </p>
              )}

              {limitedIntake && !blocked && (
                <p className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.05] p-3 text-micro text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  Intake is LIMITED / REOPENING for one or more selected SKUs — buyback quotes are
                  stepped down and the remaining quota may be smaller.
                </p>
              )}

              {preview && (
                <div
                  data-testid="buyback-preview"
                  className="space-y-2.5 rounded-card border border-lavender/25 bg-lavender/[0.035] p-3"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="micro-label text-lavender">Buyback preview</p>
                    <div className="flex flex-wrap items-center gap-2 text-micro text-text3">
                      <span className="num">
                        Total{' '}
                        <span
                          data-testid="buyback-preview-total"
                          className="text-sm font-bold text-lavender"
                        >
                          {formatUsd(preview.total_cents)}
                        </span>
                      </span>
                      <span className="num">
                        {preview.item_count} unit{preview.item_count === 1 ? '' : 's'}
                      </span>
                    </div>
                  </div>

                  <Table wrapperClassName="overflow-hidden rounded-card border border-line" compact>
                    <THead className="bg-raised/60">
                      <TR>
                        <TH className="px-2 py-1.5 font-medium">Item</TH>
                        <TH className="px-2 py-1.5 text-right font-medium">Qty</TH>
                        <TH className="px-2 py-1.5 text-right font-medium">Unit quote</TH>
                        <TH className="px-2 py-1.5 text-right font-medium">Line total</TH>
                        <TH className="px-2 py-1.5 text-right font-medium">Vault retail</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {preview.lines.map((line) => {
                        const displayName = itemDisplayName({
                          display_name: line.display_name,
                          name: nameForSku?.(line.sku, line.instance_id),
                          sku: line.sku,
                        })
                        return (
                        <TR key={`${line.index}-${line.sku}-${line.instance_id ?? ''}`}>
                          <TD
                            className="max-w-[180px] truncate px-2 py-1.5 text-text2"
                            title={displayName}
                            data-sku={line.sku}
                          >
                            {displayName}
                            <span className="ml-1.5 text-micro text-text3 uppercase">
                              {intakeStateLabel(line.intake_state)}
                            </span>
                          </TD>
                          <TD className="num px-2 py-1.5 text-right text-text2">{line.qty}</TD>
                          <TD className="num px-2 py-1.5 text-right text-text">
                            {formatUsd(line.unit_price_cents)}
                          </TD>
                          <TD className="num px-2 py-1.5 text-right font-semibold text-lavender">
                            {formatUsd(line.line_total_cents)}
                          </TD>
                          <TD className="num px-2 py-1.5 text-right text-text3">
                            {formatUsd(line.retail_sale_cents)}
                          </TD>
                        </TR>
                        )
                      })}
                    </TBody>
                  </Table>

                  <div className="grid grid-cols-2 gap-x-4 gap-y-2 text-micro sm:grid-cols-4">
                    {shownTierMultiplierBps != null && (
                      <div>
                        <p className="text-micro tracking-wide text-text3 uppercase">
                          Tier multiplier
                        </p>
                        <p className="num mt-0.5 text-text">
                          {formatPercentBps(shownTierMultiplierBps, { signed: false, decimals: 1 })}
                        </p>
                      </div>
                    )}
                    {shownReserveMultiplierBps != null && (
                      <div>
                        <p className="text-micro tracking-wide text-text3 uppercase">
                          Reserve multiplier
                        </p>
                        <p className="num mt-0.5 text-text">
                          {formatPercentBps(shownReserveMultiplierBps, { signed: false, decimals: 1 })}
                        </p>
                      </div>
                    )}
                    {previewQuota && (
                      <>
                        <div>
                          <p className="text-micro tracking-wide text-text3 uppercase">
                            Remaining quota
                          </p>
                          <p className="num mt-0.5 text-text">
                            {quotaRemainingUnits(previewQuota)} / {previewQuota.limit_units} units
                          </p>
                          <p className="num text-micro text-text3">
                            {formatUsd(quotaRemainingValueCents(previewQuota))} value left
                          </p>
                        </div>
                        <div>
                          <p className="text-micro tracking-wide text-text3 uppercase">
                            Quota reset
                          </p>
                          <p className="num mt-0.5 text-text">
                            {resetAt != null && resetAt > now
                              ? `in ${formatCountdown(resetAt - now)}`
                              : 'Window clear'}
                          </p>
                        </div>
                        <div>
                          <p className="text-micro tracking-wide text-text3 uppercase">Quota used</p>
                          <p className="num mt-0.5 text-text2">
                            {previewQuota.used_units} / {previewQuota.limit_units} units
                          </p>
                        </div>
                      </>
                    )}
                    <div>
                      <p className="text-micro tracking-wide text-text3 uppercase">
                        Vault Balance after
                      </p>
                      <p className="num mt-0.5 font-semibold text-lavender">
                        {formatUsd(preview.balance_cents + preview.total_cents)}
                      </p>
                    </div>
                    <div>
                      <p className="text-micro tracking-wide text-text3 uppercase">
                        House reserve after
                      </p>
                      <p className="num mt-0.5 text-text2">
                        {formatUsd(preview.reserve_after_cents)}
                      </p>
                    </div>
                  </div>
                </div>
              )}

              <p className="flex items-start gap-1.5 text-micro text-text3">
                <ShieldCheck className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                Selling to VAULT730 is irreversible and credits Vault Balance immediately. Items
                enter the Retail Book with their attributes; items locked on Vault/Trade or escrowed cannot be sold.
              </p>
            </div>
          )}
    </>
  )
}
