import { ArrowDownToLine, ArrowUpFromLine } from 'lucide-react'

import type { OrderSide } from '../../../api/types'
import { cn } from '../../../lib/cn'
import { formatFloatMicro, formatUsd } from '../../../lib/format'
import { InventoryPickerToolbar } from '../../inventory/InventoryPickerToolbar'
import { Badge } from '../../ui/Badge'
import { SkeletonRows } from '../../ui/Skeleton'
import type { OwnedInstance } from './useOwnedInventory'
import { shortRef } from '../../../lib/actorLabels'
import { formatTechnicalIdTag } from '../../../lib/exportSanitize'

export function FieldError({ message }: { message?: string }) {
  if (!message) {
    return null
  }
  return (
    <p role="alert" className="mt-1 text-[11px] text-loss">
      {message}
    </p>
  )
}

export function PriceInput({
  label,
  value,
  onChange,
  error,
  hint,
  disabled,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  error?: string
  hint?: string
  disabled?: boolean
}) {
  return (
    <label className="block">
      <span className="mb-1 flex items-center justify-between text-[11px] font-medium text-text2">
        {label}
        {hint && <span className="text-[10px] font-normal text-text3">{hint}</span>}
      </span>
      <div className="relative">
        <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">
          $
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={value}
          disabled={disabled}
          onChange={(event) => onChange(event.target.value)}
          aria-label={label}
          aria-invalid={Boolean(error)}
          placeholder="0.00"
          className={cn(
            'num h-10 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none transition-colors placeholder:text-text3 disabled:opacity-50',
            error ? 'border-loss/60' : 'border-line focus:border-purple/60',
          )}
        />
      </div>
      <FieldError message={error} />
    </label>
  )
}

export function TextField({
  label,
  value,
  onChange,
  error,
  hint,
  placeholder,
  inputMode = 'text',
  disabled,
}: {
  label: string
  value: string
  onChange: (value: string) => void
  error?: string
  hint?: string
  placeholder?: string
  inputMode?: 'numeric' | 'text' | 'decimal'
  disabled?: boolean
}) {
  return (
    <label className="block">
      <span className="mb-1 flex items-center justify-between text-[11px] font-medium text-text2">
        {label}
        {hint && <span className="text-[10px] font-normal text-text3">{hint}</span>}
      </span>
      <input
        type="text"
        inputMode={inputMode}
        value={value}
        disabled={disabled}
        placeholder={placeholder}
        aria-label={label}
        aria-invalid={Boolean(error)}
        onChange={(event) => onChange(event.target.value)}
        className={cn(
          'num h-10 w-full rounded-control border bg-bg/70 px-3 text-sm text-text outline-none transition-colors placeholder:text-text3 disabled:opacity-50',
          error ? 'border-loss/60' : 'border-line focus:border-purple/60',
        )}
      />
      <FieldError message={error} />
    </label>
  )
}

export function SideToggle({
  side,
  onChange,
  disabled,
}: {
  side: OrderSide
  onChange: (side: OrderSide) => void
  disabled?: boolean
}) {
  return (
    <div
      role="group"
      aria-label="Order side"
      className="grid grid-cols-2 gap-1 rounded-control border border-line bg-bg/60 p-1"
    >
      {(['buy', 'sell'] as OrderSide[]).map((option) => {
        const active = side === option
        return (
          <button
            key={option}
            type="button"
            aria-pressed={active}
            disabled={disabled}
            onClick={() => onChange(option)}
            className={cn(
              'inline-flex h-8 items-center justify-center gap-1.5 rounded-lg font-display text-xs font-semibold transition-all',
              active
                ? option === 'buy'
                  ? 'bg-profit/16 text-profit shadow-[inset_0_0_0_1px_rgba(38,255,133,0.35)]'
                  : 'bg-loss/16 text-loss shadow-[inset_0_0_0_1px_rgba(240,95,117,0.35)]'
                : 'text-text3 hover:text-text2',
            )}
          >
            {option === 'buy' ? (
              <ArrowDownToLine className="size-3.5" aria-hidden />
            ) : (
              <ArrowUpFromLine className="size-3.5" aria-hidden />
            )}
            {option === 'buy' ? 'Buy' : 'Sell'}
          </button>
        )
      })}
    </div>
  )
}

