import { useMemo, useState } from 'react'
import { PackageOpen } from 'lucide-react'

import type { QuietCounterpartyItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { wearText } from '../../lib/enumLabels'
import { formatFloatMicro, formatQty, formatUsd } from '../../lib/format'
import { setSelectionStackQty, toggleSelectionInstance, type ItemSelection } from '../../lib/items'
import { itemDisplayName } from '../../lib/skuDisplay'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { Badge, RarityPill } from '../ui/Badge'
import { QuantityStepper } from '../ui/QuantityControls'
import { SearchInput } from '../ui/SearchInput'
import { EmptyState } from '../ui/States'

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
      const name = itemDisplayName({ name: lookup.get(item.sku)?.name, sku: item.sku })
      return `${name} ${item.wear ?? ''} ${item.edition ?? ''}`.toLowerCase().includes(needle)
    })
  }, [items, query, lookup])

  if (items.length === 0) {
    return (
      <EmptyState
        icon={<PackageOpen className="size-5" />}
        title="No private inventory"
        description="This counterparty has no unlocked items in its private book right now."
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
          <p className="py-5 text-center text-xs text-text3">No items match “{query}”.</p>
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
            return (
              <div
                key={`${item.kind}:${item.instance_id ?? item.sku}`}
                className={cn(
                  'rounded-[10px] border bg-bg/50 transition-colors',
                  active ? 'border-lavender/40 bg-lavender/6' : 'border-line hover:border-line-strong',
                )}
              >
                <div className="flex items-center gap-2.5 p-2">
                  {isInstance ? (
                    <button
                      type="button"
                      aria-pressed={selectedInstance}
                      onClick={() => onChange(toggleSelectionInstance(selection, instanceId))}
                      className={cn(
                        'size-8 shrink-0 rounded-lg border text-[10px] font-semibold transition-colors',
                        selectedInstance ? 'border-lavender bg-lavender/20 text-lavender' : 'border-line bg-raised text-text3',
                      )}
                    >
                      {selectedInstance ? '✓' : 'ID'}
                    </button>
                  ) : (
                    <span className="flex size-8 shrink-0 items-center justify-center rounded-lg border border-line bg-raised text-[9px] text-text3">
                      ×N
                    </span>
                  )}
                  <div className="min-w-0 flex-1">
                    <p className="truncate font-display text-xs font-semibold text-text" title={label}>
                      {label}
                    </p>
                    <div className="mt-0.5 flex flex-wrap items-center gap-1">
                      {detail && (
                        <RarityPill
                          label={detail.rarity_name}
                          color={detail.rarity_color}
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
                        </>
                      ) : (
                        <span className="num text-[10px] text-text3">×{formatQty(item.qty)} available</span>
                      )}
                    </div>
                  </div>
                  <div className="shrink-0 text-right">
                    <p className="num text-xs font-semibold text-text">{formatUsd(item.fvm_cents)}</p>
                    <p className="text-[9px] tracking-wide text-text3 uppercase">FVM / unit</p>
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
