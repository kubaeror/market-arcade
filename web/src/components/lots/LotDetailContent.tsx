import { AlertTriangle } from 'lucide-react'

import { useActorDirectory } from '../../hooks/useActorDirectory'

import { formatSignedUsd, formatUsd, formatWorldTime, pluralize } from '../../lib/format'
import { lotStatusLabel } from '../../lib/lots'
import type { LotView } from '../../api/types'
import type { useSkuLookup } from '../../hooks/useSkuLookup'
import { Badge } from '../ui/Badge'
import { InlineError } from '../ui/States'
import { LotContents } from './LotParts'
import { LotBidForm } from './LotBidForm'
import { LotBidHistory } from './LotBidHistory'
import { LotSummarySection } from './LotSummarySection'
import { bidderLabel } from './lotBidderLabel'

export function LotDetailContent({
  lot,
  profileId,
  worldTimeMs,
  lookup,
  vaultBalanceCents,
  bidInput,
  setBidInput,
  bidCents,
  bidError,
  bidBelowMin,
  bidShortfall,
  minNext,
  busy,
  actionError,
  onBid,
}: {
  lot: LotView
  profileId: string
  worldTimeMs: number
  lookup: ReturnType<typeof useSkuLookup>
  vaultBalanceCents: number
  bidInput: string
  setBidInput: (value: string) => void
  bidCents: number | null
  bidError: string | null
  bidBelowMin: boolean
  bidShortfall: boolean
  minNext: number
  busy: boolean
  actionError: unknown
  onBid: () => void
}) {
  const directory = useActorDirectory(profileId)
  const own = lot.owner_profile_id === profileId
  const live = lot.status === 'live' && lot.end_at_ms > worldTimeMs
  const auctionLike = lot.kind !== 'bundle_buy_now'
  const leading = lot.highest_bidder_id === profileId
  const currentBid =
    lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents)

  return (
    <div className="space-y-4">
      <LotSummarySection
        lot={lot}
        profileId={profileId}
        worldTimeMs={worldTimeMs}
        minNext={minNext}
      />

      <section className="space-y-2">
        <div className="flex items-center justify-between">
          <h3 className="font-display text-xs font-semibold text-text">
            Contents{' '}
            {lot.preview_locked ? '(locked)' : `· ${pluralize(lot.item_count, 'position')}`}
          </h3>
          {lot.preview_requires_trust != null && lot.preview_locked && (
            <Badge tone="warn">Requires Elias Ward Trust L{lot.preview_requires_trust}</Badge>
          )}
        </div>
        <LotContents
          items={lot.items}
          lookup={lookup}
          previewLocked={lot.preview_locked}
          previewRequiresTrust={lot.preview_requires_trust}
          defaultExpanded
        />
        {lot.preview_locked && lot.bid_requires_trust != null && (
          <p className="rounded-control border border-warn/25 bg-warn/6 px-3 py-2 text-body-lg text-warn">
            Bidding this liquidation lot requires Elias Ward Trust L{lot.bid_requires_trust}. Preview access and
            bid access unlock through his Network perks (Lot Previews L2, Liquidation Auctions L3).
          </p>
        )}
      </section>

      {auctionLike && <LotBidHistory lot={lot} profileId={profileId} live={live} />}

      {lot.settlement && (
        <section className="rounded-card border border-profit/25 bg-profit/6 p-3 text-body-lg">
          <p className="font-display text-xs font-semibold text-profit">Settlement record</p>
          <div className="mt-1.5 grid gap-1 sm:grid-cols-3">
            <span className="text-text3">
              Hammer <span className="num text-text">{formatUsd(lot.settlement.hammer_cents)}</span>
            </span>
            <span className="text-text3">
              Commission <span className="num text-text2">{formatUsd(lot.settlement.commission_cents)}</span>
            </span>
            <span className="text-text3">
              Seller proceeds <span className="num text-text2">{formatUsd(lot.settlement.seller_proceeds_cents)}</span>
              {lot.settlement.seller_balance_delta_cents != null && (
                <span className="num text-profit" data-testid="lot-seller-delta">
                  {' '}
                  ({formatSignedUsd(lot.settlement.seller_balance_delta_cents)})
                </span>
              )}
            </span>
            <span className="text-text3">
              Buyer <span className="text-text2">{bidderLabel(lot.settlement.buyer_id, profileId, { names: directory.names })}</span>
              {lot.settlement.buyer_balance_delta_cents != null && (
                <span className="num text-loss" data-testid="lot-buyer-delta">
                  {' '}
                  ({formatSignedUsd(lot.settlement.buyer_balance_delta_cents)})
                </span>
              )}
            </span>
            <span className="text-text3">
              Prints <span className="num text-text2">{lot.settlement.tape_ids.length}</span>
            </span>
            <span className="text-text3">
              Settled <span className="text-text2">{formatWorldTime(lot.settlement.at_ms)}</span>
            </span>
          </div>
        </section>
      )}

      {lot.status !== 'live' && (
        <div className="rounded-card border border-line bg-bg/50 px-3 py-2.5 text-xs text-text2">
          This lot is <span className="font-semibold text-text">{lotStatusLabel(lot.status)}</span>
          {lot.reason ? ` — ${lot.reason}` : ''}.
          {lot.settlement && lot.owner_profile_id === profileId
            ? ` Seller proceeds ${formatUsd(lot.settlement.seller_proceeds_cents)} were credited to Vault Balance.`
            : ''}
        </div>
      )}

      {live && !own && auctionLike && (
        <LotBidForm
          lot={lot}
          profileId={profileId}
          minNext={minNext}
          currentBid={currentBid}
          leading={leading}
          bidInput={bidInput}
          setBidInput={setBidInput}
          bidCents={bidCents}
          bidError={bidError}
          bidBelowMin={bidBelowMin}
          bidShortfall={bidShortfall}
          vaultBalanceCents={vaultBalanceCents}
          busy={busy}
          onBid={onBid}
        />
      )}

      {live && own && (
        <div className="flex items-start gap-2 rounded-card border border-lavender/25 bg-lavender/6 px-3 py-2.5 text-body-lg leading-relaxed text-text2">
          <AlertTriangle className="mt-0.5 size-3.5 shrink-0 text-lavender" aria-hidden />
          <span>
            You own this lot. Self-bidding and self-buying are blocked by the engine.
            {lot.kind !== 'bundle_buy_now' && lot.bid_count > 0
              ? ' Auctions with bids cannot be cancelled.'
              : ' You can cancel it from the footer to return escrowed items.'}
          </span>
        </div>
      )}

      {actionError != null && <InlineError error={actionError} />}
    </div>
  )
}
