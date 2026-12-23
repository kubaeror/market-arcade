import { CalendarDays, CheckCircle2, Layers } from 'lucide-react'

import type { CollectionSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatPercentBps, formatQty } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { ProgressBar } from '../ui/ProgressBar'

export interface CollectionCardProps {
  collection: CollectionSummary
  onOpen: (id: string) => void
}

export function CollectionCard({ collection, onOpen }: CollectionCardProps) {
  const previews = collection.preview_items.slice(0, 4)
  const progress = collection.progress
  const completed = Boolean(progress?.completed)
  const visibleCategories = collection.categories.slice(0, 2)

  return (
    <article
      className="group relative flex min-w-0 flex-col overflow-hidden rounded-panel border border-line bg-surface shadow-card transition-all duration-200 hover:-translate-y-0.5 hover:border-purple/45 hover:shadow-pop"
      data-testid="collection-card"
      data-collection-id={collection.id}
    >
      <button
        type="button"
        onClick={() => onOpen(collection.id)}
        aria-label={`Open collection ${collection.name}`}
        className="flex h-full w-full flex-col text-left focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-lavender"
      >
        <div className="relative border-b border-line bg-canvas/60 p-2.5">
          {previews.length > 0 ? (
            <div className="grid aspect-[16/9] grid-cols-2 gap-1.5 overflow-hidden rounded-card">
              {previews.map((item) => (
                <div
                  key={item.base_id}
                  className={cn(
                    'relative flex items-center justify-center overflow-hidden rounded-lg border border-line/70',
                    previews.length === 1 && 'col-span-2',
                  )}
                  style={{
                    background: `radial-gradient(95% 95% at 50% 20%, ${item.rarity_color}30, #17151f 78%)`,
                  }}
                >
                  <ItemImage
                    image={item.image}
                    alt=""
                    className="size-full p-2"
                    glowColor={item.rarity_color}
                  />
                </div>
              ))}
            </div>
          ) : (
            <div className="flex aspect-[16/9] flex-col items-center justify-center gap-1.5 rounded-card border border-dashed border-line-strong bg-bg/30 text-text3">
              <Layers className="size-7 opacity-60" aria-hidden />
              <span className="text-[11px] font-medium">No catalog items mapped yet</span>
            </div>
          )}
          <div className="absolute top-4 left-4 flex flex-wrap gap-1.5">
            {completed && (
              <Badge tone="mint" className="shadow-sm">
                <CheckCircle2 className="size-3" aria-hidden /> Completed
              </Badge>
            )}
            {collection.item_count === 0 && (
              <Badge tone="outline" className="bg-canvas/75 backdrop-blur">
                Empty
              </Badge>
            )}
          </div>
        </div>

        <div className="flex flex-1 flex-col gap-2.5 p-3.5">
          <div>
            <h3 className="font-display text-sm leading-snug font-semibold tracking-tight text-text transition-colors group-hover:text-lavender">
              {collection.name}
            </h3>
            <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1 text-[11px] text-text3">
              <span className="num inline-flex items-center gap-1">
                <Layers className="size-3" aria-hidden /> {formatQty(collection.item_count)} items
              </span>
              {collection.release_date && (
                <span className="num inline-flex items-center gap-1">
                  <CalendarDays className="size-3" aria-hidden /> {collection.release_date}
                </span>
              )}
            </div>
          </div>

          {(visibleCategories.length > 0 || collection.categories.length > 2) && (
            <div className="flex flex-wrap items-center gap-1.5">
              {visibleCategories.map((category) => (
                <Badge key={category.category} tone="neutral">
                  {category.category_name}
                </Badge>
              ))}
              {collection.categories.length > 2 && (
                <Badge tone="neutral">+{collection.categories.length - 2}</Badge>
              )}
            </div>
          )}

          <div className="mt-auto border-t border-line pt-2.5">
            {progress ? (
              <div className="space-y-1.5">
                <div className="flex items-center justify-between gap-2 text-[11px]">
                  <span className="num text-text2">
                    {formatQty(progress.owned_distinct)} / {formatQty(progress.total_distinct)}{' '}
                    owned
                  </span>
                  <span className="num font-semibold text-lavender">
                    {formatPercentBps(progress.completion_bps, {
                      signed: false,
                      decimals: 1,
                      trim: true,
                    })}
                  </span>
                </div>
                <ProgressBar
                  value={progress.completion_bps}
                  max={10_000}
                  tone={completed ? 'profit' : 'lavender-dim'}
                  label={`${collection.name} completion`}
                  className="[&_span]:sr-only"
                />
                <p className="num text-[10px] text-text3">
                  {formatQty(progress.owned_units)} total units owned
                </p>
              </div>
            ) : (
              <p className="text-[11px] leading-relaxed text-text3">
                Start a session to track owned items and completion.
              </p>
            )}
          </div>
        </div>
      </button>
    </article>
  )
}
