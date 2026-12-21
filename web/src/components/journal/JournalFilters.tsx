import { Search, Tags, X } from 'lucide-react'

import type { JournalRange } from '../../lib/journal'
import { humanizeKey } from '../../lib/format'
import { VENUE_LABEL } from '../../lib/news'
import { Button } from '../ui/Button'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'

export function JournalFilters({
  tagFilter,
  venueFilter,
  range,
  search,
  allTags,
  allVenues,
  hasFilters,
  filteredCount,
  entriesCount,
  onTagChange,
  onVenueChange,
  onRangeChange,
  onSearchChange,
  onReset,
}: {
  tagFilter: string
  venueFilter: string
  range: JournalRange
  search: string
  allTags: string[]
  allVenues: string[]
  hasFilters: boolean
  filteredCount: number
  entriesCount: number
  onTagChange: (value: string) => void
  onVenueChange: (value: string) => void
  onRangeChange: (value: JournalRange) => void
  onSearchChange: (value: string) => void
  onReset: () => void
}) {
  return (
        <section className="panel-surface overflow-hidden">
          <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
            <div className="flex items-center gap-2.5">
              <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender">
                <Tags className="size-4" aria-hidden />
              </span>
              <div>
                <h2 className="font-display text-sm font-semibold text-text">Filters</h2>
                <p className="text-[11px] text-text3">
                  Filter entries by strategy tag, venue, date range or free-text search
                </p>
              </div>
            </div>
            {hasFilters && (
              <Button
                variant="ghost"
                size="sm"
                onClick={onReset}
                leftIcon={<X className="size-3.5" />}
              >
                Clear filters
              </Button>
            )}
          </header>
          <div className="grid gap-2.5 p-3.5 md:grid-cols-2 xl:grid-cols-[minmax(180px,1fr)_minmax(160px,0.9fr)_minmax(140px,0.7fr)_minmax(140px,0.7fr)_minmax(220px,1.3fr)]">
            <label className="block">
              <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Tag / strategy</span>
              <Select
                value={tagFilter}
                onChange={onTagChange}
                size="sm"
                aria-label="Filter by journal tag"
                options={[
                  { value: 'all', label: 'All tags' },
                  ...allTags.map((tag) => ({ value: tag, label: tag })),
                  { value: 'untagged', label: 'Untagged' },
                ]}
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Venue</span>
              <Select
                value={venueFilter}
                onChange={onVenueChange}
                size="sm"
                aria-label="Filter by venue"
                options={[
                  { value: 'all', label: 'All venues' },
                  ...allVenues.map((venue) => ({
                    value: venue,
                    label: VENUE_LABEL[venue] ?? humanizeKey(venue),
                  })),
                ]}
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Date range</span>
              <Select
                value={range}
                onChange={(value) => onRangeChange(value as JournalRange)}
                size="sm"
                aria-label="Filter by date range"
                options={[
                  { value: 'all', label: 'All time' },
                  { value: '24h', label: 'Last 24h' },
                  { value: '7d', label: 'Last 7d' },
                  { value: '30d', label: 'Last 30d' },
                ]}
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">Search</span>
              <SearchInput
                value={search}
                onChange={onSearchChange}
                placeholder="SKU, note, thesis, tag…"
                inputSize="sm"
                containerClassName="h-8"
              />
            </label>
            <div className="flex items-end">
              <div className="flex h-8 w-full items-center gap-1.5 rounded-control border border-line bg-bg/40 px-2.5 text-[10px] text-text3">
                <Search className="size-3.5 shrink-0" aria-hidden />
                {hasFilters
                  ? `${filteredCount} of ${entriesCount} entries match`
                  : 'Showing all loaded journal entries'}
              </div>
            </div>
          </div>
        </section>
  )
}
