import { Sparkles } from 'lucide-react'

import type { BundlePreview } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { InlineError } from '../ui/States'
import { Select } from '../ui/Select'

const DURATIONS = [
  { value: '1', label: '1 day' },
  { value: '3', label: '3 days' },
  { value: '7', label: '7 days' },
  { value: '14', label: '14 days' },
]

/** Step 2 of the bundle lot flow: price, duration, copy and server preview. */
export function BundleLotPriceStep({
  priceInput,
  onPriceInputChange,
  priceError,
  priceCents,
  preview,
  previewLoading,
  previewError,
  onUseSuggestedPrice,
  durationDays,
  onDurationDaysChange,
  title,
  onTitleChange,
  description,
  onDescriptionChange,
}: {
  priceInput: string
  onPriceInputChange: (value: string) => void
  priceError: string | null
  priceCents: number | null
  preview: BundlePreview | null
  previewLoading: boolean
  previewError: unknown
  onUseSuggestedPrice: () => void
  durationDays: string
  onDurationDaysChange: (value: string) => void
  title: string
  onTitleChange: (value: string) => void
  description: string
  onDescriptionChange: (value: string) => void
}) {
  return (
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
              onChange={(event) => onPriceInputChange(event.target.value)}
              inputMode="decimal"
              placeholder="0.00"
              className={cn(
                'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                priceError ? 'border-loss/60' : 'border-line focus:border-lavender/50',
              )}
            />
          </div>
          {priceError && <span className="text-body-lg text-loss">{priceError}</span>}
        </label>
        {preview && (
          <button
            type="button"
            onClick={() => onUseSuggestedPrice()}
            className="flex w-full items-center justify-between gap-2 rounded-control border border-lavender/30 bg-lavender/6 px-3 py-2 text-left text-xs transition-colors hover:bg-lavender/10"
          >
            <span>
              <span className="block font-display font-semibold text-lavender">Suggested price</span>
              <span className="text-micro text-text3">
                FVM {formatUsd(preview.fvm_total_cents)} × suggested discount{' '}
                {formatPercentBps(preview.suggested_discount_bps, { signed: false, decimals: 0 })}
              </span>
            </span>
            <span className="num shrink-0 font-semibold text-text">
              {formatUsd(preview.suggested_price_cents)}
            </span>
          </button>
        )}
        <label className="block space-y-1">
          <span className="micro-label text-text3">Duration</span>
          <Select value={durationDays} onChange={onDurationDaysChange} options={DURATIONS} />
        </label>
        <label className="block space-y-1">
          <span className="micro-label text-text3">Title (optional)</span>
          <input
            value={title}
            onChange={(event) => onTitleChange(event.target.value.slice(0, 80))}
            placeholder="e.g. Sticker capsule bundle"
            className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none focus:border-lavender/50"
          />
        </label>
        <label className="block space-y-1">
          <span className="micro-label text-text3">Description (optional)</span>
          <textarea
            value={description}
            onChange={(event) => onDescriptionChange(event.target.value.slice(0, 400))}
            rows={2}
            placeholder="Short plain-text description for buyers…"
            className="w-full resize-none rounded-control border border-line bg-bg/70 px-3 py-2 text-xs text-text outline-none focus:border-lavender/50"
          />
        </label>
      </div>
      <div className="space-y-3">
        <div className="rounded-card border border-line bg-bg/50 p-3">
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
                <dd className="num text-lavender">{formatUsd(preview.suggested_price_cents)}</dd>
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
          <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
            {preview.price_warning}
          </p>
        )}
        <div className="rounded-card border border-line bg-bg/50 p-3 text-body-lg leading-relaxed text-text3">
          <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-text">
            <Sparkles className="size-3.5 text-lavender" aria-hidden /> Fee note
          </p>
          <p className="mt-1">
            No listing fee. A 3% seller commission is deducted from the sale proceeds when a buyer purchases
            the whole lot. Cancelling before sale returns all escrowed items.
          </p>
        </div>
      </div>
    </div>
  )
}
