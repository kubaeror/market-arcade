import { useMemo, useState } from 'react'

import { centsToInput, formatPercentBps, formatUsd } from '../../../lib/format'
import { Button } from '../../ui/Button'
import { InlineError } from '../../ui/States'
import { QuantityStepper } from '../../ui/QuantityControls'
import { OwnedInstancesPicker, OrderPreviewSummary, PreviewSection, PriceInput, SellAvailabilityHint, TextField } from './TicketParts'
import { parsePositiveInt, validateIcebergTicket } from './validation'
import { useOrderSubmission } from './useOrderSubmission'
import type { TicketModeProps } from './types'

export function IcebergTicket({
  sku,
  side,
  stackable,
  bestBidCents,
  bestAskCents,
  referenceCents,
  owned,
  selectedIds,
  onSelectedIdsChange,
}: TicketModeProps) {
  const unique = !stackable
  const initialPrice =
    side === 'buy' ? (bestAskCents ?? referenceCents) : (bestBidCents ?? referenceCents)
  const [price, setPrice] = useState(centsToInput(initialPrice))
  const [qty, setQty] = useState('3')
  const [tipQty, setTipQty] = useState('1')
  const submission = useOrderSubmission(sku)

  const validation = useMemo(
    () =>
      validateIcebergTicket({
        sku,
        side,
        price,
        qty,
        tipQty,
        unique,
        selectedIds,
        availableStack: owned.availableStack,
        availableStackReason: owned.stackBlockedReason,
      }),
    [sku, side, price, qty, tipQty, unique, selectedIds, owned.availableStack, owned.stackBlockedReason],
  )
  const request = validation.request
  const freshPreview = submission.freshPreview(request)
  const isSellUnique = side === 'sell' && unique
  const isSellStack = side === 'sell' && !unique
  const qtyValue = parsePositiveInt(qty) ?? 3
  const maxQty = side === 'buy' ? 1000 : Math.max(2, owned.availableStack ?? 0)
  const tipValue = parsePositiveInt(tipQty) ?? 1
  const effectiveTotal = isSellUnique ? selectedIds.length : qtyValue
  const tipPctBps = effectiveTotal > 0 ? Math.round((tipValue / effectiveTotal) * 10_000) : 0

  return (
    <div className="space-y-3">
      <div className="rounded-lg border border-purple/35 bg-purple/10 px-2.5 py-2 text-[11px] leading-relaxed text-lavender-dim">
        Iceberg orders show only the visible tip on the public book. Hidden reserve refills the tip
        automatically as it fills; the full total quantity is escrowed up front.
      </div>

      <PriceInput
        label="Limit price"
        value={price}
        onChange={setPrice}
        error={validation.errors.price}
        hint={
          side === 'buy'
            ? `Best ask ${bestAskCents != null ? formatUsd(bestAskCents) : '—'}`
            : `Best bid ${bestBidCents != null ? formatUsd(bestBidCents) : '—'}`
        }
      />

      {isSellUnique ? (
        <OwnedInstancesPicker
          instances={owned.instances}
          selectedIds={selectedIds}
          onChange={onSelectedIdsChange}
          loading={owned.isLoading}
          isError={owned.isError}
          error={owned.error}
          onRetry={owned.refetch}
        />
      ) : (
        <div>
          <span className="mb-1 block text-[11px] font-medium text-text2">
            Total quantity (min 2) {isSellStack && <span className="font-normal text-text3">(stack)</span>}
          </span>
          <QuantityStepper
            value={qtyValue}
            min={2}
            max={maxQty}
            onChange={(value) => setQty(String(value))}
            label="Iceberg total quantity"
            presets={[3, 5, 10].filter((preset) => preset < maxQty)}
          />
          <TextField
            label="Total quantity (exact)"
            value={qty}
            onChange={setQty}
            inputMode="numeric"
            error={validation.errors.qty}
          />
          {isSellStack && (
            <div className="mt-1">
              <SellAvailabilityHint
                available={owned.availableStack ?? 0}
                reason={owned.stackBlockedReason}
              />
            </div>
          )}
        </div>
      )}

      {side === 'sell' && validation.errors.instances && (
        <p role="alert" className="text-[11px] text-loss">{validation.errors.instances}</p>
      )}

      {effectiveTotal >= 2 && (
        <div>
          <span className="mb-1 flex items-center justify-between text-[11px] font-medium text-text2">
            Visible tip quantity
            <span className="num text-[10px] font-normal text-lavender-dim">
              {formatPercentBps(tipPctBps, { signed: false, decimals: 0 })} of total
            </span>
          </span>
          <QuantityStepper
            value={Math.min(Math.max(1, tipValue), Math.max(1, effectiveTotal - 1))}
            min={1}
            max={Math.max(1, effectiveTotal - 1)}
            onChange={(value) => setTipQty(String(value))}
            label="Visible tip quantity"
          />
          <TextField
            label="Tip quantity (exact)"
            value={tipQty}
            onChange={setTipQty}
            inputMode="numeric"
            error={validation.errors.tipQty}
          />
        </div>
      )}

      {submission.error != null && <InlineError error={submission.error} />}

      <div className="grid grid-cols-2 gap-2">
        <Button
          variant="secondary"
          onClick={() => request && submission.preview(request)}
          loading={submission.previewing}
          disabled={!validation.valid || submission.submitting}
        >
          Preview
        </Button>
        <Button
          variant={side === 'buy' ? 'market' : 'primary'}
          onClick={() => request && submission.submit(request)}
          loading={submission.submitting}
          disabled={!request || !freshPreview || submission.previewing}
        >
          Place iceberg
        </Button>
      </div>
      {request && !freshPreview && (
        <p className="text-center text-[10px] text-text3">
          Preview the tip and full escrow before creating the iceberg.
        </p>
      )}

      <PreviewSection title="Iceberg preview" loading={submission.previewing} empty={!freshPreview}>
        {freshPreview && <OrderPreviewSummary preview={freshPreview} />}
      </PreviewSection>
    </div>
  )
}
