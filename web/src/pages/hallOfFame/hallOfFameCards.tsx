import { Link } from 'react-router-dom'
import { ArrowUpRight, Sparkles } from 'lucide-react'

import type { HallCollectorEntry, HallCraftEntry, HallFloatEntry } from '../../api/types'
import {
  collectorProfilePath,
  collectorTitleNames,
  craftComboLabels,
  formatMuseumFloatMicro,
  marketItemPath,
  museumFloatDisplay,
  shortInstanceRef,
} from '../../lib/hallOfFame'
import { floatView } from '../../lib/floatView'
import { editionLabel, patternTierLabel } from '../../lib/enumLabels'
import { formatPercentBps, formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { Avatar } from '../../components/ui/Avatar'
import { Badge, RarityPill, type BadgeTone } from '../../components/ui/Badge'
import { FloatBadges } from '../../components/ui/FloatBadges'
import { ItemFrame } from '../../components/ui/ItemFrame'
import { ProgressBar } from '../../components/ui/ProgressBar'
import { OwnerCard, StickerStrip } from './hallOfFameParts'

function rankTone(rank: number): BadgeTone {
  if (rank === 1) return 'profit'
  if (rank === 2) return 'lavender'
  if (rank === 3) return 'info'
  return 'neutral'
}

export function FloatCard({ entry }: { entry: HallFloatEntry }) {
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

export function CraftCard({ entry }: { entry: HallCraftEntry }) {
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

export function CollectorCard({ entry }: { entry: HallCollectorEntry }) {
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
