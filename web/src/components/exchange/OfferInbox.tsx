import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Inbox, RefreshCw } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { exchangeApi } from '../../api/endpoints'
import type { ExchangeOffer } from '../../api/types'
import { useIncrementalWindow } from '../../hooks/useIncrementalWindow'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useExchangeOffers, useExchangePartners } from '../../hooks/venueQueries'
import { isIncomingOffer, isOfferOpen } from '../../lib/exchange'
import { itemDisplayName } from '../../lib/skuDisplay'
import { invalidateVenues } from '../../lib/invalidation'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { ListWindowControls } from '../ui/ListWindowControls'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../ui/States'
import { Tabs } from '../ui/Tabs'
import { useToast } from '../ui/ToastContext'
import { shortRef } from '../../lib/actorLabels'
import { OfferCard, type OfferItemLookups } from './OfferCard'

type BoxFilter = 'incoming' | 'outgoing' | 'closed'

type ConfirmState =
  | { kind: 'accept'; offer: ExchangeOffer }
  | { kind: 'decline'; offer: ExchangeOffer }
  | { kind: 'cancel'; offer: ExchangeOffer }
  | null

export interface OfferInboxProps {
  profileId: string
  onCounter: (offer: ExchangeOffer) => void
  initialBox?: BoxFilter
}

