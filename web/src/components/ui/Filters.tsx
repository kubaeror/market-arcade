import { useState, type ReactNode } from 'react'
import { ChevronDown, RotateCcw, SlidersHorizontal, X } from 'lucide-react'

import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { centsToInput, parseUsdToCents } from '../../lib/format'
import { Button } from './Button'
import { Drawer } from './Drawer'
import { IconButton } from './IconButton'

/** Shared labelled filter field wrapper (micro-label + control). */
export function FilterField({
  label,
  hint,
  children,
  className,
}: {
  label: ReactNode
  hint?: ReactNode
  children: ReactNode
  className?: string
}) {
  return (
    <label className={cn('block min-w-0', className)}>
      <span className="mb-1 block text-micro tracking-wide text-text3">{label}</span>
      {children}
      {hint && <span className="mt-1 block text-micro leading-snug text-text3">{hint}</span>}
    </label>
  )
}

/** Shared container for stacked filter fields. */
export function FilterControls({
  children,
  className,
}: {
  children: ReactNode
  className?: string
}) {
  return <div className={cn('space-y-2.5', className)}>{children}</div>
}

export function PriceField({
  label,
  cents,
  onCommit,
}: {
  label: string
  cents: string
  onCommit: (cents: string) => void
}) {
  const [draft, setDraft] = useState(cents ? centsToInput(Number(cents)) : '')
  useResetOnChange(cents, () => {
    setDraft(cents ? centsToInput(Number(cents)) : '')
  })

  const commit = () => {
    if (draft.trim() === '') {
      onCommit('')
      return
    }
    const parsed = parseUsdToCents(draft)
    if (parsed != null) {
      onCommit(String(parsed))
    } else {
      // Blank clears the filter; invalid or zero input (shared parser rejects
      // `$0` and extra precision/scientific notation) restores the current value.
      setDraft(cents ? centsToInput(Number(cents)) : '')
    }
  }

  return (
    <FilterField label={label}>
      <div className="relative">
        <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">
          $
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={draft}
          placeholder="0.00"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          aria-label={label}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2 pl-6 text-xs text-text outline-none focus:border-purple/60"
        />
      </div>
    </FilterField>
  )
}

function formatFloatMicro(micro: string): string {
  if (!micro) {
    return ''
  }
  const value = Number(micro) / 1_000_000
  return Number.isFinite(value) ? String(value) : ''
}

export function FloatField({
  label,
  micro,
  onCommit,
}: {
  label: string
  micro: string
  onCommit: (micro: string) => void
}) {
  const [draft, setDraft] = useState(() => formatFloatMicro(micro))
  useResetOnChange(micro, () => {
    setDraft(formatFloatMicro(micro))
  })

  const commit = () => {
    const trimmed = draft.trim()
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0 && value <= 1) {
      onCommit(String(Math.round(value * 1_000_000)))
    } else {
      setDraft(formatFloatMicro(micro))
    }
  }

  return (
    <FilterField label={label}>
      <input
        type="text"
        inputMode="decimal"
        value={draft}
        placeholder="0.0000"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            commit()
            event.currentTarget.blur()
          }
        }}
        aria-label={label}
        className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60"
      />
    </FilterField>
  )
}

export function DiscountField({
  label,
  bps,
  onCommit,
}: {
  label: string
  bps: string
  onCommit: (bps: string) => void
}) {
  const [draft, setDraft] = useState(bps ? String(Number(bps) / 100) : '')
  useResetOnChange(bps, () => {
    setDraft(bps ? String(Number(bps) / 100) : '')
  })

  const commit = () => {
    const trimmed = draft.trim().replace(/[%\s]/g, '')
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0) {
      onCommit(String(Math.round(value * 100)))
    } else {
      setDraft(bps ? String(Number(bps) / 100) : '')
    }
  }

  return (
    <FilterField label={label}>
      <div className="relative">
        <input
          type="text"
          inputMode="decimal"
          value={draft}
          placeholder="Any"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          aria-label={label}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-5 pl-2 text-xs text-text outline-none focus:border-purple/60"
        />
        <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-xs text-text3">
          %
        </span>
      </div>
    </FilterField>
  )
}

export function ToggleRow({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  label: string
  hint?: string
}) {
  return (
    <label className="flex cursor-pointer items-start gap-2.5 rounded-control px-1 py-1.5 transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-4 shrink-0 accent-purple"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-micro leading-snug text-text3">{hint}</span>}
      </span>
    </label>
  )
}

export interface FacetOption {
  value: string
  label: string
  count?: number
  color?: string
}

/** Count-bearing facet checkbox used by dense Market/Vault/Trade filter lists. */
export function FacetCheckbox({
  label,
  checked,
  onChange,
  count,
  color,
  disabled = false,
  className,
}: {
  label: string
  checked: boolean
  onChange: (checked: boolean) => void
  count?: number
  color?: string
  disabled?: boolean
  className?: string
}) {
  return (
    <label
      className={cn(
        'flex cursor-pointer items-center gap-2 rounded-control px-1.5 py-1 text-xs transition-colors hover:bg-white/[0.04]',
        disabled && 'cursor-not-allowed opacity-50',
        className,
      )}
    >
      <input
        type="checkbox"
        checked={checked}
        disabled={disabled}
        onChange={(event) => onChange(event.target.checked)}
        className="size-4 shrink-0 accent-purple"
      />
      {color && (
        <span
          className="size-2 shrink-0 rounded-full border border-white/20"
          style={{ backgroundColor: color }}
          aria-hidden
        />
      )}
      <span className="min-w-0 flex-1 truncate text-text2">{label}</span>
      {count != null && <span className="num shrink-0 text-micro text-text3">{count}</span>}
    </label>
  )
}

