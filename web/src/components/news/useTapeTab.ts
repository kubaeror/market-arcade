import { useEffect, useMemo, useRef, useState } from 'react'
import { useInfiniteQuery } from '@tanstack/react-query'

import { marketApi } from '../../api/endpoints'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useMe, useMarketItems, useWorldStatus } from '../../hooks/queries'
import { useDebouncedValue } from '../../hooks/useDebouncedValue'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { tapeTimeRangeFromMs, type TapeTimeRange } from '../../lib/news'

export const TAPE_MAX_ROWS = 300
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

export function useTapeTab() {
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

  return {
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
  }
}

export type TapeTabModel = ReturnType<typeof useTapeTab>
