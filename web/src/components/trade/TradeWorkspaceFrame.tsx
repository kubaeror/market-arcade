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
      >
        Your inventory ({inventoryCount})
      </Button>
      <Button
        variant="secondary"
        size="xs"
        onClick={onOpenFilters}
        leftIcon={<SlidersHorizontal className="size-3.5" aria-hidden />}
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
        className="grid gap-3 lg:grid-cols-2"
        data-testid="trade-workspace-grid"
      >
        <section
          className="hidden min-w-0 rounded-panel border border-line bg-surface p-3 lg:sticky lg:top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] lg:block lg:max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] lg:overflow-y-auto"
          aria-label="Your inventory"
        >
          {inventoryPanel}
        </section>

        <div className="min-w-0 space-y-2.5 rounded-panel border border-line bg-surface p-3.5 lg:sticky lg:top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)] lg:max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)] lg:overflow-y-auto">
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
