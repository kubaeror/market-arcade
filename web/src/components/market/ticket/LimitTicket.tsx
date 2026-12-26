import { useMemo, useState } from 'react'

import { centsToInput, formatUsd } from '../../../lib/format'
import { Button } from '../../ui/Button'
import { InlineError } from '../../ui/States'
import { QuantityStepper } from '../../ui/QuantityControls'
import { OwnedInstancesPicker, OrderPreviewSummary, PreviewSection, PriceInput, SellAvailabilityHint, TextField } from './TicketParts'
import { parsePositiveInt, validateLimitTicket } from './validation'
import { useOrderSubmission } from './useOrderSubmission'
import type { TicketModeProps } from './types'

export function LimitTicket({
  sku,
  side,
  stackable,
  bestBidCents,
  bestAskCents,
  referenceCents,
  owned,
  selectedIds,
  onSelectedIdsChange,
  prefill,
}: TicketModeProps) {
  const unique = !stackable
  const initialPrice =
    prefill?.priceCents ??
    (side === 'buy' ? (bestAskCents ?? referenceCents) : (bestBidCents ?? referenceCents))
  const [price, setPrice] = useState(centsToInput(initialPrice))
  const [qty, setQty] = useState(String(prefill?.qty && prefill.qty > 0 ? prefill.qty : 1))
  const quoteId = prefill?.quoteId ?? null
  const submission = useOrderSubmission(sku)

  const validation = useMemo(
    () =>
      validateLimitTicket({
        sku,
        side,
        price,
        qty,
        unique,
        selectedIds,
        availableStack: owned.availableStack,
        availableStackReason: owned.stackBlockedReason,
        quoteId,
      }),
    [sku, side, price, qty, unique, selectedIds, owned.availableStack, owned.stackBlockedReason, quoteId],
  )
  const request = validation.request
  const freshPreview = submission.freshPreview(request)
  const isSellUnique = side === 'sell' && unique
  const isSellStack = side === 'sell' && !unique
  const qtyValue = parsePositiveInt(qty) ?? 1
  const maxQty = side === 'buy' ? 1000 : Math.max(1, owned.availableStack ?? 0)
  const marketable =
    request?.price_cents != null &&
    (side === 'buy' ? bestAskCents != null && request.price_cents >= bestAskCents : bestBidCents != null && request.price_cents <= bestBidCents)

  return (
    <div className="space-y-3">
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
            Quantity {isSellStack && <span className="font-normal text-text3">(stack)</span>}
          </span>
          <QuantityStepper
            value={qtyValue}
            min={1}
            max={maxQty}
            onChange={(value) => setQty(String(value))}
            label="Limit quantity"
            showSlider={maxQty > 5 && maxQty <= 1000}
            presets={[1, 5, 10].filter((preset) => preset < maxQty)}
          />
          <TextField
            label="Quantity (exact)"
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

      <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2 text-[11px] text-text3">
        {side === 'buy'
          ? marketable
            ? 'Marketable — may cross the book immediately at resting prices (price improvement applies); any remainder rests at your limit.'
            : 'Will rest as a bid at your limit price and escrow cash until filled or cancelled.'
          : 'Will escrow the selected items and rest as an ask. Seller fees apply to fills by difficulty tier.'}
      </div>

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
          {side === 'buy' ? 'Place bid' : 'Place ask'}
        </Button>
      </div>
      {request && !freshPreview && (
        <p className="text-center text-[10px] text-text3">
          Preview the current draft to unlock the order button.
        </p>
      )}

      <PreviewSection title="Limit preview" loading={submission.previewing} empty={!freshPreview}>
        {freshPreview && <OrderPreviewSummary preview={freshPreview} />}
      </PreviewSection>
    </div>
  )
}
