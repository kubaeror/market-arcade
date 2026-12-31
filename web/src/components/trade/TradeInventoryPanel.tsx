import { PackageOpen, Search } from 'lucide-react'

import { cn } from '../../lib/cn'
import { cardFromInventoryItem } from '../../lib/trade'
import {
  setSelectionStackQty,
  toggleSelectionInstance,
} from '../../lib/items'
import { NON_TRADABLE_REASON } from '../../lib/tradability'
import {
  selectAllScopeLabel,
} from '../../lib/pickerSelection'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { SkeletonGrid } from '../ui/Skeleton'
import { EmptyState, InlineEmpty, InlineError } from '../ui/States'
import { TradeItemCard } from './TradeItemCard'
import { TradeInventoryFilters } from './TradeInventoryFilters'
import { TradeInventoryGroupCard } from './TradeInventoryGroupCard'
import { isInventoryCardAvailable } from './tradeInventoryModel'
import {
  useTradeInventoryPanel,
  type TradeInventoryPanelProps,
} from './useTradeInventoryPanel'

export type { TradeInventoryPanelProps }

export function TradeInventoryPanel(props: TradeInventoryPanelProps) {
  const {
    items,
    selection,
    onChange,
    worldTimeMs,
    loading,
    error,
    onRetry,
    favorites,
    onToggleFavorite,
    onInspect,
    bulkMode,
    search,
    setSearch,
    statusFilter,
    setStatusFilter,
    sort,
    setSort,
    expandedSkus,
    hiddenNonTradable,
    tradableItems,
    normalizedItems,
    availableStackQty,
    filteredItems,
    orderedGroups,
    selectedUnits,
    selectedValueCents,
    selectableUnits,
    hasActiveFilter,
    selectAllVisible,
    clearAllSelection,
    toggleExpanded,
    selectGroup,
    inspectCards,
  } = useTradeInventoryPanel(props)

  return (
    <div className="flex min-w-0 flex-col gap-2.5" data-testid="trade-inventory-panel">
      <div className="flex items-baseline justify-between gap-2">
        <h2 className="font-display text-sm font-semibold text-white">
          Your inventory{' '}
          <span className="num text-xs font-normal text-text3">({normalizedItems.length})</span>
        </h2>
        <span className="num text-micro text-text3">{selectedUnits} selected</span>
      </div>
      <InventoryPickerToolbar
        onSelectAll={selectAllVisible}
        onClear={clearAllSelection}
        selectLabel={selectAllScopeLabel(hasActiveFilter)}
        selectDisabled={selectableUnits === 0}
        clearDisabled={selectedUnits === 0}
        selectedCount={selectedUnits}
        totalCount={selectableUnits}
        selectedValueCents={selectedValueCents}
      />
      {hiddenNonTradable > 0 && (
        <p
          role="note"
          className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[10px] leading-relaxed text-text3"
        >
          {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} hidden —{' '}
          {NON_TRADABLE_REASON}
        </p>
      )}
      <TradeInventoryFilters
        search={search}
        setSearch={setSearch}
        statusFilter={statusFilter}
        setStatusFilter={setStatusFilter}
        sort={sort}
        setSort={setSort}
      />

      {loading && items.length === 0 ? (
        <SkeletonGrid count={6} label="Loading your inventory" columnsClassName="grid-cols-2 gap-2" variant="skin" />
      ) : error && items.length === 0 ? (
        <InlineError error={error} onRetry={onRetry} />
      ) : tradableItems.length === 0 ? (
        <EmptyState
          title={hiddenNonTradable > 0 ? 'No tradable inventory' : 'Your inventory is empty'}
          description={
            hiddenNonTradable > 0
              ? `${NON_TRADABLE_REASON} Your items stay owned in Inventory.`
              : 'Buy items on the Market or VAULT730 to start trading.'
          }
          icon={<PackageOpen className="size-5" />}
          className="py-6"
        />
      ) : filteredItems.length === 0 ? (
        <InlineEmpty
          icon={<Search className="size-3.5" aria-hidden />}
          action={
            <button
              type="button"
              className="text-micro font-semibold text-lavender hover:underline"
              onClick={() => {
                setSearch('')
                setStatusFilter('all')
              }}
            >
              Clear inventory filters
            </button>
          }
        >
          No inventory items match this view.
        </InlineEmpty>
      ) : (
        <div className="grid grid-cols-2 gap-2">
          {orderedGroups.map((group) => {
            const stackItem =
              group.stacks.length > 0 && group.instances.length === 0 ? group.stacks[0] : null
            if (stackItem) {
              const maxQty = Math.max(1, availableStackQty.get(stackItem.sku) ?? stackItem.qty)
              const selectedQty = selection.stacks.find((line) => line.sku === stackItem.sku)?.qty ?? 0
              const selected = selectedQty > 0
              const available = isInventoryCardAvailable(stackItem, worldTimeMs)
              return (
                <div key={`stack:${stackItem.id}`} className={cn(!available && 'select-none')}>
                  <TradeItemCard
                    item={cardFromInventoryItem({
                      ...stackItem,
                      qty: Math.max(stackItem.qty, selectedQty),
                    })}
                    mode="inventory"
                    selected={selected}
                    disabled={!available}
                    worldTimeMs={worldTimeMs}
                    onToggle={() => {
                      if (!available) {
                        return
                      }
                      if (selected) {
                        onChange(setSelectionStackQty(selection, stackItem.sku, 0, maxQty))
                      } else {
                        onChange(setSelectionStackQty(selection, stackItem.sku, maxQty, maxQty))
                      }
                    }}
                    onQtyChange={(qty) =>
                      onChange(setSelectionStackQty(selection, stackItem.sku, qty, maxQty))
                    }
                    selectedQty={selectedQty}
                    maxQty={maxQty}
                    favorite={Boolean(favorites?.has(stackItem.sku))}
                    onToggleFavorite={
                      onToggleFavorite ? () => onToggleFavorite(stackItem.sku) : undefined
                    }
                    onInspect={
                      onInspect
                        ? () => onInspect(inspectCards, filteredItems.indexOf(stackItem))
                        : undefined
                    }
                    bulkMode={bulkMode}
                  />
                </div>
              )
            }

            const first = group.instances[0] ?? group.items[0]
            if (!first) {
              return null
            }

            if (group.count === 1) {
              const item = first
              const available = isInventoryCardAvailable(item, worldTimeMs)
              const instanceId = item.instance_id ?? item.id
              const isInstance = item.kind === 'instance'
              const selected = isInstance
                ? selection.instances.includes(instanceId)
                : (selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0) > 0
              const maxQty = isInstance ? 1 : Math.max(1, availableStackQty.get(item.sku) ?? item.qty)
              const selectedQty = isInstance
                ? 1
                : (selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0)
              return (
                <div key={`${item.kind}:${item.id}`} className={cn(!available && 'select-none')}>
                  <TradeItemCard
                    item={cardFromInventoryItem({
                      ...item,
                      qty: isInstance ? 1 : Math.max(item.qty, selectedQty),
                    })}
                    mode="inventory"
                    selected={selected}
                    disabled={!available}
                    worldTimeMs={worldTimeMs}
                    onToggle={() => {
                      if (!available) {
                        return
                      }
                      if (isInstance) {
                        onChange(toggleSelectionInstance(selection, instanceId))
                      } else if (selected) {
                        onChange(setSelectionStackQty(selection, item.sku, 0, maxQty))
                      } else {
                        onChange(setSelectionStackQty(selection, item.sku, maxQty, maxQty))
                      }
                    }}
                    onQtyChange={(qty) =>
                      onChange(setSelectionStackQty(selection, item.sku, qty, maxQty))
                    }
                    selectedQty={selectedQty}
                    maxQty={maxQty}
                    favorite={Boolean(favorites?.has(item.sku))}
                    onToggleFavorite={
                      onToggleFavorite ? () => onToggleFavorite(item.sku) : undefined
                    }
                    onInspect={
                      onInspect
                        ? () => onInspect(inspectCards, filteredItems.indexOf(item))
                        : undefined
                    }
                    bulkMode={bulkMode}
                  />
                </div>
              )
            }

            return (
              <TradeInventoryGroupCard
                key={`group:${group.sku}`}
                group={group}
                selection={selection}
                onChange={onChange}
                worldTimeMs={worldTimeMs}
                favorites={favorites}
                onToggleFavorite={onToggleFavorite}
                onInspect={onInspect}
                bulkMode={bulkMode}
                expanded={expandedSkus.has(group.sku)}
                toggleExpanded={toggleExpanded}
                selectGroup={selectGroup}
                inspectCards={inspectCards}
                filteredItems={filteredItems}
              />
            )
          })}
        </div>
      )}
    </div>
  )
}
