import { useMemo, useState } from 'react'
import {
  ChevronDown,
  ChevronUp,
  Clock3,
  ListChecks,
  Minus,
  Plus,
  ShieldCheck,
} from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { editionLabel, wearLabel } from '../../lib/catalogFacets'
import { floatView } from '../../lib/floatView'
import {
  formatFloatMicro,
  formatQty,
  formatSignedUsd,
  formatUsd,
} from '../../lib/format'
import type { InventoryTile } from '../../lib/inventory'
import {
  groupBySku,
  selectGroupSubset,
  type GroupSelectionMode,
} from '../../lib/grouping'
import { itemDisplayName } from '../../lib/skuDisplay'
import { shortRef } from '../../lib/actorLabels'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemNonTradable,
} from '../../lib/tradability'
import { certificateTierLabel } from '../../lib/vault'
import { isListedOrEscrowed, isLockedOnAnyPlatform } from '../../lib/locks'
import { Badge, RarityPill } from '../ui/Badge'
import { ItemFrame } from '../ui/ItemFrame'
import { RarityBar } from '../ui/RarityBar'
import { SelectCheckbox, SourceIcon, StickerDots } from './InventoryTileParts'
import { lockLabel, tileLockSummary } from './inventoryTileHelpers'

export function InventoryBundleCard({
  tile,
  layout,
  selectMode,
  selectedIds,
  onToggleEntry,
  onToggleTile,
  onOpenEntry,
  worldTimeMs,
  onSelectSubset,
  selectionMode = 'sell',
}: {
  tile: InventoryTile
  layout: 'grid' | 'list'
  selectMode: boolean
  selectedIds: Set<string>
  onToggleEntry: (entry: InventoryItem) => void
  onToggleTile: (tile: InventoryTile) => void
  onOpenEntry: (entry: InventoryItem) => void
  worldTimeMs: number
  onSelectSubset?: (groupEntries: InventoryItem[], subset: InventoryItem[]) => void
  selectionMode?: GroupSelectionMode
}) {
  const [expanded, setExpanded] = useState(false)
  const first = tile.entries[0]
  const firstName = itemDisplayName({ name: first.name, base_name: first.base_name, sku: first.sku, base_id: first.base_id })
  const group = useMemo(
    () => groupBySku(tile.entries, { nowMs: worldTimeMs })[0],
    [tile.entries, worldTimeMs],
  )
  const maxSelectable = useMemo(
    () =>
      group
        ? selectGroupSubset(group, group.qty, selectionMode, { nowMs: worldTimeMs }).qty
        : 0,
    [group, selectionMode, worldTimeMs],
  )
  const allSelected = tile.entries.every((entry) => selectedIds.has(entry.id))
  const someSelected = tile.entries.some((entry) => selectedIds.has(entry.id))
  const selectedCount = tile.entries.reduce(
    (count, entry) => count + (selectedIds.has(entry.id) ? 1 : 0),
    0,
  )
  const selectedValueCents = tile.entries.reduce(
    (sum, entry) => sum + (selectedIds.has(entry.id) ? entry.value_cents : 0),
    0,
  )
  const pnlPositive = tile.pnlCents > 0
  const pnlNegative = tile.pnlCents < 0
  const lock = tileLockSummary(tile, worldTimeMs)
  const lockedCount = tile.entries.filter((entry) => isListedOrEscrowed(entry) || isLockedOnAnyPlatform(entry, worldTimeMs)).length
  const certifiedCount = tile.entries.filter((entry) => entry.certificate).length
  const nonTradableCount = tile.entries.filter(isItemNonTradable).length
  const rangeLabel =
    tile.minUnitValueCents === tile.maxUnitValueCents
      ? formatUsd(tile.minUnitValueCents)
      : `${formatUsd(tile.minUnitValueCents)} – ${formatUsd(tile.maxUnitValueCents)}`

  const changeSelectedQty = (next: number) => {
    if (!group || !onSelectSubset) {
      return
    }
    const target = Math.max(0, Math.min(maxSelectable, Math.floor(next)))
    const selection = selectGroupSubset(group, target, selectionMode, {
      nowMs: worldTimeMs,
    })
    onSelectSubset(tile.entries, selection.instances)
  }

  return (
    <article
      className={cn(
        'group card-surface relative overflow-hidden p-2.5 transition-all duration-150 hover:border-line-strong',
        layout === 'list' && 'sm:col-span-full',
        someSelected && 'border-lavender/45 ring-1 ring-lavender/25',
      )}
      data-testid="inventory-tile"
      data-kind="bundle"
      data-sku={first.sku}
    >
      <div className="relative">
        <button
          type="button"
          onClick={() => setExpanded((value) => !value)}
          className="absolute inset-0 z-10 rounded-card focus-visible:outline-2 focus-visible:outline-lavender"
          aria-label={`${expanded ? 'Collapse' : 'Expand'} ${firstName} bundle of ${tile.qty}`}
          aria-expanded={expanded}
        />
        {selectMode && (
          <div className="absolute top-1 left-1 z-20" data-no-open>
            <SelectCheckbox
              checked={allSelected}
              indeterminate={someSelected}
              label={`Select all ${tile.qty} instances of ${firstName}`}
              onChange={() => onToggleTile(tile)}
            />
          </div>
        )}

        <div
          className={cn(
            'flex gap-3',
            layout === 'grid' ? 'flex-col' : 'flex-col sm:flex-row sm:items-center',
          )}
        >
          <ItemFrame
            image={first.image}
            alt={firstName}
            color={first.rarity_color}
            className={cn(
              'relative shrink-0 rounded-card',
              layout === 'grid' ? 'aspect-[4/3] w-full' : 'h-24 w-full sm:w-32',
            )}
            imageClassName={layout === 'grid' ? 'p-3 pt-5 pb-6' : 'p-2'}
          >
            <span
              className={cn(
                'num pointer-events-none absolute z-20 rounded-md border border-lavender/50 bg-black/75 px-1.5 py-0.5 text-micro font-bold text-lavender shadow-sm',
                selectMode ? 'top-9 right-2' : 'top-2 right-2',
              )}
            >
              ×{formatQty(tile.qty)}
            </span>
            <div className="pointer-events-none absolute inset-x-2 bottom-2 z-20 flex items-center justify-between gap-1">
              <RarityPill
                label={first.rarity_name}
                color={first.rarity_color}
                className="max-w-[65%] truncate px-1.5 py-0 text-micro"
              />
              {lock && (
                <span className="inline-flex items-center gap-1 rounded-md border border-warn/30 bg-black/65 px-1.5 py-0.5 text-micro text-warn backdrop-blur">
                  <Clock3 className="size-2.5" aria-hidden />
                  {lock}
                </span>
              )}
            </div>
            <RarityBar color={first.rarity_color} className="absolute inset-x-0 bottom-0 z-20" />
          </ItemFrame>

          <div className="min-w-0 flex-1">
            <div className="flex items-start justify-between gap-2">
              <h3
                className="line-clamp-2 min-w-0 font-display text-[13px] leading-snug font-semibold text-text"
                title={firstName}
              >
                {firstName}
              </h3>
              <span className="num shrink-0 rounded border border-lavender/30 bg-lavender/10 px-1.5 py-0.5 text-micro font-semibold text-lavender">
                ×{formatQty(tile.qty)}
              </span>
            </div>
            <p className="mt-0.5 truncate text-micro text-text3">
              {[wearLabel(first.wear), editionLabel(first.edition), `${tile.qty} unique instances`]
                .filter(Boolean)
                .join(' · ')}
            </p>
            <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
              {nonTradableCount > 0 && (
                <Badge tone="neutral" className="px-1.5 py-0 text-micro" title={NON_TRADABLE_REASON}>
                  {nonTradableCount} {NOT_TRADABLE_LABEL.toLowerCase()}
                </Badge>
              )}
              {certifiedCount > 0 && (
                <Badge tone="profit" className="px-1.5 py-0 text-micro">
                  <ShieldCheck className="size-2.5" aria-hidden /> {certifiedCount} certified
                </Badge>
              )}
              {lockedCount > 0 && (
                <Badge tone="warn" className="px-1.5 py-0 text-micro">
                  <Clock3 className="size-2.5" aria-hidden /> {lockedCount} locked/listed
                </Badge>
              )}
              {first.provenance_eligible && certifiedCount === 0 && (
                <Badge tone="info" className="px-1.5 py-0 text-micro">
                  <ShieldCheck className="size-2.5" aria-hidden /> Pedigree eligible
                </Badge>
              )}
            </div>

            {selectMode && onSelectSubset && (
              <div
                className="relative z-20 mt-2 flex flex-wrap items-center gap-2 rounded-lg border border-lavender/25 bg-lavender/[0.05] px-2 py-1.5"
                data-testid="bundle-select-stepper"
                data-no-open="true"
              >
                <span className="text-micro text-text3">
                  Select{' '}
                  <span className="num font-semibold text-text">{selectedCount}</span> of{' '}
                  <span className="num font-semibold text-text">{tile.qty}</span>
                </span>
                <span className="num text-micro font-medium text-lavender">
                  {formatUsd(selectedValueCents)} selected
                </span>
                <div className="ml-auto flex items-center gap-1">
                  <button
                    type="button"
                    aria-label={`Select fewer ${firstName} instances`}
                    disabled={selectedCount <= 0}
                    onClick={() => changeSelectedQty(selectedCount - 1)}
                    className="flex size-6 items-center justify-center rounded-md border border-line bg-raised text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
                  >
                    <Minus className="size-3" aria-hidden />
                  </button>
                  <button
                    type="button"
                    aria-label={`Select more ${firstName} instances`}
                    disabled={selectedCount >= maxSelectable}
                    onClick={() => changeSelectedQty(selectedCount + 1)}
                    className="flex size-6 items-center justify-center rounded-md border border-line bg-raised text-text2 transition-colors hover:border-line-strong hover:text-text disabled:opacity-40"
                  >
                    <Plus className="size-3" aria-hidden />
                  </button>
                </div>
              </div>
            )}

            <div className="mt-2 flex flex-wrap items-end justify-between gap-2">
              <div>
                <p className="text-micro tracking-wide text-text3 uppercase">
                  Unit FVM range / bundle value
                </p>
                <p className="num text-sm font-semibold text-text">
                  {rangeLabel}
                  <span className="ml-1 text-micro font-normal text-text3">
                    / {formatUsd(tile.valueCents)}
                  </span>
                </p>
                <p
                  className={cn(
                    'num mt-0.5 inline-flex items-center gap-1 text-micro font-medium',
                    pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text3',
                  )}
                >
                  {pnlPositive ? '+' : ''}
                  {formatSignedUsd(tile.pnlCents)}
                  <span className="text-micro font-normal text-text3">P/L</span>
                </p>
              </div>
              <div className="flex flex-col items-end gap-1">
                <SourceIcon source={first.source} />
                <button
                  type="button"
                  onClick={() => setExpanded((value) => !value)}
                  aria-expanded={expanded}
                  className="relative z-20 inline-flex items-center gap-1 rounded-lg border border-line bg-raised/70 px-2 py-1 text-micro font-medium text-text2 transition-colors hover:border-lavender/40 hover:text-lavender"
                >
                  {expanded ? (
                    <>
                      Hide instances <ChevronUp className="size-3" aria-hidden />
                    </>
                  ) : (
                    <>
                      <ListChecks className="size-3" aria-hidden /> Show {tile.qty} instances
                      <ChevronDown className="size-3" aria-hidden />
                    </>
                  )}
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>

      {expanded && (
        <div className="mt-3 space-y-1.5 border-t border-line pt-3" data-testid="bundle-instances">
          {tile.entries.map((entry) => {
            const selected = selectedIds.has(entry.id)
            const entryLock = lockLabel(entry, worldTimeMs)
            const entryPnlPositive = entry.pnl_cents > 0
            const entryPnlNegative = entry.pnl_cents < 0
            const floats = floatView({
              floatless: entry.floatless,
              float_micro: entry.float_micro,
            })
            const floatText =
              floats.float_micro != null ? formatFloatMicro(floats.float_micro) : null
            return (
              <div
                key={entry.id}
                className={cn(
                  'relative flex flex-wrap items-center gap-x-3 gap-y-1.5 rounded-lg border px-2.5 py-2 text-micro transition-colors hover:border-lavender/35 hover:bg-white/[0.025]',
                  selected ? 'border-lavender/40 bg-lavender/[0.04]' : 'border-line/80 bg-bg/40',
                )}
                data-testid="bundle-instance-row"
                data-instance-id={entry.instance_id ?? entry.id}
              >
                <button
                  type="button"
                  onClick={() => onOpenEntry(entry)}
                  className="absolute inset-0 z-10 rounded-lg focus-visible:outline-2 focus-visible:outline-lavender"
                  aria-label={`Open ${itemDisplayName({ name: entry.name, sku: entry.sku })} (${floatText ?? 'floatless'})`}
                />
                {selectMode && (
                  <span className="relative z-20" data-no-open>
                    <SelectCheckbox
                      checked={selected}
                      label={`Select ${itemDisplayName({ name: entry.name, sku: entry.sku })}${entry.instance_id ? ` (instance ${shortRef(entry.instance_id)})` : ''}`}
                      onChange={() => onToggleEntry(entry)}
                    />
                  </span>
                )}
                <span className="num w-[68px] shrink-0 font-semibold text-text">
                  {floatText ?? '—'}
                </span>
                <span className="shrink-0 text-text2">
                  {[wearLabel(entry.wear), editionLabel(entry.edition)].filter(Boolean).join(' · ') || '—'}
                </span>
                {!floats.floatless && entry.pattern_label && (
                  <Badge tone="lavender" className="px-1.5 py-0 text-micro">
                    {entry.pattern_label}
                  </Badge>
                )}
                {entry.certificate && (
                  <Badge tone="profit" className="px-1.5 py-0 text-micro">
                    <ShieldCheck className="size-2.5" aria-hidden /> {certificateTierLabel(entry.certificate.tier)}
                  </Badge>
                )}
                {entry.provenance_eligible && !entry.certificate && (
                  <Badge tone="info" className="px-1.5 py-0 text-micro">Pedigree</Badge>
                )}
                {isItemNonTradable(entry) && (
                  <Badge tone="neutral" className="px-1.5 py-0 text-micro" title={NON_TRADABLE_REASON}>
                    {NOT_TRADABLE_LABEL}
                  </Badge>
                )}
                <StickerDots entry={entry} />
                <span className="num ml-auto text-text">{formatUsd(entry.value_cents)}</span>
                <span
                  className={cn(
                    'num text-micro',
                    entryPnlPositive ? 'text-profit' : entryPnlNegative ? 'text-loss' : 'text-text3',
                  )}
                >
                  {formatSignedUsd(entry.pnl_cents)}
                </span>
                {entryLock && (
                  <span className="inline-flex items-center gap-1 text-micro text-warn">
                    <Clock3 className="size-2.5" aria-hidden /> {entryLock}
                  </span>
                )}
              </div>
            )
          })}
        </div>
      )}
    </article>
  )
}

