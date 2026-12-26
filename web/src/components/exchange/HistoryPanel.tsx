import { useMemo } from 'react'
import { ArrowLeftRight, EyeOff, Gavel, History, Target } from 'lucide-react'

import type { ExchangeOffer } from '../../api/types'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { shortRef } from '../../lib/actorLabels'
import { useMyWantedAds, useExchangeOffers, useExchangePartners } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { offerStatusMeta, isIncomingOffer, partnerKindLabel } from '../../lib/exchange'
import { formatQty, formatSignedUsd, formatUsd, formatWorldTime } from '../../lib/format'
import {
  formatWantedCriteria,
  wantedAdNameContext,
  wantedAdTitle,
  wantedStatusLabel,
} from '../../lib/wanted'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { StatusBadge } from '../ui/StatusBadge'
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
  const adSkus = useMemo(
    () =>
      myAds.flatMap((ad) =>
        [ad.criteria.sku, ad.criteria.base_id, ad.criteria.required_sticker_sku].filter(
          (sku): sku is string => Boolean(sku),
        ),
      ),
    [myAds],
  )
  const catalogNames = useCatalogNames(adSkus)
  const nameForSku = (sku: string) => catalogNames.get(sku)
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
      <Panel
        headerVariant="feature"
        title="Venue history"
        subtitle="Closed Exchange offers and Wanted ad fills for your profile. Settled trades show realized P&L, commission and public tape prints; private Quiet trades stay inside the Quiet Desk ledger."
        icon={<History className="size-5" aria-hidden />}
        tone="lavender"
        action={
          <>
            <Button variant="secondary" size="sm" leftIcon={<Gavel className="size-3.5" aria-hidden />} onClick={() => onOpenTab('lots')}>
              Lot House history
            </Button>
            <Button variant="secondary" size="sm" leftIcon={<EyeOff className="size-3.5" aria-hidden />} onClick={() => onOpenTab('quiet')}>
              Quiet ledger
            </Button>
          </>
        }
      />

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
          <SkeletonRows rows={4} label="Loading closed offers…" />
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
          <SkeletonRows rows={3} label="Loading wanted ad fills…" />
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
              <div key={ad.id} className="rounded-card border border-line bg-bg/40 p-3">
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      <p className="font-display text-xs font-semibold text-text">
                        {wantedAdTitle(ad, nameForSku)}
                      </p>
                      <WantedStatusBadge status={ad.status} />
                      <span className="text-micro text-text3">
                        {ad.filled_units}/{ad.quantity} filled · {formatUsd(ad.price_per_unit_cents)}/unit
                      </span>
                    </div>
                    <div className="mt-1 flex flex-wrap gap-1">
                      {formatWantedCriteria(
                        ad.criteria,
                        wantedAdNameContext(ad, nameForSku),
                      ).map((chip) => (
                        <span key={chip} className="rounded-full border border-line px-1.5 py-0.5 text-micro text-text3">
                          {chip}
                        </span>
                      ))}
                    </div>
                  </div>
                  <span className="num text-body-lg text-text3">
                    Posted {formatWorldTime(ad.created_at_ms)}
                  </span>
                </div>
                {ad.fills.length > 0 && (
                  <div className="mt-2 overflow-hidden rounded-inner border border-line">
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
                            <TD className="num text-micro text-text3" title={fill.id}>
                              {shortRef(fill.id)}
                            </TD>
                            <TD className="text-body-lg text-text2" title={fill.seller_id}>
                              {directory.label(fill.seller_id, 'Trader')}
                            </TD>
                            <TD className="num text-right text-text">{fill.qty}</TD>
                            <TD className="num text-right text-lavender">{formatUsd(fill.total_cents)}</TD>
                            <TD className="text-body-lg text-text3">{formatWorldTime(fill.at_ms)}</TD>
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
    <StatusBadge tone={status === 'open' || status === 'filled' ? 'positive' : 'neutral'}>
      {wantedStatusLabel(status)}
    </StatusBadge>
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
        <p className="num text-micro text-text3">
          <span title={offer.id}>{shortRef(offer.id)}</span> · {partnerKind}
        </p>
      </TD>
      <TD>
        <span className="text-body-lg text-text2">{incoming ? 'Incoming' : 'Outgoing'}</span>
      </TD>
      <TD>
        <StatusBadge
          tone={
            offer.status === 'accepted'
              ? 'positive'
              : offer.status === 'declined'
                ? 'negative'
                : offer.status === 'expired'
                  ? 'neutral'
                  : 'info'
          }
        >
          {status.label}
        </StatusBadge>
        {offer.decline_reason && (
          <p className="mt-1 max-w-[200px] text-micro text-text3">{offer.decline_reason}</p>
        )}
      </TD>
      <TD className="num text-right text-body-lg text-text2">
        {formatUsd(giveValue)} → {formatUsd(receiveValue)}
      </TD>
      <TD className="num text-right text-body-lg text-text2">{formatUsd(offer.commission_cents)}</TD>
      <TD className="num text-right text-body-lg">
        {offer.settlement ? (
          <span className={offer.settlement.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss'}>
            {formatSignedUsd(offer.settlement.realized_pnl_cents)}
          </span>
        ) : (
          <span className="text-text3">—</span>
        )}
      </TD>
      <TD className="text-micro text-text3">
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
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-1 font-display text-lg font-bold',
          tone === 'profit' ? 'text-profit' : tone === 'loss' ? 'text-loss' : 'text-text',
        )}
      >
        {value}
      </p>
      {sub && <p className="mt-0.5 text-micro text-text3">{sub}</p>}
    </div>
  )
}
