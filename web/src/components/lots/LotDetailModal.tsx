import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Eye, EyeOff, ShoppingBag, Trash2 } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { LotView } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { useWorldNow } from '../../hooks/useWorldNow'
import { useLotDetail } from '../../hooks/venueQueries'
import { lotTitle, shortRef } from '../../lib/actorLabels'
import { cn } from '../../lib/cn'
import { centsToInput, formatQty, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { lotKindLabel, minNextBidCents } from '../../lib/lots'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { LotDetailContent } from './LotDetailContent'

type ActionKind = 'bid' | 'buy' | 'cancel'

export interface LotDetailModalProps {
  lotId: string | null
  open: boolean
  profileId: string
  vaultBalanceCents: number
  onClose: () => void
}



export function LotDetailModal({
  lotId,
  open,
  profileId,
  vaultBalanceCents,
  onClose,
}: LotDetailModalProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const worldTimeMs = useWorldNow()
  const detailQuery = useLotDetail(open ? lotId : null)
  const lot = detailQuery.data ?? null
  const skus = useMemo(() => lot?.items.map((item) => item.sku) ?? [], [lot])
  const lookup = useSkuLookup(skus)

  const [bidInput, setBidInput] = useState('')
  const [confirm, setConfirm] = useState<ActionKind | null>(null)
  const [actionError, setActionError] = useState<unknown>(null)

  const minNext = lot ? minNextBidCents(lot) : 0
  const bidSignature = lot ? `${lot.id}:${minNext}:${lot.bid_count}:${lot.status}` : ''
  useResetOnChange(`${open}:${bidSignature}`, () => {
    if (lot) {
      setBidInput(centsToInput(minNext))
      setActionError(null)
    }
  })

  const bidCents = parseUsdToCents(bidInput)
  const bidBelowMin = bidCents != null && bidCents < minNext
  const bidError =
    bidCents == null
      ? 'Enter a USD bid amount like 125.00.'
      : bidBelowMin
        ? `Minimum next bid is ${formatUsd(minNext)}.`
        : null
  const bidShortfall = bidCents != null && bidCents > vaultBalanceCents

  const watchMutation = useMutation({
    mutationFn: async (target: LotView) => lotsApi.watch(target.id, !target.watching),
    onSuccess: (updated) => {
      invalidateVenues(queryClient)
      setActionError(null)
      toast.info(updated.watching ? 'Lot added to your watchlist.' : 'Lot removed from your watchlist.', 'Watchlist')
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Watchlist update failed')
    },
  })

  const buyMutation = useMutation({
    mutationFn: async (target: LotView) => lotsApi.buyNow(target.id),
    onSuccess: (updated) => {
      invalidateVenues(queryClient)
      setConfirm(null)
      setActionError(null)
      toast.success(
        `${lotTitle(updated, { lookup })} bought for ${formatUsd(updated.settlement?.hammer_cents ?? updated.current_price_cents)}. Items delivered with a 30-minute Market lock (available on Vault/Trade immediately).`,
        'Lot purchased',
      )
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Buy failed')
    },
  })

  const bidMutation = useMutation({
    mutationFn: async ({ target, amount }: { target: LotView; amount: number }) =>
      lotsApi.placeBid(target.id, amount),
    onSuccess: (updated) => {
      invalidateVenues(queryClient)
      setConfirm(null)
      setActionError(null)
      toast.success(
        `Bid placed at ${formatUsd(updated.highest_bid_cents ?? bidCents ?? 0)} — full amount escrowed from Vault Balance.`,
        'Bid placed',
      )
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Bid failed')
    },
  })

  const cancelMutation = useMutation({
    mutationFn: async (target: LotView) => lotsApi.cancel(target.id),
    onSuccess: (updated) => {
      invalidateVenues(queryClient)
      setConfirm(null)
      setActionError(null)
      toast.info(
        `Lot ${shortRef(updated.id)} cancelled — escrowed items returned to your inventory.`,
        'Lot cancelled',
      )
      onClose()
    },
    onError: (error) => {
      setActionError(error)
      toast.error(errorMessage(error), 'Cancel failed')
    },
  })

  const busy =
    watchMutation.isPending ||
    buyMutation.isPending ||
    bidMutation.isPending ||
    cancelMutation.isPending

  if (!open) {
    return null
  }

  return (
    <>
      <Modal
        open={open}
        onClose={() => {
          if (!busy) {
            setConfirm(null)
            onClose()
          }
        }}
        title={lot ? lotTitle(lot, { lookup }) : 'Lot details'}
        description={lot ? `Lot ${shortRef(lot.id)} · ${lotKindLabel(lot.kind)}` : undefined}
        size="xl"
        footer={
          lot ? (
            <div className="flex w-full flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  loading={watchMutation.isPending}
                  disabled={busy && !watchMutation.isPending}
                  leftIcon={
                    lot.watching ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />
                  }
                  onClick={() => {
                    setActionError(null)
                    watchMutation.mutate(lot)
                  }}
                >
                  {lot.watching ? 'Watching' : 'Watch lot'}
                </Button>
                {lot.owner_profile_id === profileId && lot.status === 'live' && (
                  <Button
                    variant="danger"
                    size="sm"
                    leftIcon={<Trash2 className="size-3.5" />}
                    disabled={busy || (lot.kind !== 'bundle_buy_now' && lot.bid_count > 0)}
                    onClick={() => {
                      setActionError(null)
                      setConfirm('cancel')
                    }}
                  >
                    Cancel lot
                  </Button>
                )}
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {lot.owner_profile_id !== profileId && lot.status === 'live' && lot.buy_now_cents != null && (
                  <Button
                    variant="secondary"
                    size="sm"
                    leftIcon={<ShoppingBag className="size-3.5" />}
                    disabled={busy}
                    onClick={() => {
                      setActionError(null)
                      setConfirm('buy')
                    }}
                  >
                    Buy now · {formatUsd(lot.buy_now_cents)}
                  </Button>
                )}
                {lot.owner_profile_id !== profileId && lot.kind === 'bundle_buy_now' && lot.status === 'live' && (
                  <Button
                    variant="primary"
                    size="sm"
                    leftIcon={<ShoppingBag className="size-3.5" />}
                    disabled={busy}
                    onClick={() => {
                      setActionError(null)
                      setConfirm('buy')
                    }}
                  >
                    Buy lot · {formatUsd(lot.price_cents ?? lot.current_price_cents)}
                  </Button>
                )}
              </div>
            </div>
          ) : undefined
        }
      >
        {detailQuery.isLoading ? (
          <p className="py-10 text-center text-xs text-text3">Loading lot details…</p>
        ) : detailQuery.isError ? (
          <InlineError error={detailQuery.error} onRetry={() => void detailQuery.refetch()} />
        ) : !lot ? (
          <p className="py-10 text-center text-xs text-text3">Lot not found.</p>
        ) : (
          <LotDetailContent
            lot={lot}
            profileId={profileId}
            worldTimeMs={worldTimeMs}
            lookup={lookup}
            vaultBalanceCents={vaultBalanceCents}
            bidInput={bidInput}
            setBidInput={setBidInput}
            bidCents={bidCents}
            bidError={bidError}
            bidBelowMin={bidBelowMin}
            bidShortfall={bidShortfall}
            minNext={minNext}
            busy={busy}
            actionError={actionError}
            onBid={() => {
              setActionError(null)
              setConfirm('bid')
            }}
          />
        )}
      </Modal>

      <ConfirmDialog
        open={confirm != null && lot != null}
        onClose={() => {
          if (!busy) {
            setConfirm(null)
            setActionError(null)
          }
        }}
        title={
          confirm === 'bid'
            ? 'Place this bid?'
            : confirm === 'buy'
              ? lot?.kind === 'bundle_buy_now'
                ? 'Buy this bundle lot?'
                : 'Buy this lot now?'
              : 'Cancel this lot?'
        }
        description={
          confirm === 'bid'
            ? 'The full bid amount is escrowed from your Vault Balance. If another trader outbids you, your escrow is refunded automatically.'
            : confirm === 'buy'
              ? 'Payment settles immediately in Vault Balance. Items transfer to your inventory with a 30-minute Market lock (available on Vault/Trade immediately).'
              : 'Escrowed items return to your inventory. Any listing fee is non-refundable.'
        }
        confirmLabel={
          confirm === 'bid'
            ? `Bid ${bidCents != null ? formatUsd(bidCents) : ''}`
            : confirm === 'buy'
              ? `Confirm purchase`
              : 'Cancel lot'
        }
        variant={confirm === 'cancel' ? 'danger' : 'primary'}
        loading={busy}
        disabled={
          confirm === 'bid'
            ? !bidCents || Boolean(bidError) || bidShortfall
            : confirm === 'buy'
              ? (lot?.buy_now_cents ?? lot?.price_cents ?? lot?.current_price_cents ?? 0) > vaultBalanceCents
              : false
        }
        onConfirm={() => {
          if (!lot) {
            return
          }
          if (confirm === 'bid' && bidCents != null) {
            bidMutation.mutate({ target: lot, amount: bidCents })
          } else if (confirm === 'buy') {
            buyMutation.mutate(lot)
          } else if (confirm === 'cancel') {
            cancelMutation.mutate(lot)
          }
        }}
      >
        {lot && (
          <div className="space-y-1.5 text-xs text-text2">
            <p className="num text-body-lg text-text3" title={lot.id}>{lot.id}</p>
            {confirm === 'bid' && (
              <>
                <Row label="Your bid" value={formatUsd(bidCents ?? 0)} />
                <Row label="Minimum next bid" value={formatUsd(minNext)} />
                <Row label="Vault Balance" value={formatUsd(vaultBalanceCents)} />
                <Row
                  label="Vault Balance after (before any outbid refund)"
                  value={formatUsd(vaultBalanceCents - (bidCents ?? 0))}
                  tone={bidShortfall ? 'loss' : 'default'}
                />
                {bidShortfall && (
                  <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg text-loss">
                    Insufficient Vault Balance.
                  </p>
                )}
              </>
            )}
            {confirm === 'buy' && (
              <>
                <Row
                  label="Price"
                  value={formatUsd(lot.buy_now_cents ?? lot.price_cents ?? lot.current_price_cents)}
                />
                <Row label="Vault Balance" value={formatUsd(vaultBalanceCents)} />
                <Row
                  label="Vault Balance after"
                  value={formatUsd(
                    vaultBalanceCents - (lot.buy_now_cents ?? lot.price_cents ?? lot.current_price_cents),
                  )}
                  tone={
                    (lot.buy_now_cents ?? lot.price_cents ?? lot.current_price_cents) > vaultBalanceCents
                      ? 'loss'
                      : 'default'
                  }
                />
                {lot.kind !== 'bundle_buy_now' && lot.bid_count > 0 && (
                  <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
                    A standing leader exists; their escrow is refunded automatically when buy-now settles.
                  </p>
                )}
              </>
            )}
            {confirm === 'cancel' && (
              <p>
                {pluralize(lot.item_count, 'position')}, {formatQty(lot.unit_count)} units return to your inventory. Listing
                fee {formatUsd(lot.listing_fee_cents)} is kept by the house.
              </p>
            )}
            {actionError != null && <InlineError error={actionError} />}
          </div>
        )}
      </ConfirmDialog>
    </>
  )
}

function Row({ label, value, tone = 'default' }: { label: string; value: string; tone?: 'default' | 'loss' }) {
  return (
    <div className="flex justify-between gap-3">
      <span className="text-text3">{label}</span>
      <span className={cn('num text-right font-medium', tone === 'loss' ? 'text-loss' : 'text-text')}>{value}</span>
    </div>
  )
}

