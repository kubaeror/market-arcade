import { Check, Search } from 'lucide-react'

import type { MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { SearchInput } from '../ui/SearchInput'
import { InlineError } from '../ui/States'
import { editionText, wearText } from '../../lib/enumLabels'

/** Wanted ad step 1: exact-SKU or base-item catalog picker. */
export function WantedTargetSection({
  targetMode,
  onTargetModeChange,
  query,
  onQueryChange,
  debounced,
  selectedSku,
  onSkuChange,
  selectedBaseId,
  selectedBaseName,
  onBaseChange,
  onWearChange,
  onEditionChange,
  results,
  baseOptions,
  searchLoading,
  searchError,
  touched,
  criteriaError,
}: {
  targetMode: 'sku' | 'base'
  onTargetModeChange: (mode: 'sku' | 'base') => void
  query: string
  onQueryChange: (value: string) => void
  debounced: string
  selectedSku: MarketItemSummary | null
  onSkuChange: (item: MarketItemSummary | null) => void
  selectedBaseId: string | null
  selectedBaseName: string
  onBaseChange: (baseId: string | null, baseName: string) => void
  onWearChange: (value: string) => void
  onEditionChange: (value: string) => void
  results: MarketItemSummary[]
  baseOptions: MarketItemSummary[]
  searchLoading: boolean
  searchError: unknown
  touched: boolean
  criteriaError: string | null
}) {
  return (
    <section className="space-y-2.5">
      <div className="flex items-center justify-between">
        <h3 className="micro-label text-text3">1 · Match target</h3>
        <div className="flex gap-1 rounded-lg border border-line bg-bg/60 p-0.5">
          {(['sku', 'base'] as const).map((mode) => (
            <button
              key={mode}
              type="button"
              onClick={() => onTargetModeChange(mode)}
              className={cn(
                'rounded-md px-2.5 py-1 text-[11px] font-semibold transition-colors',
                targetMode === mode ? 'bg-raised2 text-text' : 'text-text3 hover:text-text2',
              )}
            >
              {mode === 'sku' ? 'Exact SKU' : 'Base item (any variant)'}
            </button>
          ))}
        </div>
      </div>
      <SearchInput
        value={query}
        onChange={onQueryChange}
        placeholder="Search catalog by name, weapon or collection (min 2 chars)…"
      />
      {selectedSku && targetMode === 'sku' && (
        <div className="flex items-center gap-2 rounded-control border border-lavender-dim/30 bg-lavender-dim/6 px-3 py-2 text-xs">
          <Check className="size-3.5 text-lavender-dim" aria-hidden />
          <span className="min-w-0 flex-1 truncate font-semibold text-text" title={itemDisplayName({ name: selectedSku.name, sku: selectedSku.sku })}>
            {itemDisplayName({ name: selectedSku.name, sku: selectedSku.sku })}
          </span>
          <Badge tone="lavender-dim" title={selectedSku.sku}>
            {selectedSku.wear_name ?? itemDisplayName({ name: selectedSku.name, sku: selectedSku.sku })}
          </Badge>
          <button type="button" className="text-[11px] text-text3 underline" onClick={() => onSkuChange(null)}>
            Change
          </button>
        </div>
      )}
      {selectedBaseId && targetMode === 'base' && (
        <div className="flex items-center gap-2 rounded-control border border-lavender-dim/30 bg-lavender-dim/6 px-3 py-2 text-xs">
          <Check className="size-3.5 text-lavender-dim" aria-hidden />
          <span className="min-w-0 flex-1 truncate font-semibold text-text">{selectedBaseName}</span>
          <Badge tone="lavender-dim">Any wear / edition</Badge>
          <button
            type="button"
            className="text-[11px] text-text3 underline"
            onClick={() => {
              onBaseChange(null, '')
            }}
          >
            Change
          </button>
        </div>
      )}
      {debounced.length >= 2 && (
        <div className="max-h-[190px] space-y-1 overflow-y-auto rounded-xl border border-line bg-bg/50 p-1.5">
          {searchLoading ? (
            <p className="p-3 text-center text-xs text-text3">Searching catalog…</p>
          ) : searchError != null ? (
            <InlineError error={searchError} />
          ) : (targetMode === 'sku' ? results : baseOptions).length === 0 ? (
            <p className="flex items-center justify-center gap-1.5 p-3 text-center text-xs text-text3">
              <Search className="size-3.5" aria-hidden /> No catalog items match “{debounced}”.
            </p>
          ) : targetMode === 'sku' ? (
            results.map((item) => (
              <button
                key={item.sku}
                type="button"
                onClick={() => {
                  onSkuChange(item)
                  onBaseChange(null, '')
                  if (item.wear) onWearChange(item.wear)
                  if (item.edition) onEditionChange(item.edition)
                }}
                className={cn(
                  'flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/5',
                  selectedSku?.sku === item.sku && 'bg-lavender-dim/8',
                )}
              >
                <span className="min-w-0">
                  <span className="block truncate text-xs font-semibold text-text" title={itemDisplayName({ name: item.name, sku: item.sku })}>
                    {itemDisplayName({ name: item.name, sku: item.sku })}
                  </span>
                  <span className="block truncate text-[10px] text-text3">
                    {item.wear_name ?? wearText(item.wear) ?? 'Stackable'}
                    {item.edition && item.edition !== 'normal' ? ` · ${editionText(item.edition)}` : ''} · FVM{' '}
                    {formatUsd(item.fvm_cents)}
                  </span>
                </span>
                <span
                  className="size-2.5 shrink-0 rounded-full"
                  style={{ backgroundColor: item.rarity_color }}
                  aria-hidden
                />
              </button>
            ))
          ) : (
            baseOptions.map((item) => (
              <button
                key={item.base_id}
                type="button"
                onClick={() => {
                  onBaseChange(item.base_id, item.base_name)
                  onSkuChange(null)
                }}
                className={cn(
                  'flex w-full items-center justify-between gap-3 rounded-lg px-2.5 py-2 text-left transition-colors hover:bg-white/5',
                  selectedBaseId === item.base_id && 'bg-lavender-dim/8',
                )}
              >
                <span className="min-w-0">
                  <span className="block truncate text-xs font-semibold text-text" title={itemDisplayName({ name: item.base_name, sku: item.base_id })}>
                    {itemDisplayName({ name: item.base_name, sku: item.base_id })}
                  </span>
                  <span className="block truncate text-[10px] text-text3">
                    {item.category_name} · {item.rarity_name}
                  </span>
                </span>
                <Badge tone="outline">Base</Badge>
              </button>
            ))
          )}
        </div>
      )}
      {touched && criteriaError && <p className="text-[11px] text-loss">{criteriaError}</p>}
    </section>
  )
}