export function FacetCheckboxGroup({
  options,
  selected,
  onToggle,
  maxHeightClass = 'max-h-44',
  emptyLabel = 'No options available',
  ariaLabel,
}: {
  options: FacetOption[]
  selected: (value: string) => boolean
  onToggle: (value: string, checked: boolean) => void
  maxHeightClass?: string
  emptyLabel?: string
  ariaLabel?: string
}) {
  if (options.length === 0) {
    return <p className="px-1.5 py-1 text-micro text-text3">{emptyLabel}</p>
  }
  return (
    <div
      role="group"
      aria-label={ariaLabel}
      className={cn('space-y-0.5 overflow-y-auto pr-0.5', maxHeightClass)}
    >
      {options.map((option) => (
        <FacetCheckbox
          key={option.value}
          label={option.label}
          checked={selected(option.value)}
          count={option.count}
          color={option.color}
          onChange={(checked) => onToggle(option.value, checked)}
        />
      ))}
    </div>
  )
}

export function FilterSection({
  title,
  defaultOpen = false,
  count,
  children,
}: {
  title: string
  defaultOpen?: boolean
  count?: number
  children: ReactNode
}) {
  return (
    <details open={defaultOpen} className="group border-b border-line/70 py-1.5 last:border-b-0">
      <summary className="flex cursor-pointer list-none items-center justify-between rounded-md px-0.5 py-1 text-micro font-semibold tracking-wide text-text2 uppercase select-none hover:text-text [&::-webkit-details-marker]:hidden">
        <span className="flex items-center gap-1.5">
          {title}
          {count != null && count > 0 && (
            <span className="num rounded-full bg-purple/20 px-1.5 text-micro leading-4 font-semibold text-lavender">
              {count}
            </span>
          )}
        </span>
        <ChevronDown
          className="size-3.5 text-text3 transition-transform group-open:rotate-180"
          aria-hidden
        />
      </summary>
      <div className="pt-1.5 pb-1">{children}</div>
    </details>
  )
}

export interface FilterChipItem {
  key: string
  label: string
  onRemove: () => void
}

/** Shared active-filter chip row used by every venue toolbar. */
export function FilterChips({
  chips,
  label = 'Active',
  onClearAll,
  className,
}: {
  chips: FilterChipItem[]
  label?: string
  onClearAll?: () => void
  className?: string
}) {
  if (chips.length === 0) {
    return null
  }
  return (
    <div className={cn('flex flex-wrap items-center gap-1.5', className)}>
      <span className="micro-label text-text3">{label}</span>
      {chips.map((chip) => (
        <span
          key={chip.key}
          className="chip-active inline-flex items-center gap-1 rounded-full border py-0.5 pr-1 pl-2 text-micro"
        >
          {chip.label}
          <IconButton
            label={`Clear filter ${chip.label}`}
            size="xs"
            tone="ghost"
            className="text-current hover:bg-white/10"
            onClick={chip.onRemove}
          >
            <X className="size-3" aria-hidden />
          </IconButton>
        </span>
      ))}
      {onClearAll && chips.length > 0 && (
        <button
          type="button"
          onClick={onClearAll}
          className="text-micro font-medium text-text3 transition-colors hover:text-lavender"
        >
          Clear all
        </button>
      )}
    </div>
  )
}

/**
 * Shared filter drawer shell: bottom sheet on mobile/tablet, footer with one
 * Reset + apply action pair so every venue presents the same controls.
 */
export function FilterDrawer({
  open,
  onClose,
  title,
  subtitle = 'Filters apply live and stay synced with the URL',
  total,
  totalLabel = 'results',
  showCount = true,
  onReset,
  resetLabel = 'Reset',
  applyLabel,
  children,
  footerNote,
}: {
  open: boolean
  onClose: () => void
  title: string
  subtitle?: string
  total?: number
  totalLabel?: string
  showCount?: boolean
  onReset: () => void
  resetLabel?: string
  applyLabel?: string
  children: ReactNode
  footerNote?: string
}) {
  const countText = total != null ? ` ${total.toLocaleString('en-US')} ${totalLabel}` : ''
  return (
    <Drawer
      open={open}
      onClose={onClose}
      side="bottom"
      title={
        <span className="flex items-center gap-2">
          <SlidersHorizontal className="size-4 text-lavender" aria-hidden /> {title}
        </span>
      }
      subtitle={subtitle}
      bodyClassName="pb-2"
      footer={
        <div className="space-y-1.5">
          <div className="flex gap-2">
            <Button
              variant="secondary"
              fullWidth
              onClick={onReset}
              leftIcon={<RotateCcw className="size-4" aria-hidden />}
            >
              {resetLabel}
            </Button>
            <Button variant="primary" fullWidth onClick={onClose}>
              {applyLabel ?? (showCount ? `Show${countText || ' results'}` : 'Apply filters')}
            </Button>
          </div>
          {footerNote && <p className="text-center text-micro text-text3">{footerNote}</p>}
        </div>
      }
    >
      {children}
    </Drawer>
  )
}

/** Shared sticky filter rail wrapper aligned to the shell header token. */
export function FilterSidebar({
  children,
  ariaLabel = 'Filters',
  className,
}: {
  children: ReactNode
  ariaLabel?: string
  className?: string
}) {
  return (
    <aside className={cn('hidden w-[250px] shrink-0 lg:block', className)} aria-label={ariaLabel}>
      <div className="sticky top-[var(--shell-sticky-top)] max-h-[calc(100vh-var(--shell-sticky-top)-16px)] overflow-y-auto rounded-panel border border-line bg-surface p-3.5">
        {children}
      </div>
    </aside>
  )
}
