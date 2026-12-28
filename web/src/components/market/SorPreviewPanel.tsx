import { useState } from 'react'
import { useMutation } from '@tanstack/react-query'

import { formatApiError } from '../../api/client'
import { marketApi } from '../../api/endpoints'
import type { OrderSide } from '../../api/types'
import { formatUsd, parseUsdToCents } from '../../lib/format'
import { Button } from '../ui/Button'
import { parsePositiveInt } from './ticket/validation'

export function SorPreviewPanel({ sku }: { sku: string }) {
  const [side, setSide] = useState<OrderSide>('buy')
  const [qty, setQty] = useState('1')
  const [feeBps, setFeeBps] = useState('')
  const [limitPrice, setLimitPrice] = useState('')
  const [formError, setFormError] = useState<string | null>(null)

  const preview = useMutation({
    mutationFn: (body: {
      sku: string
      side: OrderSide
      qty: number
      fee_bps?: number | null
      limit_price_cents?: number | null
      include_derived?: boolean
    }) => marketApi.sorPreview(body),
  })

  const submit = () => {
    const parsedQty = parsePositiveInt(qty)
    if (parsedQty == null) {
      setFormError('Enter a whole SOR quantity of at least 1.')
      return
    }
    let fee: number | null = null
    if (feeBps.trim()) {
      const parsedFee = Number(feeBps.trim())
      if (!Number.isInteger(parsedFee) || parsedFee < 0 || parsedFee > 10_000) {
        setFormError('Fee must be a whole bps value from 0 to 10000.')
        return
      }
      fee = parsedFee
    }
    let limit: number | null = null
    if (limitPrice.trim()) {
      const parsedLimit = parseUsdToCents(limitPrice)
      if (parsedLimit == null) {
        setFormError('Enter a positive limit price or leave it blank.')
        return
      }
      limit = parsedLimit
    }
    setFormError(null)
    preview.mutate({
      sku,
      side,
      qty: parsedQty,
      fee_bps: fee,
      limit_price_cents: limit,
      include_derived: true,
    })
  }

  const result = preview.data?.preview
  return (
    <section
      className="rounded-panel border border-line bg-surface p-4 shadow-card"
      aria-label="Smart order routing preview"
      data-testid="sor-preview-panel"
    >
      <div className="mb-3">
        <h2 className="text-sm font-semibold tracking-tight text-text">Smart order routing</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Deterministic fee-net preview across executable book levels (bounded 20 levels).
        </p>
      </div>
      <div className="grid gap-2 sm:grid-cols-[auto_1fr_1fr_1fr_auto] sm:items-end">
        <div role="group" aria-label="SOR side" className="flex gap-1">
          {(['buy', 'sell'] as OrderSide[]).map((option) => (
            <Button
              key={option}
              size="sm"
              variant={side === option ? 'primary' : 'secondary'}
              aria-pressed={side === option}
              onClick={() => setSide(option)}
            >
              {option === 'buy' ? 'Buy' : 'Sell'}
            </Button>
          ))}
        </div>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">SOR quantity</span>
          <input
            aria-label="SOR quantity"
            inputMode="numeric"
            value={qty}
            onChange={(event) => setQty(event.target.value)}
            className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Fee (bps, optional)</span>
          <input
            aria-label="Fee bps"
            inputMode="numeric"
            value={feeBps}
            onChange={(event) => setFeeBps(event.target.value)}
            className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          />
        </label>
        <label className="block">
          <span className="mb-1 block text-[11px] font-medium text-text2">Limit price (optional)</span>
          <input
            aria-label="SOR limit price"
            inputMode="decimal"
            value={limitPrice}
            onChange={(event) => setLimitPrice(event.target.value)}
            className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-purple/60"
          />
        </label>
        <Button size="sm" onClick={submit} loading={preview.isPending}>
          Preview route
        </Button>
      </div>
      {formError && (
        <p role="alert" className="mt-2 text-[11px] text-loss">
          {formError}
        </p>
      )}
      {preview.error != null && (
        <p role="alert" className="mt-2 text-[11px] text-loss">
          {formatApiError(preview.error)}
        </p>
      )}
      {result && (
        <div className="mt-3 space-y-2 text-[11px]">
          <div className="grid grid-cols-2 gap-2 sm:grid-cols-4">
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Net</p>
              <p className="num font-semibold text-text">{formatUsd(result.net_cents)}</p>
            </div>
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Fees</p>
              <p className="num font-semibold text-text">{formatUsd(result.fee_cents)}</p>
            </div>
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Filled</p>
              <p className="num font-semibold text-text">
                {result.qty_filled}/{result.qty_requested}
              </p>
            </div>
            <div>
              <p className="text-micro tracking-wide text-text3 uppercase">Avg net</p>
              <p className="num font-semibold text-text">
                {result.average_net_price_cents != null
                  ? formatUsd(result.average_net_price_cents)
                  : '—'}
              </p>
            </div>
          </div>
          {result.levels.length > 0 && (
            <ul className="space-y-1">
              {result.levels.map((level) => (
                <li
                  key={level.price_cents}
                  className="flex items-center justify-between rounded-control border border-line/60 bg-canvas/40 px-2 py-1"
                >
                  <span className="num text-text">{formatUsd(level.price_cents)}</span>
                  <span className="text-text3">× {level.qty}</span>
                  <span className="num text-text2">net {formatUsd(level.net_cents)}</span>
                  <span className="text-micro text-text3">{level.sources.join(', ')}</span>
                </li>
              ))}
            </ul>
          )}
        </div>
      )}
    </section>
  )
}
