import { cn } from '../../lib/cn'

export interface VaultQtySliderProps {
  value: number
  max: number
  onChange: (value: number) => void
  label: string
  disabled?: boolean
  className?: string
  /** Test-id prefix; defaults to the historical Vault identifiers. */
  testIdPrefix?: string
}

/**
 * Compact Vault card/list quantity control: range input plus a numeric `×N`
 * readout, shown only for bulk-purchasable SKUs with max > 1.
 */
export function VaultQtySlider({
  value,
  max,
  onChange,
  label,
  disabled = false,
  className,
  testIdPrefix = 'vault-qty',
}: VaultQtySliderProps) {
  const safeMax = Math.max(1, Math.floor(max))
  const clamped = Math.min(safeMax, Math.max(1, Math.round(value)))
  return (
    <div
      data-testid={`${testIdPrefix}-control`}
      className={cn(
        'mt-1.5 flex items-center gap-2 rounded-control border border-line bg-bg/45 px-2 py-1',
        disabled && 'opacity-50',
        className,
      )}
    >
      <input
        type="range"
        min={1}
        max={safeMax}
        step={1}
        value={clamped}
        disabled={disabled}
        aria-label={`${label} quantity slider`}
        data-testid={`${testIdPrefix}-slider`}
        onChange={(event) => onChange(Number(event.target.value))}
        className="h-1.5 min-w-0 flex-1 accent-purple"
      />
      <span
        data-testid={`${testIdPrefix}-readout`}
        className="num min-w-[2.25rem] text-right text-micro font-semibold text-lavender"
        aria-live="polite"
      >
        ×{clamped}
      </span>
    </div>
  )
}
