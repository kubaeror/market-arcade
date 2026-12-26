import { Eraser, ListChecks } from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { Button } from '../ui/Button'

export interface InventoryPickerToolbarProps {
  onSelectAll: () => void
  onClear: () => void
  selectLabel?: string
  selectDisabled?: boolean
  clearDisabled?: boolean
  selectedCount?: number
  totalCount?: number
  selectedValueCents?: number
  disabled?: boolean
  className?: string
  testId?: string
}

/**
 * Consistent Select all / Clear control shared by every inventory picker
 * (§6.5): scope-aware label, disabled when nothing is selectable, and a
 * uniform count/value readout using shared USD formatting.
 */
export function InventoryPickerToolbar({
  onSelectAll,
  onClear,
  selectLabel = 'Select all',
  selectDisabled = false,
  clearDisabled = false,
  selectedCount,
  totalCount,
  selectedValueCents,
  disabled = false,
  className,
  testId = 'inventory-picker-toolbar',
}: InventoryPickerToolbarProps) {
  return (
    <div
      data-testid={testId}
      className={cn('flex flex-wrap items-center justify-between gap-2', className)}
    >
      {selectedCount != null && (
        <span className="num text-micro text-text3" aria-live="polite">
          <span className="font-semibold text-text">{selectedCount}</span> selected
          {totalCount != null && (
            <>
              {' '}
              of <span className="font-semibold text-text">{totalCount}</span>
            </>
          )}
          {selectedValueCents != null && (
            <>
              {' · '}
              <span className="font-medium text-lavender">{formatUsd(selectedValueCents)}</span>
            </>
          )}
        </span>
      )}
      <div className="flex flex-wrap items-center gap-1.5">
        <Button
          variant="secondary"
          size="xs"
          onClick={onSelectAll}
          disabled={disabled || selectDisabled}
          leftIcon={<ListChecks className="size-3" aria-hidden />}
        >
          {selectLabel}
        </Button>
        <Button
          variant="ghost"
          size="xs"
          onClick={onClear}
          disabled={disabled || clearDisabled}
          leftIcon={<Eraser className="size-3" aria-hidden />}
        >
          Clear
        </Button>
      </div>
    </div>
  )
}
