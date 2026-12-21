import { LayoutGrid, List, ListOrdered, SlidersHorizontal, X } from 'lucide-react'

import type { Category } from '../../api/types'
import { COLLECTION_OPTIONS, EDITION_OPTIONS, RARITY_OPTIONS, WEAR_OPTIONS } from '../../lib/catalogFacets'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { MARKET_SORTS } from '../../lib/filters'
import type { MarketFilters, MarketView } from '../../lib/filters'
import { Button } from '../ui/Button'
import { IconButton } from '../ui/IconButton'
import { Select } from '../ui/Select'

export function MarketToolbar({
  filters,
  categories,
  total,
  page,
  totalPages,
  activeCount,
  isFetching,
  openOrdersCount,
  onChange,
  onOpenFilters,
  onOpenOrders,
}: {
  filters: MarketFilters
  categories: Category[]
  total: number
  page: number
  totalPages: number
  activeCount: number
  isFetching: boolean
  openOrdersCount: number
  onChange: (patch: Partial<MarketFilters>) => void
  onOpenFilters: () => void
  onOpenOrders: () => void
}) {
  return (
    <div className="space-y-3">
      <div className="flex flex-col gap-3 xl:flex-row xl:items-end xl:justify-between">
        <div>
          <div className="flex flex-wrap items-center gap-2">
            <h1 className="font-display text-2xl font-bold tracking-tight text-text">Market</h1>
            <span className="rounded-full border border-cyan/30 bg-cyan/10 px-2 py-0.5 text-[10px] font-semibold tracking-wide text-cyan uppercase">
              Order book live
            </span>
            {isFetching && (
              <span className="text-[11px] text-text3">Updating quotes…</span>
            )}
          </div>
          <p className="mt-1 text-xs text-text2">
            {total > 0 ? (
              <>
                <span className="num font-semibold text-text">{total.toLocaleString('en-US')}</span>{' '}
                SKUs match · page {page} of {totalPages}
              </>
            ) : (
              'Browse every listed SKU with live bid, ask, spread and Steam reference.'
            )}
          </p>
        </div>

        <div className="flex flex-wrap items-center gap-2">
          <label className="flex items-center gap-1.5 text-[11px] text-text3">
            <span className="hidden sm:inline">Sort</span>
            <Select
              aria-label="Sort market items"
              size="sm"
              value={filters.sort}
              onChange={(value) => onChange({ sort: value as MarketFilters['sort'] })}
              options={MARKET_SORTS.map((option) => ({ value: option.value, label: option.label }))}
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
              ] as Array<{ id: MarketView; label: string; icon: typeof LayoutGrid }>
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
                    active ? 'bg-cyan/15 text-cyan' : 'text-text3 hover:text-text',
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
              <span className="num rounded-full bg-cyan px-1.5 text-[10px] font-bold text-[#04211f]">
                {activeCount}
              </span>
            )}
          </Button>

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenOrders}
            leftIcon={<ListOrdered className="size-3.5" />}
          >
            My orders
            {openOrdersCount > 0 && (
              <span className="num rounded-full bg-gold/20 px-1.5 text-[10px] font-semibold text-gold">
                {openOrdersCount}
              </span>
            )}
          </Button>
        </div>
      </div>

      <ActiveFilterChips filters={filters} categories={categories} onChange={onChange} />
    </div>
  )
}

export function ActiveFilterChips({
  filters,
  categories,
  onChange,
}: {
  filters: MarketFilters
  categories: Category[]
  onChange: (patch: Partial<MarketFilters>) => void
}) {
  const chips: Array<{ key: string; label: string; clear: Partial<MarketFilters> }> = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `“${filters.search.trim()}”`, clear: { search: '' } })
  }
  if (filters.category) {
    const name = categories.find((category) => category.id === filters.category)?.name ?? filters.category
    chips.push({ key: 'category', label: name, clear: { category: '' } })
  }
  if (filters.rarity) {
    const label = RARITY_OPTIONS.find((option) => option.value === filters.rarity)?.label ?? filters.rarity
    chips.push({ key: 'rarity', label, clear: { rarity: '' } })
  }
  if (filters.collection) {
    const label =
      COLLECTION_OPTIONS.find((option) => option.value === filters.collection)?.label ?? filters.collection
    chips.push({ key: 'collection', label, clear: { collection: '' } })
  }
  if (filters.wear) {
    const label = WEAR_OPTIONS.find((option) => option.value === filters.wear)?.label ?? filters.wear
    chips.push({ key: 'wear', label, clear: { wear: '' } })
  }
  if (filters.edition) {
    const label =
      EDITION_OPTIONS.find((option) => option.value === filters.edition)?.label ?? filters.edition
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
  if (filters.onlyDiscounted) {
    chips.push({ key: 'only_discounted', label: 'Discounted vs Steam', clear: { onlyDiscounted: false } })
  }
  if (filters.onlyWithOrders) {
    chips.push({ key: 'only_with_orders', label: 'Live quotes only', clear: { onlyWithOrders: false } })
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
          className="inline-flex items-center gap-1 rounded-full border border-cyan/25 bg-cyan/[0.06] py-0.5 pr-1 pl-2 text-[11px] text-cyan"
        >
          {chip.label}
          <IconButton
            label={`Clear filter ${chip.label}`}
            size="sm"
            tone="cyan"
            className="size-5"
            onClick={() => onChange(chip.clear)}
          >
            <X className="size-3" />
          </IconButton>
        </span>
      ))}
    </div>
  )
}
