import { useMemo, useState } from 'react'
import { PackageOpen } from 'lucide-react'

import type { PartnerInventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatFloatMicro, formatQty, formatUsd } from '../../lib/format'
import { setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { patternTierLabel, wearText } from '../../lib/enumLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { filterTradableItems } from '../../lib/tradability'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { EmptyState } from '../ui/States'

export interface PartnerReceivePickerProps {
  items: PartnerInventoryItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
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
      const key = item.sku.split(/[-_]/)[0] ?? item.sku
      if (!unique.has(key)) {
        unique.set(key, key.charAt(0).toUpperCase() + key.slice(1))
      }
    }
    return [...unique.entries()].map(([value, label]) => ({ value, label }))
  }, [tradableItems])

  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    return tradableItems.filter((item) => {
      if (kind !== 'all' && item.kind !== kind) {
        return false
      }
      if (category !== 'all' && !item.sku.startsWith(category)) {
        return false
      }
      if (!needle) {
        return true
      }
      const name = itemDisplayName({ name: lookup.get(item.sku)?.name, sku: item.sku })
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
        <p role="note" className="rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[10px] text-text3">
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
          <p className="py-6 text-center text-xs text-text3">No partner items match these filters.</p>
        ) : (
          filtered.map((item) => {
            const isInstance = item.kind === 'instance'
            const instanceId = item.instance_id ?? ''
            const selectedInstance = isInstance && selection.instances.includes(instanceId)
            const stackQty =
              !isInstance ? selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0 : 0
            const active = isInstance ? selectedInstance : stackQty > 0
            const detail = lookup.get(item.sku)
            const label = itemDisplayName({ name: detail?.name, sku: item.sku })
            const rarityColor = detail?.rarity_color ?? '#8b8b8b'
            return (
              <div
                key={`${item.kind}:${item.instance_id ?? item.sku}`}
                className={cn(
                  'rounded-[10px] border bg-bg/50 transition-colors',
                  active ? 'border-lavender-dim/40 bg-lavender-dim/6' : 'border-line hover:border-line-strong',
                )}
              >
                <div className="flex items-center gap-2.5 p-2">
                  {isInstance ? (
                    <button
                      type="button"
                      aria-pressed={selectedInstance}
                      aria-label={`${selectedInstance ? 'Remove' : 'Add'} ${label}`}
                      onClick={() => onChange(toggleSelectionInstance(selection, instanceId))}
                      className={cn(
                        'relative flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-lg border',
                        selectedInstance ? 'border-lavender-dim' : 'border-line',
                      )}
                      style={{ background: `radial-gradient(circle at 50% 30%, ${rarityColor}30, #16141d 80%)` }}
                    >
                      <ItemImage image={detail?.image} alt={label} className="size-full p-1" />
                      {selectedInstance && (
                        <span className="absolute inset-x-0 bottom-0 bg-lavender-dim/85 py-0.5 text-center text-[8px] font-bold text-[#100f14]">
                          ADDED
                        </span>
                      )}
                    </button>
                  ) : (
                    <div
                      className="flex size-11 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line"
                      style={{ background: `radial-gradient(circle at 50% 30%, ${rarityColor}30, #16141d 80%)` }}
                    >
                      <ItemImage image={detail?.image} alt={label} className="size-full p-1" />
                    </div>
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-display text-xs font-semibold text-text" title={label}>
                      {label}
                    </p>
                    <div className="mt-1 flex flex-wrap items-center gap-1">
                      {detail && (
                        <RarityPill
                          label={detail.rarity_name}
                          color={rarityColor}
                          className="px-1.5 py-0 text-[9px]"
                        />
                      )}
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
                          {item.pattern_tier && (
                            <Badge tone="lavender-dim" className="px-1.5 py-0 text-[9px]">
                              {patternTierLabel(item.pattern_tier) ?? item.pattern_tier}
                            </Badge>
                          )}
                        </>
                      ) : (
                        <span className="num text-[10px] text-text3">×{formatQty(item.qty)} available</span>
                      )}
                      {item.sticker_count > 0 && (
                        <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                          {item.sticker_count} sticker{item.sticker_count === 1 ? '' : 's'}
                        </Badge>
                      )}
                    </div>
                  </div>
                  <div className="shrink-0 text-right">
                    <p className="num text-xs font-semibold text-text">{formatUsd(item.partner_value_cents)}</p>
                    <p className="text-[9px] tracking-wide text-text3 uppercase">Partner value</p>
                    <p className="num text-[9px] text-text3">FVM {formatUsd(item.fvm_cents)}</p>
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
                      label={`${label} quantity`}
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
