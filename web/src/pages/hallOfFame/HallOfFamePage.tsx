import { useState } from 'react'
import { Layers, Sparkles, Trophy, Users } from 'lucide-react'

import { useHallOfFame } from '../../hooks/queries'
import { HALL_TABS, hallBoardCounts, type HallTab } from '../../lib/hallOfFame'
import { Badge } from '../../components/ui/Badge'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Skeleton, SkeletonGrid } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'
import { CollectorCard, CraftCard, FloatCard } from './hallOfFameCards'
import { BoardHeader, StatsGrid, ViewerStanding } from './hallOfFameParts'

export function HallOfFamePage() {
  const query = useHallOfFame()
  const data = query.data
  const [tab, setTab] = useState<HallTab>('float_museum')
  const counts = data
    ? hallBoardCounts(data)
    : { float_museum: 0, top_crafts: 0, top_collectors: 0 }
  const loading = query.isLoading && !data

  return (
    <PageShell width="wide">
      <PageHeader
        hero
        ariaLabel="Hall of Fame overview"
        icon={<Trophy className="size-5" aria-hidden />}
        eyebrow="Public Hall of Fame · Float Museum"
        title="The rarest floats, crafts and collectors"
        subtitle="A live public showcase built from concrete inventory only — real owned instances and stacks, never virtual storefront stock. Float Museum ranks raw floats globally, with variant-range position as secondary context alongside sticker craft uplift and collection breadth."
        badges={
          <Badge tone="outline" className="bg-canvas/60">
            Public data only · retired profiles and house books excluded
          </Badge>
        }
      >
        {data ? (
          <StatsGrid stats={data.stats} />
        ) : loading ? (
          <div className="grid grid-cols-2 gap-2 lg:grid-cols-4" aria-hidden>
            {Array.from({ length: 4 }).map((_, index) => (
              <Skeleton key={index} className="h-[66px] w-full rounded-card" />
            ))}
          </div>
        ) : null}
      </PageHeader>

      {data?.viewer && <ViewerStanding viewer={data.viewer} />}

      <div className="flex flex-col gap-3 rounded-panel border border-line bg-surface p-3">
        <Tabs<HallTab>
          ariaLabel="Hall of Fame boards"
          variant="pills"
          size="sm"
          value={tab}
          onChange={setTab}
          items={HALL_TABS.map((item) => ({
            id: item.id,
            label: item.label,
            count: counts[item.id],
          }))}
        />
      </div>

      {query.isError && data ? (
        <ErrorState
          error={query.error}
          title="Refresh failed — showing cached Hall of Fame"
          onRetry={() => void query.refetch()}
          compact
        />
      ) : null}

      {loading ? (
        <div data-testid="hall-of-fame-skeleton" aria-label="Loading Hall of Fame">
          <SkeletonGrid
            label="Loading Hall of Fame"
            count={6}
            columnsClassName="grid-cols-1 gap-3 lg:grid-cols-2"
          />
        </div>
      ) : query.isError && !data ? (
        <ErrorState
          error={query.error}
          title="Could not load the Hall of Fame"
          onRetry={() => void query.refetch()}
        />
      ) : data && tab === 'float_museum' ? (
        <section aria-label="Float Museum board">
          <BoardHeader
            title="Float Museum"
            description="Concrete unique skins ranked by raw float (lowest first), then rarity and display value. Variant-range position is shown as secondary context."
          />
          {data.float_museum.length === 0 ? (
            <EmptyState
              icon={<Sparkles className="size-5" />}
              title="No public floats on display yet"
              description="Concrete unique skins owned by public profiles or venue showcases will appear here. Retired profiles, house books and virtual stock are excluded."
            />
          ) : (
            <ol className="grid grid-cols-1 gap-3 lg:grid-cols-2" data-testid="hall-float-grid">
              {data.float_museum.map((entry) => (
                <li key={entry.instance_id} className="min-w-0">
                  <FloatCard entry={entry} />
                </li>
              ))}
            </ol>
          )}
        </section>
      ) : data && tab === 'top_crafts' ? (
        <section aria-label="Top Crafts board">
          <BoardHeader
            title="Top Crafts"
            description="Concrete unique instances with applied stickers, ranked by deterministic engine sticker uplift, then sticker reference value and count."
          />
          {data.top_crafts.length === 0 ? (
            <EmptyState
              icon={<Layers className="size-5" />}
              title="No public sticker crafts yet"
              description="Apply stickers to a public profile's unique skin and it will show up here with sticker names, values and uplift."
            />
          ) : (
            <ol className="space-y-3" data-testid="hall-craft-list">
              {data.top_crafts.map((entry) => (
                <li key={entry.instance_id} className="min-w-0">
                  <CraftCard entry={entry} />
                </li>
              ))}
            </ol>
          )}
        </section>
      ) : data && tab === 'top_collectors' ? (
        <section aria-label="Top Collectors board">
          <BoardHeader
            title="Top Collectors"
            description="Non-retired public profiles ranked by collector breadth: distinct SKUs, owned unique instances and completed collections. Balances and net worth are never shown."
          />
          {data.top_collectors.length === 0 ? (
            <EmptyState
              icon={<Users className="size-5" />}
              title="No public collectors ranked yet"
              description="Profiles with at least one owned item will appear here once they hold concrete inventory."
            />
          ) : (
            <ol className="grid grid-cols-1 gap-3 xl:grid-cols-2" data-testid="hall-collector-list">
              {data.top_collectors.map((entry) => (
                <li key={entry.profile_id} className="min-w-0">
                  <CollectorCard entry={entry} />
                </li>
              ))}
            </ol>
          )}
        </section>
      ) : (
        <EmptyState
          icon={<Trophy className="size-5" />}
          title="Hall of Fame is waiting for its first exhibit"
          description="No public concrete inventory or ranked collectors exist in this world yet."
        />
      )}
    </PageShell>
  )
}
