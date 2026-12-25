import { ShoppingCart, SlidersHorizontal } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { collectionLabel, facetVocabularyFromApi } from '../../lib/catalogFacets'
import { categoryLabel, intakeStateLabel } from '../../lib/enumLabels'
import { formatUsd } from '../../lib/format'
import {
  VAULT_DISCOUNT_OPTIONS,
  VAULT_SORTS,
  type VaultFilters,
  type VaultView,
} from '../../lib/vaultFilters'
import { Button } from '../ui/Button'
import { CatalogToolbar } from '../ui/CatalogToolbar'
import { FilterChips, type FilterChipItem } from '../ui/Filters'
import { Select } from '../ui/Select'
import { ViewToggle } from '../ui/ViewToggle'

export function VaultToolbar({
  filters,
  categories,
  facets,
  total,
  activeCount,
  isFetching,
  cartCount,
  onChange,
  onOpenFilters,
  onOpenCart,
}: {
  filters: VaultFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  total: number
  activeCount: number
  isFetching: boolean
  cartCount: number
  onChange: (patch: Partial<VaultFilters>) => void
  onOpenFilters: () => void
  onOpenCart: () => void
}) {
  return (
    <CatalogToolbar
      title="Catalog"
      meta={
        total > 0 ? (
          <>
            <span className="num font-semibold text-text">{total.toLocaleString('en-US')}</span>{' '}
            SKUs on the shelf
            {isFetching && <span className="ml-2 text-text3">Updating quotes…</span>}
          </>
        ) : null
      }
      subtitle={
        total > 0
          ? 'live stock, promos and instant buyback quotes'
          : 'Curated CS2 skins, cases, capsules and keys with transparent Steam reference discounts.'
      }
      actions={
        <>
          <label className="flex items-center gap-1.5 text-micro text-text3">
            <span className="hidden sm:inline">Sort</span>
            <Select
              aria-label="Sort VAULT730 items"
              size="sm"
              value={filters.sort}
              onChange={(value) => onChange({ sort: value as VaultFilters['sort'], page: 1 })}
              options={VAULT_SORTS.map((option) => ({ value: option.value, label: option.label }))}
              containerClassName="w-44"
            />
          </label>

          <ViewToggle<VaultView>
            value={filters.view}
            onChange={(view) => onChange({ view })}
            ariaLabel="Layout"
          />

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenFilters}
            className="lg:hidden"
            leftIcon={<SlidersHorizontal className="size-3.5" />}
          >
            Filters
            {activeCount > 0 && (
              <span className="num rounded-full bg-lavender px-1.5 text-micro font-bold text-on-accent">
                {activeCount}
              </span>
            )}
          </Button>

          <Button
            variant="primary"
            size="sm"
            onClick={onOpenCart}
            leftIcon={<ShoppingCart className="size-3.5" />}
          >
            Cart
            {cartCount > 0 && (
              <span className="num rounded-full bg-black/20 px-1.5 text-micro font-bold">
                {cartCount}
              </span>
            )}
          </Button>
        </>
      }
      chips={
        <VaultActiveChips
          filters={filters}
          categories={categories}
          facets={facets}
          onChange={onChange}
        />
      }
    />
  )
}

function VaultActiveChips({
  filters,
  categories,
  facets,
  onChange,
}: {
  filters: VaultFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  onChange: (patch: Partial<VaultFilters>) => void
}) {
  const vocab = facetVocabularyFromApi(facets)
  const chips: Array<{ key: string; label: string; clear: Partial<VaultFilters> }> = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `“${filters.search.trim()}”`, clear: { search: '' } })
  }
  if (filters.category) {
    const name =
      categories.find((category) => category.id === filters.category)?.name ??
      categoryLabel(filters.category)
    chips.push({ key: 'category', label: name, clear: { category: '' } })
  }
  if (filters.categories) {
    const label = filters.categories
      .split(',')
      .map((id) => categories.find((category) => category.id === id)?.name ?? categoryLabel(id))
      .join(' + ')
    chips.push({ key: 'categories', label, clear: { categories: '' } })
  }
  if (filters.rarity) {
    const label =
      vocab.rarities.find((option) => option.value === filters.rarity)?.label ??
      filters.rarity
    chips.push({ key: 'rarity', label, clear: { rarity: '' } })
  }
  if (filters.collection) {
    const label =
      vocab.collections.find((option) => option.value === filters.collection)?.label ??
      collectionLabel(filters.collection)
    chips.push({ key: 'collection', label, clear: { collection: '' } })
  }
  if (filters.wear) {
    const label = vocab.wears.find((option) => option.value === filters.wear)?.label ?? filters.wear
    chips.push({ key: 'wear', label, clear: { wear: '' } })
  }
  if (filters.edition) {
    const label =
      vocab.editions.find((option) => option.value === filters.edition)?.label ?? filters.edition
    chips.push({ key: 'edition', label, clear: { edition: '' } })
  }
  if (filters.priceMinCents) {
    chips.push({
      key: 'price_min_cents',
      label: `Min ${formatUsd(Number(filters.priceMinCents))}`,
      clear: { priceMinCents: '' },
    })
  }
  if (filters.priceMaxCents) {
    chips.push({
      key: 'price_max_cents',
      label: `Max ${formatUsd(Number(filters.priceMaxCents))}`,
      clear: { priceMaxCents: '' },
    })
  }
  if (filters.minDiscountBps) {
    const label =
      VAULT_DISCOUNT_OPTIONS.find((option) => option.value === filters.minDiscountBps)?.label ??
      `Discount ≥ ${Number(filters.minDiscountBps) / 100}%`
    chips.push({ key: 'min_discount_bps', label, clear: { minDiscountBps: '' } })
  }
  if (filters.onlySale) {
    chips.push({ key: 'only_sale', label: 'On sale', clear: { onlySale: false } })
  }
  if (filters.inStock) {
    chips.push({ key: 'in_stock', label: 'In stock', clear: { inStock: false } })
  }
  if (filters.intakeState) {
    chips.push({
      key: 'intake_state',
      label: `Intake ${intakeStateLabel(filters.intakeState)}`,
      clear: { intakeState: '' },
    })
  }
  const chipItems: FilterChipItem[] = chips.map((chip) => ({
    key: chip.key,
    label: chip.label,
    onRemove: () => onChange(chip.clear),
  }))
  return <FilterChips chips={chipItems} />
}

