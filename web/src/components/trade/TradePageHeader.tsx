import { Link } from 'react-router-dom'
import { History, SlidersHorizontal, Wallet } from 'lucide-react'

import { Button } from '../ui/Button'

export interface TradePageHeaderProps {
  inventoryCount: number
  activeFilterCount: number
  onOpenInventory: () => void
  onOpenFilters: () => void
}

export function TradePageHeader({
  inventoryCount,
  activeFilterCount,
  onOpenInventory,
  onOpenFilters,
}: TradePageHeaderProps) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-2">
      <div className="flex min-w-0 flex-wrap items-center gap-3">
        <h1 className="font-display text-xl leading-none font-bold tracking-tight text-white">
          Trade
        </h1>
        <nav
          aria-label="Trade sections"
          className="flex items-center gap-1 rounded-full border border-line bg-surface/80 p-0.5"
        >
          <button
            type="button"
            aria-current="page"
            className="rounded-full bg-purple-strong px-3 py-1 text-xs font-semibold text-white"
          >
            Trade
          </button>
          <button
            type="button"
            onClick={() => window.dispatchEvent(new Event('vault:open-instant-sell'))}
            className="rounded-full px-3 py-1 text-xs font-medium text-text2 transition-colors hover:text-white"
          >
            Sell
          </button>
          <Link
            to="/exchange?tab=history"
            className="inline-flex items-center gap-1 rounded-full px-3 py-1 text-xs font-medium text-text2 transition-colors hover:text-white"
          >
            <History className="size-3" aria-hidden /> History
          </Link>
          <Link
            to="/exchange"
            className="rounded-full px-3 py-1 text-[11px] font-medium text-text3 transition-colors hover:text-lavender"
          >
            All desks
          </Link>
        </nav>
      </div>
      <div className="flex items-center gap-1.5">
        <Button
          variant="secondary"
          size="xs"
          onClick={onOpenInventory}
          leftIcon={<Wallet className="size-3.5" />}
          className="xl:hidden"
        >
          Your inventory ({inventoryCount})
        </Button>
        <Button
          variant="secondary"
          size="xs"
          onClick={onOpenFilters}
          leftIcon={<SlidersHorizontal className="size-3.5" />}
          className="lg:hidden"
        >
          Filters{activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
        </Button>
      </div>
    </div>
  )
}
