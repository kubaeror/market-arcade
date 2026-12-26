import { useMemo, useState } from 'react'
import { PackageOpen, Search } from 'lucide-react'

import type { QuietCounterpartyItem } from '../../api/types'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { wearText } from '../../lib/enumLabels'
import { floatDisplayText } from '../../lib/floatView'
import { formatQty, formatUsd } from '../../lib/format'
import { setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemRow } from '../ui/ItemRow'
import { SearchInput } from '../ui/SearchInput'
import { EmptyState, InlineEmpty } from '../ui/States'

export interface QuietReceivePickerProps {
  items: QuietCounterpartyItem[]
  selection: ItemSelection
  onChange: (next: ItemSelection) => void
}

/** Pick items to receive from a Quiet counterparty's private book. */
export function QuietReceivePicker({ items, selection, onChange }: QuietReceivePickerProps) {
  const [query, setQuery] = useState('')
  const skus = useMemo(() => items.map((item) => item.sku), [items])
  const lookup = useSkuLookup(skus)
  const filtered = useMemo(() => {
    const needle = query.trim().toLowerCase()
    if (!needle) {
      return items
    }
    return items.filter((item) => {
      const name = itemDisplayName({
        name: item.display_name ?? lookup.get(item.sku)?.name,
        sku: item.sku,
      })
      return `${name} ${item.wear ?? ''} ${item.edition ?? ''}`.toLowerCase().includes(needle)
    })
  }, [items, query, lookup])

  if (items.length === 0) {
    return (
      <EmptyState
        icon={<PackageOpen className="size-5" />}
        title="No private inventory"
        description="This counterparty has no items available on Vault/Trade in its private book right now."
        className="py-8"
      />
    )
  }

  return (
    <div className="space-y-2.5">
      <SearchInput
        value={query}
        onChange={setQuery}
        placeholder="Search counterparty items…"
        inputSize="sm"
      />
      <div className="max-h-[340px] space-y-1.5 overflow-y-auto pr-1">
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
            const isInstance = item.kind === 'instance'
            const instanceId = item.instance_id ?? ''
            const selectedInstance = isInstance && selection.instances.includes(instanceId)
            const stackQty = !isInstance
              ? selection.stacks.find((line) => line.sku === item.sku)?.qty ?? 0
              : 0
            const active = isInstance ? selectedInstance : stackQty > 0
            const detail = lookup.get(item.sku)
            const label = itemDisplayName({
              name: item.display_name ?? detail?.name,
              sku: item.sku,
            })
            return (
              <ItemRow
                key={`${item.kind}:${item.instance_id ?? item.sku}`}
                label={label}
                image={detail?.image}
                rarityColor={detail?.rarity_color}
                toggleable={isInstance}
                selected={active}
                onToggle={
                  isInstance ? () => onChange(toggleSelectionInstance(selection, instanceId)) : undefined
                }
                meta={
                  <>
                    {detail && (
                      <RarityPill
                        label={detail.rarity_name}
                        color={detail.rarity_color}
                        className="px-1.5 py-0 text-micro"
                      />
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
                      <span className="num text-micro text-text3">×{formatQty(item.qty)} available</span>
                    )}
                  </>
                }
                price={formatUsd(item.fvm_cents)}
                priceLabel="FVM / unit"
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
