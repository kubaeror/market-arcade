import { useEffect, useRef } from 'react'
import { Package, ShieldCheck, Tag } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { sourceLabel } from '../../lib/inventory'
import { stickerSlotsAllowed } from '../../lib/stickerSlots'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemNonTradable,
} from '../../lib/tradability'
import { SOURCE_ICONS } from './inventoryTileHelpers'
import { certificateTierLabel } from '../../lib/vault'
import {
  isListedOrEscrowed,
  isLockedOnAnyPlatform,
  lockAriaLabel,
  lockPrefixForItem,
} from '../../lib/locks'
import { Badge } from '../ui/Badge'
import { resolvedStickerName } from '../../lib/stickerSlots'

export function SourceIcon({ source, className }: { source: string; className?: string }) {
  const Icon = SOURCE_ICONS[source] ?? Tag
  return (
    <span
      className={cn('inline-flex items-center gap-1 text-micro text-text3', className)}
      title={`Source: ${sourceLabel(source)}`}
    >
      <Icon className="size-3" aria-hidden />
      {sourceLabel(source)}
    </span>
  )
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
  const slotsTotal = stickerSlotsAllowed(entry)
  if (slotsTotal <= 0) {
    return null
  }
  if (stickers.length === 0) {
    return <span className="text-micro text-text3">No stickers</span>
  }
  return (
    <span className="inline-flex items-center gap-1">
      {[...stickers]
        .sort((a, b) => a.slot - b.slot)
        .map((sticker) => (
          <span
            key={`${sticker.slot}-${sticker.sticker_sku}`}
            title={`Slot ${sticker.slot + 1}: ${resolvedStickerName(sticker.sticker_sku, entry.sticker_previews)}`}
            className="flex size-4 items-center justify-center rounded border border-line bg-raised text-micro font-semibold text-text2"
          >
            {sticker.slot + 1}
          </span>
        ))}
      <span className="num text-micro text-text3">
        {stickers.length}/{slotsTotal}
      </span>
    </span>
  )
}

export function EntryBadges({
  entry,
  compact = false,
  worldTimeMs,
}: {
  entry: InventoryItem
  compact?: boolean
  worldTimeMs?: number
}) {
  const badges: Array<{
    key: string
    tone: 'lavender' | 'profit' | 'warn' | 'info' | 'loss' | 'neutral'
    label: string
    icon?: typeof Tag
    title?: string
  }> = []
  if (isItemNonTradable(entry)) {
    badges.push({
      key: 'not_tradable',
      tone: 'neutral',
      label: NOT_TRADABLE_LABEL,
      title: NON_TRADABLE_REASON,
    })
  }
  if (isListedOrEscrowed(entry)) {
    badges.push({ key: 'listed', tone: 'info', label: 'Listed' })
  }
  if (!isListedOrEscrowed(entry) && isLockedOnAnyPlatform(entry, worldTimeMs)) {
    badges.push({
      key: 'locked',
      tone: 'warn',
      label: lockPrefixForItem(entry),
      title: lockAriaLabel(entry, worldTimeMs) ?? undefined,
    })
  }
  if (entry.certificate) {
    badges.push({
      key: 'cert',
      tone: 'profit',
      label: certificateTierLabel(entry.certificate.tier),
      icon: ShieldCheck,
    })
  } else if (entry.provenance_eligible && entry.kind === 'instance') {
    badges.push({ key: 'pedigree', tone: 'info', label: 'Pedigree', icon: ShieldCheck })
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
          <Badge
            key={badge.key}
            tone={badge.tone}
            title={badge.title}
            className="px-1.5 py-0 text-micro"
          >
            {badge.icon && <badge.icon className="size-2.5" aria-hidden />}
            {badge.label}
          </Badge>
        ))}
        <Badge tone="neutral" className="px-1.5 py-0 text-micro">
          +{badges.length - 2}
        </Badge>
      </div>
    )
  }
  return (
    <div className="flex flex-wrap items-center gap-1">
      {badges.map((badge) => (
        <Badge
          key={badge.key}
          tone={badge.tone}
          title={badge.title}
          className="px-1.5 py-0 text-micro"
        >
          {badge.icon && <badge.icon className="size-2.5" aria-hidden />}
          {badge.label}
        </Badge>
      ))}
    </div>
  )
}
