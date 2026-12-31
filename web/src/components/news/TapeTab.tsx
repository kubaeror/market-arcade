import { Radio, RefreshCw } from 'lucide-react'

import { cn } from '../../lib/cn'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { TapeFilters } from './TapeFilters'
import { TapeList } from './TapeList'
import { useTapeTab } from './useTapeTab'

export function TapeTab() {
  const {
    entries,
    total,
    lookup,
    meId,
    handle,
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
    followLive,
    newPrintsCount,
    listRef,
    debouncedSearch,
    suggestionsQuery,
    tapeQuery,
    visibleEntries,
    hasFilters,
    resetFilters,
    resumeFollowLive,
    toggleFollowLive,
    handleTapeScroll,
  } = useTapeTab()

  return (
    <div className="space-y-3">
      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
              <Radio className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Global Tape</h2>
              <p className="text-micro text-text3">
                Every public fill across Market, VAULT, Exchange, Wanted, OTC, Lots and Liquidation.
                Quiet Desk deals never appear here.
              </p>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone="neutral" mono>
              {entries.length} / {total} prints
            </Badge>
            {!followLive && (
              <span className="text-micro text-warn" role="status">
                Auto-scroll paused
              </span>
            )}
            {newPrintsCount > 0 && (
              <button
                type="button"
                onClick={resumeFollowLive}
                className="rounded-chip border border-lavender/40 bg-lavender/10 px-2 py-1 text-micro font-semibold text-lavender hover:bg-lavender/20"
              >
                {newPrintsCount} new print{newPrintsCount === 1 ? '' : 's'} · Follow live
              </button>
            )}
            <button
              type="button"
              role="switch"
              aria-checked={followLive}
              aria-label="Follow live auto-scroll"
              onClick={toggleFollowLive}
              className={cn(
                'inline-flex h-8 items-center gap-1.5 rounded-control border px-2.5 text-micro font-semibold transition-colors',
                followLive
                  ? 'border-lavender-dim/40 bg-lavender-dim/12 text-lavender-dim'
                  : 'border-line bg-white/4 text-text3 hover:text-text2',
              )}
            >
              <span
                aria-hidden
                className={cn(
                  'size-1.5 rounded-full',
                  followLive ? 'bg-profit' : 'bg-warn',
                )}
              />
              {followLive ? 'Follow live' : 'Follow live (paused)'}
            </button>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => void tapeQuery.refetch()}
              loading={tapeQuery.isFetching && !tapeQuery.isFetchingNextPage}
              leftIcon={<RefreshCw className="size-3.5" />}
            >
              Refresh
            </Button>
          </div>
        </header>

        <TapeFilters
          searchText={searchText}
          setSearchText={setSearchText}
          selectedSku={selectedSku}
          setSelectedSku={setSelectedSku}
          venue={venue}
          setVenue={setVenue}
          bigOnly={bigOnly}
          setBigOnly={setBigOnly}
          actorInput={actorInput}
          setActorInput={setActorInput}
          range={range}
          setRange={setRange}
          hasFilters={hasFilters}
          resetFilters={resetFilters}
          lookup={lookup}
          suggestionsQuery={suggestionsQuery}
          debouncedSearch={debouncedSearch}
        />

        {tapeQuery.isLoading && !tapeQuery.data ? (
          <div className="p-4">
            <SkeletonRows rows={8} label="Loading global tape…" />
          </div>
        ) : tapeQuery.isError && !tapeQuery.data ? (
          <div className="p-4">
            <ErrorState
              error={tapeQuery.error}
              title="Tape unavailable"
              onRetry={() => void tapeQuery.refetch()}
              compact
            />
          </div>
        ) : entries.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<Radio className="size-5" />}
              title="No public prints match these filters"
              description="Fills appear on the Global Tape as trades happen on Market, VAULT730, Exchange, Wanted, OTC, Lot House and Liquidations. Try clearing filters or widening the time range."
              action={
                hasFilters ? (
                  <Button variant="secondary" size="sm" onClick={resetFilters}>
                    Clear filters
                  </Button>
                ) : undefined
              }
            />
          </div>
        ) : (
          <TapeList
            entries={entries}
            visibleEntries={visibleEntries}
            total={total}
            lookup={lookup}
            meId={meId}
            handle={handle}
            listRef={listRef}
            handleTapeScroll={handleTapeScroll}
            tapeQuery={tapeQuery}
          />
        )}
      </section>
    </div>
  )
}
