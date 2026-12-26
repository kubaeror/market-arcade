import { useState, type FormEvent } from 'react'
import { BellRing, Trash2 } from 'lucide-react'

import { errorMessage } from '../../api/client'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import {
  usePriceAlerts,
  useRemovePriceAlert,
  useSetPriceAlert,
} from '../../hooks/queries'
import { cn } from '../../lib/cn'
import { centsToInput, formatUsd, parseUsdToCents } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Button } from '../ui/Button'
import { useToast } from '../ui/ToastContext'

function parseOptionalUsdToCents(raw: string): number | null | 'invalid' {
  if (!raw.trim()) {
    return null
  }
  return parseUsdToCents(raw) ?? 'invalid'
}

/**
 * Server-persisted watchlist price target control (above/below in USD). The
 * world tick checks targets and creates bounded profile notifications.
 */
export function PriceAlertControl({ sku, displayName }: { sku: string; displayName?: string }) {
  const itemName = itemDisplayName({ name: displayName, sku })
  const alertsQuery = usePriceAlerts(true)
  const setAlert = useSetPriceAlert()
  const removeAlert = useRemovePriceAlert()
  const toast = useToast()
  const [open, setOpen] = useState(false)
  const [above, setAbove] = useState('')
  const [below, setBelow] = useState('')
  const existing = alertsQuery.data?.items.find((item) => item.sku === sku) ?? null
  useResetOnChange(
    `${open}|${existing?.above_cents ?? ''}|${existing?.below_cents ?? ''}`,
    () => {
      if (open) {
        setAbove(centsToInput(existing?.above_cents))
        setBelow(centsToInput(existing?.below_cents))
      }
    },
  )

  const submit = (event: FormEvent) => {
    event.preventDefault()
    if (setAlert.isPending) {
      return
    }
    const aboveCents = parseOptionalUsdToCents(above)
    const belowCents = parseOptionalUsdToCents(below)
    if (aboveCents === 'invalid' || belowCents === 'invalid') {
      toast.error('Enter positive USD amounts for the price targets.', 'Price alert')
      return
    }
    if (aboveCents == null && belowCents == null) {
      toast.error('Set an above or below target first.', 'Price alert')
      return
    }
    if (aboveCents != null && belowCents != null && aboveCents <= belowCents) {
      toast.error('The above target must be higher than the below target.', 'Price alert')
      return
    }
    setAlert.mutate(
      { sku, aboveCents, belowCents },
      {
        onSuccess: () => {
          toast.success('Price target saved. You will get an inbox alert when it crosses.', 'Price alert')
          setOpen(false)
        },
        onError: (error) => toast.error(errorMessage(error), 'Price alert failed'),
      },
    )
  }

  const clear = () => {
    if (removeAlert.isPending) {
      return
    }
    removeAlert.mutate(sku, {
      onSuccess: () => {
        toast.info('Price target removed.', 'Price alert')
        setOpen(false)
      },
      onError: (error) => toast.error(errorMessage(error), 'Could not remove price alert'),
    })
  }

  return (
    <div className="relative inline-flex flex-col items-start gap-1.5" data-tour="price-alert">
      <button
        type="button"
        aria-expanded={open}
        aria-label={`Price alert for ${itemName}${existing ? ' (target set)' : ''}`}
        onClick={() => setOpen((value) => !value)}
        className={cn(
          'inline-flex h-9 items-center gap-1.5 rounded-full border px-3 text-xs font-medium transition-colors',
          existing
            ? 'border-lavender-dim/50 bg-lavender-dim/12 text-lavender-dim'
            : 'border-line bg-black/35 text-text2 hover:border-lavender-dim/45 hover:text-lavender',
        )}
      >
        <BellRing className="size-3.5" aria-hidden />
        {existing ? 'Price target set' : 'Price alert'}
      </button>
      {open && (
        <form
          onSubmit={submit}
          className="z-30 w-64 space-y-2.5 rounded-card border border-line-strong bg-menu p-3 shadow-pop"
          aria-label="Price alert targets"
        >
          <p className="text-[10px] leading-relaxed text-text3">
            Get a notification when the Market mid or Vault reference crosses your target.
          </p>
          <label className="block text-[10px] font-medium tracking-wide text-text3 uppercase">
            Alert above (USD)
            <input
              type="text"
              inputMode="decimal"
              value={above}
              onChange={(event) => setAbove(event.target.value)}
              placeholder="e.g. 45.00"
              className="num mt-1 h-8 w-full rounded-control border border-line bg-canvas/70 px-2 text-xs text-text outline-none focus:border-purple/60"
            />
          </label>
          <label className="block text-[10px] font-medium tracking-wide text-text3 uppercase">
            Alert below (USD)
            <input
              type="text"
              inputMode="decimal"
              value={below}
              onChange={(event) => setBelow(event.target.value)}
              placeholder="e.g. 25.00"
              className="num mt-1 h-8 w-full rounded-control border border-line bg-canvas/70 px-2 text-xs text-text outline-none focus:border-purple/60"
            />
          </label>
          {existing && (
            <p className="num text-[10px] text-lavender-dim">
              Active: {existing.above_cents != null ? `above ${formatUsd(existing.above_cents)}` : ''}
              {existing.above_cents != null && existing.below_cents != null ? ' · ' : ''}
              {existing.below_cents != null ? `below ${formatUsd(existing.below_cents)}` : ''}
            </p>
          )}
          <div className="flex items-center gap-1.5">
            <Button type="submit" size="sm" variant="secondary" loading={setAlert.isPending}>
              Save target
            </Button>
            {existing && (
              <Button
                type="button"
                size="sm"
                variant="ghost"
                loading={removeAlert.isPending}
                onClick={clear}
                leftIcon={<Trash2 className="size-3" aria-hidden />}
              >
                Remove
              </Button>
            )}
          </div>
        </form>
      )}
    </div>
  )
}
