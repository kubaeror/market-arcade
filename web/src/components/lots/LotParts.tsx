import { useMemo, useState } from 'react'
import { ChevronDown, ChevronUp, Lock } from 'lucide-react'

import type { LotItemView, LotView, MarketItemSummary } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd, humanizeKey } from '../../lib/format'
import { prettySkuName } from '../../lib/skuDisplay'
import { ItemImage } from '../ui/ItemImage'

export interface GroupedLotItem {
  key: string
  sku: string
  kind: string
  qty: number
  fvmCents: number
  positions: number
}

export function groupLotItems(items: LotItemView[]): GroupedLotItem[] {
  const map = new Map<string, GroupedLotItem>()
  for (const item of items) {
    const key = item.kind === 'stack' ? `stack:${item.sku}` : `instance:${item.instance_id ?? item.sku}`
    const existing = map.get(key)
    if (existing) {
      existing.qty += item.qty
      existing.fvmCents += item.fvm_cents
      existing.positions += 1
    } else {
      map.set(key, {
        key,
        sku: item.sku,
        kind: item.kind,
        qty: item.qty,
        fvmCents: item.fvm_cents,
        positions: 1,
      })
    }
  }
  return [...map.values()].sort((a, b) => b.fvmCents - a.fvmCents || a.sku.localeCompare(b.sku))
}

export function lotSellerLabel(lot: Pick<LotView, 'owner_id' | 'owner_profile_id'>, profileId: string): string {
  if (lot.owner_profile_id && lot.owner_profile_id === profileId) {
    return 'You'
  }
  if (lot.owner_profile_id) {
    return `Profile ${lot.owner_profile_id}`
  }
  if (lot.owner_id.startsWith('bot_')) {
    return humanizeKey(lot.owner_id.slice(4))
  }
  if (lot.owner_id.startsWith('contact_')) {
    return humanizeKey(lot.owner_id.slice(8))
  }
  return humanizeKey(lot.owner_id)
}

export function lotSourceFirmLabel(source: string, ownerLabel: string): string {
  const trimmed = source.trim()
  if (!trimmed) {
    return ownerLabel
  }
  const withoutPrefix = trimmed.replace(/^liquidation:/, '')
  if (withoutPrefix.startsWith('bot_')) {
    return humanizeKey(withoutPrefix.slice(4))
  }
  if (withoutPrefix === 'liquidation') {
    return ownerLabel
  }
  return humanizeKey(withoutPrefix)
}

