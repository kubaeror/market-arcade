import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import { useQueryClient } from '@tanstack/react-query'
import { Minus, Plus, Tag } from 'lucide-react'

import { formatApiError } from '../../api/client'
import { itemSystemsApi } from '../../api/endpoints'
import type {
  InventoryItem,
  StickerCraftPreviewResponse,
  StickerCraftResultResponse,
} from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useKeyedAsync } from '../../hooks/useKeyedAsync'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, pluralize } from '../../lib/format'
import { invalidateItemSystems } from '../../lib/invalidation'
import { isAvailableForNonMarket } from '../../lib/locks'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  stickerIneligibleReason,
  stickerSlotsAllowed,
} from '../../lib/stickerSlots'
import { StickerCraftSummary } from './StickerCraftSummary'
import { StickerSlotPreview } from './StickerSlotPreview'
import { StickerSuccessView } from './StickerSuccessView'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { SearchInput } from '../ui/SearchInput'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'

/**
 * Sticker craft modal: apply 1–5 stickers from owned stacks to empty slots of
 * an unlocked eligible weapon skin instance. Preview shows slot plan, basis
 * change and collector uplift; applied stickers can only be removed by
 * destructive scraping from the item inspect panel (destroyed with no refund).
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
  const allowedSlots = stickerSlotsAllowed(instance ?? {})
  const ineligibleReason = instance ? stickerIneligibleReason(instance) : null
  const [slotsTotal, setSlotsTotal] = useState(allowedSlots)
  const freeSlots = slotsTotal <= 0 ? 0 : Math.max(0, slotsTotal - existingStickers.length)
  const [search, setSearch] = useState('')
  const [selection, setSelection] = useState<Record<string, number>>({})
  const [submitting, setSubmitting] = useState(false)
  const [applyError, setApplyError] = useState<unknown>(null)
  const [success, setSuccess] = useState<StickerCraftResultResponse | null>(null)

  const stacksQuery = useInventoryList(
    { group_by: 'none', kind: 'stack', category: 'stickers' },
    open && Boolean(instance),
  )
  const searchableStacks = useMemo(
    () =>
      (stacksQuery.data?.items ?? [])
        .filter(
          (item) =>
            item.kind === 'stack' &&
            item.category === 'stickers' &&
            isAvailableForNonMarket(item) &&
            item.qty > 0,
        )
        .sort((a, b) => a.name.localeCompare(b.name)),
    [stacksQuery.data?.items],
  )
  const stickerStacks = searchableStacks
  const stickerNames = useMemo(
    () =>
      Object.fromEntries(
        stickerStacks.map((stack) => [
          stack.sku,
          itemDisplayName({ name: stack.name, base_name: stack.base_name, sku: stack.sku }),
        ]),
      ),
    [stickerStacks],
  )

  useResetOnChange(`${open}:${instanceId}:${allowedSlots}`, () => {
    setSelection({})
    setSearch('')
    setApplyError(null)
    setSuccess(null)
    setSlotsTotal(allowedSlots)
  })

  const requestLines = useMemo(
    () =>
      Object.entries(selection)
        .filter(([, qty]) => qty > 0)
        .map(([sku, qty]) => ({ sku, qty })),
    [selection],
  )
  const requestSignature = useMemo(() => JSON.stringify(requestLines), [requestLines])
  const totalSelected = requestLines.reduce((sum, line) => sum + line.qty, 0)
  const previewKey =
    open && instanceId && !success && requestLines.length > 0 && freeSlots > 0
      ? `${instanceId}:${requestSignature}:${freeSlots}`
      : null
  const {
    data: preview,
    error: previewError,
    loading: previewLoading,
  } = useKeyedAsync<StickerCraftPreviewResponse>(
    previewKey,
    () => itemSystemsApi.stickerPreview(instanceId, { stickers: requestLines }),
    0,
    (data) => setSlotsTotal(data.slots_total > 0 ? data.slots_total : allowedSlots),
  )
  const previewFresh = preview != null && !previewLoading
  const activePreview = previewFresh ? preview : null

  if (!instance) {
    return null
  }
  const instanceName = itemDisplayName({ name: instance.name, base_name: instance.base_name, sku: instance.sku })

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
        result.message || `Applied ${pluralize(result.applied_qty, 'sticker')} to ${instanceName}.`,
        'Sticker craft complete',
      )
      invalidateItemSystems(queryClient)
    } catch (error) {
      setApplyError(error)
      toast.error(
        formatApiError(error),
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

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Stickers applied'
        ) : (
          <span className="flex items-center gap-2">
            <Tag className="size-4 text-lavender" aria-hidden /> Sticker craft
          </span>
        )
      }
      description={
        success
          ? undefined
          : slotsTotal <= 0
            ? `${instance.name} · ${ineligibleReason ?? 'Stickers cannot be applied to this item.'}`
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
                slotsTotal <= 0 ||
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
        <StickerSuccessView
          result={success}
          existingStickers={existingStickers}
          slotsTotal={slotsTotal}
          stickerPreviews={instance.sticker_previews}
          stickerNames={stickerNames}
        />
      ) : (
        <div className="space-y-4">
          <StickerSlotPreview
            instance={instance}
            existingStickers={existingStickers}
            planned={activePreview?.planned}
            totalSelected={totalSelected}
            freeSlots={freeSlots}
            slotsTotal={slotsTotal}
            stickerPreviews={instance.sticker_previews}
            stickerNames={stickerNames}
          />

          {slotsTotal <= 0 ? (
            <p className="rounded-card border border-warn/25 bg-warn/8 p-3 text-xs text-warn">
              {ineligibleReason ?? 'Stickers cannot be applied to this item.'}
            </p>
          ) : freeSlots <= 0 ? (
            <p className="rounded-card border border-warn/25 bg-warn/8 p-3 text-xs text-warn">
              All {slotsTotal} sticker slots on this instance are already filled. Scrape an applied
              sticker from the item inspect Overview to free a slot — scraping destroys it with no
              refund and leaves cost basis unchanged.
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
                  <SkeletonRows rows={3} label="Loading sticker slots…" />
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
                        className="text-xs font-semibold text-lavender hover:underline"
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
                      const stackName = itemDisplayName({ name: stack.name, base_name: stack.base_name, sku: stack.sku })
                      const picked = selection[stack.sku] ?? 0
                      const atLimit = totalSelected >= freeSlots || picked >= stack.qty
                      return (
                        <div
                          key={stack.id}
                          className={cn(
                            'flex items-center gap-2 rounded-card border p-2 transition-colors',
                            picked > 0 ? 'border-lavender/35 bg-lavender/[0.04]' : 'border-line bg-bg/40',
                          )}
                        >
                          <span
                            className="flex size-10 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                            style={{
                              background: `radial-gradient(100% 100% at 50% 0%, ${stack.rarity_color}28, var(--color-hero-to) 72%)`,
                            }}
                          >
                            <ItemImage
                              image={stack.image}
                              alt={stackName}
                              className="size-full p-1"
                            />
                          </span>
                          <div className="min-w-0 flex-1">
                            <p className="truncate text-xs font-semibold text-text" title={stackName}>
                              {stackName}
                            </p>
                            <p className="num mt-0.5 text-micro text-text3">
                              {formatQty(stack.qty)} in stack · {formatUsd(stack.unit_value_cents)} unit FVM
                            </p>
                          </div>
                          {picked > 0 ? (
                            <div className="flex shrink-0 items-center gap-1">
                              <button
                                type="button"
                                onClick={() => removeSticker(stack.sku)}
                                aria-label={`Remove one ${stackName}`}
                                className="flex size-7 items-center justify-center rounded-lg border border-line bg-raised text-text2 hover:border-lavender/40 hover:text-lavender"
                              >
                                <Minus className="size-3.5" />
                              </button>
                              <span className="num w-6 text-center text-xs font-semibold text-lavender">
                                {picked}
                              </span>
                            </div>
                          ) : null}
                          <button
                            type="button"
                            onClick={() => addSticker(stack)}
                            disabled={atLimit}
                            aria-label={`Add ${stackName} to next slot`}
                            className="flex size-7 shrink-0 items-center justify-center rounded-lg border border-line bg-raised text-text2 transition-colors hover:border-lavender/40 hover:text-lavender disabled:pointer-events-none disabled:opacity-35"
                          >
                            <Plus className="size-3.5" />
                          </button>
                        </div>
                      )
                    })}
                  </div>
                )}
              </div>

              <StickerCraftSummary
                freeSlots={freeSlots}
                totalSelected={totalSelected}
                previewLoading={previewLoading}
                activePreview={activePreview}
                previewError={previewError}
                stickerPreviews={instance.sticker_previews}
                stickerNames={stickerNames}
              />
            </div>
          )}

          {totalSelected > freeSlots && (
            <p className="text-micro text-loss">
              Only {freeSlots} free slot{freeSlots === 1 ? '' : 's'} remain — pick fewer stickers.
            </p>
          )}
          {applyError != null && (
            <p
              role="alert"
              className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
            >
              {formatApiError(applyError)}
            </p>
          )}
        </div>
      )}
    </Modal>
  )
}