import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import {
  Clock3,
  Eye,
  EyeOff,
  Gavel,
  Lock,
  Plus,
  RefreshCw,
  Shield,
  Timer,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { LotView, MarketItemSummary } from '../../api/types'
import { useContacts, useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useLots, useMyLots } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { auctionTimeState, minNextBidCents, lotSellerLabel } from '../../lib/lots'
import { prettySkuName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Card } from '../ui/Card'
import { ItemImage } from '../ui/ItemImage'
import { SkeletonCard } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { ConsignAuctionModal } from './ConsignAuctionModal'
import {  } from './LotParts'

type AuctionFilter = 'all' | 'ending' | 'no_reserve' | 'buy_now' | 'watching'

const ENDING_SOON_MS = 6 * 3_600_000

export function AuctionsTab({
  profileId,
  vaultBalanceCents,
  onOpenLot,
  onOpenMyLots,
}: {
  profileId: string
  vaultBalanceCents: number
  onOpenLot: (lotId: string) => void
  onOpenMyLots: () => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const me = useMe()
  const contactsQuery = useContacts()
  const myLotsQuery = useMyLots()
  const [filter, setFilter] = useState<AuctionFilter>('all')
  const [consignOpen, setConsignOpen] = useState(false)
  const lotsQuery = useLots({ kind: 'collector_auction', status: 'live' })
  const lots = useMemo(() => lotsQuery.data?.items ?? [], [lotsQuery.data?.items])
  const skus = useMemo(() => lots.flatMap((lot) => lot.items.map((item) => item.sku)), [lots])
  const lookup = useSkuLookup(skus)

  const contacts = useMemo(() => contactsQuery.data?.items ?? [], [contactsQuery.data?.items])
  const iris = contacts.find((contact) => contact.id === 'iris_chen')
  const mira = contacts.find((contact) => contact.id === 'mira_okafor')
  const consignEligible =
    Boolean(iris?.unlocked && iris.level >= 3) || Boolean(mira?.unlocked && mira.level >= 4)
  const consignNote = consignEligible
    ? 'Consignment open — 10 positions max, $2 listing fee, 5% seller commission.'
    : 'Consignment locked — reach Iris Chen Trust L3 (Collector Circle) or Mira Okafor Trust L4 (Showcase Brokerage) through the Network.'

  const myBidsByLot = useMemo(() => {
    const map = new Map<string, { amount: number; status: string }>()
    for (const bid of myLotsQuery.data?.bids ?? []) {
      const existing = map.get(bid.lot_id)
      if (!existing || bid.amount_cents > existing.amount) {
        map.set(bid.lot_id, { amount: bid.amount_cents, status: bid.status })
      }
    }
    return map
  }, [myLotsQuery.data?.bids])

  const watchMutation = useMutation({
    mutationFn: async (lot: LotView) => lotsApi.watch(lot.id, !lot.watching),
    onSuccess: (updated) => {
      invalidateVenues(queryClient)
      toast.info(updated.watching ? 'Lot added to your watchlist.' : 'Lot removed from your watchlist.', 'Watchlist')
    },
    onError: (error) => toast.error(errorMessage(error), 'Watchlist update failed'),
  })

  const filtered = useMemo(() => {
    const list = [...lots]
    switch (filter) {
      case 'ending':
        return list.filter((lot) => lot.end_at_ms - worldTimeMs <= ENDING_SOON_MS).sort((a, b) => a.end_at_ms - b.end_at_ms)
      case 'no_reserve':
        return list.filter((lot) => lot.reserve_price_cents == null)
      case 'buy_now':
        return list.filter((lot) => lot.buy_now_cents != null)
      case 'watching':
        return list.filter((lot) => lot.watching)
      default:
        return list.sort((a, b) => a.end_at_ms - b.end_at_ms)
    }
  }, [lots, filter, worldTimeMs])

  const filters: Array<{ id: AuctionFilter; label: string; icon?: typeof Timer }> = [
    { id: 'all', label: 'All live' },
    { id: 'ending', label: 'Ending soon', icon: Timer },
    { id: 'no_reserve', label: 'No reserve' },
    { id: 'buy_now', label: 'Buy now' },
    { id: 'watching', label: 'Watching', icon: Eye },
  ]

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 lg:flex-row lg:items-center lg:justify-between">
        <div>
          <h2 className="font-display text-base font-semibold text-text">Collector Auctions</h2>
          <p className="mt-0.5 max-w-2xl text-xs text-text2">
            Consigned collector pieces with reserve, Buy now and anti-snipe protection. Bids and Buy now settle in
            Vault Balance; every sale prints on the Global Tape.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button variant="secondary" size="md" onClick={onOpenMyLots}>
            My lots
          </Button>
          {consignEligible ? (
            <Button
              variant="primary"
              leftIcon={<Plus className="size-4" />}
              onClick={() => setConsignOpen(true)}
            >
              Consign auction
            </Button>
          ) : (
            <Tooltip content={consignNote}>
              <span>
                <Button variant="primary" disabled leftIcon={<Lock className="size-4" />}>
                  Consign auction
                </Button>
              </span>
            </Tooltip>
          )}
        </div>
      </div>

      {!consignEligible && (
        <div className="flex items-start gap-2 rounded-xl border border-line bg-bg/40 px-3 py-2 text-[11px] leading-relaxed text-text3">
          <Lock className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
          <span>
            {consignNote}{' '}
            <span className="text-text2">Browsing, bidding and Buy now remain open to all profiles.</span>
          </span>
        </div>
      )}

      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          {filters.map((item) => {
            const Icon = item.icon
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setFilter(item.id)}
                aria-pressed={filter === item.id}
                className={cn(
                  'inline-flex h-8 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors',
                  filter === item.id
                    ? 'border-lavender-dim/45 bg-lavender-dim/12 text-lavender-dim'
                    : 'border-line bg-white/3 text-text2 hover:border-line-strong hover:text-text',
                )}
              >
                {Icon && <Icon className="size-3" aria-hidden />}
                {item.label}
              </button>
            )
          })}
        </div>
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void lotsQuery.refetch()}
          loading={lotsQuery.isFetching}
          aria-label="Refresh auctions"
        />
      </div>

      {lotsQuery.isLoading ? (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {Array.from({ length: 6 }).map((_, index) => (
            <SkeletonCard key={index} />
          ))}
        </div>
      ) : lotsQuery.isError ? (
        <ErrorState error={lotsQuery.error} onRetry={() => void lotsQuery.refetch()} />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={<Gavel className="size-5" />}
          title={
            filter === 'watching'
              ? 'You are not watching any live auctions'
              : filter === 'ending'
                ? 'No auctions ending in the next 6 game hours'
                : filter === 'no_reserve'
                  ? 'No no-reserve auctions live'
                  : filter === 'buy_now'
                    ? 'No live auctions offer Buy now'
                    : 'No Collector Auctions are live'
          }
          description={
            filter === 'all'
              ? consignEligible
                ? 'Consign a rare item or lot to open the first auction, or check back as bots and profiles list their collections.'
                : 'Consigned collector pieces appear here when profiles and firms list them.'
              : 'Try another filter to see other live auctions.'
          }
          action={
            filter !== 'all' ? (
              <Button variant="secondary" size="sm" onClick={() => setFilter('all')}>
                Show all live
              </Button>
            ) : consignEligible ? (
              <Button variant="primary" size="sm" onClick={() => setConsignOpen(true)}>
                Consign an auction
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {filtered.map((lot) => {
            const timeState = auctionTimeState(lot.end_at_ms, worldTimeMs)
            const currentBid =
              lot.highest_bid_cents ?? (lot.bid_count > 0 ? lot.current_price_cents : lot.start_price_cents)
            const myBid = myBidsByLot.get(lot.id)
            const leading = lot.highest_bidder_id === profileId
            const own = lot.owner_profile_id === profileId
            return (
              <Card key={lot.id} className="flex flex-col gap-3" data-testid="auction-card">
                <header className="flex items-start justify-between gap-2">
                  <div className="min-w-0">
                    <h3 className="line-clamp-2 font-display text-sm leading-snug font-semibold text-text">
                      {lot.title || `Auction ${lot.id}`}
                    </h3>
                    <p className="mt-0.5 text-[10px] text-text3">
                      {lot.id} · Seller {lotSellerLabel(lot, profileId)}
                    </p>
                  </div>
                  <div className="flex shrink-0 items-center gap-1">
                    {own && <Badge tone="lavender">Your lot</Badge>}
                    <Button
                      variant={lot.watching ? 'secondary' : 'ghost'}
                      size="xs"
                      aria-label={lot.watching ? 'Stop watching lot' : 'Watch lot'}
                      title={lot.watching ? 'Watching' : 'Watch lot'}
                      disabled={watchMutation.isPending && watchMutation.variables?.id === lot.id}
                      onClick={() => watchMutation.mutate(lot)}
                      leftIcon={lot.watching ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                    >
                      {lot.watcher_count > 0 ? lot.watcher_count : undefined}
                    </Button>
                  </div>
                </header>

                <AuctionHighlights items={lot} lookup={lookup} />

                {lot.description && (
                  <p className="line-clamp-2 text-[11px] leading-relaxed text-text2">{lot.description}</p>
                )}

                <div className="flex flex-wrap gap-1">
                  {lot.reserve_price_cents == null ? (
                    <Badge tone="profit">No reserve</Badge>
                  ) : (
                    <Badge tone="outline">Reserve {formatUsd(lot.reserve_price_cents)}</Badge>
                  )}
                  {lot.buy_now_cents != null ? (
                    <Badge tone="lavender">Buy now {formatUsd(lot.buy_now_cents)}</Badge>
                  ) : (
                    <Badge tone="outline">No buy now</Badge>
                  )}
                  {lot.extensions > 0 && <Badge tone="warn">Extended {lot.extensions}/6</Badge>}
                  {leading && <Badge tone="profit">You lead</Badge>}
                  {!leading && myBid && <Badge tone="neutral">Your bid {formatUsd(myBid.amount)}</Badge>}
                </div>

                <div className="grid grid-cols-2 gap-2 text-[11px]">
                  <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
                    <p className="text-[9px] tracking-wide text-text3 uppercase">
                      {lot.bid_count > 0 ? 'Current bid' : 'Start price'}
                    </p>
                    <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">{formatUsd(currentBid)}</p>
                    <p className="num mt-0.5 text-[10px] text-text3">
                      min bid {formatUsd(minNextBidCents(lot))}
                    </p>
                  </div>
                  <div className="rounded-lg border border-line bg-bg/50 px-2.5 py-2">
                    <p className="flex items-center gap-1 text-[9px] tracking-wide text-text3 uppercase">
                      <Clock3 className="size-2.5" aria-hidden /> Ends in
                    </p>
                    <p
                      className={cn(
                        'num mt-0.5 text-sm font-semibold',
                        timeState.endingSoon ? 'text-warn' : 'text-text',
                      )}
                    >
                      {timeState.label}
                    </p>
                    <p className="text-[10px] text-text3">
                      {lot.bid_count} bid{lot.bid_count === 1 ? '' : 's'} · {lot.watcher_count} watching
                    </p>
                  </div>
                </div>

                <footer className="mt-auto flex items-center justify-between gap-2 border-t border-line pt-3">
                  <span className="num text-[10px] text-text3">
                    {lot.item_count} pos · {formatQty(lot.unit_count)}u
                  </span>
                  <div className="flex items-center gap-2">
                    <Button variant="secondary" size="sm" onClick={() => onOpenLot(lot.id)}>
                      Details
                    </Button>
                    <Button
                      variant="market"
                      size="sm"
                      leftIcon={<Gavel className="size-3.5" />}
                      onClick={() => onOpenLot(lot.id)}
                    >
                      {own ? 'View lot' : lot.buy_now_cents != null ? 'Bid / Buy now' : 'Place bid'}
                    </Button>
                  </div>
                </footer>
              </Card>
            )
          })}
        </div>
      )}

      <ConsignAuctionModal
        open={consignOpen}
        onClose={() => setConsignOpen(false)}
        onCreated={() => {
          void myLotsQuery.refetch()
        }}
        vaultBalanceCents={vaultBalanceCents}
      />
      <p className="text-[10px] text-text3">
        Signed in as <span className="text-text2">{me.data?.name ?? 'trader'}</span>. Auction listing fee and
        commissions are set by the house config ($2 + 5% in v1).
      </p>
    </div>
  )
}

function AuctionHighlights({
  items: lot,
  lookup,
}: {
  items: LotView
  lookup: Map<string, MarketItemSummary>
}) {
  const shown = lot.items.slice(0, 3)
  const extra = lot.items.length - shown.length
  if (lot.preview_locked) {
    return (
      <div className="flex items-start gap-2 rounded-xl border border-dashed border-line-strong bg-bg/50 px-3 py-2 text-[11px] text-text3">
        <Shield className="mt-0.5 size-3.5 shrink-0 text-warn" aria-hidden />
        <span>Contents hidden — requires Elias Ward Trust L{lot.preview_requires_trust ?? 2}.</span>
      </div>
    )
  }
  if (lot.items.length === 0) {
    return (
      <div className="rounded-xl border border-dashed border-line bg-bg/40 px-3 py-4 text-center text-[11px] text-text3">
        No items listed.
      </div>
    )
  }
  return (
    <div className="flex items-center gap-2">
      <div className="flex -space-x-2">
        {shown.map((item, index) => {
          const detail = lookup.get(item.sku)
          return (
            <div
              key={`${item.instance_id ?? item.sku}:${index}`}
              className="relative flex size-12 items-center justify-center overflow-hidden rounded-xl border border-line bg-bg"
              style={{
                background: detail
                  ? `radial-gradient(circle at 50% 30%, ${detail.rarity_color}32, #16141d 82%)`
                  : undefined,
              }}
              title={detail?.name ?? prettySkuName(item.sku)}
            >
              <ItemImage image={detail?.image} alt={detail?.name ?? item.sku} className="size-full p-1" />
              {item.qty > 1 && (
                <span className="num absolute right-0.5 bottom-0.5 rounded bg-black/75 px-1 text-[9px] font-bold text-lavender">
                  ×{item.qty}
                </span>
              )}
            </div>
          )
        })}
      </div>
      <div className="min-w-0 text-[11px]">
        <p className="truncate font-semibold text-text2">
          {lookup.get(shown[0]?.sku ?? '')?.name ?? (shown[0] ? prettySkuName(shown[0].sku) : 'Collector items')}
        </p>
        <p className="text-text3">
          {lot.item_count} position{lot.item_count === 1 ? '' : 's'} · {formatQty(lot.unit_count)} units
          {extra > 0 ? ` · +${extra} more` : ''}
        </p>
      </div>
    </div>
  )
}
