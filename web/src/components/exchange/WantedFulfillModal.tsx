import { useEffect, useMemo, useRef, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'
import { CheckCircle2, PackageSearch } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { wantedApi } from '../../api/endpoints'
import type { InventoryItem, StackLine, WantedAdView, WantedFulfillResult } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { useWantedMatches } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { formatFloatMicro, formatQty, formatSignedUsd, formatUsd, pluralWord } from '../../lib/format'
import { invalidateVenues } from '../../lib/invalidation'
import {
  clearSelection,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import { isItemTradable } from '../../lib/tradability'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { shortRef } from '../../lib/actorLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatWantedCriteria, wantedAdNameContext, wantedAdTitle } from '../../lib/wanted'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { Modal } from '../ui/Modal'
import { QuantityStepper } from '../ui/QuantityControls'
import { EmptyState, ErrorState, InlineError } from '../ui/States'
import { useToast } from '../ui/ToastContext'
import { fulfillmentStatusLabel, wearText } from '../../lib/enumLabels'

function stackUnitCount(stacks: StackLine[]): number {
  return stacks.reduce((total, line) => total + line.qty, 0)
}

type TradableMatch = {
  kind: string
  sku: string
  instance_id?: string | null
  qty: number
}

/** Deterministically selects matching units up to the wanted ad's remaining cap. */
function buildMaxMatchingSelection(matches: TradableMatch[], budget: number): ItemSelection {
  const instances: string[] = []
  const stacks: StackLine[] = []
  let remaining = Math.max(0, budget)
  for (const match of matches) {
    if (remaining <= 0) {
      break
    }
    if (match.kind === 'instance' && match.instance_id) {
      instances.push(match.instance_id)
      remaining -= 1
    } else if (match.kind === 'stack') {
      const take = Math.min(match.qty, remaining)
      if (take > 0) {
        stacks.push({ sku: match.sku, qty: take })
        remaining -= take
      }
    }
  }
  return { instances, stacks }
}

export interface WantedFulfillModalProps {
  ad: WantedAdView | null
  open: boolean
  onClose: () => void
  nameForSku?: (sku: string) => string | undefined
}

export function WantedFulfillModal({ ad, open, onClose, nameForSku }: WantedFulfillModalProps) {
  const queryClient = useQueryClient()
  const toast = useToast()
  const matchesQuery = useWantedMatches(open && ad ? ad.id : null)
  const inventoryQuery = useInventoryList({ group_by: 'none' }, open)
  const [selection, setSelection] = useState<ItemSelection>({ instances: [], stacks: [] })
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [submitError, setSubmitError] = useState<unknown>(null)
  const [result, setResult] = useState<WantedFulfillResult | null>(null)
  const initKeyRef = useRef('')

  const matches = useMemo(() => matchesQuery.data?.matches ?? [], [matchesQuery.data?.matches])
  const inventoryById = useMemo(() => {
    const map = new Map<string, InventoryItem>()
    for (const item of inventoryQuery.data?.items ?? []) {
      if (item.instance_id) {
        map.set(item.instance_id, item)
      }
    }
    return map
  }, [inventoryQuery.data?.items])
  const inventoryBySku = useMemo(() => {
    const map = new Map<string, InventoryItem>()
    for (const item of inventoryQuery.data?.items ?? []) {
      if (item.kind === 'stack' && !map.has(item.sku)) {
        map.set(item.sku, item)
      }
    }
    return map
  }, [inventoryQuery.data?.items])

  const inventoryReady =
    inventoryQuery.data != null && !inventoryQuery.isLoading && !inventoryQuery.isError
  const matchClassification = useMemo(() => {
    const tradableMatches: typeof matches = []
    let hiddenNonTradableMatches = 0
    let hiddenNonTradableUnits = 0
    if (!inventoryReady) {
      return { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits }
    }
    for (const match of matches) {
      const item =
        match.kind === 'instance' && match.instance_id
          ? inventoryById.get(match.instance_id)
          : inventoryBySku.get(match.sku)
      if (!item) {
        // Fail closed when inventory could not resolve a match row.
        continue
      }
      if (!isItemTradable(item)) {
        hiddenNonTradableMatches += 1
        hiddenNonTradableUnits += match.kind === 'stack' ? match.qty : 1
        continue
      }
      tradableMatches.push(match)
    }
    return { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits }
  }, [inventoryById, inventoryBySku, inventoryReady, matches])
  const { tradableMatches, hiddenNonTradableMatches, hiddenNonTradableUnits } =
    matchClassification
  const tradableMatchUnits = useMemo(
    () => tradableMatches.reduce((total, match) => total + (match.kind === 'stack' ? match.qty : 1), 0),
    [tradableMatches],
  )

  // Prefill the maximum matching selection whenever a new ad is opened.
  // Never reset the completed result view when the post-fulfill refetch
  // changes the remaining matches.
  useEffect(() => {
    if (!open || !ad || !matchesQuery.data || !inventoryReady || result) {
      return
    }
    const key = `${ad.id}:${tradableMatchUnits}:${tradableMatches.length}`
    if (initKeyRef.current === key) {
      return
    }
    initKeyRef.current = key
    setSelection(buildMaxMatchingSelection(tradableMatches, ad.remaining))
    setResult(null)
    setSubmitError(null)
  }, [ad, inventoryReady, matchesQuery.data, open, result, tradableMatches, tradableMatchUnits])

  const pruneKey = inventoryReady
    ? JSON.stringify(
        tradableMatches.map((match) => [
          match.kind,
          match.kind === 'instance' ? match.instance_id : match.sku,
          match.qty,
        ]),
      )
    : ''
  useResetOnChange(pruneKey, () => {
    if (!inventoryReady) {
      return
    }
    setSelection((current) => {
      const allowedInstances = new Set(
        tradableMatches
          .filter((match) => match.kind === 'instance' && match.instance_id)
          .map((match) => match.instance_id as string),
      )
      const stackMax = new Map<string, number>()
      for (const match of tradableMatches) {
        if (match.kind === 'stack') {
          stackMax.set(match.sku, (stackMax.get(match.sku) ?? 0) + match.qty)
        }
      }
      const instances = current.instances.filter((id) => allowedInstances.has(id))
      const stacks = current.stacks
        .map((line) => ({
          sku: line.sku,
          qty: Math.min(line.qty, stackMax.get(line.sku) ?? 0),
        }))
        .filter((line) => line.qty > 0)
      const unchanged =
        instances.length === current.instances.length &&
        stacks.length === current.stacks.length &&
        stacks.every(
          (line, index) =>
            line.sku === current.stacks[index]?.sku && line.qty === current.stacks[index]?.qty,
        )
      return unchanged ? current : { instances, stacks }
    })
  })

  useResetOnChange(open, () => {
    if (!open) {
      setConfirmOpen(false)
      setSubmitError(null)
      setResult(null)
    }
  })
  useEffect(() => {
    if (!open) {
      initKeyRef.current = ''
    }
  }, [open])

  const mutation = useMutation({
    mutationFn: async (payload: ItemSelection) => {
      if (!ad) {
        throw new Error('No wanted ad selected')
      }
      return wantedApi.fulfill(ad.id, {
        instance_ids: payload.instances,
        stacks: payload.stacks,
      })
    },
    onSuccess: (fulfillResult) => {
      invalidateVenues(queryClient)
      setResult(fulfillResult)
      setConfirmOpen(false)
      setSubmitError(null)
      toast.success(
        `Delivered ${fulfillResult.qty} unit${fulfillResult.qty === 1 ? '' : 's'} · payout ${formatUsd(fulfillResult.payout_cents)}.`,
        'Wanted ad fulfilled',
      )
    },
    onError: (error) => {
      setSubmitError(error)
      toast.error(errorMessage(error), 'Could not fulfill ad')
    },
  })

  if (!ad) {
    return null
  }

  const selectedUnits = selection.instances.length + stackUnitCount(selection.stacks)
  const requiredUnits = ad.remaining
  const partialOk = ad.partial_fill
  const countValid = selectedUnits > 0 && selectedUnits <= requiredUnits
  const fullFillValid = partialOk || selectedUnits === requiredUnits
  const canSubmit =
    inventoryReady &&
    !matchesQuery.isLoading &&
    countValid &&
    fullFillValid &&
    !mutation.isPending &&
    !result
  const estimatedPayoutCents = selectedUnits * ad.price_per_unit_cents
  const criteriaChips = formatWantedCriteria(ad.criteria, wantedAdNameContext(ad, nameForSku))
  const pickerReady =
    inventoryReady && !matchesQuery.isLoading && !matchesQuery.isError

  const resetAndClose = () => {
    if (mutation.isPending) {
      return
    }
    setConfirmOpen(false)
    onClose()
  }

  return (
    <>
      <Modal
        open={open}
        onClose={resetAndClose}
        title={
          result
            ? 'Fulfillment complete'
            : `Fulfill wanted ad · ${wantedAdTitle(ad, nameForSku)}`
        }
        description={
          result
            ? 'Items were delivered atomically and escrow paid to your Vault Balance.'
            : `${ad.partial_fill ? 'Partial fills allowed' : 'Full fill required'} · ${formatUsd(ad.price_per_unit_cents)} per unit · ${requiredUnits} unit${requiredUnits === 1 ? '' : 's'} still open`
        }
        size="lg"
        footer={
          result ? (
            <Button variant="primary" onClick={resetAndClose}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={resetAndClose} disabled={mutation.isPending}>
                Cancel
              </Button>
              <Button
                variant="primary"
                disabled={!canSubmit}
                loading={mutation.isPending}
                onClick={() => {
                  if (selection.instances.length === 0 && selection.stacks.length === 0) {
                    setSubmitError(new Error('Select at least one matching item.'))
                    return
                  }
                  setSubmitError(null)
                  setConfirmOpen(true)
                }}
              >
                Fulfill {selectedUnits > 0 ? `${selectedUnits} unit${selectedUnits === 1 ? '' : 's'}` : 'ad'}
              </Button>
            </>
          )
        }
      >
        {result ? (
          <div className="space-y-3">
            <div className="flex items-start gap-3 rounded-card border border-profit/30 bg-profit/8 p-4">
              <CheckCircle2 className="mt-0.5 size-5 shrink-0 text-profit" aria-hidden />
              <div className="space-y-1 text-xs">
                <p className="font-display text-sm font-semibold text-text">{result.message}</p>
                <p className="text-text2">
                  Delivered <span className="num text-text">{result.qty}</span> {pluralWord(result.qty, 'unit')} ·
                  payout <span className="num text-profit">{formatUsd(result.payout_cents)}</span> · commission{' '}
                  <span className="num text-text2">{formatUsd(result.commission_cents)}</span>
                </p>
                <p className="text-text2">
                  Realized P&amp;L{' '}
                  <span className={cn('num', result.realized_pnl_cents >= 0 ? 'text-profit' : 'text-loss')}>
                    {formatSignedUsd(result.realized_pnl_cents)}
                  </span>{' '}
                  · {result.tape_ids.length} public {pluralWord(result.tape_ids.length, 'print')}
                </p>
                {result.counterparty_label && result.counterparty_balance_delta_cents != null && (
                  <p className="text-text2" data-testid="wanted-fulfill-counterparty">
                    {result.counterparty_label}{' '}
                    <span className={cn('num', result.counterparty_balance_delta_cents >= 0 ? 'text-profit' : 'text-loss')}>
                      {formatSignedUsd(result.counterparty_balance_delta_cents)}
                    </span>{' '}
                    · Your Vault{' '}
                    <span className="num text-profit">
                      {formatSignedUsd(result.profile_balance_delta_cents ?? result.payout_cents)}
                    </span>
                  </p>
                )}
                <p className="text-text3">
                  Remaining on ad: <span className="num">{result.remaining_units}</span> · status{' '}
                  {fulfillmentStatusLabel(result.status)}
                </p>
              </div>
            </div>
            <div className="rounded-card border border-line bg-bg/50 p-3 text-body-lg text-text3">
              Received items are delivered to the buyer with a 30-minute Market lock
              (available on Vault/Trade immediately, blocked on Market until it expires); your
              Vault Balance payout is available immediately after settlement.
            </div>
          </div>
        ) : (
          <div className="space-y-4">
            <div className="flex flex-wrap gap-1.5">
              {criteriaChips.map((chip) => (
                <Badge key={chip} tone="neutral" className="font-normal">
                  {chip}
                </Badge>
              ))}
            </div>

            {matchesQuery.isLoading ||
            (inventoryQuery.isLoading && !inventoryReady) ? (
              <p className="py-8 text-center text-xs text-text3">
                Scanning your inventory for matches…
              </p>
            ) : matchesQuery.isError ? (
              <ErrorState
                error={matchesQuery.error}
                compact
                onRetry={() => void matchesQuery.refetch()}
              />
            ) : inventoryQuery.isError && !inventoryQuery.data ? (
              <ErrorState
                error={inventoryQuery.error}
                compact
                onRetry={() => void inventoryQuery.refetch()}
              />
            ) : (
              <>
                {tradableMatches.length === 0 && (
                  <EmptyState
                    icon={<PackageSearch className="size-5" />}
                    title="No matching items"
                    description={
                      hiddenNonTradableMatches > 0
                        ? 'Matching items you own are non-tradable and cannot fulfill wanted ads.'
                        : "None of your items available on Vault/Trade satisfy this ad's criteria right now."
                    }
                  />
                )}
                {pickerReady && (
                  <InventoryPickerToolbar
                    onSelectAll={() =>
                      setSelection(buildMaxMatchingSelection(tradableMatches, requiredUnits))
                    }
                    onClear={() => setSelection(clearSelection())}
                    selectLabel="Select all"
                    selectDisabled={tradableMatchUnits === 0}
                    clearDisabled={selectedUnits === 0 || mutation.isPending}
                    selectedCount={selectedUnits}
                    totalCount={tradableMatchUnits}
                    selectedValueCents={estimatedPayoutCents}
                  />
                )}
                {tradableMatches.length > 0 && (
              <div className="space-y-2">
                <div className="flex items-center justify-between text-body-lg text-text3">
                  <span>
                    Matches in your inventory: <span className="num text-text2">{tradableMatchUnits}</span>{' '}
                    units
                  </span>
                  {hiddenNonTradableMatches > 0 && (
                    <span className="text-warn">
                      {hiddenNonTradableUnits} non-tradable unit
                      {hiddenNonTradableUnits === 1 ? '' : 's'} hidden
                    </span>
                  )}
                  <span className="num text-text2">
                    Selected {selectedUnits} / {requiredUnits}
                  </span>
                </div>
                <div className="max-h-[340px] space-y-1.5 overflow-y-auto pr-1">
                  {tradableMatches.map((match) => {
                    const isInstance = match.kind === 'instance' && Boolean(match.instance_id)
                    if (isInstance) {
                      const id = match.instance_id ?? ''
                      const item = inventoryById.get(id)
                      const selected = selection.instances.includes(id)
                      const lockLabel = item ? lockShortLabel(item) : null
                      const lockTitle = item ? lockAriaLabel(item) ?? undefined : undefined
                      return (
                        <button
                          key={`i:${id}`}
                          type="button"
                          aria-pressed={selected}
                          onClick={() => setSelection(toggleSelectionInstance(selection, id))}
                          className={cn(
                            'flex w-full items-center justify-between gap-3 rounded-card border p-2.5 text-left transition-colors',
                            selected ? 'border-lavender-dim/40 bg-lavender-dim/6' : 'border-line bg-bg/40 hover:border-line-strong',
                          )}
                        >
                          <div className="min-w-0">
                            <p
                              className="truncate font-display text-xs font-semibold text-text"
                              title={itemDisplayName({ name: item?.name, sku: match.sku })}
                            >
                              {itemDisplayName({ name: item?.name, sku: match.sku })}
                            </p>
                            <p className="mt-0.5 truncate text-micro text-text3">
                              instance {shortRef(id)}
                              {item?.wear ? ` · ${wearText(item.wear)}` : ''}
                              {item?.float_micro != null ? ` · float ${formatFloatMicro(item.float_micro)}` : ''}
                            </p>
                            {lockLabel && (
                              <Badge
                                tone="outline"
                                className="mt-1 px-1.5 py-0 text-micro"
                                title={lockTitle}
                                aria-label={lockTitle}
                              >
                                {lockLabel}
                              </Badge>
                            )}
                          </div>
                          <Badge tone={selected ? 'info' : 'outline'}>{selected ? 'Selected' : 'Select'}</Badge>
                        </button>
                      )
                    }
                    const item = inventoryBySku.get(match.sku)
                    const selectedQty = selection.stacks.find((line) => line.sku === match.sku)?.qty ?? 0
                    const stackLockLabel = item ? lockShortLabel(item) : null
                    const stackLockTitle = item ? lockAriaLabel(item) ?? undefined : undefined
                    return (
                      <div key={`s:${match.sku}`} className="rounded-card border border-line bg-bg/40 p-2.5">
                        <div className="flex items-center justify-between gap-3">
                          <div className="min-w-0">
                            <p
                              className="truncate font-display text-xs font-semibold text-text"
                              title={itemDisplayName({ name: item?.name, sku: match.sku })}
                            >
                              {itemDisplayName({ name: item?.name, sku: match.sku })}
                            </p>
                            <p className="mt-0.5 text-micro text-text3">
                              Stackable · {match.qty} matching of {item?.qty ?? match.qty} owned
                            </p>
                            {stackLockLabel && (
                              <Badge
                                tone="outline"
                                className="mt-1 px-1.5 py-0 text-micro"
                                title={stackLockTitle}
                                aria-label={stackLockTitle}
                              >
                                {stackLockLabel}
                              </Badge>
                            )}
                          </div>
                          <Badge tone={selectedQty > 0 ? 'info' : 'outline'}>×{formatQty(selectedQty)}</Badge>
                        </div>
                        <div className="mt-2 flex justify-end">
                          <QuantityStepper
                            value={selectedQty}
                            min={0}
                            max={match.qty}
                            onChange={(next) =>
                              setSelection(setSelectionStackQty(selection, match.sku, next, match.qty))
                            }
                            label={`${itemDisplayName({ name: item?.name, sku: match.sku })} quantity`}
                            className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
                          />
                        </div>
                      </div>
                    )
                  })}
                </div>
              </div>
                )}
              </>
            )}

            <div className="rounded-card border border-line bg-bg/50 p-3 text-xs">
              <div className="flex items-center justify-between">
                <span className="text-text3">Estimated payout (server finalizes)</span>
                <span className="num font-semibold text-lavender">{formatUsd(estimatedPayoutCents)}</span>
              </div>
              <div className="mt-1 flex items-center justify-between text-body-lg text-text3">
                <span>Deposit: your Vault Balance · no seller commission in v1</span>
                <span className="num">
                  {selectedUnits} × {formatUsd(ad.price_per_unit_cents)}
                </span>
              </div>
            </div>

            {!fullFillValid && selectedUnits > 0 && (
              <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
                This ad requires a full fill of {requiredUnits} unit{requiredUnits === 1 ? '' : 's'}. Select{' '}
                {requiredUnits - selectedUnits} more or deselect items.
              </p>
            )}
            {selectedUnits > requiredUnits && (
              <p className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-body-lg text-loss">
                Only {requiredUnits} unit{requiredUnits === 1 ? '' : 's'} remain on this ad.
              </p>
            )}
            {submitError != null && <InlineError error={submitError} />}
          </div>
        )}
      </Modal>

      <ConfirmDialog
        open={confirmOpen && !result}
        onClose={() => {
          if (!mutation.isPending) {
            setConfirmOpen(false)
          }
        }}
        title={`Deliver ${selectedUnits} unit${selectedUnits === 1 ? '' : 's'} to fulfill this ad?`}
        description="Delivery is atomic: matching items leave your inventory, the buyer receives them with a 30-minute Market lock, and escrow pays your Vault Balance."
        confirmLabel={`Fulfill for ${formatUsd(estimatedPayoutCents)}`}
        variant="primary"
        loading={mutation.isPending}
        onConfirm={() => mutation.mutate(selection)}
      >
        <div className="space-y-1 text-xs text-text2">
          <div className="flex justify-between">
            <span>Units delivered</span>
            <span className="num text-text">{selectedUnits}</span>
          </div>
          <div className="flex justify-between">
            <span>Price per unit</span>
            <span className="num text-text">{formatUsd(ad.price_per_unit_cents)}</span>
          </div>
          <div className="flex justify-between border-t border-line pt-1">
            <span>Escrow payout to Vault Balance</span>
            <span className="num font-semibold text-lavender">{formatUsd(estimatedPayoutCents)}</span>
          </div>
          {submitError != null && <InlineError error={submitError} />}
        </div>
      </ConfirmDialog>
    </>
  )
}
