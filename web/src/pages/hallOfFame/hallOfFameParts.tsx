import { Link } from 'react-router-dom'

import type { HallOwner, HallStats, HallViewer } from '../../api/types'
import {
  floatPercentileLabel,
  formatMuseumFloatMicro,
  ownerInitials,
  ownerProfilePath,
  ownerRoleLabel,
} from '../../lib/hallOfFame'
import { formatQty, formatUsd } from '../../lib/format'
import { Avatar } from '../../components/ui/Avatar'
import { Badge, type BadgeTone } from '../../components/ui/Badge'
import { ItemImage } from '../../components/ui/ItemImage'
import { SectionHeading } from '../../components/ui/SectionHeading'

function ownerTone(owner: HallOwner): BadgeTone {
  if (owner.kind === 'profile') {
    return 'info'
  }
  if (owner.kind === 'bot') {
    return 'info'
  }
  return 'neutral'
}

export function OwnerCard({ owner }: { owner: HallOwner }) {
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

export function StickerStrip({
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

export function StatsGrid({ stats }: { stats: HallStats }) {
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

export function ViewerStanding({ viewer }: { viewer: HallViewer }) {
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

export function BoardHeader({ title, description }: { title: string; description: string }) {
  return <SectionHeading title={title} subtitle={description} size="md" className="mb-2.5" />
}
