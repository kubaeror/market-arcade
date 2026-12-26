import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowUpRight, Layers, Sparkles, Trophy, Users } from 'lucide-react'

import type {
  HallCollectorEntry,
  HallCraftEntry,
  HallFloatEntry,
  HallOwner,
  HallStats,
  HallViewer,
} from '../../api/types'
import { useHallOfFame } from '../../hooks/queries'
import {
  collectorProfilePath,
  collectorTitleNames,
  craftComboLabels,
  floatPercentileLabel,
  formatMuseumFloatMicro,
  HALL_TABS,
  hallBoardCounts,
  marketItemPath,
  museumFloatDisplay,
  ownerInitials,
  ownerProfilePath,
  ownerRoleLabel,
  shortInstanceRef,
  type HallTab,
} from '../../lib/hallOfFame'
import { floatView } from '../../lib/floatView'
import { editionLabel, patternTierLabel } from '../../lib/enumLabels'
import { formatPercentBps, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { Avatar } from '../../components/ui/Avatar'
import { Badge, RarityPill, type BadgeTone } from '../../components/ui/Badge'
import { FloatBadges } from '../../components/ui/FloatBadges'
import { ItemImage } from '../../components/ui/ItemImage'
import { ProgressBar } from '../../components/ui/ProgressBar'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { ItemFrame } from '../../components/ui/ItemFrame'
import { SectionHeading } from '../../components/ui/SectionHeading'
import { Skeleton, SkeletonGrid } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'

function ownerTone(owner: HallOwner): BadgeTone {
  if (owner.kind === 'profile') {
    return 'info'
  }
  if (owner.kind === 'bot') {
    return 'info'
  }
  return 'neutral'
}

function OwnerCard({ owner }: { owner: HallOwner }) {
  const profilePath = ownerProfilePath(owner)
  const initials = ownerInitials(owner, owner.handle)
  return (
    <div className="flex min-w-0 items-center gap-2 border-t border-line pt-2.5">
      <Avatar initials={initials} color={owner.avatar_color ?? undefined} size="xs" />
      <div className="min-w-0 flex-1">
        <p className="text-micro tracking-wide text-text3 uppercase">{ownerRoleLabel(owner)}</p>
        {profilePath ? (
          <Link
            to={profilePath}
            className="block truncate text-xs font-semibold text-text transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
          >
            {owner.handle}
          </Link>
        ) : (
          <p className="truncate text-xs font-semibold text-text">{owner.handle}</p>
        )}
      </div>
      <Badge tone={ownerTone(owner)} className="shrink-0">
        {owner.kind === 'profile' ? 'Profile' : owner.kind === 'bot' ? 'Bot' : 'Venue'}
      </Badge>
    </div>
  )
}

function StickerStrip({
  stickers,
}: {
  stickers: Array<{ slot: number; sticker_sku: string; name: string; image: string; value_cents?: number }>
}) {
  if (stickers.length === 0) {
    return null
  }
  return (
    <ul className="flex flex-wrap gap-1.5" aria-label="Applied stickers" data-testid="hall-stickers">
      {stickers.map((sticker) => (
        <li
          key={`${sticker.slot}-${sticker.sticker_sku}`}
          className="flex min-w-0 items-center gap-1.5 rounded-full border border-line bg-canvas/50 py-0.5 pr-2 pl-1 text-micro text-text2"
          title={`${sticker.name}${sticker.value_cents != null ? ` · ${formatUsd(sticker.value_cents)}` : ''}`}
        >
          <ItemImage
            image={sticker.image}
            alt=""
            className="size-5 shrink-0 rounded-full"
            imgClassName="drop-shadow-none"
          />
          <span className="max-w-[170px] truncate">{sticker.name}</span>
          {sticker.value_cents != null && (
            <span className="num shrink-0 text-text3">{formatUsd(sticker.value_cents)}</span>
          )}
        </li>
      ))}
    </ul>
  )
}

function FloatCard({ entry }: { entry: HallFloatEntry }) {
  const itemPath = marketItemPath(entry.sku)
  const display = museumFloatDisplay(entry)
  return (
    <article
      className="group flex min-w-0 flex-col overflow-hidden rounded-panel border border-line bg-surface shadow-card transition-colors hover:border-purple/45"
      data-testid="hall-float-card"
      data-instance-id={entry.instance_id}
    >
      <div className="flex gap-3 border-b border-line bg-canvas/40 p-3">
        <ItemFrame
          image={entry.image}
          alt=""
          color={entry.rarity_color}
          className="size-24 shrink-0 rounded-card"
          imageClassName="p-2"
        >
          <Link
            to={itemPath}
            aria-label={`View ${entry.name} on the Market`}
            className="absolute inset-0 z-10 rounded-card focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-lavender"
          />
        </ItemFrame>
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-start justify-between gap-1.5">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge tone={entry.rank === 1 ? 'profit' : 'lavender'} mono>
                #{entry.rank}
              </Badge>
              <span
                className="num rounded-sm text-micro text-text3 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
                data-testid="hall-instance-ref"
                tabIndex={0}
                title={entry.instance_id}
                aria-label={`${entry.name} instance reference ${shortInstanceRef(entry.instance_id)}`}
              >
                Ref {shortInstanceRef(entry.instance_id)}
              </span>
            </div>
            <div className="flex flex-wrap justify-end gap-1">
              {display.hasFloat && (
                <FloatBadges
                  badges={display.badges}
                  tier={display.tier}
                  testId="hall-float-badges"
                />
              )}
            </div>
          </div>
          <Link
            to={itemPath}
            className="mt-1.5 block font-display text-sm leading-snug font-semibold text-text transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
          >
            {entry.name}
          </Link>
          <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
            <RarityPill label={entry.rarity_name} color={entry.rarity_color} />
            <Badge tone="neutral">{entry.category_name}</Badge>
            {entry.wear_name && <Badge tone="outline">{entry.wear_name}</Badge>}
            {entry.edition && entry.edition !== 'normal' && (
              <Badge tone="info">{editionLabel(entry.edition)}</Badge>
            )}
            {entry.sticker_count > 0 && (
              <Badge tone="info">
                {entry.sticker_count} sticker{entry.sticker_count === 1 ? '' : 's'}
              </Badge>
            )}
          </div>
          {(entry.pattern_label || entry.pattern_tier) && (
            <p className="mt-1.5 flex flex-wrap items-center gap-1 text-micro text-text2">
              <Sparkles className="size-3 text-lavender-dim" aria-hidden />
              {entry.pattern_label ?? patternTierLabel(entry.pattern_tier ?? '') ?? '—'}
              {entry.pattern_label && entry.pattern_tier && (
                <span className="text-text3">· {patternTierLabel(entry.pattern_tier)}</span>
              )}
            </p>
          )}
        </div>
      </div>

      <div className="flex flex-1 flex-col gap-2.5 p-3">
        <dl className="grid grid-cols-2 gap-2 text-micro">
          <div>
            <dt className="text-text3">Float</dt>
            <dd className="num mt-0.5 font-semibold text-text">{display.floatLabel}</dd>
          </div>
          <div>
            <dt className="text-text3">Variant position (of range)</dt>
            <dd className="num mt-0.5 font-semibold text-lavender">
              {display.percentileLabel ?? '—'}
            </dd>
          </div>
          <div>
            <dt className="text-text3">Display value</dt>
            <dd className="num mt-0.5 font-semibold text-text">{formatUsd(entry.display_value_cents)}</dd>
          </div>
          <div>
            <dt className="text-text3">Variant range</dt>
            <dd className="num mt-0.5 text-text2">{display.rangeLabel}</dd>
          </div>
        </dl>
        {display.percentileBps != null && (
          <ProgressBar
            value={display.percentileBps}
            max={10_000}
            tone="lavender"
            size="xs"
            label={`${entry.name} variant position of range`}
            className="[&_span]:sr-only"
          />
        )}
        {display.hasFloat && (
          <p className="num text-micro text-text3">
            0% = variant minimum float · 100% = variant maximum float
          </p>
        )}
        <StickerStrip stickers={entry.stickers} />
        <div className="mt-auto space-y-2.5">
          <OwnerCard owner={entry.owner} />
          <Link
            to={itemPath}
            className="inline-flex items-center gap-1 text-micro font-semibold text-lavender-dim transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
          >
            Inspect on Market <ArrowUpRight className="size-3" aria-hidden />
          </Link>
        </div>
      </div>
    </article>
  )
}

function CraftCard({ entry }: { entry: HallCraftEntry }) {
  const itemPath = marketItemPath(entry.sku)
  const comboLabels = craftComboLabels(entry)
  const floats = floatView({
    floatless: entry.floatless,
    float_micro: entry.float_micro,
  })
  return (
    <article
      className="group flex min-w-0 flex-col gap-3 overflow-hidden rounded-panel border border-line bg-surface p-3 shadow-card transition-colors hover:border-purple/45 sm:flex-row"
      data-testid="hall-craft-card"
      data-instance-id={entry.instance_id}
    >
      <ItemFrame
        image={entry.image}
        alt=""
        color={entry.rarity_color}
        className="aspect-[4/3] w-full shrink-0 rounded-card sm:size-28 sm:aspect-auto"
        imageClassName="p-2"
      >
        <Link
          to={itemPath}
          aria-label={`View ${entry.name} on the Market`}
          className="absolute inset-0 z-10 rounded-card focus-visible:outline-2 focus-visible:outline-offset-[-2px] focus-visible:outline-lavender"
        />
      </ItemFrame>
      <div className="flex min-w-0 flex-1 flex-col gap-2">
        <div className="flex flex-wrap items-start justify-between gap-2">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-1.5">
              <Badge tone={entry.rank === 1 ? 'profit' : 'lavender'} mono>
                #{entry.rank}
              </Badge>
              <RarityPill label={entry.rarity_name} color={entry.rarity_color} />
              {entry.wear_name && <Badge tone="outline">{entry.wear_name}</Badge>}
              {comboLabels.map((label) => (
                <Badge key={label} tone="info">
                  {label}
                </Badge>
              ))}
              <span
                className="num rounded-sm text-micro text-text3 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
                data-testid="hall-craft-instance-ref"
                tabIndex={0}
                title={entry.instance_id}
                aria-label={`${entry.name} instance reference ${shortInstanceRef(entry.instance_id)}`}
              >
                Ref {shortInstanceRef(entry.instance_id)}
              </span>
            </div>
            <Link
              to={itemPath}
              className="mt-1 block font-display text-sm leading-snug font-semibold text-text transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
            >
              {entry.name}
            </Link>
          </div>
          <div className="text-right">
            <p className="text-micro tracking-wide text-text3 uppercase">Sticker uplift</p>
            <p className="num text-sm font-bold text-mint">{formatUsd(entry.sticker_uplift_cents)}</p>
            <p className="num text-micro text-text3">
              +{formatPercentBps(entry.sticker_premium_bps, { signed: false, decimals: 1, trim: true })} of FVM
            </p>
          </div>
        </div>
        <dl className="grid grid-cols-2 gap-2 text-micro sm:grid-cols-4">
          <div>
            <dt className="text-text3">Slots used</dt>
            <dd className="num mt-0.5 font-semibold text-text">
              {entry.sticker_count} / {entry.sticker_slots_total}
            </dd>
          </div>
          <div>
            <dt className="text-text3">Sticker refs</dt>
            <dd className="num mt-0.5 font-semibold text-text">{formatUsd(entry.sticker_total_value_cents)}</dd>
          </div>
          <div>
            <dt className="text-text3">Display value</dt>
            <dd className="num mt-0.5 font-semibold text-text">{formatUsd(entry.display_value_cents)}</dd>
          </div>
          <div>
            <dt className="text-text3">Float</dt>
            <dd className="num mt-0.5 text-text2">
              {floats.float_micro != null ? formatMuseumFloatMicro(floats.float_micro) : '—'}
            </dd>
          </div>
        </dl>
        {!floats.floatless && entry.pattern_label && (
          <p className="flex items-center gap-1 text-micro text-text2">
            <Sparkles className="size-3 text-lavender-dim" aria-hidden />
            {entry.pattern_label}
            {entry.pattern_tier && <span className="text-text3">· {patternTierLabel(entry.pattern_tier)}</span>}
          </p>
        )}
        <StickerStrip stickers={entry.stickers} />
        <div className="mt-auto flex flex-wrap items-end justify-between gap-2">
          <div className="min-w-[180px] flex-1">
            <OwnerCard owner={entry.owner} />
          </div>
          <Link
            to={itemPath}
            className="inline-flex items-center gap-1 text-micro font-semibold text-lavender-dim transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
          >
            Inspect on Market <ArrowUpRight className="size-3" aria-hidden />
          </Link>
        </div>
      </div>
    </article>
  )
}

function rankTone(rank: number): BadgeTone {
  if (rank === 1) return 'profit'
  if (rank === 2) return 'lavender'
  if (rank === 3) return 'info'
  return 'neutral'
}

function CollectorCard({ entry }: { entry: HallCollectorEntry }) {
  const profilePath = collectorProfilePath(entry)
  const titleLabels = collectorTitleNames(entry.titles)
  return (
    <article
      className="flex min-w-0 flex-col gap-3 rounded-panel border border-line bg-surface p-3 shadow-card transition-colors hover:border-purple/45"
      data-testid="hall-collector-card"
      data-profile-id={entry.profile_id}
    >
      <div className="flex items-start gap-3">
        <Avatar
          initials={entry.avatar.initials}
          color={entry.avatar.color}
          size="md"
          label={`${entry.name} avatar`}
        />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone={rankTone(entry.rank)} mono>
              #{entry.rank}
            </Badge>
            <Badge tone="outline">{humanizeKey(entry.difficulty)}</Badge>
            {entry.division_name && <Badge tone="neutral">{entry.division_name}</Badge>}
          </div>
          <Link
            to={profilePath}
            className="mt-1 block truncate font-display text-sm font-semibold text-text transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
          >
            {entry.name}
          </Link>
          {titleLabels.length > 0 && (
            <div className="mt-1.5 flex flex-wrap gap-1" aria-label={`${entry.name} titles`}>
              {titleLabels.map((title) => (
                <Badge key={title} tone="info">
                  {title}
                </Badge>
              ))}
            </div>
          )}
        </div>
        <div className="shrink-0 text-right">
          <p className="text-micro tracking-wide text-text3 uppercase">Collector score</p>
          <p className="num text-lg font-extrabold text-lavender">{formatQty(entry.collector_score)}</p>
        </div>
      </div>
      <dl className="grid grid-cols-2 gap-2 border-t border-line pt-2.5 text-micro sm:grid-cols-4">
        <div>
          <dt className="text-text3">Unique instances</dt>
          <dd className="num mt-0.5 font-semibold text-text">{formatQty(entry.owned_instances)}</dd>
        </div>
        <div>
          <dt className="text-text3">Distinct SKUs</dt>
          <dd className="num mt-0.5 font-semibold text-text">{formatQty(entry.distinct_skus)}</dd>
        </div>
        <div>
          <dt className="text-text3">Completed collections</dt>
          <dd className="num mt-0.5 font-semibold text-text">
            {formatQty(entry.completed_collections)} / {formatQty(entry.started_collections)} started
          </dd>
        </div>
        <div>
          <dt className="text-text3">Stackable units</dt>
          <dd className="num mt-0.5 font-semibold text-text">{formatQty(entry.stack_units)}</dd>
        </div>
      </dl>
      <div className="mt-auto flex items-center justify-between gap-2 border-t border-line pt-2.5">
        <span className="text-micro text-text3">
          Score = distinct SKUs + instances + 10 × completed collections
        </span>
        <Link
          to={profilePath}
          className="inline-flex shrink-0 items-center gap-1 text-micro font-semibold text-lavender-dim transition-colors hover:text-lavender focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-lavender"
        >
          Public profile <ArrowUpRight className="size-3" aria-hidden />
        </Link>
      </div>
    </article>
  )
}

function StatsGrid({ stats }: { stats: HallStats }) {
  return (
    <div className="relative mt-4 grid grid-cols-2 gap-2 lg:grid-cols-4" data-testid="hall-stats">
      <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Public instances</p>
        <p className="num mt-0.5 text-sm font-bold text-text">{formatQty(stats.public_instances)}</p>
        <p className="text-micro text-text3">{formatQty(stats.public_owners)} public owners</p>
      </div>
      <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Best float</p>
        <p className="num mt-0.5 text-sm font-bold text-lavender">
          {stats.best_float_micro != null ? formatMuseumFloatMicro(stats.best_float_micro) : '—'}
        </p>
        <p className="num text-micro text-text3">
          {stats.best_float_micro != null && stats.best_float_percentile_bps != null
            ? `Variant position: ${floatPercentileLabel(stats.best_float_percentile_bps)}`
            : 'No public skin floats yet'}
        </p>
      </div>
      <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Top display value</p>
        <p className="num mt-0.5 text-sm font-bold text-mint">
          {stats.top_value_cents != null ? formatUsd(stats.top_value_cents) : '—'}
        </p>
        <p className="text-micro text-text3">{formatQty(stats.public_collectors)} ranked collectors</p>
      </div>
      <div className="rounded-card border border-line bg-canvas/50 px-3 py-2">
        <p className="text-micro tracking-wide text-text3 uppercase">Sticker showcase</p>
        <p className="num mt-0.5 text-sm font-bold text-text">{formatQty(stats.sticker_instances)}</p>
        <p className="text-micro text-text3">
          {formatQty(stats.public_stacks)} public stacks · {formatQty(stats.public_profiles)} profiles
        </p>
      </div>
    </div>
  )
}

function ViewerStanding({ viewer }: { viewer: HallViewer }) {
  return (
    <section
      aria-label="Your Hall of Fame standing"
      className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-purple/35 bg-surface p-3"
      data-testid="hall-viewer"
    >
      <div className="flex min-w-0 items-center gap-2.5">
        <Avatar
          initials={viewer.avatar.initials}
          color={viewer.avatar.color}
          size="sm"
          label={`${viewer.name} avatar`}
        />
        <div className="min-w-0">
          <p className="micro-label text-lavender-dim">Your public standing</p>
          <p className="truncate font-display text-sm font-semibold text-text">{viewer.name}</p>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-1.5 text-micro text-text2">
        <Badge tone="lavender" mono>
          {viewer.rank != null ? `#${viewer.rank} collector` : 'Unranked collector'}
        </Badge>
        <Badge tone="neutral" mono>
          Score {formatQty(viewer.collector_score)}
        </Badge>
        <Badge tone="outline">{formatQty(viewer.owned_instances)} instances</Badge>
        <Badge tone="outline">{formatQty(viewer.distinct_skus)} SKUs</Badge>
        <Badge tone="outline">{formatQty(viewer.completed_collections)} collections</Badge>
        {!viewer.listed && <Badge tone="outline">Outside returned top board</Badge>}
      </div>
    </section>
  )
}

function BoardHeader({ title, description }: { title: string; description: string }) {
  return <SectionHeading title={title} subtitle={description} size="md" className="mb-2.5" />
}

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
