import { useEffect, useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { ArrowLeft, ArrowRight, Check, Sparkles, Tag } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { lotsApi } from '../../api/endpoints'
import type { BundlePreview, InventoryItem } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, parseUsdToCents } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  normalizeSelectableInventory,
  selectionUnitCount,
  type ItemSelection,
} from '../../lib/items'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { Select } from '../ui/Select'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { ItemPicker } from '../venues/ItemPicker'

const DURATIONS = [
  { value: '1', label: '1 day' },
  { value: '3', label: '3 days' },
  { value: '7', label: '7 days' },
  { value: '14', label: '14 days' },
]

function selectionItems(selection: ItemSelection, items: InventoryItem[]): Array<{ label: string; qty: number }> {
  const byInstance = new Map(items.filter((i) => i.kind === 'instance').map((i) => [i.instance_id ?? i.id, i]))
  const byStack = new Map(items.filter((i) => i.kind === 'stack').map((i) => [i.sku, i]))
  const rows: Array<{ label: string; qty: number }> = []
  for (const id of selection.instances) {
    rows.push({ label: byInstance.get(id)?.name ?? `Instance ${id}`, qty: 1 })
  }
  for (const line of selection.stacks) {
    rows.push({ label: byStack.get(line.sku)?.name ?? line.sku, qty: line.qty })
  }
  return rows
}

