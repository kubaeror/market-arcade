import { useMemo, useState } from 'react'
import { Layers, RotateCcw, SearchX, Trophy } from 'lucide-react'

import { useCollections } from '../../hooks/queries'
import type { CollectionSummary } from '../../api/types'
import { formatPercentBps, formatQty } from '../../lib/format'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import {
  collectionStatusCounts,
  filterCollections,
  type CollectionStatusFilter,
} from '../../lib/collections'
import { Button } from '../../components/ui/Button'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { SearchInput } from '../../components/ui/SearchInput'
import { SkeletonGrid } from '../../components/ui/Skeleton'
import { Tabs } from '../../components/ui/Tabs'
import { ProgressBar } from '../../components/ui/ProgressBar'
import { Badge } from '../../components/ui/Badge'
import { CollectionCard } from '../../components/collections/CollectionCard'
import { CollectionDetailModal } from '../../components/collections/CollectionDetailModal'

export function CollectionsPage() {
  const listQuery = useCollections()
  const [status, setStatus] = useState<CollectionStatusFilter>('all')
  const [search, setSearch] = useState('')
  const [selectedId, setSelectedId] = useState<string | null>(null)

  const items = useMemo(() => listQuery.data?.items ?? [], [listQuery.data?.items])
  const counts = useMemo(() => collectionStatusCounts(items), [items])
  const filtered = useMemo(() => filterCollections(items, status, search), [items, status, search])
  const viewerProgress = listQuery.data?.viewer_progress ?? null

  const resetControls = () => {
    setStatus('all')
    setSearch('')
  }

  return (
    <PageShell width="wide">
      <PageHeader
        hero
        ariaLabel="Collection album overview"
        icon={<Layers className="size-5" aria-hidden />}
        eyebrow="Collection album"
        title="Track every collection"
        subtitle={
          <>
            Browse all {formatQty(listQuery.data?.total ?? items.length)} CS2 collections, see
            their catalog items and check which ones your active profile owns — instances and
            stack quantities both count.
          </>
        }
        badges={
          !viewerProgress ? (
            <Badge tone="outline">Album progress unavailable without an active session</Badge>
          ) : undefined
        }
      >
        {viewerProgress && (
          <div className="space-y-2">
            <div className="grid w-full gap-2 sm:grid-cols-4">
              <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Completed</p>
                <p className="num mt-0.5 flex items-center gap-1 text-sm font-bold text-mint">
                  <Trophy className="size-3.5" aria-hidden />
                  {formatQty(viewerProgress.completed_count)}
                </p>
              </div>
              <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Started</p>
                <p className="num mt-0.5 text-sm font-bold text-text">
                  {formatQty(viewerProgress.started_count)}
                </p>
              </div>
              <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Items owned</p>
                <p className="num mt-0.5 text-sm font-bold text-text">
                  {formatQty(viewerProgress.owned_distinct)} / {formatQty(viewerProgress.total_distinct)}
                </p>
              </div>
              <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
                <p className="text-micro tracking-wide text-text3 uppercase">Album progress</p>
                <p className="num mt-0.5 text-sm font-bold text-lavender">
                  {formatPercentBps(viewerProgress.completion_bps, {
                    signed: false,
                    decimals: 1,
                    trim: true,
                  })}
                </p>
              </div>
            </div>
            <ProgressBar
              value={viewerProgress.completion_bps}
              max={10_000}
              tone="lavender"
              label="Collection album completion"
              className="[&_span]:sr-only"
            />
          </div>
        )}
      </PageHeader>

      <div className="flex flex-col gap-3 rounded-panel border border-line bg-surface p-3 lg:flex-row lg:items-center lg:justify-between">
        <SearchInput
          value={search}
          onChange={setSearch}
          placeholder="Search collections, categories or items…"
          aria-label="Search collections"
          inputSize="sm"
          containerClassName="w-full lg:max-w-sm"
        />
        <Tabs<CollectionStatusFilter>
          ariaLabel="Filter collections by progress"
          variant="pills"
          size="sm"
          value={status}
          onChange={setStatus}
          items={[
            { id: 'all', label: 'All', count: items.length },
            { id: 'completed', label: 'Completed', count: counts.completed },
            { id: 'in_progress', label: 'In progress', count: counts.in_progress },
            { id: 'missing', label: 'Not started', count: counts.missing },
          ]}
        />
      </div>

      {listQuery.isError && listQuery.data ? (
        <ErrorState
          error={listQuery.error}
          title="Refresh failed — showing cached collections"
          onRetry={() => void listQuery.refetch()}
          compact
        />
      ) : null}

      {listQuery.isLoading && !listQuery.data ? (
        <SkeletonGrid
          label="Loading collections…"
          count={8}
          columnsClassName="grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4"
        />
      ) : listQuery.isError && !listQuery.data ? (
        <ErrorState
          error={listQuery.error}
          title="Could not load the collection album"
          onRetry={() => void listQuery.refetch()}
        />
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={search.trim() ? <SearchX className="size-5" /> : <Layers className="size-5" />}
          title={search.trim() ? 'No collections match this search' : 'No collections in this view'}
          description={
            search.trim()
              ? 'Try a broader collection, category or item name, or clear the filters.'
              : 'Switch progress status or clear the search to see all collections.'
          }
          action={
            <Button
              variant="secondary"
              size="sm"
              onClick={resetControls}
              leftIcon={<RotateCcw className="size-3.5" />}
            >
              Clear album filters
            </Button>
          }
        />
      ) : (
        <>
          <div className="flex flex-wrap items-center justify-between gap-2 text-micro text-text3">
            <p className="num">
              Showing <span className="text-text2">{formatQty(filtered.length)}</span> of{' '}
              <span className="text-text2">{formatQty(items.length)}</span> collections
            </p>
            {!viewerProgress && (
              <Badge tone="outline">Progress unavailable without an active session</Badge>
            )}
          </div>
          <div
            className="grid grid-cols-1 gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4"
            data-testid="collections-grid"
          >
            {filtered.map((collection: CollectionSummary) => (
              <CollectionCard
                key={collection.id}
                collection={collection}
                onOpen={setSelectedId}
              />
            ))}
          </div>
        </>
      )}

      <CollectionDetailModal collectionId={selectedId} onClose={() => setSelectedId(null)} />
    </PageShell>
  )
}
