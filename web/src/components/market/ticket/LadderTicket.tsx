import { useMemo, useState } from 'react'
import { useMutation, useQueryClient } from '@tanstack/react-query'

import { formatApiError } from '../../../api/client'
import { marketApi } from '../../../api/endpoints'
import type { LadderPreviewResponse, LadderRequest } from '../../../api/types'
import { centsToInput, formatUsd, parseUsdToCents } from '../../../lib/format'
import { Button } from '../../ui/Button'
import { InlineError } from '../../ui/States'
import { Select } from '../../ui/Select'
import { QuantityStepper } from '../../ui/QuantityControls'
import { useToast } from '../../ui/ToastContext'
import {
  LadderPreviewSummary,
  OwnedInstancesPicker,
  PreviewSection,
  PriceInput,
  SellAvailabilityHint,
  TextField,
} from './TicketParts'
import { parsePositiveInt, requestKey, validateLadderTicket } from './validation'
import type { TicketModeProps } from './types'

export function LadderTicket({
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
  const initialStart =
    side === 'buy' ? (bestAskCents ?? referenceCents) : (bestBidCents ?? referenceCents)
  const initialEnd = side === 'buy' ? (referenceCents ?? initialStart) : (referenceCents ?? initialStart)
  const [totalQty, setTotalQty] = useState('3')
  const [startPrice, setStartPrice] = useState(centsToInput(initialStart))
  const [endPrice, setEndPrice] = useState(centsToInput(initialEnd))
  const [steps, setSteps] = useState('3')
  const [distribution, setDistribution] = useState<LadderRequest['distribution']>('equal')
  const [manualQuantities, setManualQuantities] = useState('')
  const [prepared, setPrepared] = useState<{ key: string; data: LadderPreviewResponse } | null>(null)
  const [error, setError] = useState<unknown>(null)
  const queryClient = useQueryClient()
  const toast = useToast()

  const validation = useMemo(
    () =>
      validateLadderTicket({
        sku,
        side,
        totalQty,
        startPrice,
        endPrice,
        steps,
        distribution,
        manualQuantities,
        unique,
        selectedIds,
        availableStack: owned.availableStack,
        availableStackReason: owned.stackBlockedReason,
      }),
    [
      sku,
      side,
      totalQty,
      startPrice,
      endPrice,
      steps,
      distribution,
      manualQuantities,
      unique,
      selectedIds,
      owned.availableStack,
      owned.stackBlockedReason,
    ],
  )
  const request = validation.request
  const freshPreview =
    request && prepared && prepared.key === requestKey(request) ? prepared.data : null

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ['market', 'items'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'detail'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'book'] })
    void queryClient.invalidateQueries({ queryKey: ['market', 'orders'] })
    void queryClient.invalidateQueries({ queryKey: ['tape'] })
    void queryClient.invalidateQueries({ queryKey: ['me'] })
    void queryClient.invalidateQueries({ queryKey: ['world', 'status'] })
  }

  const previewMutation = useMutation({
    mutationFn: (body: LadderRequest) => marketApi.previewLadder(body),
    onSuccess: (data, body) => {
      setPrepared({ key: requestKey(body), data })
      setError(null)
    },
    onError: (err) => {
      setPrepared(null)
      setError(err)
      toast.error(
        formatApiError(err),
        'Ladder preview rejected',
      )
    },
  })

  const createMutation = useMutation({
    mutationFn: (body: LadderRequest) => marketApi.createLadder(body),
    onSuccess: (data) => {
      toast.success(
        `Ladder created with ${data.orders.length} child ${data.orders.length === 1 ? 'order' : 'orders'} across ${data.ladder.steps} steps.`,
        'Ladder placed',
      )
      setPrepared(null)
      setError(null)
      invalidate()
    },
    onError: (err) => {
      setError(err)
      setPrepared(null)
      toast.error(
        formatApiError(err),
        'Ladder rejected',
      )
      invalidate()
    },
  })

  const pending = previewMutation.isPending || createMutation.isPending
  const isSellUnique = side === 'sell' && unique
  const isSellStack = side === 'sell' && !unique
  const stepsValue = parsePositiveInt(steps) ?? 2
  const totalValue = parsePositiveInt(totalQty) ?? 3
  const maxQty = side === 'buy' ? 1000 : Math.max(1, owned.availableStack ?? 0)

  return (
    <div className="space-y-3">
      <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2 text-[11px] leading-relaxed text-text3">
        A ladder splits one order into 2–10 limit orders between a start and end price. Preview is
        sequential: each step sees the liquidity and escrow left by earlier steps. Cancel the whole
        ladder from My orders.
      </div>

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
            Total quantity {isSellStack && <span className="font-normal text-text3">(stack)</span>}
          </span>
          <QuantityStepper
            value={totalValue}
            min={2}
            max={maxQty}
            onChange={(value) => setTotalQty(String(value))}
            label="Ladder total quantity"
            presets={[3, 6, 10].filter((preset) => preset < maxQty)}
          />
          <TextField
            label="Total quantity (exact)"
            value={totalQty}
            onChange={setTotalQty}
            inputMode="numeric"
            error={validation.errors.totalQty}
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
      {isSellUnique && selectedIds.length > 0 && validation.errors.totalQty && (
        <p role="alert" className="text-[11px] text-loss">{validation.errors.totalQty}</p>
      )}

      <div className="grid grid-cols-2 gap-2.5">
        <PriceInput
          label="Start price"
          value={startPrice}
          onChange={setStartPrice}
          error={validation.errors.startPrice}
          hint={side === 'buy' ? 'Lowest step' : 'First ask'}
        />
        <PriceInput
          label="End price"
          value={endPrice}
          onChange={setEndPrice}
          error={validation.errors.endPrice}
          hint="Linear interpolation"
        />
      </div>

      <div className="grid grid-cols-2 gap-2.5">
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Steps (2–10)</span>
          <Select
            aria-label="Ladder steps"
            value={steps}
            onChange={setSteps}
            options={Array.from({ length: 9 }, (_, index) => {
              const value = index + 2
              return { value: String(value), label: `${value} steps` }
            })}
          />
          {validation.errors.steps && <p role="alert" className="mt-1 text-[11px] text-loss">{validation.errors.steps}</p>}
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Distribution</span>
          <Select
            aria-label="Ladder distribution"
            value={distribution}
            onChange={(value) => setDistribution(value as LadderRequest['distribution'])}
            options={[
              { value: 'equal', label: 'Equal' },
              { value: 'linear', label: 'Linear (1..N)' },
              { value: 'exponential', label: 'Exponential (2^N)' },
              { value: 'manual', label: 'Manual' },
            ]}
          />
        </label>
      </div>
      <p className="text-[10px] text-text3">
        {stepsValue} steps · prices interpolate linearly from{' '}
        {parseUsdToCents(startPrice) != null
          ? formatUsd(parseUsdToCents(startPrice)!)
          : 'start'}{' '}
        to {parseUsdToCents(endPrice) != null ? formatUsd(parseUsdToCents(endPrice)!) : 'end'}.
      </p>

      {distribution === 'manual' && (
        <TextField
          label="Per-step quantities"
          value={manualQuantities}
          onChange={setManualQuantities}
          placeholder={`${stepsValue} numbers, e.g. ${Array.from({ length: stepsValue }, () => '1').join(', ')}`}
          hint={`length ${stepsValue}, sums to total`}
          error={validation.errors.quantities}
        />
      )}

      {error != null && <InlineError error={error} />}

      <div className="grid grid-cols-2 gap-2">
        <Button
          variant="secondary"
          onClick={() => request && previewMutation.mutate(request)}
          loading={previewMutation.isPending}
          disabled={!validation.valid || pending}
        >
          Preview ladder
        </Button>
        <Button
          variant={side === 'buy' ? 'market' : 'primary'}
          onClick={() => request && createMutation.mutate(request)}
          loading={createMutation.isPending}
          disabled={!request || !freshPreview || pending}
        >
          Create ladder
        </Button>
      </div>
      {request && !freshPreview && (
        <p className="text-center text-[10px] text-text3">
          Preview all steps and escrow totals to unlock ladder creation.
        </p>
      )}

      <PreviewSection title="Ladder preview" loading={previewMutation.isPending} empty={!freshPreview}>
        {freshPreview && <LadderPreviewSummary preview={freshPreview} />}
      </PreviewSection>
    </div>
  )
}
