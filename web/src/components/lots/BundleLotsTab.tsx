import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Layers, Plus, RefreshCw, Search } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { LotView } from '../../api/types'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useMe } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useLots } from '../../hooks/venueQueries'
import { lotTitle } from '../../lib/actorLabels'
import { formatUsd } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { lotFvmTotalCents } from '../../lib/lots'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { BundleLotCard } from './BundleLotCard'
import { CreateBundleLotModal } from './CreateBundleLotModal'

export function BundleLotsTab({
  profileId,
  onOpenLot,
}: {
  profileId: string
  onOpenLot: (lotId: string) => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const me = useMe()
  const [status, setStatus] = useState('live')
  const [search, setSearch] = useState('')
  const debouncedSearch = useDebouncedValue(search.trim(), 250)
  const [createOpen, setCreateOpen] = useState(false)
  const [buyTarget, setBuyTarget] = useState<LotView | null>(null)
  const [buyError, setBuyError] = useState<unknown>(null)

  const params = useMemo(
    () => ({
      kind: 'bundle_buy_now',
      ...(status !== 'all' ? { status } : {}),
      ...(debouncedSearch ? { search: debouncedSearch } : {}),
    }),
    [status, debouncedSearch],
  )
  const lotsQuery = useLots(params)
  const lots = useMemo(() => lotsQuery.data?.items ?? [], [lotsQuery.data?.items])
  const skus = useMemo(() => lots.flatMap((lot) => lot.items.map((item) => item.sku)), [lots])
  const lookup = useSkuLookup(skus)

  const buyMutation = useMutation({
    mutationFn: async (lot: LotView) => lotsApi.buyNow(lot.id),
    onSuccess: (lot) => {
      invalidateVenues(queryClient)
      setBuyTarget(null)
      setBuyError(null)
      toast.success(
        `Bought ${lotTitle(lot, { lookup })} for ${formatUsd(lot.settlement?.hammer_cents ?? lot.current_price_cents)} — items delivered with a 30-minute Market lock (available on Vault/Trade immediately).`,
        'Bundle lot purchased',
      )
    },
    onError: (error) => {
      setBuyError(error)
      toast.error(errorMessage(error), 'Could not buy bundle lot')
    },
  })

  const vaultBalance = me.data?.balances.vault_cents ?? 0
  const buyPrice = buyTarget ? buyTarget.price_cents ?? buyTarget.current_price_cents : 0
  const buyShortfall = buyPrice > vaultBalance

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div>
          <h2 className="font-display text-base font-semibold text-text">Bundle Lots</h2>
          <p className="mt-0.5 text-xs text-text2">
            Whole-lot buy-now bundles from profiles and firms. No listing fee; 3% seller commission on sale.
          </p>
        </div>
        <Button
          variant="primary"
          leftIcon={<Plus className="size-4" />}
          onClick={() => setCreateOpen(true)}
        >
          New bundle lot
        </Button>
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <SearchInput
          value={search}
          onChange={setSearch}
          placeholder="Search bundles by title, description or SKU…"
          inputSize="sm"
          containerClassName="w-64"
        />
        <Select
          value={status}
          onChange={setStatus}
          size="sm"
          aria-label="Filter bundle lots by status"
          containerClassName="w-36"
          options={[
            { value: 'live', label: 'Live lots' },
            { value: 'all', label: 'All statuses' },
            { value: 'settled', label: 'Settled' },
            { value: 'unsold', label: 'Unsold' },
          ]}
        />
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void lotsQuery.refetch()}
          loading={lotsQuery.isFetching}
          aria-label="Refresh bundle lots"
        />
      </div>

      {lotsQuery.isLoading ? (
        <SkeletonGrid
          count={6}
          label="Loading bundle lots"
          columnsClassName="gap-3 md:grid-cols-2 xl:grid-cols-3"
        />
      ) : lotsQuery.isError ? (
        <ErrorState error={lotsQuery.error} onRetry={() => void lotsQuery.refetch()} />
      ) : lots.length === 0 ? (
        <EmptyState
          icon={debouncedSearch ? <Search className="size-5" /> : <Layers className="size-5" />}
          title={debouncedSearch ? 'No bundle lots match that search' : 'No bundle lots here yet'}
          description={
            debouncedSearch
              ? 'Try a different SKU, title or clear the search and status filters.'
              : 'Fresh worlds start with no lots — other profiles and firms create bundle lots as the world ticks. Bundle any mix of your items available on Vault/Trade into a whole-lot buy-now listing, or create the first lot now.'
          }
          action={
            debouncedSearch ? (
              <Button variant="secondary" size="sm" onClick={() => setSearch('')}>
                Clear search
              </Button>
            ) : (
              <Button variant="primary" size="sm" onClick={() => setCreateOpen(true)}>
                Create the first bundle lot
              </Button>
            )
          }
        />
      ) : (
        <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
          {lots.map((lot) => (
            <BundleLotCard
              key={lot.id}
              lot={lot}
              profileId={profileId}
              lookup={lookup}
              nowMs={worldTimeMs}
              onOpen={() => onOpenLot(lot.id)}
              onBuy={() => {
                setBuyError(null)
                setBuyTarget(lot)
              }}
            />
          ))}
        </div>
      )}

      <CreateBundleLotModal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        worldTimeMs={worldTimeMs}
        onCreated={() => {
          setStatus('live')
          setSearch('')
        }}
      />

      <ConfirmDialog
        open={buyTarget != null}
        onClose={() => {
          if (!buyMutation.isPending) {
            setBuyTarget(null)
            setBuyError(null)
          }
        }}
        title="Buy this bundle lot?"
        description="The whole lot is bought in one transaction using Vault Balance. All contained items move to your inventory with a 30-minute Market lock (available on Vault/Trade immediately)."
        confirmLabel={`Buy lot · ${formatUsd(buyPrice)}`}
        variant="primary"
        loading={buyMutation.isPending}
        disabled={buyShortfall}
        onConfirm={() => {
          if (buyTarget && !buyShortfall) {
            setBuyError(null)
            buyMutation.mutate(buyTarget)
          }
        }}
      >
        {buyTarget && (
          <div className="space-y-2 text-xs">
            <div className="flex justify-between">
              <span className="text-text3">Lot</span>
              <span className="font-semibold text-text">{lotTitle(buyTarget, { lookup })}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Positions / units</span>
              <span className="num text-text">
                {buyTarget.item_count} / {buyTarget.unit_count}
              </span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">FVM total</span>
              <span className="num text-text">{formatUsd(lotFvmTotalCents(buyTarget.items))}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Lot price</span>
              <span className="num font-semibold text-lavender">{formatUsd(buyPrice)}</span>
            </div>
            <div className="my-2 border-t border-line" />
            <div className="flex justify-between">
              <span className="text-text3">Vault Balance</span>
              <span className="num text-text">{formatUsd(vaultBalance)}</span>
            </div>
            <div className="flex justify-between">
              <span className="text-text3">Vault Balance after</span>
              <span className={buyShortfall ? 'num font-semibold text-loss' : 'num font-semibold text-text'}>
                {formatUsd(vaultBalance - buyPrice)}
              </span>
            </div>
            {buyShortfall && (
              <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg text-loss">
                Insufficient Vault Balance — you need {formatUsd(buyPrice - vaultBalance)} more.
              </p>
            )}
            {buyError != null && <InlineError error={buyError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
