import { Crosshair, ListOrdered, SlidersHorizontal } from 'lucide-react'

import type { Category, MarketFacetsResponse } from '../../api/types'
import { facetVocabularyFromApi } from '../../lib/catalogFacets'
import { formatFloatMicro, formatUsd } from '../../lib/format'
import { MARKET_SORTS } from '../../lib/filters'
import type { MarketFilters, MarketView } from '../../lib/filters'
import { Button } from '../ui/Button'
import { CatalogToolbar } from '../ui/CatalogToolbar'
import { FilterChips, type FilterChipItem } from '../ui/Filters'
import { Select } from '../ui/Select'
import { ViewToggle } from '../ui/ViewToggle'

export function MarketToolbar({
  filters,
  categories,
  facets,
  total,
  page,
  totalPages,
  activeCount,
  isFetching,
  openOrdersCount,
  onChange,
  onOpenFilters,
  onOpenOrders,
  onOpenAutoBuy,
}: {
  filters: MarketFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  total: number
  page: number
  totalPages: number
  activeCount: number
  isFetching: boolean
  openOrdersCount: number
  onChange: (patch: Partial<MarketFilters>) => void
  onOpenFilters: () => void
  onOpenOrders: () => void
  onOpenAutoBuy: () => void
}) {
  return (
    <CatalogToolbar
      title="Market catalog"
      meta={
        total > 0 ? (
          <>
            <span className="num font-semibold text-text">{total.toLocaleString('en-US')}</span>{' '}
            skins · page {page} of {totalPages}
            {isFetching && <span className="ml-2 text-text3">Updating quotes…</span>}
          </>
        ) : null
      }
      subtitle={
        total > 0
          ? undefined
          : 'Browse every listed SKU with live bid, ask, spread and Steam reference.'
      }
      actions={
        <>
          <label className="flex items-center gap-1.5 text-micro text-text3">
            <span className="hidden sm:inline">Sort</span>
            <Select
              aria-label="Sort market items"
              size="sm"
              value={filters.sort}
              onChange={(value) => onChange({ sort: value as MarketFilters['sort'] })}
              options={MARKET_SORTS.map((option) => ({ value: option.value, label: option.label }))}
              containerClassName="w-40"
            />
          </label>

          <ViewToggle<MarketView>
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
              <span className="num rounded-full bg-purple px-1.5 text-micro font-bold text-white">
                {activeCount}
              </span>
            )}
          </Button>

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenAutoBuy}
            leftIcon={<Crosshair className="size-3.5" />}
          >
            Auto-Buy
          </Button>

          <Button
            variant="secondary"
            size="sm"
            onClick={onOpenOrders}
            leftIcon={<ListOrdered className="size-3.5" />}
          >
            My orders
            {openOrdersCount > 0 && (
              <span className="num rounded-full bg-purple/25 px-1.5 text-micro font-semibold text-lavender">
                {openOrdersCount}
              </span>
            )}
          </Button>
        </>
      }
      chips={
        <ActiveFilterChips
          filters={filters}
          categories={categories}
          facets={facets}
          onChange={onChange}
        />
      }
    />
  )
}

export function ActiveFilterChips({
  filters,
  categories,
  facets,
  onChange,
}: {
  filters: MarketFilters
  categories: Category[]
  facets?: MarketFacetsResponse
  onChange: (patch: Partial<MarketFilters>) => void
}) {
  const vocab = facetVocabularyFromApi(facets)
  const chips: Array<{ key: string; label: string; clear: Partial<MarketFilters> }> = []
  if (filters.search.trim()) {
    chips.push({ key: 'search', label: `“${filters.search.trim()}”`, clear: { search: '' } })
  }
  if (filters.category) {
    const name =
      categories.find((category) => category.id === filters.category)?.name ?? filters.category
    chips.push({ key: 'category', label: name, clear: { category: '' } })
  }
  if (filters.rarity) {
    const label = vocab.rarities.find((option) => option.value === filters.rarity)?.label ?? filters.rarity
    chips.push({ key: 'rarity', label, clear: { rarity: '' } })
  }
  if (filters.collection) {
    const label =
      vocab.collections.find((option) => option.value === filters.collection)?.label ??
      filters.collection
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
  if (filters.stickerType) {
    const label =
      vocab.stickerTypes.find((option) => option.value === filters.stickerType)?.label ??
      filters.stickerType
    chips.push({ key: 'sticker_type', label: `Type: ${label}`, clear: { stickerType: '' } })
  }
  if (filters.stickerEffect) {
    const label =
      vocab.stickerEffects.find((option) => option.value === filters.stickerEffect)?.label ??
      filters.stickerEffect
    chips.push({ key: 'sticker_effect', label: `Effect: ${label}`, clear: { stickerEffect: '' } })
  }
  if (filters.tournament) {
    const label =
      vocab.tournaments.find((option) => option.value === filters.tournament)?.label ??
      filters.tournament
    chips.push({ key: 'tournament', label: `Tournament: ${label}`, clear: { tournament: '' } })
  }
  if (filters.team) {
    const label =
      vocab.teams.find((option) => option.value === filters.team)?.label ?? filters.team
    chips.push({ key: 'team', label: `Team: ${label}`, clear: { team: '' } })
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
  if (filters.floatMinMicro) {
    chips.push({
      key: 'float_min_micro',
      label: `Float ≥ ${formatFloatMicro(Number(filters.floatMinMicro))}`,
      clear: { floatMinMicro: '' },
    })
  }
  if (filters.floatMaxMicro) {
    chips.push({
      key: 'float_max_micro',
      label: `Float ≤ ${formatFloatMicro(Number(filters.floatMaxMicro))}`,
      clear: { floatMaxMicro: '' },
    })
  }
  if (filters.onlyDiscounted) {
    chips.push({ key: 'only_discounted', label: 'Discounted vs Steam', clear: { onlyDiscounted: false } })
  }
  if (filters.onlyWithOrders) {
    chips.push({ key: 'only_with_orders', label: 'Live quotes only', clear: { onlyWithOrders: false } })
  }
  const chipItems: FilterChipItem[] = chips.map((chip) => ({
    key: chip.key,
    label: chip.label,
    onRemove: () => onChange(chip.clear),
  }))
  return <FilterChips chips={chipItems} />
}
