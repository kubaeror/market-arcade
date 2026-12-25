import { useEffect, useRef, useState, type CSSProperties, type ReactNode, type Ref } from 'react'
import { SlidersHorizontal, Wallet } from 'lucide-react'

import { Button } from '../ui/Button'
import { Drawer } from '../ui/Drawer'
import { FilterDrawer } from '../ui/Filters'

export interface TradeWorkspaceHeaderControls {
  inventoryCount: number
  activeFilterCount: number
  onOpenInventory: () => void
  onOpenFilters: () => void
}

export interface TradeWorkspaceFrameProps {
  inventoryCount: number
  activeFilterCount: number
  renderHeader?: (controls: TradeWorkspaceHeaderControls) => ReactNode
  offerBar: (barRef: Ref<HTMLElement>) => ReactNode
  banner?: ReactNode
  inventoryPanel: ReactNode
  filterPanel: ReactNode
  toolbar: ReactNode
  chips?: ReactNode
  extra?: ReactNode
  results: ReactNode
  overlays?: ReactNode
  filterDrawerTitle?: string
  filterDrawerSubtitle?: string
  filterDrawerTotal?: number
  filterDrawerTotalLabel?: string
  onResetFilters: () => void
}

function TradeMobileActions({
  inventoryCount,
  activeFilterCount,
  onOpenInventory,
  onOpenFilters,
}: TradeWorkspaceHeaderControls) {
  return (
    <div className="flex flex-wrap items-center gap-2" data-testid="trade-mobile-actions">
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
    </div>
  )
}

/** Shared CS.MONEY workspace layout shell used by partner and Vault Shop trade modes. */
export function TradeWorkspaceFrame({
  inventoryCount,
  activeFilterCount,
  renderHeader,
  offerBar,
  banner,
  inventoryPanel,
  filterPanel,
  toolbar,
  chips,
  extra,
  results,
  overlays,
  filterDrawerTitle = 'Trade filters',
  filterDrawerSubtitle = 'Live Trade filters synced with the URL',
  filterDrawerTotal,
  filterDrawerTotalLabel = 'items',
  onResetFilters,
}: TradeWorkspaceFrameProps) {
  const [inventoryOpen, setInventoryOpen] = useState(false)
  const [filtersOpen, setFiltersOpen] = useState(false)
  const offerBarRef = useRef<HTMLElement>(null)
  const [offerBarHeight, setOfferBarHeight] = useState<number | null>(null)

  useEffect(() => {
    const bar = offerBarRef.current
    if (!bar) {
      return
    }
    const measure = () => {
      const height = Math.ceil(bar.getBoundingClientRect().height)
      if (height > 0) {
        setOfferBarHeight(height)
      }
    }
    measure()
    if (typeof ResizeObserver === 'undefined') {
      return
    }
    const observer = new ResizeObserver(measure)
    observer.observe(bar)
    return () => observer.disconnect()
  }, [])

  const headerControls: TradeWorkspaceHeaderControls = {
    inventoryCount,
    activeFilterCount,
    onOpenInventory: () => setInventoryOpen(true),
    onOpenFilters: () => setFiltersOpen(true),
  }

  return (
    <div
      className="min-w-0 space-y-3"
      data-testid="trade-shell"
      style={
        offerBarHeight != null
          ? ({ '--trade-offer-bar-height': `${offerBarHeight}px` } as CSSProperties)
          : undefined
      }
    >
      {renderHeader ? renderHeader(headerControls) : <TradeMobileActions {...headerControls} />}

      {offerBar(offerBarRef)}
      {banner}

      <div
        className="grid gap-3 lg:grid-cols-[248px_minmax(0,1fr)] xl:grid-cols-[260px_248px_minmax(0,1fr)]"
        data-testid="trade-workspace-grid"
      >
        <aside className="hidden xl:block" aria-label="Your inventory">
          <div className="sticky top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] overflow-y-auto rounded-panel border border-line bg-surface p-3">
            {inventoryPanel}
          </div>
        </aside>

        <aside className="hidden lg:block" aria-label="Trade filters">
          <div className="sticky top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] overflow-y-auto rounded-panel border border-line bg-surface p-3.5">
            {filterPanel}
          </div>
        </aside>

        <div className="min-w-0 space-y-2.5">
          {toolbar}
          {chips}
          {extra}
          {results}
        </div>
      </div>

      <Drawer
        open={inventoryOpen}
        onClose={() => setInventoryOpen(false)}
        side="left"
        width="sm"
        title="Your inventory"
      >
        {inventoryPanel}
      </Drawer>
      <FilterDrawer
        open={filtersOpen}
        onClose={() => setFiltersOpen(false)}
        title={filterDrawerTitle}
        subtitle={filterDrawerSubtitle}
        total={filterDrawerTotal}
        totalLabel={filterDrawerTotalLabel}
        onReset={onResetFilters}
      >
        {filterPanel}
      </FilterDrawer>

      {overlays}
    </div>
  )
}
