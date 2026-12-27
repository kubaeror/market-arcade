import { useEffect, useMemo, useRef, useState } from 'react'
import { Link } from 'react-router-dom'
import { useInfiniteQuery } from '@tanstack/react-query'
import {
  ArrowRight,
  Filter,
  PlayCircle,
  Radio,
  RefreshCw,
  RotateCcw,
  X,
} from 'lucide-react'

import { marketApi } from '../../api/endpoints'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useMe, useMarketItems, useWorldStatus } from '../../hooks/queries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, formatWorldTime } from '../../lib/format'
import {
  TAPE_TIME_RANGES,
  VENUE_LABEL,
  VENUE_TONE,
  tapeTimeRangeFromMs,
  type TapeTimeRange,
} from '../../lib/news'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { SearchInput } from '../ui/SearchInput'
import { Select } from '../ui/Select'
import { SkeletonRows } from '../ui/Skeleton'
import { ListWindowControls } from '../ui/ListWindowControls'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { PrintTags } from '../market/PrintTags'
import { itemDisplayName } from '../../lib/skuDisplay'

const TAPE_MAX_ROWS = 300
const TAPE_SCROLL_TOP_THRESHOLD_PX = 8

function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = useState(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return false
    }
    return window.matchMedia('(prefers-reduced-motion: reduce)').matches
  })
  useEffect(() => {
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
      return
    }
    const query = window.matchMedia('(prefers-reduced-motion: reduce)')
    const onChange = () => setReduced(query.matches)
    onChange()
    query.addEventListener?.('change', onChange)
    return () => query.removeEventListener?.('change', onChange)
  }, [])
  return reduced
}

