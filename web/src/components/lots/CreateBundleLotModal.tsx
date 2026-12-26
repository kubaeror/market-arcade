import { lotTitle, shortRef } from '../../lib/actorLabels'
import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { ArrowLeft, ArrowRight, Check, Tag } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { BundlePreview, InventoryItem } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { cn } from '../../lib/cn'
import { centsToInput, formatQty, formatUsd, parseUsdToCents, pluralize } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  normalizeSelectableInventory,
  selectionUnitCount,
  type ItemSelection,
} from '../../lib/items'
import { countNonTradableItems } from '../../lib/tradability'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ItemPicker } from '../venues/ItemPicker'
import { BundleLotPriceStep } from './BundleLotPriceStep'
import { BundleLotReviewStep } from './BundleLotReviewStep'

function selectionItems(selection: ItemSelection, items: InventoryItem[]): Array<{ label: string; qty: number }> {
  const byInstance = new Map(items.filter((i) => i.kind === 'instance').map((i) => [i.instance_id ?? i.id, i]))
  const byStack = new Map(items.filter((i) => i.kind === 'stack').map((i) => [i.sku, i]))
  const rows: Array<{ label: string; qty: number }> = []
  for (const id of selection.instances) {
    const instance = byInstance.get(id)
    rows.push({
      label: instance
        ? itemDisplayName({ name: instance.name, base_name: instance.base_name, sku: instance.sku, base_id: instance.base_id })
        : `Unavailable item (instance ${shortRef(id)})`,
      qty: 1,
    })
  }
  for (const line of selection.stacks) {
    rows.push({ label: itemDisplayName({ name: byStack.get(line.sku)?.name, sku: line.sku }), qty: line.qty })
  }
  return rows
}

