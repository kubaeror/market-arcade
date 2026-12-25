import { History, SlidersHorizontal, Wallet } from 'lucide-react'

import { PageHeader } from '../layout/PageHeader'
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
    <PageHeader
      title="Trade"
      eyebrow="CS.MONEY trade workspace"
      subtitle="Swap inventory against partners, firms and local profiles with live quotes and escrow."
      badges={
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
      }
      actions={
        <>
          <Button
            variant="secondary"
            size="xs"
            onClick={onOpenInventory}
            leftIcon={<Wallet className="size-3.5" aria-hidden />}
            className="xl:hidden"
          >
            Your inventory ({inventoryCount})
          </Button>
          <Button
            variant="secondary"
            size="xs"
            onClick={onOpenFilters}
            leftIcon={<SlidersHorizontal className="size-3.5" aria-hidden />}
            className="lg:hidden"
          >
            Filters{activeFilterCount > 0 ? ` (${activeFilterCount})` : ''}
          </Button>
        </>
      }
    />
  )
}
