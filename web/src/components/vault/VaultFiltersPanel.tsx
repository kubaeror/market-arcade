import { RotateCcw, SlidersHorizontal } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { facetVocabularyFromApi } from '../../lib/catalogFacets'
import { cn } from '../../lib/cn'
import {
  VAULT_DISCOUNT_OPTIONS,
  activeVaultFilterCount,
  DEFAULT_VAULT_FILTERS,
  type VaultFilters,
} from '../../lib/vaultFilters'
import {
  FacetCheckboxGroup,
  FilterField,
  FilterSection,
  PriceField,
  ToggleRow,
  type FacetOption,
} from '../ui/Filters'
import { SearchInput } from '../ui/SearchInput'
import { SectionHeading } from '../ui/SectionHeading'
import { Select } from '../ui/Select'

function facetOptions(
  rows: Array<{ id: string; name: string; count?: number; color?: string }> | undefined,
  fallback: FacetOption[],
): FacetOption[] {
  if (rows && rows.length > 0) {
    return rows.map((row) => ({
      value: row.id,
      label: row.name,
      count: row.count,
      color: row.color,
    }))
  }
  return fallback
}

export function VaultFiltersPanel({
  filters,
  categories,
  facets,
  onChange,
  onReset,
}: {
  filters: VaultFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  onChange: (patch: Partial<VaultFilters>) => void
  onReset: () => void
}) {
  const activeCount = activeVaultFilterCount(filters)
  const vocab = facetVocabularyFromApi(facets)
  const sortedCategories = [...categories].sort((a, b) => a.order - b.order)

  const categoryOptions: FacetOption[] =
    facets?.categories && facets.categories.length > 0
      ? [...facets.categories]
          .sort((a, b) => a.order - b.order)
          .map((category) => ({
            value: category.id,
            label: category.name,
            count: category.count,
          }))
      : sortedCategories.map((category) => ({ value: category.id, label: category.name }))

  const wearOptions = facetOptions(facets?.wears, vocab.wears)
  const editionOptions = facetOptions(facets?.editions, vocab.editions)
  const rarityOptions = facetOptions(facets?.rarities, vocab.rarities)
  const collectionOptions = facetOptions(facets?.collections, vocab.collections)
  const campaignCategories = filters.categories
    ? filters.categories.split(',').filter(Boolean)
    : []
  const categorySelected = (value: string) =>
    filters.category === value || campaignCategories.includes(value)

  const toggleCategory = (value: string, checked: boolean) => {
    if (checked) {
      onChange({ category: value, categories: '' })
      return
    }
    if (filters.category === value) {
      onChange({ category: '' })
      return
    }
    if (campaignCategories.includes(value)) {
      const next = campaignCategories.filter((entry) => entry !== value)
      onChange({ categories: next.join(','), ...(next.length === 1 ? { category: next[0] } : {}) })
    }
  }

  return (
    <div className="space-y-3.5">
      <SectionHeading
        title="Filters"
        size="sm"
        icon={<SlidersHorizontal className="size-4" />}
        count={activeCount}
        action={
          <button
            type="button"
            onClick={onReset}
            disabled={activeCount === 0 && filters.sort === DEFAULT_VAULT_FILTERS.sort}
            className="inline-flex items-center gap-1 text-micro text-text3 transition-colors hover:text-lavender-dim disabled:opacity-40"
          >
            <RotateCcw className="size-3" aria-hidden /> Reset
          </button>
        }
      />

      <SearchInput
        value={filters.search}
        onChange={(value) => onChange({ search: value })}
        placeholder="Search skins, cases, collections…"
        inputSize="sm"
      />

      <div className="flex flex-wrap gap-1.5">
        {[
          { label: 'Under $5', cents: '500' },
          { label: 'Under $25', cents: '2500' },
          { label: 'Under $100', cents: '10000' },
        ].map((preset) => (
          <button
            key={preset.cents}
            type="button"
            onClick={() => onChange({ priceMaxCents: preset.cents })}
            className={cn(
              'rounded-full border px-2 py-0.5 text-micro transition-colors',
              filters.priceMaxCents === preset.cents ? 'chip-active' : 'chip-idle',
            )}
          >
            {preset.label}
          </button>
        ))}
      </div>

      <div className="space-y-1 border-t border-line pt-2">
        <FilterSection title="Price" defaultOpen>
          <div className="grid grid-cols-2 gap-2">
            <PriceField
              label="Min price"
              cents={filters.priceMinCents}
              onCommit={(cents) => onChange({ priceMinCents: cents })}
            />
            <PriceField
              label="Max price"
              cents={filters.priceMaxCents}
              onCommit={(cents) => onChange({ priceMaxCents: cents })}
            />
          </div>
        </FilterSection>

        <FilterSection title="Category / weapon" defaultOpen>
          <FacetCheckboxGroup
            ariaLabel="Categories"
            options={categoryOptions}
            selected={categorySelected}
            onToggle={toggleCategory}
            maxHeightClass="max-h-44"
            emptyLabel="No categories reported"
          />
        </FilterSection>

        <FilterSection title="Wear / exterior" defaultOpen>
          <FacetCheckboxGroup
            ariaLabel="Wear"
            options={wearOptions}
            selected={(value) => filters.wear === value}
            onToggle={(value, checked) => onChange({ wear: checked ? value : '' })}
          />
        </FilterSection>

        <FilterSection title="Edition">
          <FacetCheckboxGroup
            ariaLabel="Edition"
            options={editionOptions}
            selected={(value) => filters.edition === value}
            onToggle={(value, checked) => onChange({ edition: checked ? value : '' })}
          />
        </FilterSection>

        <FilterSection title="Rarity">
          <FacetCheckboxGroup
            ariaLabel="Rarity"
            options={rarityOptions}
            selected={(value) => filters.rarity === value}
            onToggle={(value, checked) => onChange({ rarity: checked ? value : '' })}
            maxHeightClass="max-h-48"
          />
        </FilterSection>

        <FilterSection title="Collection">
          <FacetCheckboxGroup
            ariaLabel="Collection"
            options={collectionOptions}
            selected={(value) => filters.collection === value}
            onToggle={(value, checked) => onChange({ collection: checked ? value : '' })}
            maxHeightClass="max-h-48"
          />
        </FilterSection>

        <FilterSection title="Deals & intake" defaultOpen>
          <div className="grid grid-cols-2 gap-2">
            <FilterField label="Discount">
              <Select
                aria-label="Minimum discount vs Steam reference"
                size="sm"
                value={filters.minDiscountBps}
                onChange={(value) => onChange({ minDiscountBps: value })}
                options={VAULT_DISCOUNT_OPTIONS}
              />
            </FilterField>
            <FilterField label="Intake state">
              <Select
                aria-label="Intake state"
                size="sm"
                value={filters.intakeState}
                onChange={(value) => onChange({ intakeState: value })}
                options={[
                  { value: '', label: 'Any intake' },
                  { value: 'open', label: 'Open' },
                  { value: 'limited', label: 'Limited' },
                  { value: 'full', label: 'Full' },
                  { value: 'reopening', label: 'Reopening' },
                ]}
              />
            </FilterField>
          </div>
        </FilterSection>

        <FilterSection title="Availability" defaultOpen>
          <div className="-mx-1 space-y-0.5">
            <ToggleRow
              checked={filters.onlySale}
              onChange={(checked) => onChange({ onlySale: checked })}
              label="On sale"
              hint="SKUs with an active Vault promo right now"
            />
            <ToggleRow
              checked={filters.belowSteam}
              onChange={(checked) => onChange({ belowSteam: checked })}
              label="Below Steam"
              hint="Only SKUs priced below their simulated Steam reference"
            />
            <ToggleRow
              checked={filters.inStock}
              onChange={(checked) => onChange({ inStock: checked })}
              label="In stock"
              hint="Hide sold-out SKUs"
            />
          </div>
        </FilterSection>
      </div>
    </div>
  )
}
