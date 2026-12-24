import { Gavel } from 'lucide-react'

import type { LotView } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { cn } from '../../lib/cn'
import { centsToInput, formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'
import { bidderLabel } from './lotBidderLabel'

export function LotBidForm({
  lot,
  profileId,
  minNext,
  currentBid,
  leading,
  bidInput,
  setBidInput,
  bidCents,
  bidError,
  bidBelowMin,
  bidShortfall,
  vaultBalanceCents,
  busy,
  onBid,
}: {
  lot: LotView
  profileId: string
  minNext: number
  currentBid: number
  leading: boolean
  bidInput: string
  setBidInput: (value: string) => void
  bidCents: number | null
  bidError: string | null
  bidBelowMin: boolean
  bidShortfall: boolean
  vaultBalanceCents: number
  busy: boolean
  onBid: () => void
}) {
  const directory = useActorDirectory(profileId)
  return (
    <>
      <section className="space-y-3 rounded-card border border-lavender-dim/25 bg-lavender-dim/4 p-3">
          <div className="flex flex-wrap items-end justify-between gap-3">
            <div className="min-w-[180px] flex-1 space-y-1">
              <label className="block">
                <span className="micro-label text-text3">Your bid (USD)</span>
                <div className="relative mt-1">
                  <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">
                    $
                  </span>
                  <input
                    value={bidInput}
                    onChange={(event) => setBidInput(event.target.value)}
                    inputMode="decimal"
                    className={cn(
                      'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                      (bidError || bidBelowMin || bidShortfall) && bidInput
                        ? 'border-loss/60'
                        : 'border-line focus:border-lavender-dim/50',
                    )}
                    aria-label="Bid amount in USD"
                  />
                </div>
              </label>
              <div className="flex flex-wrap items-center gap-2 text-micro text-text3">
                <button
                  type="button"
                  onClick={() => setBidInput(centsToInput(minNext))}
                  className="rounded border border-line px-1.5 py-0.5 hover:border-lavender-dim/40 hover:text-lavender-dim"
                >
                  Min {formatUsd(minNext)}
                </button>
                {[1, 2, 5].map((percent) => {
                  const current = bidCents ?? minNext
                  const bump = Math.max(minNext, current + Math.round((current * percent) / 100))
                  return (
                    <button
                      key={percent}
                      type="button"
                      onClick={() => setBidInput(centsToInput(bump))}
                      className="rounded border border-line px-1.5 py-0.5 hover:border-lavender-dim/40 hover:text-lavender-dim"
                    >
                      +{percent}%
                    </button>
                  )
                })}
              </div>
            </div>
            <Button
              variant="market"
              leftIcon={<Gavel className="size-4" />}
              disabled={busy || !bidCents || Boolean(bidError) || bidShortfall}
              onClick={onBid}
            >
              Place bid {bidCents != null ? formatUsd(bidCents) : ''}
            </Button>
          </div>
          {bidInput && bidError && <p className="text-body-lg text-loss">{bidError}</p>}
          {bidShortfall && (
            <p className="text-body-lg text-loss">
              Bid exceeds your Vault Balance of {formatUsd(vaultBalanceCents)}.
            </p>
          )}
          <div className="grid gap-1 text-body-lg text-text3 sm:grid-cols-2">
            <span>
              Escrow for this bid:{' '}
              <span className="num text-text">{formatUsd(bidCents ?? 0)}</span> from Vault Balance
            </span>
            <span>
              Vault Balance after escrow:{' '}
              <span className="num text-text">
                {formatUsd(vaultBalanceCents - (bidCents ?? 0))}
              </span>
            </span>
          </div>
          {lot.bid_count > 0 && !leading && (
            <p className="text-micro text-text3">
              Leading bid is {formatUsd(currentBid)} by {bidderLabel(lot.highest_bidder_id ?? 'unknown', profileId, { names: directory.names })}.
            </p>
          )}
          {leading && (
            <p className="text-micro text-profit">
              You currently lead at {formatUsd(currentBid)}. A new bid must be at least {formatUsd(minNext)}.
            </p>
          )}
      </section>
    </>
  )
}
