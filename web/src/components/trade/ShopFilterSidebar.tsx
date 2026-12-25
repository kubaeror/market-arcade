import { useEffect, useMemo, useState } from 'react'
import { RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { ShopFacets } from '../../api/types'
import {
  activeShopFilterCount,
  DEFAULT_SHOP_FILTERS,
  type ShopFilters,
} from '../../lib/shopFilters'
import { toggleCsv } from '../../lib/tradeFilters'
import { Button } from '../ui/Button'
import {
  DiscountField,
  FacetCheckboxGroup,
  FilterControls,
  FilterField,
  FilterSection,
  PriceField,
  ToggleRow,
  type FacetOption,
} from '../ui/Filters'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

export interface ShopFilterSidebarProps {
  filters: ShopFilters
  facets?: ShopFacets
  onChange: (patch: Partial<ShopFilters>) => void
  onReset: () => void
}

/** VAULT730 Shop filter rail built from the shared CS.MONEY filter primitives. */
export function ShopFilterSidebar({
  filters,
  facets,
  onChange,
  onReset,
}: ShopFilterSidebarProps) {
  const activeCount = activeShopFilterCount(filters)
  const [searchDraft, setSearchDraft] = useState(filters.search)
  const [searchSync, setSearchSync] = useState({
    observed: filters.search,
    committed: filters.search,
  })

  if (searchSync.observed !== filters.search) {
    const isOwnEcho = filters.search === searchSync.committed
    setSearchSync({
      observed: filters.search,
      committed: isOwnEcho ? searchSync.committed : filters.search,
    })
    if (!isOwnEcho && searchDraft !== filters.search) {
      setSearchDraft(filters.search)
    }
  }

  useEffect(() => {
    if (searchDraft === filters.search) {
      return
    }
    const timer = window.setTimeout(() => {
      setSearchSync((current) => ({ ...current, committed: searchDraft }))
      onChange({ search: searchDraft, page: 1 })
    }, 250)
    return () => window.clearTimeout(timer)
  }, [searchDraft, filters.search, onChange])

  const effectiveCategories = useMemo(() => {
    const fromCats = filters.categories ? filters.categories.split(',').filter(Boolean) : []
    if (fromCats.length > 0) {
      return fromCats
    }
    return filters.category ? [filters.category] : []
  }, [filters.category, filters.categories])

  const categoryOptions: FacetOption[] = (facets?.categories ?? []).map((category) => ({
    value: category.id,
    label: category.name,
    count: category.count,
  }))
  const wearOptions = facets?.wears ?? []
  const editionOptions = facets?.editions ?? []
  const rarityOptions = facets?.rarities ?? []
  const collectionOptions = facets?.collections ?? []

  return (
    <div className="space-y-3" data-testid="shop-filter-sidebar">
      <div className="flex items-center justify-between gap-2">
        <h2 className="micro-label flex items-center gap-1.5 text-text2">
          <SlidersHorizontal className="size-3.5 text-lavender-dim" aria-hidden /> Filters
          {activeCount > 0 && (
            <span className="num rounded-full bg-purple/25 px-1.5 text-micro text-lavender">
              {activeCount}
            </span>
          )}
        </h2>
        <Button
          variant="ghost"
          size="xs"
          onClick={onReset}
          disabled={
            activeCount === 0 &&
            filters.sort === DEFAULT_SHOP_FILTERS.sort &&
            filters.page === DEFAULT_SHOP_FILTERS.page &&
            filters.perPage === DEFAULT_SHOP_FILTERS.perPage
          }
          leftIcon={<RotateCcw className="size-3" aria-hidden />}
        >
          Reset
        </Button>
      </div>

      <SearchInput
        value={searchDraft}
        onChange={setSearchDraft}
        placeholder="Search name, SKU, collection…"
        aria-label="Search VAULT730 Shop"
        inputSize="sm"
      />

      <FilterSection title="Price & promo" defaultOpen>
        <FilterControls>
          <div className="grid grid-cols-2 gap-2">
            <PriceField
              label="Min price"
              cents={filters.priceMinCents}
              onCommit={(cents) => onChange({ priceMinCents: cents, page: 1 })}
            />
            <PriceField
              label="Max price"
              cents={filters.priceMaxCents}
              onCommit={(cents) => onChange({ priceMaxCents: cents, page: 1 })}
            />
          </div>
          <div className="grid grid-cols-2 gap-2">
            <DiscountField
              label="Min discount vs reference (%)"
              bps={filters.minDiscountBps}
              onCommit={(bps) => onChange({ minDiscountBps: bps, page: 1 })}
            />
            <div className="flex flex-wrap content-end gap-1.5 pb-0.5">
              {[
                { label: 'Under $5', cents: '500' },
                { label: 'Under $25', cents: '2500' },
                { label: 'Under $100', cents: '10000' },
              ].map((preset) => (
                <Button
                  key={preset.cents}
                  size="xs"
                  variant={filters.priceMaxCents === preset.cents ? 'active' : 'secondary'}
                  className="rounded-full"
                  onClick={() => onChange({ priceMaxCents: preset.cents, page: 1 })}
                >
                  {preset.label}
                </Button>
              ))}
            </div>
          </div>
          <ToggleRow
            checked={filters.onlyPromo}
            onChange={(checked) => onChange({ onlyPromo: checked, page: 1 })}
            label="On sale only"
            hint="VAULT730 Shop SKUs with an active promo price"
          />
          <ToggleRow
            checked={filters.inStock}
            onChange={(checked) => onChange({ inStock: checked, page: 1 })}
            label="In stock only"
            hint="Hide sold-out shop SKUs"
          />
        </FilterControls>
      </FilterSection>

      {categoryOptions.length > 0 && (
        <FilterSection title="Category" defaultOpen>
          <FacetCheckboxGroup
            ariaLabel="Shop categories"
            options={categoryOptions}
            selected={(value) => effectiveCategories.includes(value)}
            onToggle={(value, checked) => {
              const base = effectiveCategories.join(',')
              onChange({
                category: '',
                categories: toggleCsv(base, value, checked),
                page: 1,
              })
            }}
            maxHeightClass="max-h-44"
          />
        </FilterSection>
      )}

      {wearOptions.length > 0 && (
        <FilterField label="Exterior">
          <Select
            aria-label="Shop exterior"
            size="sm"
            value={filters.wear}
            onChange={(value) => onChange({ wear: value, page: 1 })}
            options={[
              { value: '', label: 'Any exterior' },
              ...wearOptions.map((wear) => ({
                value: wear.id,
                label: `${wear.id.toUpperCase()} · ${wear.name} (${wear.count})`,
              })),
            ]}
          />
        </FilterField>
      )}

      {editionOptions.length > 0 && (
        <FilterField label="Edition">
          <Select
            aria-label="Shop edition"
            size="sm"
            value={filters.edition}
            onChange={(value) => onChange({ edition: value, page: 1 })}
            options={[
              { value: '', label: 'Any edition' },
              ...editionOptions.map((edition) => ({
                value: edition.id,
                label: `${edition.name} (${edition.count})`,
              })),
            ]}
          />
        </FilterField>
      )}

      {rarityOptions.length > 0 && (
        <FilterField label="Rarity / Quality">
          <Select
            aria-label="Shop rarity"
            size="sm"
            value={filters.rarity}
            onChange={(value) => onChange({ rarity: value, page: 1 })}
            options={[
              { value: '', label: 'Any rarity' },
              ...rarityOptions.map((rarity) => ({
                value: rarity.id,
                label: `${rarity.name} (${rarity.count})`,
              })),
            ]}
          />
        </FilterField>
      )}

      {collectionOptions.length > 0 && (
        <FilterField label="Collection">
          <Select
            aria-label="Shop collection"
            size="sm"
            value={filters.collection}
            onChange={(value) => onChange({ collection: value, page: 1 })}
            options={[
              { value: '', label: 'Any collection' },
              ...collectionOptions.map((collection) => ({
                value: collection.id,
                label: `${collection.name} (${collection.count})`,
              })),
            ]}
          />
        </FilterField>
      )}

      {facets && (facets.categories?.length ?? 0) > 0 && (
        <p className="text-micro leading-relaxed text-text3">
          {facets.categories.reduce((sum, row) => sum + row.count, 0)} tradable shop SKUs · keys,
          collectibles and souvenir-only stickers are never tradable.
        </p>
      )}
    </div>
  )
}
