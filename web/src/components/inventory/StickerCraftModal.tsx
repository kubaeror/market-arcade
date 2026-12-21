import { useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { AlertTriangle, Minus, Plus, Sparkles, Tag } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import { itemSystemsApi } from '../../api/endpoints'
import type {
  InventoryItem,
  StickerCraftPreviewResponse,
  StickerCraftResultResponse,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { invalidateItemSystems } from '../../lib/invalidation'
import { prettySkuName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { StickerSuccessView } from './StickerSuccessView'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { SearchInput } from '../ui/SearchInput'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

const TOTAL_SLOTS = 4

/**
 * Sticker craft modal: apply 1–4 stickers from owned stacks to empty slots of
 * an unlocked unique instance. Preview shows slot plan, basis change and
 * collector uplift; stickers can never be removed or scraped.
 */
export function StickerCraftModal({
  open,
  onClose,
  instance,
}: {
  open: boolean
  onClose: () => void
  instance: InventoryItem | null
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const instanceId = instance?.instance_id ?? instance?.id ?? ''
  const existingStickers = instance?.stickers ?? []
  const [slotsTotal, setSlotsTotal] = useState(TOTAL_SLOTS)
  const freeSlots = Math.max(0, slotsTotal - existingStickers.length)
  const [search, setSearch] = useState('')
  const [selection, setSelection] = useState<Record<string, number>>({})
  const [preview, setPreview] = useState<StickerCraftPreviewResponse | null>(null)
  const [previewFor, setPreviewFor] = useState<string | null>(null)
  const [previewError, setPreviewError] = useState<unknown>(null)
  const [previewLoading, setPreviewLoading] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [applyError, setApplyError] = useState<unknown>(null)
  const [success, setSuccess] = useState<StickerCraftResultResponse | null>(null)
  const seqRef = useRef(0)

  const stacksQuery = useInventoryList(
    { group_by: 'none', kind: 'stack', category: 'stickers' },
    open && Boolean(instance),
  )
  const stickerStacks = useMemo(
    () =>
      (stacksQuery.data?.items ?? [])
        .filter(
          (item) =>
            item.kind === 'stack' &&
            item.category === 'stickers' &&
            !item.locked &&
            item.status === 'available' &&
            item.qty > 0,
        )
        .sort((a, b) => a.name.localeCompare(b.name)),
    [stacksQuery.data?.items],
  )

  useEffect(() => {
    if (!open) {
      seqRef.current += 1
      setSelection({})
      setSearch('')
      setPreview(null)
      setPreviewFor(null)
      setPreviewError(null)
      setPreviewLoading(false)
      setApplyError(null)
      setSuccess(null)
      setSlotsTotal(TOTAL_SLOTS)
      return
    }
    setSelection({})
    setSearch('')
    setPreview(null)
    setPreviewFor(null)
    setPreviewError(null)
    setApplyError(null)
    setSuccess(null)
  }, [open, instanceId])

  const requestLines = useMemo(
    () =>
      Object.entries(selection)
        .filter(([, qty]) => qty > 0)
        .map(([sku, qty]) => ({ sku, qty })),
    [selection],
  )
  const requestSignature = useMemo(() => JSON.stringify(requestLines), [requestLines])
  const totalSelected = requestLines.reduce((sum, line) => sum + line.qty, 0)
  const previewFresh = preview != null && previewFor === requestSignature && !previewLoading
  const activePreview = previewFresh ? preview : null

  useEffect(() => {
    if (!open || !instanceId || success || requestLines.length === 0 || freeSlots <= 0) {
      setPreview(null)
      setPreviewFor(null)
      setPreviewError(null)
      setPreviewLoading(false)
      return
    }
    const seq = ++seqRef.current
    setPreviewLoading(true)
    setPreviewError(null)
    setPreview(null)
    setPreviewFor(null)
    itemSystemsApi
      .stickerPreview(instanceId, { stickers: requestLines })
      .then((data) => {
        if (seq === seqRef.current) {
          setPreview(data)
          setPreviewFor(requestSignature)
          setSlotsTotal(data.slots_total || TOTAL_SLOTS)
          setPreviewLoading(false)
        }
      })
      .catch((error: unknown) => {
        if (seq === seqRef.current) {
          setPreview(null)
          setPreviewFor(null)
          setPreviewError(error)
          setPreviewLoading(false)
        }
      })
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, instanceId, requestSignature, freeSlots, success])

  if (!instance) {
    return null
  }

  const addSticker = (stack: InventoryItem) => {
    if (success || totalSelected >= freeSlots) {
      return
    }
    setSelection((current) => {
      const existing = current[stack.sku] ?? 0
      if (existing >= stack.qty) {
        return current
      }
      return { ...current, [stack.sku]: existing + 1 }
    })
  }

  const removeSticker = (sku: string) => {
    if (success) {
      return
    }
    setSelection((current) => {
      const existing = current[sku] ?? 0
      if (existing <= 1) {
        const next = { ...current }
        delete next[sku]
        return next
      }
      return { ...current, [sku]: existing - 1 }
    })
  }

  const apply = async () => {
    if (submitting || !activePreview || requestLines.length === 0 || previewError) {
      return
    }
    setSubmitting(true)
    setApplyError(null)
    try {
      const result = await itemSystemsApi.stickerApply(instanceId, { stickers: requestLines })
      setSuccess(result)
      toast.success(
        result.message || `Applied ${result.applied_qty} sticker(s) to ${instance.name}.`,
        'Sticker craft complete',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      setApplyError(error)
      toast.error(
        isApiError(error) ? `${error.code}: ${error.message}` : errorMessage(error),
        'Sticker craft failed',
      )
    } finally {
      setSubmitting(false)
    }
  }

  const filteredStacks = stickerStacks.filter((stack) => {
    const term = search.trim().toLowerCase()
    if (!term) {
      return true
    }
    return (
      stack.name.toLowerCase().includes(term) ||
      stack.sku.toLowerCase().includes(term) ||
      stack.base_name.toLowerCase().includes(term)
    )
  })

  const slotIndexes = Array.from({ length: TOTAL_SLOTS }, (_, index) => index)

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Stickers applied'
        ) : (
          <span className="flex items-center gap-2">
            <Tag className="size-4 text-gold" aria-hidden /> Sticker craft
          </span>
        )
      }
      description={
        success
          ? undefined
          : `${instance.name} · ${existingStickers.length}/${slotsTotal} slots used · ${freeSlots} free slot${freeSlots === 1 ? '' : 's'}`
      }
      size="lg"
      footer={
        success ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => void apply()}
              loading={submitting || (previewLoading && totalSelected > 0)}
              disabled={
                totalSelected === 0 ||
                totalSelected > freeSlots ||
                !activePreview ||
                previewLoading ||
                previewError != null
              }
            >
              {totalSelected === 0
                ? 'Pick stickers to apply'
                : `Apply ${totalSelected} sticker${totalSelected === 1 ? '' : 's'}`}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <StickerSuccessView result={success} existingStickers={existingStickers} slotsTotal={slotsTotal} />
      ) : (
        <div className="space-y-4">
          <div className="flex items-center gap-3 rounded-card border border-line bg-bg/45 p-3">
            <span
              className="flex size-14 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
              style={{
                background: `radial-gradient(100% 100% at 50% 0%, ${instance.rarity_color}30, #0d1117 72%)`,
              }}
            >
              <ItemImage
                image={instance.image}
                alt={instance.name}
                className="size-full p-1"
                glowColor={instance.rarity_color}
              />
            </span>
            <div className="min-w-0 flex-1">
              <p className="truncate font-display text-sm font-semibold text-text">
                {instance.name}
              </p>
              <p className="mt-0.5 text-[11px] text-text3">
                {existingStickers.length}/{slotsTotal} slots used · {freeSlots} free
              </p>
              <div className="mt-1.5">
                <Badge tone="gold" className="px-1.5 py-0 text-[9px]">
                  <Sparkles className="size-2.5" aria-hidden /> {totalSelected} / {freeSlots} picked
                </Badge>
              </div>
            </div>
          </div>

          <div className="grid grid-cols-4 gap-2" aria-label="Sticker slot preview">
            {slotIndexes.map((slot) => {
              const existing = existingStickers.find((sticker) => sticker.slot === slot)
              const planned = activePreview?.planned.find((plan) => plan.slot === slot)
              return (
                <div
                  key={slot}
                  className={cn(
                    'flex min-h-[72px] flex-col items-center justify-center rounded-lg border px-1.5 py-2 text-center text-[10px]',
                    existing
                      ? 'border-line bg-bg/45 text-text2'
                      : planned
                        ? 'border-gold/45 bg-gold/10 text-gold'
                        : 'border-dashed border-line text-text3',
                  )}
                >
                  <span className="micro-label text-[9px] text-text3">Slot {slot + 1}</span>
                  <span className="mt-1 line-clamp-2 break-all">
                    {existing
                      ? prettySkuName(existing.sticker_sku)
                      : planned
                        ? prettySkuName(planned.sticker_sku)
                        : 'Open slot'}
                  </span>
                  {planned && (
                    <span className="num mt-0.5 text-[9px] text-text3">
                      basis {formatUsd(planned.cost_basis_cents)}
                    </span>
                  )}
                </div>
              )
            })}
          </div>

          {freeSlots <= 0 ? (
            <p className="rounded-card border border-warn/25 bg-warn/8 p-3 text-xs text-warn">
              All {slotsTotal} sticker slots on this instance are already filled. Stickers cannot be
              removed or scraped.
            </p>
          ) : (
            <div className="grid gap-3 md:grid-cols-[minmax(0,1fr)_minmax(0,340px)]">
              <div className="space-y-2">
                <SearchInput
                  value={search}
                  onChange={setSearch}
                  placeholder="Search sticker stacks…"
                  inputSize="sm"
                />
                {stacksQuery.isLoading ? (
                  <SkeletonRows rows={3} />
                ) : stacksQuery.isError ? (
                  <InlineError
                    error={stacksQuery.error}
                    onRetry={() => void stacksQuery.refetch()}
                  />
                ) : stickerStacks.length === 0 ? (
                  <EmptyState
                    title="No unlocked sticker stacks"
                    description="Open sticker capsules or buy stickers on VAULT730 to use as craft inputs."
                    action={
                      <Link
                        to="/vault?category=stickers"
                        onClick={onClose}
                        className="text-xs font-semibold text-gold hover:underline"
                      >
                        Browse stickers
                      </Link>
                    }
                    className="py-6"
                  />
                ) : filteredStacks.length === 0 ? (
                  <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                    No sticker stacks match “{search}”.
                  </p>
                ) : (
                  <div className="max-h-[min(38vh,300px)] space-y-1.5 overflow-y-auto pr-0.5">
                    {filteredStacks.map((stack) => {
                      const picked = selection[stack.sku] ?? 0
                      const atLimit = totalSelected >= freeSlots || picked >= stack.qty
                      return (
                        <div
                          key={stack.id}
                          className={cn(
                            'flex items-center gap-2 rounded-card border p-2 transition-colors',
                            picked > 0 ? 'border-gold/35 bg-gold/[0.04]' : 'border-line bg-bg/40',
                          )}
                        >
                          <span
                            className="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                            style={{
                              background: `radial-gradient(100% 100% at 50% 0%, ${stack.rarity_color}28, #0d1117 72%)`,
                            }}
                          >
                            <ItemImage
                              image={stack.image}
                              alt={stack.name}
                              className="size-full p-1"
                            />
                          </span>
                          <div className="min-w-0 flex-1">
                            <p className="truncate text-xs font-semibold text-text" title={stack.name}>
                              {stack.name}
                            </p>
                            <p className="num mt-0.5 text-[10px] text-text3">
                              {formatQty(stack.qty)} in stack · {formatUsd(stack.unit_value_cents)} unit FVM
                            </p>
                          </div>
                          {picked > 0 ? (
                            <div className="flex shrink-0 items-center gap-1">
                              <button
                                type="button"
                                onClick={() => removeSticker(stack.sku)}
                                aria-label={`Remove one ${stack.name}`}
                                className="flex size-7 items-center justify-center rounded-lg border border-line bg-raised text-text2 hover:border-gold/40 hover:text-gold"
                              >
                                <Minus className="size-3.5" />
                              </button>
                              <span className="num w-6 text-center text-xs font-semibold text-gold">
                                {picked}
                              </span>
                            </div>
                          ) : null}
                          <button
                            type="button"
                            onClick={() => addSticker(stack)}
                            disabled={atLimit}
                            aria-label={`Add ${stack.name} to next slot`}
                            className="flex size-7 shrink-0 items-center justify-center rounded-lg border border-line bg-raised text-text2 transition-colors hover:border-gold/40 hover:text-gold disabled:pointer-events-none disabled:opacity-35"
                          >
                            <Plus className="size-3.5" />
                          </button>
                        </div>
                      )
                    })}
                  </div>
                )}
              </div>

              <div className="space-y-2.5">
                <div className="rounded-card border border-gold/25 bg-gold/[0.035] p-3 text-[11px]">
                  <p className="micro-label mb-2 flex items-center gap-1.5 text-gold">
                    <Sparkles className="size-3.5" aria-hidden /> Craft preview
                  </p>
                  {totalSelected === 0 ? (
                    <p className="leading-relaxed text-text3">
                      Pick up to {freeSlots} sticker{freeSlots === 1 ? '' : 's'} from your stacks to
                      preview slot placement, cost basis and collector uplift.
                    </p>
                  ) : previewLoading && !activePreview ? (
                    <SkeletonRows rows={4} />
                  ) : previewError != null ? (
                    <InlineError error={previewError} />
                  ) : activePreview ? (
                    <dl className="grid grid-cols-2 gap-x-3 gap-y-2">
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">Planned stickers</dt>
                        <dd className="num mt-0.5 text-text">
                          {activePreview.requested_qty} · slots {activePreview.slots_used} →{' '}
                          {activePreview.slots_used + activePreview.requested_qty}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">Sticker basis</dt>
                        <dd className="num mt-0.5 text-text">
                          {formatUsd(activePreview.sticker_cost_basis_cents)}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">Cost basis</dt>
                        <dd className="num mt-0.5 text-text">
                          {formatUsd(activePreview.current_basis_cents)} →{' '}
                          <span className="text-gold">{formatUsd(activePreview.new_basis_cents)}</span>
                        </dd>
                      </div>
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">Estimated value</dt>
                        <dd className="num mt-0.5 text-text">
                          {formatUsd(activePreview.current_value_cents)} →{' '}
                          <span className="text-profit">{formatUsd(activePreview.new_value_cents)}</span>
                        </dd>
                      </div>
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">
                          Collector uplift
                        </dt>
                        <dd className="num mt-0.5 font-semibold text-gold">
                          {formatUsd(activePreview.sticker_uplift_cents)}
                        </dd>
                      </div>
                      <div>
                        <dt className="text-[10px] tracking-wide text-text3 uppercase">
                          Sticker premium
                        </dt>
                        <dd className="num mt-0.5 text-text">
                          {formatPercentBps(activePreview.sticker_premium_bps, { signed: false, decimals: 2 })}
                        </dd>
                      </div>
                      {activePreview.planned.length > 0 && (
                        <div className="col-span-2 border-t border-line pt-2">
                          <dt className="text-[10px] tracking-wide text-text3 uppercase">
                            Slot plan
                          </dt>
                          <dd className="mt-1 space-y-0.5">
                            {activePreview.planned.map((plan) => (
                              <p key={`${plan.slot}-${plan.sticker_sku}`} className="text-[11px] text-text2">
                                Slot {plan.slot + 1}: {humanizeKey(plan.sticker_sku.replace(/[-_]/g, ' '))}
                              </p>
                            ))}
                          </dd>
                        </div>
                      )}
                    </dl>
                  ) : null}
                </div>

                <p className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.04] p-2.5 text-[11px] text-warn">
                  <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                  Irreversible: stickers are consumed from stacks and cannot be removed or scraped.
                  Cost basis increases by the consumed sticker bases; uplift is not guaranteed at
                  resale.
                </p>
              </div>
            </div>
          )}

          {totalSelected > freeSlots && (
            <p className="text-[11px] text-loss">
              Only {freeSlots} free slot{freeSlots === 1 ? '' : 's'} remain — pick fewer stickers.
            </p>
          )}
          {applyError != null && (
            <p
              role="alert"
              className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
            >
              {isApiError(applyError)
                ? `${applyError.code}: ${applyError.message}`
                : errorMessage(applyError)}
            </p>
          )}
        </div>
      )}
    </Modal>
  )
}