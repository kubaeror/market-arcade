import { useMemo, useState } from 'react'
import { PackageOpen, Search } from 'lucide-react'

import type { PartnerInventoryItem } from '../../api/types'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { patternTierLabel, wearText } from '../../lib/enumLabels'
import { formatFloatMicro, formatQty, formatUsd } from '../../lib/format'
import { setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { itemDisplayName } from '../../lib/skuDisplay'
import { filterTradableItems } from '../../lib/tradability'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemRow } from '../ui/ItemRow'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { EmptyState, InlineEmpty } from '../ui/States'

export interface PartnerReceivePickerProps {
  items: PartnerInventoryItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
}

function categoryKey(item: PartnerInventoryItem, category?: string | null): string {
  return category ?? item.sku.split(/[-_]/)[0] ?? item.sku
}

/** Partner inventory browser for the "You receive" side of the Exchange builder. */
export function PartnerReceivePicker({ items, selection, onChange }: PartnerReceivePickerProps) {
  const [query, setQuery] = useState('')
  const [kind, setKind] = useState('all')
  const [category, setCategory] = useState('all')
  const tradableItems = useMemo(() => filterTradableItems(items), [items])
  const hiddenNonTradable = items.length - tradableItems.length
  const skus = useMemo(() => tradableItems.map((item) => item.sku), [tradableItems])
  const lookup = useSkuLookup(skus)

  const categories = useMemo(() => {
    const unique = new Map<string, string>()
    for (const item of tradableItems) {
      const detail = lookup.get(item.sku)
      const value = categoryKey(item, detail?.category ?? item.category)
      const fallback = item.sku.split(/[-_]/)[0] ?? item.sku
      const label =
        detail?.category_name ??
        item.category_name ??
        (fallback.charAt(0).toUpperCase() + fallback.slice(1))
      if (!unique.has(value)) {
        unique.set(value, label)
      }
    }
    return [...unique.entries()].map(([value, label]) => ({ value, label }))
  }, [tradableItems, lookup])

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return tradableItems.filter((item) => {
      if (kind !== 'all' && item.kind !== kind) {
        return false
      }
      const detail = lookup.get(item.sku)
      if (category !== 'all' && categoryKey(item, detail?.category ?? item.category) !== category) {
        return false
      }
      if (!needle) {
        return true
      }
      const name = itemDisplayName({ name: detail?.name ?? item.name, sku: item.sku })
      return `${name} ${item.wear ?? ''} ${item.edition ?? ''}`.toLowerCase().includes(needle)
    })
  }, [tradableItems, query, kind, category, lookup])

  if (tradableItems.length === 0) {
    return (
      <EmptyState
        title={hiddenNonTradable > 0 ? 'No tradable partner items' : 'Partner inventory is empty'}
        description={
          hiddenNonTradable > 0
            ? 'This partner only has non-tradable items available right now.'
            : 'This partner has no available items to trade right now.'
        }
        icon={<PackageOpen className="size-5" />}
        className="py-8"
      />
    )
  }

  return (
    <div className="space-y-2.5">
      {hiddenNonTradable > 0 && (
        <p role="note" className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-micro text-text3">
          {hiddenNonTradable} non-tradable partner item{hiddenNonTradable === 1 ? '' : 's'} hidden.
        </p>
      )}
      <SearchInput value={query} onChange={setQuery} placeholder="Search partner items…" inputSize="sm" />
      <div className="grid grid-cols-2 gap-2">
        <Select
          value={kind}
          onChange={setKind}
          size="sm"
          aria-label="Filter by item type"
          options={[
            { value: 'all', label: 'All types' },
            { value: 'instance', label: 'Unique instances' },
            { value: 'stack', label: 'Stackables' },
          ]}
        />
        <Select
          value={category}
          onChange={setCategory}
          size="sm"
          aria-label="Filter by category"
          options={[{ value: 'all', label: 'All categories' }, ...categories]}
        />
      </div>
      <div className="max-h-[420px] space-y-1.5 overflow-y-auto pr-1">
        {filtered.length === 0 ? (
          <InlineEmpty
            icon={<Search className="size-3.5" aria-hidden />}
            action={
              <button
                type="button"
                className="text-micro font-semibold text-lavender hover:underline"
                onClick={() => {
                  setQuery('')
                  setKind('all')
                  setCategory('all')
                }}
              >
                Clear filters
              </button>
            }
          >
            No partner items match these filters.
          </InlineEmpty>
        ) : (
          filtered.map((item) => {
            const isInstance = item.kind === 'instance'
            const instanceId = item.instance_id ?? ''
            const selectedInstance = isInstance && selection.instances.includes(instanceId)
            const stackQty = !isInstance
              ? selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
              : 0
            const active = isInstance ? selectedInstance : stackQty > 0
            const detail = lookup.get(item.sku)
            const label = itemDisplayName({ name: detail?.name ?? item.name, sku: item.sku })
            const rarityColor = detail?.rarity_color ?? item.rarity_color ?? null
            const rarityName = detail?.rarity_name ?? item.rarity_name
            return (
              <ItemRow
                key={`${item.kind}:${item.instance_id ?? item.sku}`}
                label={label}
                image={detail?.image ?? item.image}
                rarityColor={rarityColor}
                toggleable={isInstance}
                selected={active}
                onToggle={
                  isInstance ? () => onChange(toggleSelectionInstance(selection, instanceId)) : undefined
                }
                meta={
                  <>
                    {rarityName &&
                      (rarityColor ? (
                        <RarityPill
                          label={rarityName}
                          color={rarityColor}
                          className="px-1.5 py-0 text-micro"
                        />
                      ) : (
                        <Badge tone="outline" className="px-1.5 py-0 text-micro">
                          {rarityName}
                        </Badge>
                      ))}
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
                        {item.pattern_tier && (
                          <Badge tone="info" className="px-1.5 py-0 text-micro">
                            {patternTierLabel(item.pattern_tier) ?? item.pattern_tier}
                          </Badge>
                        )}
                      </>
                    ) : (
                      <span className="num text-micro text-text3">×{formatQty(item.qty)} available</span>
                    )}
                    {item.sticker_count > 0 && (
                      <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                        {item.sticker_count} sticker{item.sticker_count === 1 ? '' : 's'}
                      </Badge>
                    )}
                  </>
                }
                price={formatUsd(item.partner_value_cents)}
                priceLabel="Partner value"
                secondaryPrice={
                  <p className="num text-micro text-text3">FVM {formatUsd(item.fvm_cents)}</p>
                }
                stackQty={stackQty}
                maxQty={item.qty}
                onStackQtyChange={
                  isInstance
                    ? undefined
                    : (next) => onChange(setSelectionStackQty(selection, item.sku, next, item.qty))
                }
                quantityLabel={`${label} quantity`}
              />
            )
          })
        )}
      </div>
    </div>
  )
}
