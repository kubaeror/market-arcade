import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { Gavel, Lock } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import { clearSelection, normalizeSelectableInventory, selectionUnitCount, type ItemSelection } from '../../lib/items'
import { countNonTradableItems } from '../../lib/tradability'
import { AUCTION_DURATIONS_MS, auctionDurationLabel } from '../../lib/lots'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { Select } from '../ui/Select'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ItemPicker } from '../venues/ItemPicker'

const MAX_POSITIONS = 10
const LISTING_FEE_CENTS = 200
const COMMISSION_BPS = 500

function optionalPrice(raw: string): { cents: number | null; invalid: boolean } {
  const trimmed = raw.trim()
  if (!trimmed) {
    return { cents: null, invalid: false }
  }
  const cents = parseUsdToCents(trimmed)
  return { cents, invalid: cents == null }
}

export function ConsignAuctionModal({
  open,
  onClose,
  onCreated,
  vaultBalanceCents,
  worldTimeMs = 0,
}: {
  open: boolean
  onClose: () => void
  onCreated?: () => void
  vaultBalanceCents: number
  worldTimeMs?: number
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const inventoryQuery = useInventoryList({ group_by: 'none' }, open)
  const inventory = useMemo(
    () => normalizeSelectableInventory(inventoryQuery.data?.items ?? [], worldTimeMs),
    [inventoryQuery.data?.items, worldTimeMs],
  )
  const hiddenNonTradableCount = useMemo(
    () => countNonTradableItems(inventoryQuery.data?.items ?? []),
    [inventoryQuery.data?.items],
  )
  const [selection, setSelection] = useState<ItemSelection>(clearSelection())
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [startInput, setStartInput] = useState('')
  const [reserveInput, setReserveInput] = useState('')
  const [buyNowInput, setBuyNowInput] = useState('')
  const [durationMs, setDurationMs] = useState(String(AUCTION_DURATIONS_MS[1]))
  const [selectionWarning, setSelectionWarning] = useState<string | null>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [touched, setTouched] = useState(false)

  const positions = selection.instances.length + selection.stacks.length
  const units = selectionUnitCount(selection)
  const startCents = parseUsdToCents(startInput)
  const reserve = optionalPrice(reserveInput)
  const buyNow = optionalPrice(buyNowInput)

  const titleError = !title.trim() ? 'Title is required.' : title.trim().length > 80 ? 'Title is too long.' : null
  const descriptionError = description.length > 400 ? 'Description must be 400 characters or fewer.' : null
  const startError = !startInput.trim() ? 'Enter a starting price.' : startCents == null ? 'Enter a price like 50.00.' : null
  const reserveError = reserve.invalid
    ? 'Enter a valid reserve price.'
    : reserve.cents != null && startCents != null && reserve.cents < startCents
      ? 'Reserve must be at least the start price.'
      : null
  const buyNowError = buyNow.invalid
    ? 'Enter a valid buy-now price.'
    : buyNow.cents != null && startCents != null && buyNow.cents <= startCents
      ? 'Buy now must exceed the start price.'
      : buyNow.cents != null && reserve.cents != null && buyNow.cents < reserve.cents
        ? 'Buy now must be at least the reserve price.'
        : null
  const feeShortfall = vaultBalanceCents < LISTING_FEE_CENTS
  const itemsError = positions === 0 ? 'Select at least one item.' : positions > MAX_POSITIONS ? `Maximum ${MAX_POSITIONS} positions.` : null
  const canSubmit =
    !titleError &&
    !descriptionError &&
    !startError &&
    !reserveError &&
    !buyNowError &&
    !itemsError &&
    !feeShortfall

  const reset = () => {
    setSelection(clearSelection())
    setTitle('')
    setDescription('')
    setStartInput('')
    setReserveInput('')
    setBuyNowInput('')
    setDurationMs(String(AUCTION_DURATIONS_MS[1]))
    setSelectionWarning(null)
    setConfirmOpen(false)
    setSubmitError(null)
    setTouched(false)
  }

  const mutation = useMutation({
    mutationFn: async () => {
      return lotsApi.createAuction({
        title: title.trim(),
        description: description.trim(),
        instances: selection.instances,
        stacks: selection.stacks,
        start_price_cents: startCents ?? 0,
        reserve_price_cents: reserve.cents,
        buy_now_cents: buyNow.cents,
        duration_ms: Number(durationMs),
      })
    },
    onSuccess: (lot) => {
      invalidateVenues(queryClient)
      setConfirmOpen(false)
      toast.success(
        `${lot.title} listed with ${pluralize(lot.item_count, 'position')}. $2.00 listing fee charged; 5% commission applies on sale.`,
        'Collector auction consigned',
      )
      reset()
      onCreated?.()
      onClose()
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Could not consign auction')
    },
  })

  const handleSelection = (next: ItemSelection) => {
    const nextPositions = next.instances.length + next.stacks.length
    if (nextPositions > MAX_POSITIONS) {
      setSelectionWarning(`Auctions support up to ${MAX_POSITIONS} positions. Remove an item or lower a stack quantity first.`)
      return
    }
    setSelectionWarning(null)
    setSelection(next)
  }

  const estimatedCommission = startCents != null ? Math.round((startCents * COMMISSION_BPS) / 10_000) : null
  const durationLabel = auctionDurationLabel(Number(durationMs))

  return (
    <>
      <Modal
        open={open}
        onClose={() => {
          if (!mutation.isPending) {
            onClose()
          }
        }}
        title="Consign a Collector Auction"
        description="List up to 10 positions with a starting price, optional reserve and optional Buy now. Consignment requires Iris Chen Trust L3 or Mira Okafor Trust L4."
        size="xl"
        footer={
          <>
            <Button
              variant="ghost"
              disabled={mutation.isPending}
              onClick={() => {
                reset()
                onClose()
              }}
            >
              Cancel
            </Button>
            <Button
              variant="primary"
              leftIcon={<Gavel className="size-4" />}
              disabled={mutation.isPending}
              onClick={() => {
                setTouched(true)
                if (!canSubmit) {
                  return
                }
                setSubmitError(null)
                setConfirmOpen(true)
              }}
            >
              Review & consign
            </Button>
          </>
        }
      >
        <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
          <div className="space-y-3">
            <div className="flex items-center justify-between text-body-lg text-text3">
              <span className="micro-label text-text3">1 · Select items</span>
              <span className="num text-text2">
                {positions} / {MAX_POSITIONS} positions · {formatQty(units)} units
              </span>
            </div>
            {selectionWarning != null && (
              <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
                {selectionWarning}
              </p>
            )}
            <ItemPicker
              items={inventory}
              selection={selection}
              onChange={handleSelection}
              emptyTitle="No available items"
              emptyDescription="Items locked on Vault/Trade, listed or escrowed cannot be consigned."
              heightClass="max-h-[320px]"
              excludedNonTradableCount={hiddenNonTradableCount}
              worldTimeMs={worldTimeMs}
              maxPositions={MAX_POSITIONS}
            />
            {touched && itemsError && <p className="text-body-lg text-loss">{itemsError}</p>}
          </div>

          <div className="space-y-3">
            <h3 className="micro-label text-text3">2 · Auction terms</h3>
            <label className="block space-y-1">
              <span className="micro-label text-text3">Title</span>
              <input
                value={title}
                onChange={(event) => setTitle(event.target.value.slice(0, 80))}
                placeholder="e.g. Ruby Doppler Karambit — low float"
                className={cn(
                  'h-9 w-full rounded-control border bg-bg/70 px-3 text-xs text-text outline-none',
                  touched && titleError ? 'border-loss/60' : 'border-line focus:border-lavender/50',
                )}
              />
              <span className="flex justify-between text-micro text-text3">
                <span>{touched && titleError ? <span className="text-loss">{titleError}</span> : 'Plain text, max 80 chars'}</span>
                <span className="num">{title.trim().length}/80</span>
              </span>
            </label>
            <label className="block space-y-1">
              <span className="micro-label text-text3">Description</span>
              <textarea
                value={description}
                onChange={(event) => setDescription(event.target.value.slice(0, 400))}
                rows={3}
                placeholder="Highlight the items, float, stickers or pedigree buyers should know."
                className="w-full resize-none rounded-control border border-line bg-bg/70 px-3 py-2 text-xs text-text outline-none focus:border-lavender/50"
              />
              <span className="flex justify-between text-micro text-text3">
                <span>{descriptionError ?? 'Plain text, max 400 chars'}</span>
                <span className="num">{description.length}/400</span>
              </span>
            </label>
            <div className="grid grid-cols-2 gap-2">
              <label className="space-y-1">
                <span className="micro-label text-text3">Start price</span>
                <PriceInput
                  value={startInput}
                  onChange={setStartInput}
                  placeholder="50.00"
                  invalid={touched && Boolean(startError)}
                />
                {touched && startError && <span className="text-micro text-loss">{startError}</span>}
              </label>
              <label className="space-y-1">
                <span className="micro-label text-text3">Duration</span>
                <Select
                  value={durationMs}
                  onChange={setDurationMs}
                  size="sm"
                  options={AUCTION_DURATIONS_MS.map((ms) => ({
                    value: String(ms),
                    label: auctionDurationLabel(ms),
                  }))}
                />
              </label>
              <label className="space-y-1">
                <span className="micro-label text-text3">Reserve (optional)</span>
                <PriceInput
                  value={reserveInput}
                  onChange={setReserveInput}
                  placeholder="No reserve"
                  invalid={touched && Boolean(reserveError)}
                />
                {touched && reserveError && <span className="text-micro text-loss">{reserveError}</span>}
              </label>
              <label className="space-y-1">
                <span className="micro-label text-text3">Buy now (optional)</span>
                <PriceInput
                  value={buyNowInput}
                  onChange={setBuyNowInput}
                  placeholder="Optional"
                  invalid={touched && Boolean(buyNowError)}
                />
                {touched && buyNowError && <span className="text-micro text-loss">{buyNowError}</span>}
              </label>
            </div>
            <div className="rounded-card border border-line bg-bg/50 p-3 text-body-lg leading-relaxed text-text3">
              <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                <Lock className="size-3.5 text-lavender" aria-hidden /> Fees &amp; rules
              </p>
              <div className="mt-1.5 space-y-1">
                <div className="flex justify-between">
                  <span>Listing fee (non-refundable, charged now)</span>
                  <span className="num text-text">{formatUsd(LISTING_FEE_CENTS)}</span>
                </div>
                <div className="flex justify-between">
                  <span>Seller commission on final sale (5%)</span>
                  <span className="num text-text2">
                    {estimatedCommission != null ? `≈ ${formatUsd(estimatedCommission)} at start` : '5% of hammer'}
                  </span>
                </div>
                <div className="flex justify-between">
                  <span>Vault Balance after listing fee</span>
                  <span className={feeShortfall ? 'num text-loss' : 'num text-text'}>
                    {formatUsd(vaultBalanceCents - LISTING_FEE_CENTS)}
                  </span>
                </div>
              </div>
              {feeShortfall && (
                <p className="mt-1.5 text-loss">
                  Insufficient Vault Balance for the {formatUsd(LISTING_FEE_CENTS)} listing fee.
                </p>
              )}
            </div>
            <div className="rounded-card border border-lavender-dim/20 bg-lavender-dim/4 p-3 text-body-lg leading-relaxed text-text3">
              <p className="font-semibold text-text2">{durationLabel} live auction</p>
              <p className="mt-1">
                Minimum increment is max($0.50, 2% of current price). Bids in the final 5 game minutes extend the
                auction by 5 minutes (max 6 extensions). Unsold lots return items; the listing fee is kept.
              </p>
            </div>
            {submitError != null && <InlineError error={submitError} />}
          </div>
        </div>
      </Modal>

      <ConfirmDialog
        open={confirmOpen}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title="Consign this Collector Auction?"
        description="The non-refundable $2.00 listing fee is charged from Vault Balance and all selected items are escrowed together."
        confirmLabel={`Pay ${formatUsd(LISTING_FEE_CENTS)} & list auction`}
        variant="primary"
        loading={mutation.isPending}
        onConfirm={() => mutation.mutate()}
      >
        <div className="space-y-1.5 text-xs text-text2">
          <div className="flex justify-between gap-3">
            <span className="text-text3">Title</span>
            <span className="truncate font-semibold text-text">{title.trim()}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-text3">Positions / units</span>
            <span className="num text-text">
              {positions} / {formatQty(units)}
            </span>
          </div>
          <div className="flex justify-between">
            <span className="text-text3">Start price</span>
            <span className="num font-semibold text-lavender">{formatUsd(startCents ?? 0)}</span>
          </div>
          <div className="flex justify-between">
            <span className="text-text3">Reserve / Buy now</span>
            <span className="num text-text">
              {reserve.cents != null ? formatUsd(reserve.cents) : 'No reserve'} /{' '}
              {buyNow.cents != null ? formatUsd(buyNow.cents) : 'None'}
            </span>
          </div>
          <div className="flex justify-between">
            <span className="text-text3">Duration</span>
            <span className="text-text">{durationLabel}</span>
          </div>
          <div className="flex items-center justify-between border-t border-line pt-1.5">
            <span className="text-text3">Listing fee (now)</span>
            <Badge tone="lavender" className="num">
              {formatUsd(LISTING_FEE_CENTS)}
            </Badge>
          </div>
          <p className="text-body-lg text-text3">
            5% seller commission is deducted from the final hammer price when the auction settles.
          </p>
          {submitError != null && <InlineError error={submitError} />}
        </div>
      </ConfirmDialog>
    </>
  )
}

function PriceInput({
  value,
  onChange,
  placeholder,
  invalid,
}: {
  value: string
  onChange: (value: string) => void
  placeholder: string
  invalid?: boolean
}) {
  return (
    <div className="relative">
      <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">$</span>
      <input
        value={value}
        onChange={(event) => onChange(event.target.value)}
        inputMode="decimal"
        placeholder={placeholder}
        className={cn(
          'num h-8 w-full rounded-control border bg-bg/70 pr-2 pl-6 text-xs text-text outline-none',
          invalid ? 'border-loss/60' : 'border-line focus:border-lavender/50',
        )}
      />
    </div>
  )
}