export function LotContents({
  items,
  lookup,
  previewLocked = false,
  previewRequiresTrust,
  defaultExpanded = false,
  collapsedCount = 4,
}: {
  items: LotItemView[]
  lookup: Map<string, MarketItemSummary>
  previewLocked?: boolean
  previewRequiresTrust?: number | null
  defaultExpanded?: boolean
  collapsedCount?: number
}) {
  const [expanded, setExpanded] = useState(defaultExpanded)
  const grouped = useMemo(() => groupLotItems(items), [items])

  if (previewLocked) {
    return (
      <div className="rounded-xl border border-dashed border-line-strong bg-bg/50 p-4">
        <div className="flex items-start gap-2.5">
          <span className="flex size-9 shrink-0 items-center justify-center rounded-xl border border-warn/30 bg-warn/10 text-warn">
            <Lock className="size-4" aria-hidden />
          </span>
          <div>
            <p className="font-display text-xs font-semibold text-text">Contents preview locked</p>
            <p className="mt-1 text-[11px] leading-relaxed text-text2">
              Full lot contents are hidden at your current Elias Ward trust. Reach{' '}
              <span className="font-semibold text-text">Trust L{previewRequiresTrust ?? 2}</span> to inspect item
              lists and FVM before bidding. Smaller liquidation lots bid access opens at L2, larger lots at L3.
            </p>
            <p className="mt-1.5 text-[10px] text-text3">
              Position count and units remain visible so you can judge lot size. Upgrade via the Network tab.
            </p>
          </div>
        </div>
      </div>
    )
  }

  if (grouped.length === 0) {
    return (
      <p className="rounded-xl border border-dashed border-line px-3 py-4 text-center text-[11px] text-text3">
        No contents listed.
      </p>
    )
  }

  const visible = expanded ? grouped : grouped.slice(0, collapsedCount)
  const hidden = grouped.length - visible.length

  return (
    <div className="space-y-2">
      <div className="grid grid-cols-4 gap-1.5 sm:grid-cols-6">
        {grouped.slice(0, 8).map((entry) => {
          const detail = lookup.get(entry.sku)
          return (
            <div
              key={entry.key}
              className="relative flex aspect-square items-center justify-center overflow-hidden rounded-lg border border-line bg-bg/60"
              style={{
                background: detail
                  ? `radial-gradient(circle at 50% 30%, ${detail.rarity_color}30, #16141d 82%)`
                  : undefined,
              }}
              title={`${detail?.name ?? prettySkuName(entry.sku)} ×${entry.qty}`}
            >
              <ItemImage image={detail?.image} alt={detail?.name ?? entry.sku} className="size-full p-1" />
              {entry.qty > 1 && (
                <span className="num absolute right-1 bottom-1 rounded border border-lavender/40 bg-black/75 px-1 text-[9px] font-bold text-lavender">
                  ×{formatQty(entry.qty)}
                </span>
              )}
            </div>
          )
        })}
        {grouped.length > 8 && (
          <div className="flex aspect-square items-center justify-center rounded-lg border border-dashed border-line text-[10px] text-text3">
            +{grouped.length - 8}
          </div>
        )}
      </div>

      <div className="rounded-xl border border-line bg-bg/40">
        <ul className={cn('divide-y divide-line/60', expanded && 'max-h-[260px] overflow-y-auto')}>
          {visible.map((entry) => {
            const detail = lookup.get(entry.sku)
            return (
              <li key={entry.key} className="flex items-center gap-2.5 px-2.5 py-2">
                <div
                  className="flex size-8 shrink-0 items-center justify-center overflow-hidden rounded-md border border-line"
                  style={{
                    background: detail
                      ? `radial-gradient(circle at 50% 30%, ${detail.rarity_color}30, #16141d 82%)`
                      : undefined,
                  }}
                >
                  <ItemImage image={detail?.image} alt={detail?.name ?? entry.sku} className="size-full p-0.5" />
                </div>
                <div className="min-w-0 flex-1">
                  <p className="truncate text-[11px] font-semibold text-text">
                    {detail?.name ?? prettySkuName(entry.sku)}
                  </p>
                  <p className="flex flex-wrap items-center gap-1 text-[10px] text-text3">
                    {entry.kind === 'stack' ? 'Stack' : 'Unique instance'}
                    {detail?.wear_name ? ` · ${detail.wear_name}` : ''}
                    {entry.positions > 1 && entry.kind === 'stack' ? ` · ${entry.positions} positions` : ''}
                  </p>
                </div>
                <div className="shrink-0 text-right">
                  <p className="num text-[11px] font-semibold text-text">×{formatQty(entry.qty)}</p>
                  <p className="num text-[10px] text-text3">{formatUsd(entry.fvmCents)}</p>
                </div>
              </li>
            )
          })}
        </ul>
        {grouped.length > collapsedCount && (
          <button
            type="button"
            onClick={() => setExpanded((value) => !value)}
            className="flex w-full items-center justify-center gap-1 border-t border-line px-2 py-1.5 text-[11px] font-semibold text-lavender-dim hover:bg-lavender-dim/5"
          >
            {expanded ? (
              <>
                <ChevronUp className="size-3.5" aria-hidden /> Collapse contents
              </>
            ) : (
              <>
                <ChevronDown className="size-3.5" aria-hidden /> Show all {grouped.length} positions (+
                {hidden})
              </>
            )}
          </button>
        )}
      </div>
    </div>
  )
}