export function OwnedInstancesPicker({
  instances,
  selectedIds,
  onChange,
  loading,
  error,
  isError,
  onRetry,
}: {
  instances: OwnedInstance[]
  selectedIds: string[]
  onChange: (ids: string[]) => void
  loading: boolean
  error?: unknown
  isError?: boolean
  onRetry?: () => void
}) {
  const selected = new Set(selectedIds)
  if (loading) {
    return <SkeletonRows rows={2} label="Loading owned instances…" />
  }
  if (isError) {
    return (
      <div className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-[11px] text-loss">
        Could not load your inventory.{' '}
        {onRetry && (
          <button type="button" onClick={onRetry} className="font-semibold underline">
            Retry
          </button>
        )}
      </div>
    )
  }
  if (instances.length === 0) {
    return (
      <p className="rounded-control border border-dashed border-line px-3 py-2.5 text-[11px] text-text3">
        You don&apos;t own any instances of this item yet.
      </p>
    )
  }
  const toggle = (id: string) => {
    const next = new Set(selected)
    if (next.has(id)) {
      next.delete(id)
    } else {
      next.add(id)
    }
    onChange([...next])
  }
  const eligible = instances.filter((instance) => !instance.locked)
  const selectedEligible = eligible.filter((instance) => selected.has(instance.id))
  const selectedValueCents = selectedEligible.reduce(
    (sum, instance) => sum + instance.valueCents,
    0,
  )
  return (
    <div>
      <div className="mb-1 flex items-center justify-between gap-2">
        <span className="text-[11px] font-medium text-text2">Pick owned instances</span>
        <InventoryPickerToolbar
          className="flex-1 justify-end"
          onSelectAll={() => onChange(eligible.map((instance) => instance.id))}
          onClear={() => onChange([])}
          selectLabel="Select all"
          selectDisabled={eligible.length === 0}
          clearDisabled={selectedIds.length === 0}
          selectedCount={selectedEligible.length}
          totalCount={eligible.length}
          selectedValueCents={selectedValueCents}
        />
      </div>
      <div className="max-h-36 space-y-1 overflow-y-auto rounded-control border border-line bg-bg/50 p-1.5">
        {instances.map((instance) => (
          <label
            key={instance.id}
            className={cn(
              'flex cursor-pointer items-center gap-2 rounded-lg px-2 py-1.5 text-[11px] transition-colors',
              instance.locked ? 'cursor-not-allowed opacity-50' : 'hover:bg-white/5',
              selected.has(instance.id) && 'bg-purple/15',
            )}
          >
            <input
              type="checkbox"
              checked={selected.has(instance.id)}
              disabled={instance.locked}
              title={instance.blockedReason ?? undefined}
              aria-label={`${instance.name ?? 'Owned item'} (instance ${shortRef(instance.id)})${
                instance.blockedReason ? ` (${instance.blockedReason})` : ''
              }`}
              onChange={() => toggle(instance.id)}
              className="size-3.5 accent-purple"
            />
            <span
              className="num min-w-0 flex-1 truncate text-text2"
              title={`${formatTechnicalIdTag(instance.id)} · instance ${shortRef(instance.id)}`}
            >
              {instance.wearName ?? 'Variant'} · float {formatFloatMicro(instance.floatMicro)}
            </span>
            <span className="num shrink-0 text-text">{formatUsd(instance.valueCents)}</span>
            {instance.lockLabel && (
              <Badge
                tone={instance.locked ? 'warn' : 'outline'}
                title={instance.blockedReason ?? instance.lockAriaLabel ?? undefined}
              >
                {instance.locked ? instance.lockLabel : `${instance.lockLabel} (Market ok)`}
              </Badge>
            )}
            {!instance.lockLabel && instance.status === 'listed' && (
              <Badge tone="warn">Listed</Badge>
            )}
          </label>
        ))}
      </div>
      {error != null && (
        <p className="mt-1 text-[10px] text-text3">Inventory selection may be stale.</p>
      )}
    </div>
  )
}

export {
  LadderPreviewSummary,
  Metric,
  MetricGrid,
  OrderPreviewSummary,
  PreviewSection,
  SellAvailabilityHint,
} from './TicketPreviewParts'
