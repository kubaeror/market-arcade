import { LayoutGrid, List, ShoppingCart, SlidersHorizontal, X } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { collectionLabel, facetVocabularyFromApi } from '../../lib/catalogFacets'
import { categoryLabel, intakeStateLabel } from '../../lib/enumLabels'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import {
  VAULT_DISCOUNT_OPTIONS,
  VAULT_SORTS,
  type VaultFilters,
  type VaultView,
} from '../../lib/vaultFilters'
import { Button } from '../ui/Button'
import { IconButton } from '../ui/IconButton'
import { Select } from '../ui/Select'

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
    <div className="space-y-3">
      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="font-display text-2xl font-bold tracking-tight text-text">
              VAULT730 <span className="text-lavender-dim">Storefront</span>
            </h1>
            <span className="rounded-full border border-purple/35 bg-purple/15 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-lavender uppercase">
              Retail Book
            </span>
            {isFetching && <span className="text-[11px] text-text3">Updating quotes…</span>}
          </div>
          <p className="mt-1 text-xs text-text2">
            {total > 0 ? (
              <>
                <span className="num font-semibold text-text">{total.toLocaleString('en-US')}</span>{' '}
                SKUs on the shelf · live stock, promos and instant buyback quotes
              </>
            ) : (
              'Curated CS2 skins, cases, capsules and keys with transparent Steam reference discounts.'
            )}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5 text-[11px] text-text3">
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

          <div
            role="group"
            aria-label="Layout"
            className="flex items-center gap-0.5 rounded-control border border-line bg-bg/60 p-0.5"
          >
            {(
              [
                { id: 'grid', label: 'Grid view', icon: LayoutGrid },
                { id: 'list', label: 'List view', icon: List },
              ] as Array<{ id: VaultView; label: string; icon: typeof LayoutGrid }>
            ).map((option) => {
              const Icon = option.icon
              const active = filters.view === option.id
              return (
                <button
                  key={option.id}
                  type="button"
                  aria-label={option.label}
                  aria-pressed={active}
                  title={option.label}
                  onClick={() => onChange({ view: option.id })}
                  className={cn(
                    'flex size-7 items-center justify-center rounded-lg transition-colors',
                    active ? 'bg-purple/25 text-lavender' : 'text-text3 hover:text-text',
                  )}
                >
                  <Icon className="size-3.5" aria-hidden />
                </button>
              )
            })}
          </div>

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenFilters}
            className="lg:hidden"
            leftIcon={<SlidersHorizontal className="size-3.5" />}
          >
            Filters
            {activeCount > 0 && (
              <span className="num rounded-full bg-lavender px-1.5 text-[10px] font-bold text-[#100f14]">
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
              <span className="num rounded-full bg-black/20 px-1.5 text-[10px] font-bold">
                {cartCount}
              </span>
            )}
          </Button>
        </div>
      </div>
      <VaultActiveChips filters={filters} categories={categories} facets={facets} onChange={onChange} />
    </div>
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
      categories.find((category) => category.id === filters.category)?.name ?? categoryLabel(filters.category)
    chips.push({ key: 'category', label: name, clear: { category: '' } })
  }
  if (filters.categories) {
    const label = filters.categories
      .split(',')
      .map(
        (id) => categories.find((category) => category.id === id)?.name ?? categoryLabel(id),
      )
      .join(' + ')
    chips.push({ key: 'categories', label, clear: { categories: '' } })
  }
  if (filters.rarity) {
    const label =
      vocab.rarities.find((option) => option.value === filters.rarity)?.label ?? filters.rarity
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
  if (chips.length === 0) {
    return null
  }
  return (
    <div className="flex flex-wrap items-center gap-1.5">
      <span className="micro-label text-[10px] text-text3">Active</span>
      {chips.map((chip) => (
        <span
          key={chip.key}
          className="inline-flex items-center gap-1 rounded-full border border-purple/35 bg-purple/15 py-0.5 pr-1 pl-2 text-[11px] text-lavender"
        >
          {chip.label}
          <IconButton
            label={`Clear filter ${chip.label}`}
            size="sm"
            tone="ghost"
            className="size-5 text-lavender hover:bg-purple/25"
            onClick={() => onChange(chip.clear)}
          >
            <X className="size-3" />
          </IconButton>
        </span>
      ))}
    </div>
  )
}
