import { useMemo, useState } from 'react'
import { PackageOpen, Search } from 'lucide-react'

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
import { Badge, RarityPill } from '../ui/Badge'
import { ItemRow } from '../ui/ItemRow'
import { SearchInput } from '../ui/SearchInput'
import { EmptyState, InlineEmpty } from '../ui/States'

export interface ItemPickerProps {
  items: InventoryItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
  emptyTitle?: string
  emptyDescription?: string
  heightClass?: string
  disabledReason?: string
}

/**
 * Compact inventory picker shared by secondary venues: toggles unique
 * instances and sets partial stack quantities through the shared ItemRow.
 * Locked/listed items are filtered by the caller; values are server FVM.
 */
export function ItemPicker({
  items,
  selection,
  onChange,
  emptyTitle = 'No available items',
  emptyDescription = 'Unlock or acquire items to add them to this trade.',
  heightClass = 'max-h-[420px]',
  disabledReason,
}: ItemPickerProps) {
  const [query, setQuery] = useState('')
  const filtered = useMemo(() => filterInventoryItems(items, query), [items, query])

  if (items.length === 0) {
    return (
      <EmptyState
        title={emptyTitle}
        description={disabledReason ?? emptyDescription}
        icon={<PackageOpen className="size-5" />}
        className="py-8"
      />
    )
  }

  return (
    <div className="space-y-2.5">
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder="Search your inventory…"
        inputSize="sm"
      />
      <div className={cn('space-y-1.5 overflow-y-auto pr-1', heightClass)}>
        {filtered.length === 0 ? (
          <InlineEmpty
            icon={<Search className="size-3.5" aria-hidden />}
            action={
              <button
                type="button"
                className="text-micro font-semibold text-lavender hover:underline"
                onClick={() => setQuery('')}
              >
                Reset search
              </button>
            }
          >
            No items match “{query}”.
          </InlineEmpty>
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
              <ItemRow
                key={item.id}
                label={displayName}
                image={item.image}
                rarityColor={item.rarity_color}
                toggleable={isInstance}
                selected={rowSelected}
                onToggle={
                  isInstance ? () => onChange(toggleSelectionInstance(selection, instanceId)) : undefined
                }
                meta={
                  <>
                    <RarityPill
                      label={item.rarity_name}
                      color={item.rarity_color}
                      className="px-1.5 py-0 text-micro"
                    />
                    {isInstance ? (
                      <>
                        {item.wear && (
                          <Badge tone="outline" className="px-1.5 py-0 text-micro">
                            {wearText(item.wear)}
                          </Badge>
                        )}
                        {item.float_micro != null && (
                          <span className="num text-micro text-text3">{formatFloatMicro(item.float_micro)}</span>
                        )}
                      </>
                    ) : (
                      <span className="num text-micro text-text3">×{formatQty(item.qty)} in stack</span>
                    )}
                  </>
                }
                price={formatUsd(item.unit_value_cents)}
                priceLabel="FVM"
                stackQty={stackQty}
                maxQty={item.qty}
                onStackQtyChange={
                  isInstance
                    ? undefined
                    : (next) => onChange(setSelectionStackQty(selection, item.sku, next, item.qty))
                }
                quantityLabel={`${displayName} quantity`}
              />
            )
          })
        )}
      </div>
    </div>
  )
}
