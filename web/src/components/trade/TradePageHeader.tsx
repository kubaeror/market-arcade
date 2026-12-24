import { History, SlidersHorizontal, Wallet } from 'lucide-react'

import { Button } from '../ui/Button'
import { PageNav } from '../ui/Tabs'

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
        <PageNav
          ariaLabel="Trade sections"
          items={[
            { id: 'trade', label: 'Trade', active: true },
            {
              id: 'sell',
              label: 'Sell',
              onClick: () => window.dispatchEvent(new Event('vault:open-instant-sell')),
            },
            {
              id: 'history',
              label: (
                <>
                  <History className="size-3" aria-hidden /> History
                </>
              ),
              href: '/exchange?tab=history',
            },
            {
              id: 'all-desks',
              label: 'All desks',
              href: '/exchange',
            },
          ]}
        />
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
