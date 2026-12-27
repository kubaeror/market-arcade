import { useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { ArrowRight, FolderInput } from 'lucide-react'

import { formatApiError } from '../../api/client'
import { inventoryApi } from '../../api/endpoints'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import type { InventoryLockerSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, pluralize } from '../../lib/format'
import { MAX_BULK_MOVE_ITEMS, buildMovePayload, type MoveSource } from '../../lib/inventory'
import { invalidateInventoryState } from '../../lib/invalidation'
import { LockerIcon } from '../../lib/lockerIcons'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { QuantityStepper } from '../ui/QuantityControls'
import { InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { itemDisplayName } from '../../lib/skuDisplay'

export interface MoveSourceItem extends MoveSource {
  sku: string
  name?: string
  variantLine?: string
  currentLockerId?: string | null
}

/**
 * Move modal with locker choice and partial-stack steppers (`Move 3 of 10`).
 * Lockers are organization only — ownership, locks and valuation are unchanged.
 */
export function MoveToLockerModal({
  open,
  onClose,
  sources,
  lockers,
  initialLockerId,
}: {
  open: boolean
  onClose: () => void
  sources: MoveSourceItem[]
  lockers: InventoryLockerSummary[]
  initialLockerId?: string | null
}) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const mainLockerId = lockers.find((locker) => locker.is_main)?.id ?? ''
  const [lockerId, setLockerId] = useState('')
  const [stackQtys, setStackQtys] = useState<Record<string, number>>({})
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState<unknown>(null)

  useResetOnChange(open, () => {
    if (open) {
      const defaultTarget =
        initialLockerId && lockers.some((locker) => locker.id === initialLockerId)
          ? initialLockerId
          : mainLockerId || lockers[0]?.id || ''
      setLockerId(defaultTarget)
      const nextQtys: Record<string, number> = {}
      for (const source of sources) {
        if (source.kind === 'stack') {
          nextQtys[source.id] = Math.max(1, source.availableQty)
        }
      }
      setStackQtys(nextQtys)
      setError(null)
    } else {
      setLockerId('')
      setStackQtys({})
      setError(null)
    }
  })

  const targetLocker = lockers.find((locker) => locker.id === lockerId)
  const overCap = sources.length > MAX_BULK_MOVE_ITEMS
  const payload = useMemo(
    () =>
      buildMovePayload(
        sources.map((source) => ({
          kind: source.kind,
          id: source.id,
          availableQty: source.availableQty,
          moveQty: source.kind === 'stack' ? (stackQtys[source.id] ?? source.availableQty) : 1,
        })),
        targetLocker?.is_main || !lockerId ? null : lockerId,
      ),
    [lockerId, sources, stackQtys, targetLocker],
  )

  const movedUnits = sources.reduce((sum, source) => {
    if (source.kind === 'stack') {
      return sum + Math.min(source.availableQty, Math.max(1, stackQtys[source.id] ?? source.availableQty))
    }
    return sum + 1
  }, 0)

  const confirmLabel = (() => {
    if (sources.length === 1 && sources[0].kind === 'stack') {
      const source = sources[0]
      const qty = Math.min(source.availableQty, Math.max(1, stackQtys[source.id] ?? source.availableQty))
      return `Move ${qty} of ${source.availableQty}`
    }
    return `Move ${sources.length} item${sources.length === 1 ? '' : 's'}`
  })()

  const submit = async () => {
    if (submitting || !lockerId || sources.length === 0 || overCap) {
      return
    }
    setSubmitting(true)
    setError(null)
    try {
      const response = await inventoryApi.move(payload)
      const targetName = targetLocker?.name ?? 'Main Shelf'
      toast.success(
        `Moved ${pluralize(response.moved_instances.length, 'instance')} and ${pluralize(response.moved_stack_units, 'stack unit')} to ${targetName}.`,
        'Items moved',
      )
      invalidateInventoryState(queryClient)
      onClose()
    } catch (err) {
      setError(err)
      toast.error(
        formatApiError(err),
        'Move failed',
      )
    } finally {
      setSubmitting(false)
    }
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <FolderInput className="size-4 text-lavender" aria-hidden /> Move to locker
        </span>
      }
      description="Choose a destination locker. Partial stack moves split the stack and preserve average cost basis, locks and source."
      size="md"
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={submitting}>
            Cancel
          </Button>
          <Button
            variant="primary"
            onClick={() => void submit()}
            loading={submitting}
            disabled={!lockerId || sources.length === 0 || overCap}
          >
            {confirmLabel}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        {error != null && <InlineError error={error} />}
        {overCap && (
          <p
            role="alert"
            data-testid="move-cap-error"
            className="rounded-control border border-loss/30 bg-loss/8 px-2.5 py-2 text-xs text-loss"
          >
            Batch move limit is {MAX_BULK_MOVE_ITEMS} entries — {sources.length} selected. Choose
            fewer entries and try again; no move request was sent.
          </p>
        )}

        <div>
          <label htmlFor="move-locker-target" className="mb-1.5 block text-[11px] font-medium text-text2">
            Destination locker
          </label>
          <div className="grid gap-1.5 sm:grid-cols-2">
            {lockers.map((locker) => {
              const active = locker.id === lockerId
              return (
                <button
                  key={locker.id}
                  type="button"
                  id={locker.id === lockers[0]?.id ? 'move-locker-target' : undefined}
                  aria-pressed={active}
                  onClick={() => setLockerId(locker.id)}
                  className={cn(
                    'flex items-center gap-2 rounded-control border px-2.5 py-2 text-left transition-colors',
                    active
                      ? 'border-lavender/45 bg-lavender/10 text-lavender'
                      : 'border-line bg-bg/45 text-text2 hover:border-line-strong hover:text-text',
                  )}
                >
                  <span
                    className="flex size-7 shrink-0 items-center justify-center rounded-lg border"
                    style={{
                      borderColor: `${locker.color}66`,
                      backgroundColor: `${locker.color}22`,
                      color: locker.color,
                    }}
                  >
                    <LockerIcon icon={locker.icon} className="size-3.5" />
                  </span>
                  <span className="min-w-0 flex-1">
                    <span className="flex items-center gap-1.5 text-xs font-semibold">
                      <span className="truncate">{locker.name}</span>
                      {locker.is_main && (
                        <span className="rounded border border-line px-1 text-micro font-normal text-text3 uppercase">
                          Main
                        </span>
                      )}
                    </span>
                    <span className="num block text-[10px] text-text3">
                      {formatQty(locker.total_units)} units
                    </span>
                  </span>
                  {active && <ArrowRight className="size-3.5 shrink-0" aria-hidden />}
                </button>
              )
            })}
            {lockers.length === 0 && (
              <p className="text-xs text-text3">No lockers loaded yet.</p>
            )}
          </div>
        </div>

        <div>
          <p className="mb-1.5 text-[11px] font-medium text-text2">
            Items to move ({sources.length})
          </p>
          <div className="max-h-[min(40vh,320px)] space-y-1.5 overflow-y-auto pr-0.5">
            {sources.map((source) => {
              const isStack = source.kind === 'stack'
              const qty = isStack
                ? Math.min(source.availableQty, Math.max(1, stackQtys[source.id] ?? source.availableQty))
                : 1
              const currentLocker = lockers.find((locker) => locker.id === source.currentLockerId)
              return (
                <div
                  key={`${source.kind}:${source.id}`}
                  className="rounded-card border border-line bg-bg/40 p-2.5"
                >
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="min-w-0">
                      <p
                        className="truncate text-xs font-semibold text-text"
                        title={`${itemDisplayName({ name: source.name, sku: source.sku })} · ${source.sku}`}
                      >
                        {itemDisplayName({ name: source.name, sku: source.sku })}
                      </p>
                      <p className="mt-0.5 truncate text-[10px] text-text3">
                        {source.variantLine ? `${source.variantLine} · ` : ''}
                        {isStack
                          ? `Stack of ${source.availableQty}`
                          : 'Unique instance ×1'}
                        {currentLocker ? ` · in ${currentLocker.name}` : ''}
                      </p>
                    </div>
                    {isStack && (
                      <div className="w-[170px]">
                        <QuantityStepper
                          value={qty}
                          min={1}
                          max={source.availableQty}
                          onChange={(value) =>
                            setStackQtys((current) => ({ ...current, [source.id]: value }))
                          }
                          label={`Move quantity for ${itemDisplayName({ name: source.name, sku: source.sku })}`}
                          disabled={submitting}
                          showSlider={source.availableQty > 5}
                          presets={[1, 5, 10].filter(
                            (preset) => preset < source.availableQty && preset !== qty,
                          )}
                        />
                      </div>
                    )}
                  </div>
                  {isStack && (
                    <p className="num mt-1 text-[10px] text-text3">
                      Move {qty} of {source.availableQty}
                      {qty < source.availableQty ? ' — the remainder stays in its current locker.' : ''}
                    </p>
                  )}
                </div>
              )
            })}
            {sources.length === 0 && (
              <p className="rounded-card border border-dashed border-line px-3 py-5 text-center text-xs text-text3">
                Select items to move first.
              </p>
            )}
          </div>
        </div>

        <p className="text-[11px] text-text3">
          Moving <span className="num text-text2">{movedUnits}</span> unit
          {movedUnits === 1 ? '' : 's'} to{' '}
          <span className="font-medium text-text2">{targetLocker?.name ?? 'pick a locker'}</span>.
          Locker changes never affect ownership, locks, escrow or valuation.
        </p>
      </div>
    </Modal>
  )
}
