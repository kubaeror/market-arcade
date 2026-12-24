import { useMemo } from 'react'
import { Radio } from 'lucide-react'

import { useGameFeed } from '../../hooks/gamesQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  gamePoolLabel,
  gameRarityLabel,
} from '../../lib/gameFilters'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Skeleton } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'

/** Public live-drop feed (real recorded game results only, newest first). */
export function GameFeedPanel({ limit = 50 }: { limit?: number }) {
  const feedQuery = useGameFeed(limit)
  const items = useMemo(() => feedQuery.data?.items ?? [], [feedQuery.data?.items])
  const skus = useMemo(
    () => [...new Set(items.map((item) => item.sku).filter((sku): sku is string => Boolean(sku)))],
    [items],
  )
  const lookup = useSkuLookup(skus)

  return (
    <section
      aria-label="Live drop feed"
      data-testid="game-feed-panel"
      className="min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <header>
        <h2 className="flex items-center gap-2 font-display text-sm font-semibold text-text">
          <Radio className="size-4 text-lavender-dim" aria-hidden /> Live drop feed
        </h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Public-safe newest-first records of real case drops, upgrader wins and battle winners. No
          fabricated entries.
        </p>
      </header>

      {feedQuery.isLoading && !feedQuery.data ? (
        <div className="space-y-2" aria-hidden>
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-14 w-full rounded-card" />
          ))}
        </div>
      ) : feedQuery.isError && !feedQuery.data ? (
        <ErrorState
          error={feedQuery.error}
          title="Could not load live drops"
          onRetry={() => void feedQuery.refetch()}
          compact
        />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Radio className="size-5" />}
          title="No live drops yet"
          description="Public case drops valued at or above the visibility floor, upgrader wins and battle winners will appear here."
          className="py-8"
        />
      ) : (
        <ul className="space-y-2">
          {items.map((entry) => {
            const resolved = entry.sku ? lookup.get(entry.sku) : undefined
            const name = entry.sku
              ? itemDisplayName({ name: resolved?.name, sku: entry.sku })
              : 'Unknown item'
            return (
              <li
                key={entry.id}
                data-testid="game-feed-entry"
                data-feed-id={entry.id}
                className="rounded-card border border-line/70 bg-bg/40 p-2.5 text-xs"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="min-w-0">
                    <p className="flex flex-wrap items-center gap-1.5 font-semibold text-text">
                      {humanizeKey(entry.kind)}
                      <span className="font-normal text-text3">· {entry.actor_name}</span>
                      <Badge tone={entry.actor_kind === 'bot' ? 'info' : 'lavender-dim'} className="px-1.5 py-0 text-[9px]">
                        {entry.actor_kind === 'bot' ? 'Bot' : 'Profile'}
                      </Badge>
                      {entry.big_pull && (
                        <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
                          BIG PULL
                        </Badge>
                      )}
                    </p>
                    <p className="mt-0.5 truncate text-[11px] text-text2" title={entry.sku ?? ''}>
                      {name}
                    </p>
                    <p className="num mt-0.5 truncate text-[10px] text-text3">{entry.sku ?? '—'}</p>
                  </div>
                  <div className="shrink-0 text-right">
                    <p className="num text-sm font-bold text-text">{formatUsd(entry.value_cents)}</p>
                    <p className="num text-[10px] text-text3">{formatWorldTime(entry.world_time_ms)}</p>
                  </div>
                </div>
                <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
                  {entry.case_rarity && (
                    <Badge tone="lavender-dim" className="px-1.5 py-0 text-[9px]">
                      {gameRarityLabel(entry.case_rarity)}
                    </Badge>
                  )}
                  {entry.pool_type && (
                    <Badge tone="neutral" className="px-1.5 py-0 text-[9px]">
                      {gamePoolLabel(entry.pool_type)}
                    </Badge>
                  )}
                  {entry.mode && (
                    <Badge tone="outline" className="px-1.5 py-0 text-[9px]">
                      {entry.mode === 'highest' ? 'Highest' : 'Underdog'}
                    </Badge>
                  )}
                  {entry.case_id && (
                    <span className="num text-[10px] text-text3">{entry.case_id}</span>
                  )}
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </section>
  )
}
