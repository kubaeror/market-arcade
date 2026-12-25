import type { TradeFilters } from '../../lib/tradeFilters'
import type { TradeChip } from '../../pages/trade/tradeChips'
import { FilterChips } from '../ui/Filters'

export interface TradeActiveChipsProps {
  chips: TradeChip[]
  activeCount: number
  onClear: (patch: Partial<TradeFilters>) => void
  onReset: () => void
}

export function TradeActiveChips({ chips, activeCount, onClear, onReset }: TradeActiveChipsProps) {
  if (chips.length === 0) {
    return null
  }
  return (
    <div aria-label="Active filters">
      <FilterChips
        label={`${activeCount} active`}
        chips={chips.map((chip) => ({
          key: chip.key,
          label: chip.label,
          onRemove: () => onClear({ ...chip.clear, page: 1 }),
        }))}
        onClearAll={onReset}
      />
    </div>
  )
}
