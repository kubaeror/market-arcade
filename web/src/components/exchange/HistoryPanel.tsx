import { useMemo } from 'react'
import { ArrowLeftRight, EyeOff, Gavel, History, Target } from 'lucide-react'

import type { ExchangeOffer } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { shortRef } from '../../lib/actorLabels'
import { useMyWantedAds, useExchangeOffers, useExchangePartners } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { offerStatusMeta, isIncomingOffer, partnerKindLabel } from '../../lib/exchange'
import { formatQty, formatSignedUsd, formatUsd, formatWorldTime } from '../../lib/format'
import { formatWantedCriteria, wantedAdTitle, wantedStatusLabel } from '../../lib/wanted'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export interface HistoryPanelProps {
  profileId: string
  onOpenTab: (tab: 'trade' | 'offers' | 'wanted' | 'quiet' | 'lots') => void
}

export function HistoryPanel({
  profileId,
  onOpenTab,
}: HistoryPanelProps) {
  const worldTimeMs = useWorldNow()
  const directory = useActorDirectory(profileId)
  const offersQuery = useExchangeOffers('all')
  const partnersQuery = useExchangePartners()
  const myAdsQuery = useMyWantedAds({})
  const offers = useMemo(() => offersQuery.data?.items ?? [], [offersQuery.data?.items])
  const closedOffers = useMemo(
    () => offers.filter((offer) => offer.status !== 'pending' && offer.status !== 'countered'),
    [offers],
  )
  const myAds = useMemo(() => myAdsQuery.data?.items ?? [], [myAdsQuery.data?.items])
  const adsWithFills = useMemo(() => myAds.filter((ad) => ad.fills.length > 0), [myAds])
  const partners = useMemo(
    () => new Map((partnersQuery.data?.items ?? []).map((partner) => [partner.id, partner])),
    [partnersQuery.data?.items],
  )

  const totals = useMemo(() => {
    let realized = 0
    let commission = 0
    let accepted = 0
    for (const offer of closedOffers) {
      if (offer.status === 'accepted' && offer.settlement) {
        accepted += 1
        realized += offer.settlement.realized_pnl_cents
        commission += offer.settlement.commission_cents
      }
    }
    return { realized, commission, accepted }
  }, [closedOffers])

  const wantedFilledUnits = useMemo(
    () => myAds.reduce((total, ad) => total + ad.filled_units, 0),
    [myAds],
  )
  const wantedPayout = useMemo(
    () =>
      myAds.reduce(
        (total, ad) => total + ad.fills.reduce((sum, fill) => sum + fill.total_cents, 0),
        0,
      ),
    [myAds],
  )

  return (
    <div className="space-y-4">
      <div className="panel-surface flex flex-col gap-3 p-4 lg:flex-row lg:items-center lg:justify-between">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-lavender/30 bg-lavender/10 text-lavender">
            <History className="size-5" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-base font-semibold text-text">Venue history</h2>
            <p className="mt-0.5 max-w-2xl text-xs leading-relaxed text-text2">
              Closed Exchange offers and Wanted ad fills for your profile. Settled trades show realized P&amp;L,
              commission and public tape prints; private Quiet trades stay inside the Quiet Desk ledger.
            </p>
          </div>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button variant="secondary" size="sm" leftIcon={<Gavel className="size-3.5" />} onClick={() => onOpenTab('lots')}>
            Lot House history
          </Button>
          <Button variant="secondary" size="sm" leftIcon={<EyeOff className="size-3.5" />} onClick={() => onOpenTab('quiet')}>
            Quiet ledger
          </Button>
        </div>
      </div>

      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <HistoryStat label="Accepted Exchange trades" value={formatQty(totals.accepted)} />
        <HistoryStat
          label="Exchange realized P&L"
          value={formatSignedUsd(totals.realized)}
          tone={totals.realized >= 0 ? 'profit' : 'loss'}
        />
        <HistoryStat label="Exchange commission paid" value={formatUsd(totals.commission)} />
        <HistoryStat
          label="Wanted filled units"
          value={`${formatQty(wantedFilledUnits)} · ${formatUsd(wantedPayout)}`}
          sub={`${adsWithFills.length} ad${adsWithFills.length === 1 ? '' : 's'} with fills`}
        />
      </div>

      <Panel
        title="Closed Exchange offers"
        subtitle={`${closedOffers.length} closed offer${closedOffers.length === 1 ? '' : 's'} · ${worldTimeMs > 0 ? 'all time' : ''}`}
        icon={<ArrowLeftRight className="size-4" />}
        tone="lavender-dim"
        action={
          <Button variant="ghost" size="xs" onClick={() => onOpenTab('offers')}>
            Open inbox
          </Button>
        }
      >
        {offersQuery.isLoading ? (
          <SkeletonRows rows={4} />
        ) : offersQuery.isError ? (
          <ErrorState error={offersQuery.error} compact onRetry={() => void offersQuery.refetch()} />
        ) : closedOffers.length === 0 ? (
          <EmptyState
            title="No closed Exchange offers yet"
            description="Accepted, declined, cancelled and expired offers are archived here after their 12 game-hour window or settlement."
            action={
              <Button variant="primary" size="sm" onClick={() => onOpenTab('trade')}>
                Build a trade
              </Button>
            }
            className="py-8"
          />
        ) : (
          <Table>
            <THead>
              <TR>
                <TH>Offer / partner</TH>
                <TH>Direction</TH>
                <TH>Status</TH>
                <TH className="text-right">Values (give → receive)</TH>
                <TH className="text-right">Commission</TH>
                <TH className="text-right">Realized P&amp;L</TH>
                <TH>Closed / expiry</TH>
              </TR>
            </THead>
            <TBody>
              {closedOffers.map((offer) => {
                const swapped =
                  offer.partner_id === `profile_${profileId}` && offer.profile_id !== profileId
                const partnerKey = swapped ? `profile_${offer.profile_id}` : offer.partner_id
                const partner = partners.get(partnerKey)
                return (
                  <ClosedOfferRow
                    key={offer.id}
                    offer={offer}
                    profileId={profileId}
                    partnerName={partner?.name}
                    partnerKind={partner ? partnerKindLabel(partner.kind) : swapped ? 'Local profile' : 'Partner'}
                    partnerFallback={directory.label(
                      swapped ? offer.profile_id : offer.partner_id,
                      'Trader',
                    )}
                    worldTimeMs={worldTimeMs}
                  />
                )
              })}
            </TBody>
          </Table>
        )}
      </Panel>

      <Panel
        title="Wanted ad fills"
        subtitle={`${myAds.length} of your ad${myAds.length === 1 ? '' : 's'} · ${adsWithFills.length} with fills`}
        icon={<Target className="size-4" />}
        tone="lavender"
        action={
          <Button variant="ghost" size="xs" onClick={() => onOpenTab('wanted')}>
            Open Wanted board
          </Button>
        }
      >
        {myAdsQuery.isLoading ? (
          <SkeletonRows rows={3} />
        ) : myAdsQuery.isError ? (
          <ErrorState error={myAdsQuery.error} compact onRetry={() => void myAdsQuery.refetch()} />
        ) : myAds.length === 0 ? (
          <EmptyState
            title="You have not posted any wanted ads"
            description="Post a wanted ad with escrowed Vault Balance; every partial or full fill is recorded here with seller, units and payout."
            action={
              <Button variant="primary" size="sm" onClick={() => onOpenTab('wanted')}>
                Post a wanted ad
              </Button>
            }
            className="py-8"
          />
        ) : (
          <div className="space-y-3">
            {myAds.map((ad) => (
              <div key={ad.id} className="rounded-xl border border-line bg-bg/40 p-3">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="font-display text-xs font-semibold text-text">{wantedAdTitle(ad)}</p>
                      <span className={cn('inline-flex')}>
                        <WantedStatusBadge status={ad.status} />
                      </span>
                      <span className="text-[10px] text-text3">
                        {ad.filled_units}/{ad.quantity} filled · {formatUsd(ad.price_per_unit_cents)}/unit
                      </span>
                    </div>
                    <div className="mt-1 flex flex-wrap gap-1">
                      {formatWantedCriteria(ad.criteria).map((chip) => (
                        <span key={chip} className="rounded-full border border-line px-1.5 py-0.5 text-[9px] text-text3">
                          {chip}
                        </span>
                      ))}
                    </div>
                  </div>
                  <span className="num text-[11px] text-text3">
                    Posted {formatWorldTime(ad.created_at_ms)}
                  </span>
                </div>
                {ad.fills.length > 0 && (
                  <div className="mt-2 overflow-hidden rounded-lg border border-line">
                    <Table>
                      <THead>
                        <TR>
                          <TH>Fill</TH>
                          <TH>Seller</TH>
                          <TH className="text-right">Units</TH>
                          <TH className="text-right">Paid from escrow</TH>
                          <TH>World time</TH>
                        </TR>
                      </THead>
                      <TBody>
                        {ad.fills.map((fill) => (
                          <TR key={fill.id}>
                            <TD className="num text-[10px] text-text3" title={fill.id}>
                              {shortRef(fill.id)}
                            </TD>
                            <TD className="text-[11px] text-text2" title={fill.seller_id}>
                              {directory.label(fill.seller_id, 'Trader')}
                            </TD>
                            <TD className="num text-right text-text">{fill.qty}</TD>
                            <TD className="num text-right text-lavender">{formatUsd(fill.total_cents)}</TD>
                            <TD className="text-[11px] text-text3">{formatWorldTime(fill.at_ms)}</TD>
                          </TR>
                        ))}
                      </TBody>
                    </Table>
                  </div>
                )}
              </div>
            ))}
          </div>
        )}
      </Panel>
    </div>
  )
}

