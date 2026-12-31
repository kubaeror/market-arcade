import { ChevronDown, ChevronUp } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import {
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import {
  expandGroup,
  ownedItemRef,
  type ItemGroup,
} from '../../lib/grouping'
import { isItemTradable } from '../../lib/tradability'
import { cardFromInventoryItem, type TradeCardData } from '../../lib/trade'
import { QuantityStepper } from '../ui/QuantityControls'
import { TradeItemCard } from './TradeItemCard'
import { isInventoryCardAvailable, replaceGroupInstances } from './tradeInventoryModel'

interface TradeInventoryGroupCardProps {
  group: ItemGroup<InventoryItem>
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
  worldTimeMs: number
  favorites?: Set<string>
  onToggleFavorite?: (sku: string) => void
  onInspect?: (cards: TradeCardData[], index: number) => void
  bulkMode: boolean
  expanded: boolean
  toggleExpanded: (sku: string) => void
  selectGroup: (group: ItemGroup<InventoryItem>, qty: number) => void
  inspectCards: TradeCardData[]
  filteredItems: InventoryItem[]
}

export function TradeInventoryGroupCard({
  group,
  selection,
  onChange,
  worldTimeMs,
  favorites,
  onToggleFavorite,
  onInspect,
  bulkMode,
  expanded,
  toggleExpanded,
  selectGroup,
  inspectCards,
  filteredItems,
}: TradeInventoryGroupCardProps) {
  const first = group.instances[0] ?? group.items[0]
  if (!first) {
    return null
  }
  const groupIds = group.instances.map(ownedItemRef)
  const selectedCount = groupIds.filter((id) => selection.instances.includes(id)).length
  const available = group.instances.some((item) =>
    isInventoryCardAvailable(item, worldTimeMs),
  )
  const expandedEntries = expanded
    ? expandGroup(group, { nowMs: worldTimeMs })
    : []
  return (
    <div
      data-testid="trade-group-card"
      data-group-sku={group.sku}
      className={cn(!available && 'select-none')}
    >
      <TradeItemCard
        item={cardFromInventoryItem({ ...first, qty: 1 })}
        mode="inventory"
        selected={selectedCount > 0}
        disabled={!available}
        worldTimeMs={worldTimeMs}
        onToggle={() => {
          if (!available) {
            return
          }
          if (selectedCount > 0) {
            onChange(replaceGroupInstances(selection, groupIds, []))
          } else {
            selectGroup(group, group.qty)
          }
        }}
        favorite={Boolean(favorites?.has(first.sku))}
        onToggleFavorite={
          onToggleFavorite ? () => onToggleFavorite(first.sku) : undefined
        }
        onInspect={
          onInspect
            ? () => onInspect(inspectCards, filteredItems.indexOf(first))
            : undefined
        }
        bulkMode={bulkMode}
        badgeText={`×${group.qty}`}
        extraContent={
          <div className="mt-2 space-y-1.5" data-testid="trade-group-controls">
            <div className="flex flex-wrap items-center justify-between gap-1.5">
              <span className="num text-micro text-text3">
                Selected{' '}
                <span className="font-semibold text-text">{selectedCount}</span> of{' '}
                <span className="font-semibold text-text">{group.qty}</span>
              </span>
              <button
                type="button"
                onClick={() => toggleExpanded(group.sku)}
                aria-expanded={expanded}
                aria-label={`${expanded ? 'Hide' : 'Show'} ${group.qty} instances of ${group.displayName}`}
                className="inline-flex items-center gap-1 rounded-md border border-line bg-raised/70 px-1.5 py-0.75 text-micro font-medium text-text2 transition-colors hover:border-lavender/45 hover:text-lavender"
              >
                {expanded ? (
                  <ChevronUp className="size-3" aria-hidden />
                ) : (
                  <ChevronDown className="size-3" aria-hidden />
                )}
                {expanded ? 'Hide instances' : 'Show instances'}
              </button>
            </div>
            {selectedCount > 0 && (
              <div className="border-t border-line/70 pt-1.5">
                <p className="num mb-1 text-micro text-text3" data-testid="trade-selected-qty">
                  Selected {selectedCount} of {group.qty}
                </p>
                <QuantityStepper
                  value={selectedCount}
                  min={1}
                  max={group.qty}
                  onChange={(qty) => selectGroup(group, qty)}
                  label={`${group.displayName} quantity`}
                  showSlider={group.qty > 10}
                  quickMax={false}
                  className="[&_button]:size-6 [&_button]:rounded-md [&_input]:h-6 [&_input]:w-9 [&_input]:text-body-lg"
                />
              </div>
            )}
            {expanded && (
              <div
                className="space-y-1 border-t border-line/70 pt-1.5"
                data-testid="trade-group-instances"
              >
                {expandedEntries.map((entry, index) => {
                  const ref = ownedItemRef(entry.item)
                  const eligible =
                    isInventoryCardAvailable(entry.item, worldTimeMs) &&
                    isItemTradable(entry.item)
                  const checked = selection.instances.includes(ref)
                  const floatText =
                    entry.floatMicro != null ? formatFloatMicro(entry.floatMicro) : null
                  const variant = [
                    wearLabel(entry.item.wear),
                    editionLabel(entry.item.edition),
                  ]
                    .filter(Boolean)
                    .join(' · ')
                  return (
                    <label
                      key={ref}
                      data-testid="trade-group-instance-row"
                      data-instance-id={ref}
                      className={cn(
                        'flex cursor-pointer items-center gap-2 rounded-md border px-2 py-1 text-micro transition-colors',
                        checked
                          ? 'border-lavender/45 bg-lavender/[0.06]'
                          : 'border-line/80 bg-bg/40',
                        !eligible && 'cursor-not-allowed opacity-55',
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        disabled={!eligible}
                        onChange={() => {
                          if (!eligible) {
                            return
                          }
                          onChange(toggleSelectionInstance(selection, ref))
                        }}
                        aria-label={`Select ${group.displayName} instance ${
                          floatText ?? index + 1
                        }`}
                        className="size-3.5 shrink-0 accent-lavender"
                      />
                      <span className="num w-[54px] shrink-0 font-semibold text-text">
                        {floatText ?? '—'}
                      </span>
                      <span className="min-w-0 flex-1 truncate text-text2">
                        {variant || '—'}
                      </span>
                      <span className="num shrink-0 text-text">
                        {formatUsd(entry.unitValueCents)}
                      </span>
                    </label>
                  )
                })}
              </div>
            )}
          </div>
        }
      />
    </div>
  )
}