export function TapeTab() {
  const me = useMe(true)
  const statusQuery = useWorldStatus()
  const status = statusQuery.data
  const worldMs = status?.world_time_ms ?? 0

  const [searchText, setSearchText] = useState('')
  const [selectedSku, setSelectedSku] = useState('')
  const [venue, setVenue] = useState('')
  const [bigOnly, setBigOnly] = useState(false)
  const [actorInput, setActorInput] = useState('')
  const [range, setRange] = useState<TapeTimeRange>('all')
  const [followLive, setFollowLive] = useState(true)
  const [newPrintsCount, setNewPrintsCount] = useState(0)
  const listRef = useRef<HTMLDivElement>(null)
  const newestEntryIdRef = useRef<number | null>(null)
  const reducedMotion = usePrefersReducedMotion()
  const debouncedSearch = useDebouncedValue(searchText.trim(), 220)
  const debouncedActor = useDebouncedValue(actorInput.trim(), 300)

  const suggestionsQuery = useMarketItems(
    { search: debouncedSearch, per_page: 6, page: 1 },
    debouncedSearch.length >= 2 && !selectedSku,
  )
  const fromMs = tapeTimeRangeFromMs(range, worldMs)

  const tapeQuery = useInfiniteQuery({
    queryKey: [
      'tape',
      'news',
      { sku: selectedSku, venue, bigOnly, actor: debouncedActor, fromMs },
    ] as const,
    queryFn: ({ pageParam }) =>
      marketApi.tape({
        sku: selectedSku || undefined,
        venue: venue || undefined,
        big_only: bigOnly || undefined,
        actor: debouncedActor || undefined,
        from_ms: fromMs,
        limit: 50,
        before_id: pageParam,
      }),
    initialPageParam: undefined as number | undefined,
    getNextPageParam: (lastPage) => lastPage.next_cursor ?? undefined,
    staleTime: 2_000,
  })

  const entries = useMemo(
    () => tapeQuery.data?.pages.flatMap((page) => page.items) ?? [],
    [tapeQuery.data?.pages],
  )
  const total = tapeQuery.data?.pages[0]?.total ?? entries.length
  const printSkus = useMemo(() => {
    const unique = [...new Set(entries.map((entry) => entry.sku))]
    return unique.slice(0, 80)
  }, [entries])
  const lookup = useSkuLookup(printSkus)
  const meId = me.data?.id ?? ''
  const directory = useActorDirectory(meId)

  const scrollToTop = (behavior: ScrollBehavior) => {
    const node = listRef.current
    if (!node) {
      return
    }
    if (typeof node.scrollTo === 'function') {
      node.scrollTo({ top: 0, behavior })
    } else {
      node.scrollTop = 0
    }
  }

  useEffect(() => {
    const newestId = entries[0]?.id ?? null
    const previousId = newestEntryIdRef.current
    if (previousId == null) {
      newestEntryIdRef.current = newestId
      return
    }
    if (newestId == null || newestId === previousId) {
      return
    }
    const previousIndex = entries.findIndex((entry) => entry.id === previousId)
    const arrived = previousIndex === -1 ? entries.length : previousIndex
    newestEntryIdRef.current = newestId
    if (arrived <= 0) {
      return
    }
    if (followLive && !reducedMotion) {
      scrollToTop('smooth')
    } else {
      setNewPrintsCount((count) => count + arrived)
    }
    // Scroll behavior intentionally depends only on entry arrivals and the
    // current follow/reduced-motion preference.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [entries, followLive, reducedMotion])

  const resumeFollowLive = () => {
    setFollowLive(true)
    setNewPrintsCount(0)
    if (!reducedMotion) {
      scrollToTop('smooth')
    }
  }

  const toggleFollowLive = () => {
    if (followLive) {
      setFollowLive(false)
      return
    }
    resumeFollowLive()
  }

  const handleTapeScroll = () => {
    const node = listRef.current
    if (!node) {
      return
    }
    if (followLive && node.scrollTop > TAPE_SCROLL_TOP_THRESHOLD_PX) {
      setFollowLive(false)
    }
  }

  const visibleEntries = useMemo(() => entries.slice(0, TAPE_MAX_ROWS), [entries])

  const hasFilters = Boolean(
    selectedSku || venue || bigOnly || debouncedActor || range !== 'all',
  )
  const resetFilters = () => {
    setSearchText('')
    setSelectedSku('')
    setVenue('')
    setBigOnly(false)
    setActorInput('')
    setRange('all')
    setNewPrintsCount(0)
  }

  const handle = (id: string) => directory.label(id, 'Trader')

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
          <>
            <div
              ref={listRef}
              onScroll={handleTapeScroll}
              data-testid="tape-list"
              className="max-h-[70vh] overflow-y-auto"
            >
              <Table>
                <THead>
                  <TR>
                    <TH>Time</TH>
                    <TH>Venue</TH>
                    <TH>Item</TH>
                    <TH className="text-right">Qty</TH>
                    <TH className="text-right">Price</TH>
                    <TH className="text-right">Value</TH>
                    <TH>Buyer → Seller</TH>
                    <TH className="text-right">Replay</TH>
                  </TR>
                </THead>
                <TBody>
                  {visibleEntries.map((entry) => {
                  const detail = lookup.get(entry.sku)
                  const displayName = itemDisplayName({ name: detail?.name, sku: entry.sku })
                  return (
                    <TR
                      key={entry.id}
                      className={cn(
                        entry.big_print &&
                          'bg-lavender/[0.055] hover:bg-lavender/[0.08]',
                      )}
                    >
                      <TD className="num whitespace-nowrap text-micro text-text3">
                        {formatWorldTime(entry.world_time_ms)}
                      </TD>
                      <TD>
                        <div className="flex flex-wrap items-center gap-1">
                          <Badge tone={VENUE_TONE[entry.venue] ?? 'neutral'} className="text-micro">
                            {VENUE_LABEL[entry.venue] ?? entry.venue.toUpperCase()}
                          </Badge>
                          {entry.big_print && (
                            <Badge tone="lavender" className="text-micro font-bold">
                              BIG PRINT
                            </Badge>
                          )}
                          <PrintTags side={entry.side} relatedIds={entry.related_ids} />
                        </div>
                      </TD>
                      <TD>
                        <div className="flex items-center gap-2">
                          <ItemImage
                            image={detail?.image}
                            alt={displayName}
                            className="size-8 shrink-0 rounded-lg border border-line/60 bg-bg/50"
                          />
                          <div className="min-w-0">
                            <Link
                              to={`/market/${encodeURIComponent(entry.sku)}`}
                              className="block max-w-[220px] truncate text-xs font-medium text-text hover:text-lavender-dim"
                              title={`${displayName} · ${entry.sku}`}
                            >
                              {displayName}
                            </Link>
                          </div>
                        </div>
                      </TD>
                      <TD className="num text-right">{formatQty(entry.qty)}</TD>
                      <TD className="num text-right font-medium text-text">
                        {formatUsd(entry.unit_price_cents)}
                      </TD>
                      <TD className="num text-right font-medium text-text">
                        {formatUsd(entry.gross_cents)}
                      </TD>
                      <TD className="max-w-[220px]">
                        <span className="flex items-center gap-1.5 text-micro">
                          <span
                            className={cn(
                              'truncate',
                              entry.buyer_id === meId ? 'font-semibold text-lavender-dim' : 'text-text2',
                            )}
                            title={entry.buyer_id}
                          >
                            {handle(entry.buyer_id)}
                          </span>
                          <ArrowRight className="size-3 shrink-0 text-text3" aria-hidden />
                          <span
                            className={cn(
                              'truncate',
                              entry.seller_id === meId ? 'font-semibold text-lavender' : 'text-text2',
                            )}
                            title={entry.seller_id}
                          >
                            {handle(entry.seller_id)}
                          </span>
                        </span>
                      </TD>
                      <TD className="text-right">
                        <Link
                          to={`/replay?sku=${encodeURIComponent(entry.sku)}&at=${entry.world_time_ms}`}
                          className="inline-flex items-center gap-1 rounded-lg border border-line px-2 py-1 text-micro font-semibold text-lavender-dim transition-colors hover:border-lavender-dim/40 hover:bg-lavender-dim/10"
                          title="Replay this print on the tape timeline"
                          aria-label={`Replay ${displayName} print from ${formatWorldTime(entry.world_time_ms)}`}
                        >
                          <PlayCircle className="size-3.5" aria-hidden /> Replay
                        </Link>
                      </TD>
                    </TR>
                  )
                })}
                </TBody>
              </Table>
            </div>
            {entries.length > TAPE_MAX_ROWS && (
              <p className="border-t border-line px-4 py-2 text-micro text-text3" role="note">
                Showing the newest {TAPE_MAX_ROWS} of {entries.length} loaded prints. Refine filters
                or load another view for older prints.
              </p>
            )}
            <ListWindowControls
              visible={visibleEntries.length}
              total={
                entries.length > TAPE_MAX_ROWS
                  ? visibleEntries.length
                  : Math.max(visibleEntries.length, total)
              }
              step={50}
              hasMore={Boolean(tapeQuery.hasNextPage)}
              onShowMore={() => void tapeQuery.fetchNextPage()}
              loadingMore={tapeQuery.isFetchingNextPage}
              stale={tapeQuery.isFetching && Boolean(tapeQuery.data)}
              staleLabel="Refreshing tape — showing the last loaded prints…"
              loadMoreLabel="Load more prints"
              itemLabel="prints"
              ariaLabel="Global tape pagination"
            />
          </>
        )}
      </section>
    </div>
  )
}

