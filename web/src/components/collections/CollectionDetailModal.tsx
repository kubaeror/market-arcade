import { Link } from 'react-router-dom'
import { ArrowUpRight, Layers } from 'lucide-react'

import { useCollectionDetail } from '../../hooks/queries'
import { itemDisplayName } from '../../lib/skuDisplay'
import { formatPercentBps, formatQty } from '../../lib/format'
import { Badge, RarityPill } from '../ui/Badge'
import { EmptyState, ErrorState } from '../ui/States'
import { ItemImage } from '../ui/ItemImage'
import { Modal } from '../ui/Modal'
import { ProgressBar } from '../ui/ProgressBar'
import { Skeleton, SkeletonRows } from '../ui/Skeleton'

export interface CollectionDetailModalProps {
  collectionId: string | null
  onClose: () => void
}

export function CollectionDetailModal({ collectionId, onClose }: CollectionDetailModalProps) {
  const detailQuery = useCollectionDetail(collectionId)
  const detail = detailQuery.data
  const progress = detail?.progress
  const completed = Boolean(progress?.completed)

  return (
    <Modal
      open={Boolean(collectionId)}
      onClose={onClose}
      title={detail?.name ?? 'Collection detail'}
      description={
        detail
          ? [
              detail.release_date ? `Released ${detail.release_date}` : null,
              `${formatQty(detail.item_count)} catalog items`,
            ]
              .filter(Boolean)
              .join(' · ')
          : undefined
      }
      size="xl"
      bodyClassName="space-y-4"
    >
      {detailQuery.isError && detail ? (
        <ErrorState
          error={detailQuery.error}
          title="Refresh failed — showing cached collection detail"
          onRetry={() => void detailQuery.refetch()}
          compact
        />
      ) : null}

      {detailQuery.isLoading && !detail ? (
        <div className="space-y-3">
          <Skeleton className="h-16 w-full" />
          <SkeletonRows rows={6} />
        </div>
      ) : detailQuery.isError && !detail ? (
        <ErrorState
          error={detailQuery.error}
          title="Could not load this collection"
          onRetry={() => void detailQuery.refetch()}
          compact
        />
      ) : detail ? (
        <>
          {progress && (
            <section
              aria-label="Collection progress"
              className="rounded-card border border-line bg-raised/45 p-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <p className="text-xs font-semibold text-text">
                    {formatQty(progress.owned_distinct)} of{' '}
                    {formatQty(progress.total_distinct)} distinct items owned
                  </p>
                  <p className="num mt-0.5 text-[11px] text-text3">
                    {formatQty(progress.owned_units)} total units ·{' '}
                    {formatPercentBps(progress.completion_bps, {
                      signed: false,
                      decimals: 1,
                      trim: true,
                    })}
                  </p>
                </div>
                {completed && <Badge tone="mint">Completed</Badge>}
              </div>
              <ProgressBar
                value={progress.completion_bps}
                max={10_000}
                tone={completed ? 'profit' : 'lavender-dim'}
                label="Collection completion"
                className="mt-2 [&_span]:sr-only"
              />
            </section>
          )}

          {detail.categories.length > 0 && (
            <div className="flex flex-wrap items-center gap-1.5" aria-label="Category breakdown">
              {detail.categories.map((category) => (
                <Badge key={category.category} tone="neutral">
                  {category.category_name} · {category.count}
                </Badge>
              ))}
            </div>
          )}

          {detail.items.length === 0 ? (
            <EmptyState
              icon={<Layers className="size-5" />}
              title="No catalog items mapped"
              description="This collection exists in the catalog metadata but has no base items assigned in the current data."
            />
          ) : (
            <div className="space-y-4">
              {detail.categories.map((category) => {
                const items = detail.items.filter((item) => item.category === category.category)
                if (items.length === 0) {
                  return null
                }
                return (
                  <section key={category.category} aria-label={category.category_name}>
                    <div className="mb-2 flex items-center justify-between gap-2">
                      <h3 className="font-display text-xs font-semibold tracking-wide text-text2 uppercase">
                        {category.category_name}
                      </h3>
                      <span className="num text-[10px] text-text3">{category.count} items</span>
                    </div>
                    <ul className="grid gap-2 sm:grid-cols-2">
                      {items.map((item) => {
                        const displayName = itemDisplayName({
                          name: item.name,
                          base_id: item.base_id,
                        })
                        return (
                          <li
                            key={item.base_id}
                            className="flex items-center gap-3 rounded-card border border-line bg-canvas/45 p-2.5"
                            data-testid="collection-item"
                            data-owned={item.owned ? 'true' : 'false'}
                          >
                            <div
                              className="flex size-12 shrink-0 items-center justify-center overflow-hidden rounded-lg border border-line/70"
                              style={{
                                background: `radial-gradient(90% 90% at 50% 20%, ${item.rarity_color}2e, #17151f 80%)`,
                              }}
                            >
                              <ItemImage image={item.image} alt="" className="size-full p-1" />
                            </div>
                            <div className="min-w-0 flex-1">
                              <p className="truncate text-xs font-semibold text-text" title={displayName}>
                                {displayName}
                              </p>
                              <div className="mt-1 flex flex-wrap items-center gap-1.5">
                                <RarityPill
                                  label={item.rarity_name}
                                  color={item.rarity_color}
                                  className="text-[10px]"
                                />
                                {item.owned ? (
                                  <Badge tone="mint">
                                    Owned{item.owned_units > 1 ? ` · ${formatQty(item.owned_units)}` : ''}
                                  </Badge>
                                ) : (
                                  <Badge tone="neutral">Missing</Badge>
                                )}
                              </div>
                            </div>
                            <Link
                              to={`/market?search=${encodeURIComponent(item.name)}`}
                              aria-label={`Search market for ${displayName}`}
                              title="Find on Market"
                              onClick={onClose}
                              className="inline-flex size-8 shrink-0 items-center justify-center rounded-control border border-line bg-raised/60 text-text2 transition-colors hover:border-purple/45 hover:text-lavender"
                            >
                              <ArrowUpRight className="size-3.5" aria-hidden />
                            </Link>
                          </li>
                        )
                      })}
                    </ul>
                  </section>
                )
              })}
            </div>
          )}
        </>
      ) : null}
    </Modal>
  )
}
