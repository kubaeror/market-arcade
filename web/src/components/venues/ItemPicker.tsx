import { useMemo, useState } from 'react'
import { Check, PackageOpen } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { wearText } from '../../lib/enumLabels'
import { formatFloatMicro, formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  filterInventoryItems,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import { NON_TRADABLE_REASON, filterTradableItems } from '../../lib/tradability'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { EmptyState } from '../ui/States'

export interface ItemPickerProps {
  items: InventoryItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
  emptyTitle?: string
  emptyDescription?: string
  heightClass?: string
  disabledReason?: string
  excludedNonTradableCount?: number
}

/**
 * Inventory picker used across secondary venues: toggle unique instances and
 * set partial stack quantities with search. Locked/listed items are filtered
 * by the caller; all values shown are server FVM fields.
 */
export function ItemPicker({
  items,
  selection,
  onChange,
  emptyTitle = 'No available items',
  emptyDescription = 'Unlock or acquire items to add them to this trade.',
  heightClass = 'max-h-[420px]',
  disabledReason,
  excludedNonTradableCount = 0,
}: ItemPickerProps) {
  const [query, setQuery] = useState('')
  const tradableItems = useMemo(() => filterTradableItems(items), [items])
  const hiddenNonTradable = Math.max(
    excludedNonTradableCount,
    items.length - tradableItems.length,
  )
  const filtered = useMemo(
    () => filterInventoryItems(tradableItems, query),
    [tradableItems, query],
  )

  if (tradableItems.length === 0) {
    return (
      <EmptyState
        title={hiddenNonTradable > 0 ? 'No tradable items available' : emptyTitle}
        description={
          disabledReason ??
          (hiddenNonTradable > 0
            ? `${NON_TRADABLE_REASON} Non-tradable items stay owned in your inventory but cannot be selected for trades.`
            : emptyDescription)
        }
        icon={<PackageOpen className="size-5" />}
        className="py-8"
      />
    )
  }

  return (
    <div className="space-y-2.5">
      {hiddenNonTradable > 0 && (
        <p
          role="note"
          className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[10px] leading-relaxed text-text3"
        >
          {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} hidden — keys and
          collectible medals/trophies cannot be traded.
        </p>
      )}
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder="Search your inventory…"
        inputSize="sm"
      />
      <div className={cn('space-y-1.5 overflow-y-auto pr-1', heightClass)}>
        {filtered.length === 0 ? (
          <p className="py-6 text-center text-xs text-text3">No items match “{query}”.</p>
        ) : (
          filtered.map((item) => {
            const instanceId = item.instance_id ?? item.id
            const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })
            const isInstance = item.kind === 'instance'
            const selectedInstance = isInstance && selection.instances.includes(instanceId)
            const stackLine = !isInstance ? selection.stacks.find((line) => line.sku === item.sku) : undefined
            const stackQty = stackLine?.qty ?? 0
            const rowSelected = isInstance ? selectedInstance : stackQty > 0
            return (
              <div
                key={item.id}
                className={cn(
                  'rounded-[10px] border bg-bg/50 transition-colors',
                  rowSelected ? 'border-lavender-dim/40 bg-lavender-dim/6' : 'border-line hover:border-line-strong',
                )}
              >
                <div className="flex items-center gap-2.5 p-2">
                  {isInstance ? (
                    <button
                      type="button"
                      aria-pressed={selectedInstance}
                      aria-label={`${selectedInstance ? 'Remove' : 'Add'} ${displayName}`}
                      onClick={() => onChange(toggleSelectionInstance(selection, instanceId))}
                      className={cn(
                        'relative flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-lg border',
                        selectedInstance ? 'border-lavender-dim' : 'border-line',
                      )}
                      style={{ background: `radial-gradient(circle at 50% 30%, ${item.rarity_color}30, #16141d 80%)` }}
                    >
                      <ItemImage image={item.image} alt={displayName} className="size-full p-1" />
                      {selectedInstance && (
                        <span className="absolute inset-0 flex items-center justify-center bg-lavender-dim/35">
                          <Check className="size-4 text-white" aria-hidden />
                        </span>
                      )}
                    </button>
                  ) : (
                    <div
                      className="relative flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                      style={{ background: `radial-gradient(circle at 50% 30%, ${item.rarity_color}30, #16141d 80%)` }}
                    >
                      <ItemImage image={item.image} alt={displayName} className="size-full p-1" />
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-display text-xs font-semibold text-text" title={displayName}>
                      {displayName}
                    </p>
                    <div className="mt-1 flex flex-wrap items-center gap-1">
                      <RarityPill
                        label={item.rarity_name}
                        color={item.rarity_color}
                        className="px-1.5 py-0 text-[9px]"
                      />
                      {isInstance ? (
                        <>
                          {item.wear && (
                            <Badge tone="outline" className="px-1.5 py-0 text-[9px]">
                              {wearText(item.wear)}
                            </Badge>
                          )}
                          {item.float_micro != null && (
                            <span className="num text-[10px] text-text3">{formatFloatMicro(item.float_micro)}</span>
                          )}
                        </>
                      ) : (
                        <span className="num text-[10px] text-text3">×{formatQty(item.qty)} in stack</span>
                      )}
                    </div>
                  </div>
                  <div className="shrink-0 text-right">
                    <p className="num text-xs font-semibold text-text">{formatUsd(item.unit_value_cents)}</p>
                    <p className="text-[9px] tracking-wide text-text3 uppercase">FVM</p>
                  </div>
                </div>
                {!isInstance && (
                  <div className="flex items-center justify-between gap-2 border-t border-line/70 px-2 py-1.5">
                    <span className="text-[10px] text-text3">
                      {stackQty > 0 ? `${stackQty} selected` : 'Pick quantity'}
                    </span>
                    <QuantityStepper
                      value={stackQty}
                      min={0}
                      max={item.qty}
                      onChange={(next) =>
                        onChange(setSelectionStackQty(selection, item.sku, next, item.qty))
                      }
                      label={`${displayName} quantity`}
                      className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
                    />
                  </div>
                )}
              </div>
            )
          })
        )}
      </div>
    </div>
  )
}