function WantedStatusBadge({ status }: { status: string }) {
  return (
    <span
      className={cn(
        'inline-flex rounded-full border px-2 py-0.5 text-[10px] capitalize',
        status === 'open' || status === 'filled' ? 'border-profit/30 text-profit' : 'border-line text-text3',
      )}
    >
      {wantedStatusLabel(status)}
    </span>
  )
}

function ClosedOfferRow({
  offer,
  profileId,
  partnerName,
  partnerKind,
  partnerFallback,
  worldTimeMs,
}: {
  offer: ExchangeOffer
  profileId: string
  partnerName: string | undefined
  partnerKind: string
  partnerFallback: string
  worldTimeMs: number
}) {
  const status = offerStatusMeta(offer.status)
  const incoming = isIncomingOffer(offer, profileId)
  const swapped = offer.partner_id === `profile_${profileId}` && offer.profile_id !== profileId
  const name = partnerName ?? partnerFallback
  const giveValue = swapped ? offer.partner_gives_value_cents : offer.profile_gives_value_cents
  const receiveValue = swapped ? offer.profile_gives_value_cents : offer.partner_gives_value_cents
  return (
    <TR>
      <TD>
        <p className="text-xs font-semibold text-text">{name}</p>
        <p className="num text-[10px] text-text3">
          <span title={offer.id}>{shortRef(offer.id)}</span> · {partnerKind}
        </p>
      </TD>
      <TD>
        <span className="text-[11px] text-text2">{incoming ? 'Incoming' : 'Outgoing'}</span>
      </TD>
      <TD>
        <span
          className={cn(
            'inline-flex rounded-full border px-2 py-0.5 text-[10px] font-medium',
            offer.status === 'accepted'
              ? 'border-profit/30 bg-profit/10 text-profit'
              : offer.status === 'declined'
                ? 'border-loss/30 bg-loss/10 text-loss'
                : offer.status === 'expired'
                  ? 'border-line text-text3'
                  : 'border-line text-text2',
          )}
        >
          {status.label}
        </span>
        {offer.decline_reason && (
          <p className="mt-1 max-w-[200px] text-[10px] text-text3">{offer.decline_reason}</p>
        )}
      </TD>
      <TD className="num text-right text-[11px] text-text2">
        {formatUsd(giveValue)} → {formatUsd(receiveValue)}
      </TD>
      <TD className="num text-right text-[11px] text-text2">{formatUsd(offer.commission_cents)}</TD>
      <TD className="num text-right text-[11px]">
        {offer.settlement ? (
          <span className={offer.settlement.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss'}>
            {formatSignedUsd(offer.settlement.realized_pnl_cents)}
          </span>
        ) : (
          <span className="text-text3">—</span>
        )}
      </TD>
      <TD className="text-[10px] text-text3">
        {offer.settlement
          ? formatWorldTime(offer.settlement.settled_at_ms)
          : offer.status === 'expired' || offer.expires_at_ms <= worldTimeMs
            ? 'Expired'
            : formatWorldTime(offer.expires_at_ms)}
      </TD>
    </TR>
  )
}

function HistoryStat({
  label,
  value,
  sub,
  tone = 'default',
}: {
  label: string
  value: string
  sub?: string
  tone?: 'default' | 'profit' | 'loss'
}) {
  return (
    <div className="card-surface px-3 py-2.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 font-display text-lg font-bold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
      {sub && <p className="mt-0.5 text-[10px] text-text3">{sub}</p>}
    </div>
  )
}
