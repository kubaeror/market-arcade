import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Eye, Gavel, Lock, Plus, RefreshCw, Timer } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { LotView } from '../../api/types'
import { useContacts, useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useLots, useMyLots } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { invalidateVenues } from '../../lib/invalidation'
import { Button } from '../ui/Button'
import { SkeletonCard } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Tooltip } from '../ui/Tooltip'
import { useToast } from '../ui/ToastContext'
import { AuctionCard } from './AuctionCard'
import { ConsignAuctionModal } from './ConsignAuctionModal'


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
          {filtered.map((lot) => (
            <AuctionCard
              key={lot.id}
              lot={lot}
              profileId={profileId}
              worldTimeMs={worldTimeMs}
              lookup={lookup}
              myBid={myBidsByLot.get(lot.id)}
              watchPending={watchMutation.isPending && watchMutation.variables?.id === lot.id}
              onWatch={() => watchMutation.mutate(lot)}
              onOpenLot={onOpenLot}
            />
          ))}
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