export function CreateBundleLotModal({
  open,
  onClose,
  onCreated,
}: {
  open: boolean
  onClose: () => void
  onCreated?: () => void
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const inventoryQuery = useInventoryList({ group_by: 'none' }, open)
  const inventory = useMemo(
    () => normalizeSelectableInventory(inventoryQuery.data?.items ?? []),
    [inventoryQuery.data?.items],
  )
  const [step, setStep] = useState(1)
  const [selection, setSelection] = useState<ItemSelection>(clearSelection())
  const [priceInput, setPriceInput] = useState('')
  const [durationDays, setDurationDays] = useState('3')
  const [title, setTitle] = useState('')
  const [description, setDescription] = useState('')
  const [preview, setPreview] = useState<BundlePreview | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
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
    setPreview(null)
    setPreviewError(null)
    setPreviewLoading(false)
    setConfirmOpen(false)
    setSubmitError(null)
  }

  // Quote the bundle preview from the server whenever items/duration change.
  useEffect(() => {
    if (!open || step !== 2 || units === 0) {
      return
    }
    let cancelled = false
    setPreviewLoading(true)
    setPreviewError(null)
    const timer = window.setTimeout(() => {
      lotsApi
        .previewBundle({
          instances: selection.instances,
          stacks: selection.stacks,
          price_cents: priceCents ?? 0,
          duration_days: Number(durationDays),
          title: title.trim(),
          description: description.trim(),
        })
        .then((response) => {
          if (!cancelled) {
            setPreview(response)
            setPreviewLoading(false)
            setPriceInput((current) => {
              if (current.trim()) {
                return current
              }
              return response.suggested_price_cents > 0
                ? (response.suggested_price_cents / 100).toFixed(2)
                : current
            })
          }
        })
        .catch((error: unknown) => {
          if (!cancelled) {
            setPreview(null)
            setPreviewError(error)
            setPreviewLoading(false)
          }
        })
    }, 250)
    return () => {
      cancelled = true
      window.clearTimeout(timer)
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, step, selectionSig])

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
      toast.success(`Bundle lot ${lot.id} is live with ${lot.item_count} position(s).`, 'Bundle lot listed')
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
        description="Escrow any mix of unlocked items into a whole-lot buy-now listing. Buyers pay in Vault Balance; seller commission is 3% on sale."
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
          <ol className="flex items-center gap-2 text-[11px]">
            {['Select items', 'Price & duration', 'Review'].map((label, index) => {
              const number = index + 1
              const active = step === number
              const done = step > number
              return (
                <li key={label} className="flex flex-1 items-center gap-2">
                  <span
                    className={cn(
                      'flex size-5 items-center justify-center rounded-full border text-[10px] font-bold',
                      active
                        ? 'border-gold bg-gold/15 text-gold'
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
              <div className="flex items-center justify-between text-[11px] text-text3">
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
                emptyDescription="Locked, listed or escrowed items cannot enter a bundle lot."
                heightClass="max-h-[400px]"
                disabledReason="Unlock or acquire items first."
              />
            </div>
          )}

          {step === 2 && (
            <div className="grid gap-4 md:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
              <div className="space-y-3">
                <label className="block space-y-1">
                  <span className="micro-label text-text3">Whole-lot price (USD)</span>
                  <div className="relative">
                    <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">
                      $
                    </span>
                    <input
                      value={priceInput}
                      onChange={(event) => setPriceInput(event.target.value)}
                      inputMode="decimal"
                      placeholder="0.00"
                      className={cn(
                        'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                        priceError ? 'border-loss/60' : 'border-line focus:border-gold/50',
                      )}
                    />
                  </div>
                  {priceError && <span className="text-[11px] text-loss">{priceError}</span>}
                </label>
                {preview && (
                  <button
                    type="button"
                    onClick={() => setPriceInput((preview.suggested_price_cents / 100).toFixed(2))}
                    className="flex w-full items-center justify-between gap-2 rounded-control border border-gold/30 bg-gold/6 px-3 py-2 text-left text-xs transition-colors hover:bg-gold/10"
                  >
                    <span>
                      <span className="block font-display font-semibold text-gold">Suggested price</span>
                      <span className="text-[10px] text-text3">
                        FVM {formatUsd(preview.fvm_total_cents)} × suggested discount{' '}
                        {(preview.suggested_discount_bps / 100).toFixed(0)}%
                      </span>
                    </span>
                    <span className="num shrink-0 font-semibold text-text">
                      {formatUsd(preview.suggested_price_cents)}
                    </span>
                  </button>
                )}
                <label className="block space-y-1">
                  <span className="micro-label text-text3">Duration</span>
                  <Select value={durationDays} onChange={setDurationDays} options={DURATIONS} />
                </label>
                <label className="block space-y-1">
                  <span className="micro-label text-text3">Title (optional)</span>
                  <input
                    value={title}
                    onChange={(event) => setTitle(event.target.value.slice(0, 80))}
                    placeholder="e.g. Sticker capsule bundle"
                    className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none focus:border-gold/50"
                  />
                </label>
                <label className="block space-y-1">
                  <span className="micro-label text-text3">Description (optional)</span>
                  <textarea
                    value={description}
                    onChange={(event) => setDescription(event.target.value.slice(0, 400))}
                    rows={2}
                    placeholder="Short plain-text description for buyers…"
                    className="w-full resize-none rounded-control border border-line bg-bg/70 px-3 py-2 text-xs text-text outline-none focus:border-gold/50"
                  />
                </label>
              </div>
              <div className="space-y-3">
                <div className="rounded-xl border border-line bg-bg/50 p-3">
                  <p className="micro-label text-text3">Server bundle preview</p>
                  {previewLoading && !preview ? (
                    <p className="mt-2 text-xs text-text3">Calculating FVM and suggested price…</p>
                  ) : previewError ? (
                    <div className="mt-2">
                      <InlineError error={previewError} />
                    </div>
                  ) : preview ? (
                    <dl className="mt-2 space-y-1.5 text-xs">
                      <div className="flex justify-between">
                        <dt className="text-text3">Positions / units</dt>
                        <dd className="num text-text2">
                          {preview.item_count} / {preview.unit_count}
                        </dd>
                      </div>
                      <div className="flex justify-between">
                        <dt className="text-text3">FVM total</dt>
                        <dd className="num text-text">{formatUsd(preview.fvm_total_cents)}</dd>
                      </div>
                      <div className="flex justify-between">
                        <dt className="text-text3">Suggested price</dt>
                        <dd className="num text-gold">{formatUsd(preview.suggested_price_cents)}</dd>
                      </div>
                      <div className="flex justify-between">
                        <dt className="text-text3">Duration</dt>
                        <dd className="num text-text2">{Math.round(preview.duration_ms / 86_400_000)} days</dd>
                      </div>
                      {priceCents != null && (
                        <div className="flex justify-between border-t border-line pt-1.5">
                          <dt className="text-text3">Discount vs FVM</dt>
                          <dd className="num text-profit">
                            {preview.fvm_total_cents > 0
                              ? `${Math.round((1 - priceCents / preview.fvm_total_cents) * 100)}%`
                              : '—'}
                          </dd>
                        </div>
                      )}
                    </dl>
                  ) : (
                    <p className="mt-2 text-xs text-text3">Price and duration will be quoted here.</p>
                  )}
                </div>
                {preview?.price_warning && (
                  <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn">
                    {preview.price_warning}
                  </p>
                )}
                <div className="rounded-xl border border-line bg-bg/50 p-3 text-[11px] leading-relaxed text-text3">
                  <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
                    <Sparkles className="size-3.5 text-gold" aria-hidden /> Fee note
                  </p>
                  <p className="mt-1">
                    No listing fee. A 3% seller commission is deducted from the sale proceeds when a buyer purchases
                    the whole lot. Cancelling before sale returns all escrowed items.
                  </p>
                </div>
              </div>
            </div>
          )}

          {step === 3 && (
            <div className="space-y-3">
              <div className="rounded-xl border border-gold/25 bg-gold/5 p-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div>
                    <p className="font-display text-sm font-semibold text-text">
                      {title.trim() || 'Untitled bundle lot'}
                    </p>
                    <p className="mt-0.5 text-[11px] text-text3">
                      {positions} position{positions === 1 ? '' : 's'} · {formatQty(units)} units ·{' '}
                      {durationDays} day{durationDays === '1' ? '' : 's'}
                    </p>
                    {description.trim() && (
                      <p className="mt-1 max-w-lg text-[11px] text-text2">{description.trim()}</p>
                    )}
                  </div>
                  <Badge tone="gold" className="num">
                    {formatUsd(priceCents ?? 0)}
                  </Badge>
                </div>
              </div>
              <ul className="max-h-[220px] divide-y divide-line/60 overflow-y-auto rounded-xl border border-line bg-bg/40">
                {rows.map((row, index) => (
                  <li key={`${row.label}:${index}`} className="flex items-center justify-between gap-2 px-3 py-2 text-[11px]">
                    <span className="truncate text-text2">{row.label}</span>
                    <span className="num shrink-0 text-text3">×{row.qty}</span>
                  </li>
                ))}
              </ul>
              <div className="grid gap-2 text-xs sm:grid-cols-2">
                <div className="rounded-lg border border-line bg-bg/50 px-3 py-2">
                  <p className="text-[10px] text-text3">Listing fee</p>
                  <p className="num mt-0.5 font-semibold text-profit">$0.00</p>
                </div>
                <div className="rounded-lg border border-line bg-bg/50 px-3 py-2">
                  <p className="text-[10px] text-text3">Estimated 3% commission on sale</p>
                  <p className="num mt-0.5 font-semibold text-text">
                    {estimatedCommission != null ? formatUsd(estimatedCommission) : '—'}
                  </p>
                </div>
              </div>
              <p className="text-[11px] leading-relaxed text-text3">
                Listing escrows these items immediately. Buyers pay the whole lot price in Vault Balance; you receive
                the price minus the 3% commission. You can cancel anytime before a sale.
              </p>
              {submitError != null && <InlineError error={submitError} />}
            </div>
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
            <span className="num font-semibold text-gold">{formatUsd(priceCents ?? 0)}</span>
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
