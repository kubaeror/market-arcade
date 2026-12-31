import type { MarketItemSummary } from '../../api/types'
import type { AutoBuyFormState } from '../../lib/autoBuy'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { InlineEmpty } from '../ui/States'
import { SearchInput } from '../ui/SearchInput'
import { SegmentedControl } from '../ui/Tabs'

export function AutoBuyTargetPicker({
  form,
  targetLabel,
  search,
  onSearchChange,
  debouncedSearch,
  searching,
  results,
  baseOptions,
  onChooseSku,
  onChooseBase,
  patch,
}: {
  form: AutoBuyFormState
  targetLabel: string
  search: string
  onSearchChange: (value: string) => void
  debouncedSearch: string
  searching: boolean
  results: MarketItemSummary[]
  baseOptions: Map<string, string>
  onChooseSku: (item: MarketItemSummary) => void
  onChooseBase: (baseId: string, baseName: string) => void
  patch: (value: Partial<AutoBuyFormState>) => void
}) {
  return (
    <div className="rounded-control border border-line bg-canvas/40 p-2.5">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <span className="text-micro tracking-wide text-text3 uppercase">Target</span>
        <SegmentedControl
          ariaLabel="Target type"
          value={form.selectorMode}
          onChange={(selectorMode) => patch({ selectorMode })}
          items={[
            { id: 'sku', label: 'Exact SKU' },
            { id: 'base', label: 'Base item (all variants)' },
          ]}
          segmentAppearance="control"
        />
      </div>
      <p className="mt-2 text-xs font-medium text-text" aria-live="polite">
        {targetLabel ? targetLabel : 'No target selected yet'}
      </p>
      {form.selectorMode === 'sku' && form.sku && (
        <p className="mt-0.5 text-micro text-text3">Exact variant match</p>
      )}
      {form.selectorMode === 'base' && form.baseId && (
        <p className="mt-0.5 text-micro text-text3">Every wear/edition variant of this base</p>
      )}
      <div className="mt-2">
        <SearchInput
          value={search}
          onChange={onSearchChange}
          inputSize="sm"
          aria-label={
            form.selectorMode === 'sku'
              ? 'Search SKU to target'
              : 'Search base item to target'
          }
          placeholder={
            form.selectorMode === 'sku'
              ? 'Search a skin, sticker or item name…'
              : 'Search a base item name…'
          }
        />
      </div>
      {debouncedSearch.length >= 2 && (
        <div className="mt-2 max-h-44 space-y-1 overflow-y-auto" role="listbox" aria-label="Target search results">
          {searching && results.length === 0 ? (
            <InlineEmpty>Searching…</InlineEmpty>
          ) : results.length === 0 ? (
            <InlineEmpty>No matching items.</InlineEmpty>
          ) : form.selectorMode === 'sku' ? (
            results.map((item) => {
              const name = itemDisplayName({
                name: item.name,
                base_name: item.base_name,
                sku: item.sku,
              })
              const selected = form.sku === item.sku
              return (
                <button
                  key={item.sku}
                  type="button"
                  role="option"
                  aria-selected={selected}
                  onClick={() => onChooseSku(item)}
                  className="flex w-full items-center justify-between gap-2 rounded-control border border-transparent px-2 py-1.5 text-left text-xs text-text2 hover:border-lavender/30 hover:bg-lavender/10"
                >
                  <span className="min-w-0 truncate">{name}</span>
                  <span className="shrink-0 text-micro text-text3">
                    {item.best_ask_cents != null ? `ask ${formatUsd(item.best_ask_cents)}` : 'no ask'}
                  </span>
                </button>
              )
            })
          ) : (
            [...baseOptions.entries()].map(([baseId, baseName]) => (
              <button
                key={baseId}
                type="button"
                role="option"
                aria-selected={form.baseId === baseId}
                onClick={() => onChooseBase(baseId, baseName)}
                className="flex w-full items-center justify-between gap-2 rounded-control border border-transparent px-2 py-1.5 text-left text-xs text-text2 hover:border-lavender/30 hover:bg-lavender/10"
              >
                <span className="min-w-0 truncate">{baseName}</span>
                <span className="shrink-0 text-micro text-text3">all variants</span>
              </button>
            ))
          )}
        </div>
      )}
    </div>
  )
}
