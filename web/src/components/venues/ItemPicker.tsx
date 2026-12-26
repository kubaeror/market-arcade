import { useMemo, useState } from 'react'
import { PackageOpen, Search } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { wearText } from '../../lib/enumLabels'
import { floatDisplayText } from '../../lib/floatView'
import { formatQty, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  clearSelection,
  filterInventoryItems,
  selectionUnitCount,
  setSelectionStackQty,
  toggleSelectionInstance,
  type ItemSelection,
} from '../../lib/items'
import type { GroupSelectionMode } from '../../lib/grouping'
import {
  selectAllEligibleInventory,
  selectAllScopeLabel,
  selectionValueCents,
} from '../../lib/pickerSelection'
import { NON_TRADABLE_REASON, filterTradableItems } from '../../lib/tradability'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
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
  excludedNonTradableCount?: number
  worldTimeMs?: number
  /** Optional selection caps enforced by Select all (positions/units). */
  maxPositions?: number
  maxUnits?: number
  selectionMode?: GroupSelectionMode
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
  excludedNonTradableCount = 0,
  worldTimeMs = 0,
  maxPositions,
  maxUnits,
  selectionMode = 'give',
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
  const hasFilter = query.trim().length > 0
  const selectable = useMemo(
    () => selectAllEligibleInventory(filtered, { mode: selectionMode, nowMs: worldTimeMs }),
    [filtered, selectionMode, worldTimeMs],
  )
  const selectableUnits = selectionUnitCount(selectable)
  const selectedUnits = selectionUnitCount(selection)
  const selectedValueCents = useMemo(
    () => selectionValueCents(selection, tradableItems),
    [selection, tradableItems],
  )
  const capBlocksAll =
    (maxPositions != null && maxPositions <= 0) || (maxUnits != null && maxUnits <= 0)
  const selectAllDisabled = capBlocksAll || selectableUnits === 0

  if (tradableItems.length === 0) {
    return (
      <EmptyState
        title={hiddenNonTradable > 0 ? 'No tradable items available' : emptyTitle}
        description={
          hiddenNonTradable > 0
            ? `${NON_TRADABLE_REASON} Non-tradable items stay owned in your inventory but cannot be selected for trades.`
            : disabledReason ?? emptyDescription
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
          className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-micro leading-relaxed text-text3"
        >
          {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} hidden — keys,
          collectibles and souvenir-only stickers cannot be traded.
        </p>
      )}
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder="Search your inventory…"
        inputSize="sm"
      />
      <InventoryPickerToolbar
        onSelectAll={() =>
          onChange(
            selectAllEligibleInventory(filtered, {
              mode: selectionMode,
              maxPositions,
              maxUnits,
              nowMs: worldTimeMs,
            }),
          )
        }
        onClear={() => onChange(clearSelection())}
        selectLabel={selectAllScopeLabel(hasFilter)}
        selectDisabled={selectAllDisabled}
        clearDisabled={selectedUnits === 0}
        selectedCount={selectedUnits}
        totalCount={selectableUnits}
        selectedValueCents={selectedValueCents}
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
            const lockLabel = lockShortLabel(item, worldTimeMs)
            const lockTitle = lockAriaLabel(item, worldTimeMs) ?? undefined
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
                    {lockLabel && (
                      <Badge tone="outline" title={lockTitle} aria-label={lockTitle}>
                        {lockLabel}
                      </Badge>
                    )}
                    {isInstance ? (
                      <>
                        {item.wear && (
                          <Badge tone="outline" className="px-1.5 py-0 text-micro">
                            {wearText(item.wear)}
                          </Badge>
                        )}
                        {floatDisplayText({
                          floatless: item.floatless,
                          float_micro: item.float_micro,
                        }) && (
                          <span className="num text-micro text-text3">
                            {floatDisplayText({
                              floatless: item.floatless,
                              float_micro: item.float_micro,
                            })}
                          </span>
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
