import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Plus, RefreshCw, Search, Target } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { wantedApi } from '../../api/endpoints'
import type { WantedAdView } from '../../api/types'
import { useCatalogNames } from '../../hooks/useCatalogNames'
import { useContacts, useMe } from '../../hooks/queries'
import { useMyWantedAds, useWantedAds } from '../../hooks/venueQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { invalidateVenues } from '../../lib/invalidation'
import { shortRef } from '../../lib/actorLabels'
import { formatUsd } from '../../lib/format'
import { wantedAdTitle } from '../../lib/wanted'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { Panel } from '../ui/Card'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Tabs } from '../ui/Tabs'
import { useToast } from '../ui/ToastContext'
import { WantedAdCard } from './WantedAdCard'
import { WantedCreateModal } from './WantedCreateModal'
import { WantedFulfillModal } from './WantedFulfillModal'

type WantedView = 'all' | 'for_you' | 'mine' | 'contacts'

export function WantedBoard() {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const me = useMe()
  const contactsQuery = useContacts()
  const [view, setView] = useState<WantedView>('all')
  const [status, setStatus] = useState('open')
  const [search, setSearch] = useState('')
  const [createOpen, setCreateOpen] = useState(false)
  const [fulfillTarget, setFulfillTarget] = useState<WantedAdView | null>(null)
  const [cancelTarget, setCancelTarget] = useState<WantedAdView | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)

  const listParams = useMemo(() => {
    const params: { status?: string; for_you?: boolean; poster?: string } = {}
    if (status !== 'all') {
      params.status = status
    }
    if (view === 'for_you') {
      params.for_you = true
    }
    if (view === 'contacts') {
      params.poster = 'contact'
    }
    return params
  }, [status, view])

  const boardQuery = useWantedAds(listParams, view !== 'mine')
  const mineQuery = useMyWantedAds(
    status !== 'all' ? { status } : {},
    view === 'mine',
  )
  const activeQuery = view === 'mine' ? mineQuery : boardQuery
  const ads = useMemo(() => activeQuery.data?.items ?? [], [activeQuery.data?.items])
  const contacts = useMemo(() => contactsQuery.data?.items ?? [], [contactsQuery.data?.items])
  const profileId = me.data?.id ?? ''
  const adSkus = useMemo(
    () =>
      ads.flatMap((ad) =>
        [ad.criteria.sku, ad.criteria.base_id, ad.criteria.required_sticker_sku].filter(
          (sku): sku is string => Boolean(sku),
        ),
      ),
    [ads],
  )
  const catalogNames = useCatalogNames(adSkus)
  const nameForSku = (sku: string) => catalogNames.get(sku)

  const filtered = useMemo(() => {
    const needle = search.trim().toLowerCase()
    if (!needle) {
      return ads
    }
    return ads.filter((ad) =>
      [
        ad.title,
        ad.poster_id,
        ad.criteria.sku ?? '',
        ad.criteria.base_id ?? '',
        ad.criteria.wear ?? '',
        ad.criteria.edition ?? '',
      ]
        .join(' ')
        .toLowerCase()
        .includes(needle),
    )
  }, [ads, search])

  const cancelMutation = useMutation({
    mutationFn: async (ad: WantedAdView) => wantedApi.cancel(ad.id),
    onMutate: (ad) => {
      setBusyId(ad.id)
    },
    onSuccess: (ad) => {
      invalidateVenues(queryClient)
      setBusyId(null)
      setCancelTarget(null)
      toast.info(
        `${wantedAdTitle(ad, nameForSku)} (${shortRef(ad.id)}) cancelled — remaining escrow returned to your Vault Balance.`,
        'Wanted ad cancelled',
      )
    },
    onError: (error) => {
      setBusyId(null)
      toast.error(errorMessage(error), 'Could not cancel ad')
    },
  })

  const views = [
    { id: 'all' as const, label: 'All' },
    { id: 'for_you' as const, label: 'For you' },
    { id: 'mine' as const, label: 'My ads' },
    { id: 'contacts' as const, label: 'Contacts' },
  ]

  return (
    <div className="space-y-4">
      <Panel
        headerVariant="feature"
        title="Wanted Board"
        subtitle="Post buy orders with escrowed Vault Balance, or fulfill other traders’ ads from your inventory for a direct payout with no seller fee."
        icon={<Target className="size-5" aria-hidden />}
        tone="lavender"
        action={
          <Button
            variant="primary"
            leftIcon={<Plus className="size-4" aria-hidden />}
            onClick={() => setCreateOpen(true)}
          >
            New wanted ad
          </Button>
        }
      />

      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <Tabs items={views} value={view} onChange={setView} variant="pills" ariaLabel="Wanted board views" />
        <div className="flex flex-wrap items-center gap-2">
          <SearchInput
            value={search}
            onChange={setSearch}
            placeholder="Filter ads by item or poster…"
            inputSize="sm"
            containerClassName="w-56"
          />
          <Select
            value={status}
            onChange={setStatus}
            size="sm"
            aria-label="Filter by ad status"
            containerClassName="w-36"
            options={[
              { value: 'open', label: 'Open ads' },
              { value: 'all', label: 'All statuses' },
              { value: 'filled', label: 'Filled' },
              { value: 'expired', label: 'Expired' },
            ]}
          />
          <Button
            variant="ghost"
            size="sm"
            leftIcon={<RefreshCw className="size-3.5" />}
            onClick={() => void activeQuery.refetch()}
            loading={activeQuery.isFetching}
            aria-label="Refresh wanted board"
          />
        </div>
      </div>

      {activeQuery.isLoading ? (
        <SkeletonGrid
          count={6}
          label="Loading wanted ads"
          columnsClassName="gap-3 md:grid-cols-2 xl:grid-cols-3"
        />
      ) : activeQuery.isError ? (
        <ErrorState error={activeQuery.error} onRetry={() => void activeQuery.refetch()} />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={view === 'for_you' ? <Search className="size-5" /> : <Target className="size-5" />}
          title={
            view === 'mine'
              ? 'You have no wanted ads here'
              : view === 'for_you'
                ? 'No ads match your inventory right now'
                : search
                  ? 'No ads match this filter'
                  : 'No wanted ads on the board'
          }
          description={
            view === 'mine'
              ? 'Post a wanted ad with escrowed Vault Balance and let bots and local profiles deliver matching items.'
              : view === 'for_you'
                ? 'For you shows open ads whose criteria are satisfied by items available on Vault/Trade in your inventory.'
                : 'Try clearing the search or status filter, or check back after the next world tick.'
          }
          action={
            view === 'mine' ? (
              <Button variant="primary" size="sm" onClick={() => setCreateOpen(true)}>
                Post a wanted ad
              </Button>
            ) : search || status !== 'open' ? (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setSearch('')
                  setStatus('open')
                }}
              >
                Reset filters
              </Button>
            ) : undefined
          }
        />
      ) : (
        <>
          <p className="text-micro text-text3">
            Showing <span className="num text-text2">{filtered.length}</span> ad{filtered.length === 1 ? '' : 's'}
            {view === 'for_you' ? ' matching your inventory' : ''}
          </p>
          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3">
            {filtered.map((ad) => (
              <WantedAdCard
                key={ad.id}
                ad={ad}
                profileId={profileId}
                contacts={contacts}
                nowMs={worldTimeMs}
                busy={busyId === ad.id || cancelMutation.isPending}
                nameForSku={nameForSku}
                onFulfill={(target) => setFulfillTarget(target)}
                onCancel={(target) => setCancelTarget(target)}
              />
            ))}
          </div>
        </>
      )}

      <WantedCreateModal
        open={createOpen}
        onClose={() => setCreateOpen(false)}
        vaultBalanceCents={me.data?.balances.vault_cents ?? 0}
      />
      <WantedFulfillModal
        ad={fulfillTarget}
        open={fulfillTarget != null}
        nameForSku={nameForSku}
        onClose={() => setFulfillTarget(null)}
      />
      <ConfirmDialog
        open={cancelTarget != null}
        onClose={() => {
          if (!cancelMutation.isPending) {
            setCancelTarget(null)
          }
        }}
        title="Cancel this wanted ad?"
        description="Remaining escrow returns to your Vault Balance. Recorded fills stay final."
        confirmLabel="Cancel ad"
        variant="danger"
        loading={cancelMutation.isPending}
        onConfirm={() => {
          if (cancelTarget) {
            cancelMutation.mutate(cancelTarget)
          }
        }}
      >
        {cancelTarget && (
          <div className="space-y-1 text-xs text-text2">
            <p className="num text-text3" title={cancelTarget.id}>
              {wantedAdTitle(cancelTarget, nameForSku)} · {shortRef(cancelTarget.id)}
            </p>
            <p>
              Remaining units: <span className="num text-text">{cancelTarget.remaining}</span>
            </p>
            <p>
              Escrow to refund:{' '}
              <span className="num font-semibold text-lavender">
                {formatUsd(cancelTarget.escrow_remaining_cents)}
              </span>
            </p>
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
