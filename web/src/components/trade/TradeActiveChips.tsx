import { RotateCcw, SlidersHorizontal, X } from 'lucide-react'

import type { TradeFilters } from '../../lib/tradeFilters'
import type { TradeChip } from '../../pages/trade/tradeChips'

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
    <div className="flex flex-wrap items-center gap-1.5" aria-label="Active filters">
      <span className="flex items-center gap-1 text-[11px] text-text3">
        <SlidersHorizontal className="size-3" aria-hidden /> {activeCount} active
      </span>
      {chips.map((chip) => (
        <button
          key={chip.key}
          type="button"
          onClick={() => onClear({ ...chip.clear, page: 1 })}
          className="inline-flex items-center gap-1 rounded-full border border-purple/35 bg-purple/12 px-2 py-0.5 text-[10px] text-lavender transition-colors hover:bg-purple/25"
          aria-label={`Remove filter ${chip.label}`}
        >
          {chip.label}
          <X className="size-2.5" aria-hidden />
        </button>
      ))}
      <button
        type="button"
        onClick={onReset}
        className="inline-flex items-center gap-1 text-[11px] font-semibold text-lavender hover:underline"
      >
        <RotateCcw className="size-3" aria-hidden /> Reset
      </button>
    </div>
  )
}