export function CreateBundleLotModal({
  open,
  onClose,
  onCreated,
  worldTimeMs = 0,
}: {
  open: boolean
  onClose: () => void
  onCreated?: () => void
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
  const [step, setStep] = useState(1)
  const [selection, setSelection] = useState<ItemSelection>(clearSelection())
  const [priceInput, setPriceInput] = useState('')
  const [durationDays, setDurationDays] = useState('3')
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)

  const units = selectionUnitCount(selection)
  const positions = selection.instances.length + selection.stacks.length
  const priceCents = parseUsdToCents(priceInput)
  const selectionSig = useMemo(() => JSON.stringify({ selection, durationDays }), [selection, durationDays])

  const reset = () => {
    setStep(1)
    setSelection(clearSelection())
    setPriceInput('')
    setDurationDays('3')
    setTitle('')
    setDescription('')
    setConfirmOpen(false)
    setSubmitError(null)
  }

  // Quote the bundle preview from the server whenever items/duration change.
  const previewKey = open && step === 2 && units > 0 ? selectionSig : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<BundlePreview>(
    previewKey,
    () =>
      lotsApi.previewBundle({
        instances: selection.instances,
        stacks: selection.stacks,
        price_cents: priceCents ?? 0,
        duration_days: Number(durationDays),
        title: title.trim(),
        description: description.trim(),
      }),
    250,
    (response) => {
      setPriceInput((current) => {
        if (current.trim()) {
          return current
        }
        return response.suggested_price_cents > 0
          ? centsToInput(response.suggested_price_cents)
          : current
      })
    },
  )

  const mutation = useMutation({
    mutationFn: async () =>
      lotsApi.createBundle({
        instances: selection.instances,
        stacks: selection.stacks,
        price_cents: priceCents ?? 0,
        duration_days: Number(durationDays),
        title: title.trim(),
        description: description.trim(),
      }),
    onSuccess: (lot) => {
      invalidateVenues(queryClient)
      setConfirmOpen(false)
      const names = new Map(
        inventory
          .filter((item) => item.sku && item.name)
          .map((item) => [item.sku, item.name]),
      )
      toast.success(
        `${lotTitle(lot, names)} is live with ${pluralize(lot.item_count, 'position')}.`,
        'Bundle lot listed',
      )
      reset()
      onCreated?.()
      onClose()
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Could not list bundle lot')
    },
  })

  const rows = useMemo(
    () => selectionItems(selection, inventoryQuery.data?.items ?? []),
    [selection, inventoryQuery.data?.items],
  )
  const estimatedCommission = priceCents != null ? Math.round(priceCents * 0.03) : null
  const priceError =
    step >= 2 && priceInput.trim() !== '' && priceCents == null
      ? 'Enter a positive USD price like 24.50.'
      : step >= 2 && priceInput.trim() === ''
        ? 'Enter a whole-lot price.'
        : null
  const canNext = step === 1 ? units > 0 : step === 2 ? priceCents != null : true

  return (
    <>
      <Modal
        open={open}
        onClose={() => {
          if (!mutation.isPending) {
            reset()
            onClose()
          }
        }}
        title="New bundle lot"
        description="Escrow any mix of items available on Vault/Trade into a whole-lot buy-now listing. Buyers pay in Vault Balance; seller commission is 3% on sale."
        size="lg"
        footer={
          <>
            {step > 1 && (
              <Button
                variant="ghost"
                leftIcon={<ArrowLeft className="size-4" />}
                onClick={() => setStep((value) => value - 1)}
                disabled={mutation.isPending}
              >
                Back
              </Button>
            )}
            <div className="flex-1" />
            <Button
              variant="ghost"
              onClick={() => {
                reset()
                onClose()
              }}
              disabled={mutation.isPending}
            >
              Cancel
            </Button>
            {step < 3 ? (
              <Button
                variant="primary"
                rightIcon={<ArrowRight className="size-4" />}
                disabled={!canNext || (step === 2 && Boolean(priceError))}
                onClick={() => setStep((value) => value + 1)}
              >
                {step === 1 ? `Continue with ${positions} position${positions === 1 ? '' : 's'}` : 'Review bundle'}
              </Button>
            ) : (
              <Button
                variant="primary"
                leftIcon={<Tag className="size-4" />}
                disabled={mutation.isPending || priceCents == null || units === 0}
                onClick={() => {
                  setSubmitError(null)
                  setConfirmOpen(true)
                }}
              >
                List bundle lot
              </Button>
            )}
          </>
        }
      >
        <div className="space-y-4">
          <ol className="flex items-center gap-2 text-body-lg">
            {['Select items', 'Price & duration', 'Review'].map((label, index) => {
              const number = index + 1
              const active = step === number
              const done = step > number
              return (
                <li key={label} className="flex flex-1 items-center gap-2">
                  <span
                    className={cn(
                      'flex size-5 items-center justify-center rounded-full border text-micro font-bold',
                      active
                        ? 'border-lavender bg-lavender/15 text-lavender'
                        : done
                          ? 'border-profit bg-profit/15 text-profit'
                          : 'border-line text-text3',
                    )}
                  >
                    {done ? <Check className="size-3" aria-hidden /> : number}
                  </span>
                  <span className={cn(active ? 'font-semibold text-text' : 'text-text3')}>{label}</span>
                  {index < 2 && <span className="h-px flex-1 bg-line" aria-hidden />}
                </li>
              )
            })}
          </ol>

          {step === 1 && (
            <div className="space-y-3">
              <div className="flex items-center justify-between text-body-lg text-text3">
                <span>Pick unique instances and partial stack quantities to escrow.</span>
                <span className="num text-text2">
                  {positions} positions · {units} units
                </span>
              </div>
              <ItemPicker
                items={inventory}
                selection={selection}
                onChange={setSelection}
                emptyTitle="No available items to bundle"
                emptyDescription="Items locked on Vault/Trade, listed or escrowed cannot enter a bundle lot."
                heightClass="max-h-[400px]"
                disabledReason="Wait for Vault/Trade locks to expire or acquire tradable items first."
                excludedNonTradableCount={hiddenNonTradableCount}
                worldTimeMs={worldTimeMs}
              />
            </div>
          )}

          {step === 2 && (
            <BundleLotPriceStep
              priceInput={priceInput}
              onPriceInputChange={setPriceInput}
              priceError={priceError}
              priceCents={priceCents}
              preview={preview}
              previewLoading={previewLoading}
              previewError={previewError}
              onUseSuggestedPrice={() =>
                setPriceInput((preview?.suggested_price_cents ?? 0) > 0
                  ? centsToInput(preview?.suggested_price_cents)
                  : priceInput)
              }
              durationDays={durationDays}
              onDurationDaysChange={setDurationDays}
              title={title}
              onTitleChange={setTitle}
              description={description}
              onDescriptionChange={setDescription}
            />
          )}

          {step === 3 && (
            <BundleLotReviewStep
              title={title}
              description={description}
              positions={positions}
              units={units}
              durationDays={durationDays}
              priceCents={priceCents}
              rows={rows}
              estimatedCommission={estimatedCommission}
              submitError={submitError}
            />
          )}
        </div>
      </Modal>

      <ConfirmDialog
        open={confirmOpen}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title="List this bundle lot?"
        description="All selected items move into escrow until the lot sells, expires or is cancelled."
        confirmLabel={`List for ${formatUsd(priceCents ?? 0)}`}
        variant="primary"
        loading={mutation.isPending}
        onConfirm={() => mutation.mutate()}
      >
        <div className="space-y-1 text-xs text-text2">
          <div className="flex justify-between">
            <span>Positions / units</span>
            <span className="num text-text">
              {positions} / {formatQty(units)}
            </span>
          </div>
          <div className="flex justify-between">
            <span>Price</span>
            <span className="num font-semibold text-lavender">{formatUsd(priceCents ?? 0)}</span>
          </div>
          <div className="flex justify-between">
            <span>Duration</span>
            <span className="num text-text">{durationDays} days</span>
          </div>
          <div className="flex justify-between">
            <span>Listing fee</span>
            <span className="num text-profit">$0.00</span>
          </div>
          {submitError != null && <InlineError error={submitError} />}
        </div>
      </ConfirmDialog>
    </>
  )
}
