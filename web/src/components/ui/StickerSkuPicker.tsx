import { useMemo, useState } from 'react'
import { useQuery } from '@tanstack/react-query'
import { X } from 'lucide-react'

import { marketApi } from '../../api/endpoints'
import { queryKeys } from '../../api/queryKeys'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { itemDisplayName, skuDisplayName } from '../../lib/skuDisplay'
import { Button } from './Button'
import { ItemImage } from './ItemImage'
import { SearchInput } from './SearchInput'

/**
 * Searchable sticker picker storing the canonical sticker SKU internally while
 * showing catalog display names/images. Never asks users to type raw slugs.
 */
export function StickerSkuPicker({
  value,
  onChange,
  ariaLabel,
  placeholder = 'Search stickers by name or SKU…',
}: {
  value: string
  onChange: (sku: string) => void
  ariaLabel: string
  placeholder?: string
}) {
  const [query, setQuery] = useState('')
  const debounced = useDebouncedValue(query.trim(), 250)
  const resultsQuery = useQuery({
    queryKey: queryKeys.market.items({
      search: debounced,
      category: 'stickers',
      page: 1,
      per_page: 8,
    }),
    queryFn: () =>
      marketApi.items({
        search: debounced,
        category: 'stickers',
        page: 1,
        per_page: 8,
      }),
    enabled: debounced.length >= 2,
    staleTime: 15_000,
  })
  const lookup = useSkuLookup(value ? [value] : [], undefined, Boolean(value))
  const selected = value ? lookup.get(value) : undefined
  const selectedLabel = value
    ? itemDisplayName({ name: selected?.name, base_name: selected?.base_name, sku: value }) ||
      skuDisplayName(value)
    : ''
  const results = useMemo(() => resultsQuery.data?.items ?? [], [resultsQuery.data?.items])

  return (
    <div className="space-y-1.5">
      {value && (
        <div className="flex items-center gap-2 rounded-control border border-lavender-dim/30 bg-lavender-dim/6 px-2.5 py-1.5 text-xs">
          {selected?.image ? (
            <ItemImage image={selected.image} alt={selectedLabel} className="size-6 shrink-0" />
          ) : null}
          <span className="min-w-0 flex-1 truncate font-medium text-text" title={value}>
            {selectedLabel}
          </span>
          <Button
            type="button"
            variant="ghost"
            size="xs"
            aria-label={`Clear ${ariaLabel}`}
            onClick={() => onChange('')}
            leftIcon={<X className="size-3" />}
          >
            Clear
          </Button>
        </div>
      )}
      <SearchInput
        value={query}
        onChange={setQuery}
        inputSize="sm"
        aria-label={ariaLabel}
        placeholder={placeholder}
      />
      {debounced.length >= 2 && (
        <div
          className="max-h-44 space-y-0.5 overflow-y-auto rounded-control border border-line bg-bg/60 p-1"
          role="listbox"
          aria-label="Sticker search results"
        >
          {resultsQuery.isFetching && results.length === 0 ? (
            <p className="px-2 py-1.5 text-[11px] text-text3">Searching stickers…</p>
          ) : results.length === 0 ? (
            <p className="px-2 py-1.5 text-[11px] text-text3">No matching stickers.</p>
          ) : (
            results.map((item) => {
              const name = itemDisplayName({
                name: item.name,
                base_name: item.base_name,
                sku: item.sku,
              })
              return (
                <button
                  key={item.sku}
                  type="button"
                  role="option"
                  aria-selected={value === item.sku}
                  onClick={() => {
                    onChange(item.sku)
                    setQuery('')
                  }}
                  className="flex w-full items-center gap-2 rounded-md px-2 py-1.5 text-left text-[11px] text-text2 hover:bg-lavender/10 hover:text-text"
                >
                  {item.image ? (
                    <ItemImage image={item.image} alt="" className="size-6 shrink-0" />
                  ) : null}
                  <span className="min-w-0 flex-1 truncate">{name}</span>
                </button>
              )
            })
          )}
        </div>
      )}
    </div>
  )
}