export function OfferInbox({
  profileId,
  onCounter,
  initialBox = 'incoming',
}: OfferInboxProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const offersQuery = useExchangeOffers('all')
  const partnersQuery = useExchangePartners()
  const inventoryQuery = useInventoryList({ group_by: 'none' })
  const [box, setBox] = useState<BoxFilter>(initialBox)
  const [confirm, setConfirm] = useState<ConfirmState>(null)
  const [declineReason, setDeclineReason] = useState('')
  const [actionError, setActionError] = useState<unknown>(null)
  const [busyId, setBusyId] = useState<string | null>(null)

  const offers = useMemo(() => offersQuery.data?.items ?? [], [offersQuery.data?.items])
  const partnerMap = useMemo(
    () => new Map((partnersQuery.data?.items ?? []).map((partner) => [partner.id, partner])),
    [partnersQuery.data?.items],
  )
  const inventoryNames = useMemo(() => {
    const names = new Map<string, string>()
    for (const item of inventoryQuery.data?.items ?? []) {
      const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku, base_id: item.base_id })
      if (item.instance_id) {
        names.set(item.instance_id, displayName)
      }
      if (item.sku) {
        names.set(item.sku, displayName)
      }
    }
    return names
  }, [inventoryQuery.data?.items])
  const offerStackSkus = useMemo(() => {
    const skus = new Set<string>()
    for (const offer of offers) {
      for (const line of [
        ...offer.profile_gives_stacks,
        ...offer.profile_receives_stacks,
      ]) {
        if (line.sku) {
          skus.add(line.sku)
        }
      }
    }
    return [...skus]
  }, [offers])
  const skuLookup = useSkuLookup(offerStackSkus)
  const lookups = useMemo<OfferItemLookups>(() => {
    const inventoryById = new Map<string, NonNullable<typeof inventoryQuery.data>['items'][number]>()
    const inventoryBySku = new Map<string, NonNullable<typeof inventoryQuery.data>['items'][number]>()
    for (const item of inventoryQuery.data?.items ?? []) {
      const id = item.instance_id ?? item.id
      if (id) {
        inventoryById.set(id, item)
      }
      if (item.sku && !inventoryBySku.has(item.sku)) {
        inventoryBySku.set(item.sku, item)
      }
    }
    return { inventoryById, inventoryBySku, skuLookup }
  }, [inventoryQuery.data?.items, skuLookup])

  const buckets = useMemo(() => {
    const incoming: ExchangeOffer[] = []
    const outgoing: ExchangeOffer[] = []
    const closed: ExchangeOffer[] = []
    for (const offer of offers) {
      if (!isOfferOpen(offer)) {
        closed.push(offer)
        continue
      }
      if (isIncomingOffer(offer, profileId)) {
        incoming.push(offer)
      } else {
        outgoing.push(offer)
      }
    }
    return { incoming, outgoing, closed }
  }, [offers, profileId])

  const visibleAll = buckets[box]
  const windowState = useIncrementalWindow({
    total: visibleAll.length,
    step: 12,
    initial: 12,
    resetKey: box,
  })
  const visible =
    windowState.visibleCount >= visibleAll.length
      ? visibleAll
      : visibleAll.slice(0, windowState.visibleCount)
  const stale = offersQuery.isFetching === true && Boolean(offersQuery.data)

  const mutation = useMutation({
    mutationFn: async ({
      state,
      declineReason,
    }: {
      state: NonNullable<ConfirmState>
      declineReason: string
    }) => {
      if (state.kind === 'accept') {
        return exchangeApi.acceptOffer(state.offer.id)
      }
      if (state.kind === 'decline') {
        return exchangeApi.declineOffer(state.offer.id, declineReason || undefined)
      }
      return exchangeApi.cancelOffer(state.offer.id)
    },
    onMutate: ({ state }) => {
      setBusyId(state.offer.id)
      setActionError(null)
    },
    onSuccess: (offer, { state }) => {
      invalidateVenues(queryClient)
      setConfirm(null)
      setBusyId(null)
      setDeclineReason('')
      if (state.kind === 'accept') {
        toast.success(
          `Offer ${shortRef(offer.id)} accepted — ${offer.settlement ? 'items and Vault top-ups settled atomically.' : 'settled.'}`,
          'Trade accepted',
        )
      } else if (state.kind === 'decline') {
        toast.info(`Offer ${shortRef(offer.id)} declined.`, 'Offer declined')
      } else {
        toast.info(`Offer ${shortRef(offer.id)} cancelled.`, 'Offer cancelled')
      }
    },
    onError: (error, { state }) => {
      setBusyId(null)
      setActionError(error)
      toast.error(errorMessage(error), state.kind === 'accept' ? 'Could not accept offer' : 'Action failed')
    },
  })

  const openConfirm = (kind: 'accept' | 'decline' | 'cancel', offer: ExchangeOffer) => {
    setActionError(null)
    setDeclineReason('')
    setConfirm({ kind, offer })
  }

  if (offersQuery.isLoading) {
    return <SkeletonRows rows={4} label="Loading exchange offers…" />
  }
  if (offersQuery.isError) {
    return <ErrorState error={offersQuery.error} onRetry={() => void offersQuery.refetch()} />
  }

  const tabs = [
    { id: 'incoming' as const, label: 'Incoming', count: buckets.incoming.length },
    { id: 'outgoing' as const, label: 'Outgoing', count: buckets.outgoing.length },
    { id: 'closed' as const, label: 'Closed', count: buckets.closed.length },
  ]

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <Tabs
          items={tabs}
          value={box}
          onChange={setBox}
          variant="pills"
          ariaLabel="Exchange offer box"
        />
        <Button
          variant="ghost"
          size="sm"
          leftIcon={<RefreshCw className="size-3.5" />}
          onClick={() => void offersQuery.refetch()}
          loading={offersQuery.isFetching}
        >
          Refresh inbox
        </Button>
      </div>
      {actionError != null && !confirm && <InlineError error={actionError} />}
      {visibleAll.length === 0 ? (
        <EmptyState
          icon={<Inbox className="size-5" />}
          title={
            box === 'incoming'
              ? 'No incoming offers'
              : box === 'outgoing'
                ? 'No open outgoing offers'
                : 'No closed offers yet'
          }
          description={
            box === 'incoming'
              ? 'Contacts, firms and local profiles can send you offers here. Build one in Trade builder to start trading.'
              : box === 'outgoing'
                ? 'Offers you send that need the other side’s decision appear here until accepted, countered or expired.'
                : 'Accepted, declined, cancelled and expired offers stay here with their settlement details.'
          }
          action={
            box === 'incoming' && buckets.outgoing.length > 0 ? (
              <Button variant="secondary" size="sm" onClick={() => setBox('outgoing')}>
                View outgoing ({buckets.outgoing.length})
              </Button>
            ) : undefined
          }
        />
      ) : (
        <div className="space-y-3" aria-busy={stale || undefined}>
          <div className="grid gap-3 2xl:grid-cols-2">
            {visible.map((offer) => (
              <OfferCard
                key={offer.id}
                offer={offer}
                profileId={profileId}
                partner={partnerMap.get(
                  offer.partner_id === `profile_${profileId}` && offer.profile_id !== profileId
                    ? `profile_${offer.profile_id}`
                    : offer.partner_id,
                )}
                incoming={isIncomingOffer(offer, profileId)}
                worldTimeMs={worldTimeMs}
                busy={busyId === offer.id}
                inventoryNames={inventoryNames}
                lookups={lookups}
                onAccept={(target) => openConfirm('accept', target)}
                onDecline={(target) => openConfirm('decline', target)}
                onCancel={(target) => openConfirm('cancel', target)}
                onCounter={onCounter}
              />
            ))}
          </div>
          {visibleAll.length > 12 && (
            <ListWindowControls
              visible={visible.length}
              total={visibleAll.length}
              step={12}
              hasMore={windowState.hasMore}
              onShowMore={windowState.showMore}
              stale={stale}
              staleLabel="Refreshing offers — showing the last loaded inbox…"
              loadMoreLabel="Show more offers"
              itemLabel="offers"
              ariaLabel="Offer inbox pagination"
            />
          )}
        </div>
      )}

      <ConfirmDialog
        open={confirm != null}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirm(null)
          }
        }}
        title={
          confirm?.kind === 'accept'
            ? 'Accept this exchange offer?'
            : confirm?.kind === 'decline'
              ? 'Decline this offer?'
              : 'Cancel your offer?'
        }
        description={
          confirm?.kind === 'accept'
            ? 'Accepting settles atomically: items, Vault top-ups and commission move immediately. Received items get a 30-minute Market lock (available on Vault/Trade immediately).'
            : confirm?.kind === 'decline'
              ? 'The other side will see this offer as declined.'
              : 'This withdraws your offer before the partner accepts it.'
        }
        confirmLabel={
          confirm?.kind === 'accept' ? 'Accept offer' : confirm?.kind === 'decline' ? 'Decline' : 'Cancel offer'
        }
        variant={confirm?.kind === 'accept' ? 'success' : 'danger'}
        loading={mutation.isPending}
        onConfirm={() => {
          if (confirm) {
            mutation.mutate({ state: confirm, declineReason: declineReason.trim() })
          }
        }}
      >
        {confirm && (
          <div className="space-y-2 text-xs text-text2">
            <p className="num text-text3" title={confirm.offer.id}>
              Offer {shortRef(confirm.offer.id)}
            </p>
            {confirm.kind === 'decline' && (
              <label className="block space-y-1">
                <span className="micro-label text-text3">Reason (optional)</span>
                <input
                  value={declineReason}
                  onChange={(event) => setDeclineReason(event.target.value.slice(0, 160))}
                  placeholder="Not interested in these terms"
                  className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none focus:border-lavender-dim/50"
                />
              </label>
            )}
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>
    </div>
  )
}
