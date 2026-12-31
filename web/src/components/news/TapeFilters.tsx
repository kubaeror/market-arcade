import { Filter, RotateCcw, X } from 'lucide-react'

import { itemDisplayName } from '../../lib/skuDisplay'
import {
  TAPE_TIME_RANGES,
  VENUE_LABEL,
  type TapeTimeRange,
} from '../../lib/news'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import type { TapeTabModel } from './useTapeTab'

interface TapeFiltersProps {
  searchText: string
  setSearchText: (value: string) => void
  selectedSku: string
  setSelectedSku: (value: string) => void
  venue: string
  setVenue: (value: string) => void
  bigOnly: boolean
  setBigOnly: (value: boolean) => void
  actorInput: string
  setActorInput: (value: string) => void
  range: TapeTimeRange
  setRange: (value: TapeTimeRange) => void
  hasFilters: boolean
  resetFilters: () => void
  lookup: TapeTabModel['lookup']
  suggestionsQuery: TapeTabModel['suggestionsQuery']
  debouncedSearch: string
}

export function TapeFilters({
  searchText,
  setSearchText,
  selectedSku,
  setSelectedSku,
  venue,
  setVenue,
  bigOnly,
  setBigOnly,
  actorInput,
  setActorInput,
  range,
  setRange,
  hasFilters,
  resetFilters,
  lookup,
  suggestionsQuery,
  debouncedSearch,
}: TapeFiltersProps) {
  return (
    <div className="grid gap-2.5 border-b border-line px-4 py-3 md:grid-cols-2 xl:grid-cols-[minmax(220px,1.4fr)_repeat(4,minmax(120px,0.8fr))_auto]">
      <div className="relative">
        <label className="mb-1 block text-micro tracking-wide text-text3 uppercase">
          SKU / item search
        </label>
        {selectedSku ? (
          <div className="flex h-10 items-center justify-between gap-2 rounded-control border border-lavender-dim/35 bg-lavender-dim/[0.06] px-3">
            <span
              className="truncate text-xs text-text"
              title={itemDisplayName({ name: lookup.get(selectedSku)?.name, sku: selectedSku })}
            >
              {itemDisplayName({ name: lookup.get(selectedSku)?.name, sku: selectedSku })}
            </span>
            <button
              type="button"
              aria-label="Clear SKU filter"
              onClick={() => {
                setSelectedSku('')
                setSearchText('')
              }}
              className="rounded p-0.5 text-text3 hover:text-text"
            >
              <X className="size-3.5" />
            </button>
          </div>
        ) : (
          <>
            <SearchInput
              value={searchText}
              onChange={setSearchText}
              placeholder="Type item name or SKU…"
              inputSize="sm"
              containerClassName="h-10"
              onKeyDown={(event) => {
                if (event.key === 'Enter' && searchText.trim()) {
                  const raw = searchText.trim()
                  if (suggestionsQuery.data?.items[0]) {
                    setSelectedSku(suggestionsQuery.data.items[0].sku)
                    setSearchText('')
                  } else if (/^[A-Za-z0-9_.-]+$/.test(raw)) {
                    setSelectedSku(raw)
                    setSearchText('')
                  }
                }
              }}
            />
            {debouncedSearch.length >= 2 && suggestionsQuery.data && (
              <ul className="absolute top-full right-0 left-0 z-30 mt-1 max-h-60 overflow-y-auto rounded-card border border-line-strong bg-menu p-1 shadow-pop">
                {suggestionsQuery.data.items.length === 0 ? (
                  <li className="px-2 py-2 text-micro text-text3">No matching SKUs</li>
                ) : (
                  suggestionsQuery.data.items.map((item) => (
                    <li key={item.sku}>
                      <button
                        type="button"
                        onClick={() => {
                          setSelectedSku(item.sku)
                          setSearchText('')
                        }}
                        className="flex w-full items-center justify-between gap-2 rounded-lg px-2 py-1.5 text-left text-micro text-text2 hover:bg-white/5 hover:text-text"
                      >
                        <span className="truncate">
                          {itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })}
                        </span>
                        {item.wear_name ? (
                          <span className="num shrink-0 text-micro text-text3">{item.wear_name}</span>
                        ) : null}
                      </button>
                    </li>
                  ))
                )}
              </ul>
            )}
          </>
        )}
      </div>

      <label className="block">
        <span className="mb-1 block text-micro tracking-wide text-text3 uppercase">Venue</span>
        <Select
          value={venue}
          onChange={setVenue}
          options={[
            { value: '', label: 'All venues' },
            ...Object.entries(VENUE_LABEL).map(([id, label]) => ({
              value: id,
              label,
            })),
          ]}
          aria-label="Filter tape by venue"
        />
      </label>

      <label className="block">
        <span className="mb-1 block text-micro tracking-wide text-text3 uppercase">
          Actor ID (advanced)
        </span>
        <input
          type="text"
          value={actorInput}
          onChange={(event) => setActorInput(event.target.value)}
          placeholder="Profile or firm ID"
          className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-xs text-text outline-none placeholder:text-text3 focus:border-lavender-dim/50"
          aria-label="Filter tape by actor ID (advanced)"
        />
      </label>

      <label className="block">
        <span className="mb-1 block text-micro tracking-wide text-text3 uppercase">Time range</span>
        <Select
          value={range}
          onChange={(value) => setRange(value as TapeTimeRange)}
          options={TAPE_TIME_RANGES.map((entry) => ({ value: entry.id, label: entry.label }))}
          aria-label="Filter tape by time range"
        />
      </label>

      <div className="flex items-end">
        <label className="flex h-10 cursor-pointer items-center gap-2 rounded-control border border-line bg-bg/50 px-3 text-xs text-text2">
          <input
            type="checkbox"
            checked={bigOnly}
            onChange={(event) => setBigOnly(event.target.checked)}
            className="size-4 accent-lavender"
          />
          <Filter className="size-3.5 text-lavender" aria-hidden /> Big prints only
        </label>
      </div>

      <div className="flex items-end">
        <Button
          variant="ghost"
          size="sm"
          onClick={resetFilters}
          disabled={!hasFilters}
          leftIcon={<RotateCcw className="size-3.5" />}
          className="h-10"
        >
          Reset
        </Button>
      </div>
    </div>
  )
}
