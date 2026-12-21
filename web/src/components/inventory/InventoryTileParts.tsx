import { useEffect, useRef } from 'react'
import {
  Gift,
  Package,
  Repeat,
  ScrollText,
  Shield,
  ShieldCheck,
  Sparkles,
  Store,
  Tag,
  Vault,
} from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import {
  formatCountdown,
  formatFloatMicro,
  humanizeKey,
} from '../../lib/format'
import type { InventoryTile } from '../../lib/inventory'
import { sourceLabel } from '../../lib/inventory'
import { certificateTierLabel } from '../../lib/vault'
import { Badge } from '../ui/Badge'


export const SOURCE_ICONS: Record<string, typeof Store> = {
  market: Store,
  vault: Vault,
  container: Package,
  trade_up: Sparkles,
  sticker_craft: Tag,
  armory: Shield,
  quest_reward: ScrollText,
  reward: Gift,
  exchange: Repeat,
  lot_house: Package,
  wanted: Tag,
  quiet: Shield,
  liquidation: Sparkles,
}

export function SourceIcon({ source, className }: { source: string; className?: string }) {
  const Icon = SOURCE_ICONS[source] ?? Tag
  return (
    <span
      className={cn('inline-flex items-center gap-1 text-[10px] text-text3', className)}
      title={`Source: ${sourceLabel(source)}`}
    >
      <Icon className="size-3" aria-hidden />
      {sourceLabel(source)}
    </span>
  )
}

export function lockLabel(entry: InventoryItem, worldTimeMs: number): string | null {
  if (entry.status === 'listed') {
    return 'Listed in order'
  }
  if (entry.locked) {
    if (entry.unlock_at_ms != null && entry.unlock_at_ms > worldTimeMs) {
      return `Locked ${formatCountdown(entry.unlock_at_ms - worldTimeMs)}`
    }
    return 'Locked'
  }
  return null
}

export function tileLockSummary(tile: InventoryTile, worldTimeMs: number): string | null {
  const listed = tile.entries.filter((entry) => entry.status === 'listed').length
  const lockedEntries = tile.entries.filter(
    (entry) => entry.locked && entry.status !== 'listed',
  )
  const parts: string[] = []
  if (listed > 0) {
    parts.push(tile.entries.length > 1 ? `${listed} listed` : 'Listed in order')
  }
  if (lockedEntries.length > 0) {
    const nextUnlock = lockedEntries
      .map((entry) => entry.unlock_at_ms)
      .filter((value): value is number => value != null && value > worldTimeMs)
      .sort((a, b) => a - b)[0]
    const prefix = lockedEntries.length > 1 ? `${lockedEntries.length} locked` : 'Locked'
    parts.push(
      nextUnlock != null ? `${prefix} ${formatCountdown(nextUnlock - worldTimeMs)}` : prefix,
    )
  }
  return parts.length > 0 ? parts.join(' · ') : null
}

export function SelectCheckbox({
  checked,
  indeterminate = false,
  disabled,
  label,
  onChange,
}: {
  checked: boolean
  indeterminate?: boolean
  disabled?: boolean
  label: string
  onChange: () => void
}) {
  const ref = useRef<HTMLInputElement>(null)
  useEffect(() => {
    if (ref.current) {
      ref.current.indeterminate = indeterminate && !checked
    }
  }, [indeterminate, checked])
  return (
    <input
      ref={ref}
      type="checkbox"
      checked={checked}
      disabled={disabled}
      aria-label={label}
      onClick={(event) => event.stopPropagation()}
      onChange={onChange}
      className="size-4 accent-lavender"
    />
  )
}

export function StickerDots({ entry }: { entry: InventoryItem }) {
  const stickers = entry.stickers ?? []
  if (stickers.length === 0) {
    return <span className="text-[10px] text-text3">No stickers</span>
  }
  return (
    <span className="inline-flex items-center gap-1">
      {[...stickers]
        .sort((a, b) => a.slot - b.slot)
        .map((sticker) => (
          <span
            key={`${sticker.slot}-${sticker.sticker_sku}`}
            title={`Slot ${sticker.slot + 1}: ${humanizeKey(sticker.sticker_sku.replace(/[-_]/g, ' '))}`}
            className="flex size-4 items-center justify-center rounded border border-line bg-raised text-[9px] font-semibold text-text2"
          >
            {sticker.slot + 1}
          </span>
        ))}
      <span className="num text-[10px] text-text3">{stickers.length}/4</span>
    </span>
  )
}

export function EntryBadges({ entry, compact = false }: { entry: InventoryItem; compact?: boolean }) {
  const badges: Array<{ key: string; tone: 'lavender' | 'lavender-dim' | 'profit' | 'warn' | 'info' | 'loss' | 'neutral'; label: string; icon?: typeof Tag }> = []
  if (entry.status === 'listed') {
    badges.push({ key: 'listed', tone: 'info', label: 'Listed' })
  }
  if (entry.locked && entry.status !== 'listed') {
    badges.push({ key: 'locked', tone: 'warn', label: 'Locked' })
  }
  if (entry.certificate) {
    badges.push({
      key: 'cert',
      tone: 'profit',
      label: certificateTierLabel(entry.certificate.tier),
      icon: ShieldCheck,
    })
  } else if (entry.provenance_eligible && entry.kind === 'instance') {
    badges.push({ key: 'pedigree', tone: 'lavender-dim', label: 'Pedigree', icon: ShieldCheck })
  }
  if (entry.is_container) {
    const opens = entry.container_opens_available ?? 0
    badges.push({
      key: 'container',
      tone: opens > 0 ? 'lavender' : 'loss',
      label: opens > 0 ? `Container · ${opens} open${opens === 1 ? '' : 's'}` : 'Container · need keys',
      icon: Package,
    })
  }
  if (compact && badges.length > 2) {
    return (
      <div className="flex flex-wrap items-center gap-1">
        {badges.slice(0, 2).map((badge) => (
          <Badge key={badge.key} tone={badge.tone} className="px-1.5 py-0 text-[9px]">
            {badge.icon && <badge.icon className="size-2.5" aria-hidden />}
            {badge.label}
          </Badge>
        ))}
        <Badge tone="neutral" className="px-1.5 py-0 text-[9px]">
          +{badges.length - 2}
        </Badge>
      </div>
    )
  }
  return (
    <div className="flex flex-wrap items-center gap-1">
      {badges.map((badge) => (
        <Badge key={badge.key} tone={badge.tone} className="px-1.5 py-0 text-[9px]">
          {badge.icon && <badge.icon className="size-2.5" aria-hidden />}
          {badge.label}
        </Badge>
      ))}
    </div>
  )
}

export function variantLine(entry: InventoryItem): string {
  if (entry.kind === 'instance') {
    return [
      wearLabel(entry.wear),
      editionLabel(entry.edition),
      entry.float_micro != null ? `float ${formatFloatMicro(entry.float_micro)}` : null,
    ]
      .filter(Boolean)
      .join(' · ')
  }
  return [entry.category_name, entry.item_type ? humanizeKey(entry.item_type) : null]
    .filter(Boolean)
    .join(' · ')
}

