import { Clock3 } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatSignedUsd, formatUsd } from '../../lib/format'
import type { InventoryTile } from '../../lib/inventory'
import { RarityPill } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { RarityBar } from '../ui/RarityBar'
import { InventoryBundleCard } from './InventoryBundleCard'
import { EntryBadges, SelectCheckbox, SourceIcon, StickerDots } from './InventoryTileParts'
import { lockLabel, variantLine } from './inventoryTileHelpers'

export function InventoryTileCard({
  tile,
  layout,
  selectMode,
  selectedIds,
  onToggleEntry,
  onToggleTile,
  onOpenEntry,
  worldTimeMs,
}: {
  tile: InventoryTile
  layout: 'grid' | 'list'
  selectMode: boolean
  selectedIds: Set<string>
  onToggleEntry: (entry: InventoryItem) => void
  onToggleTile: (tile: InventoryTile) => void
  onOpenEntry: (entry: InventoryItem) => void
  worldTimeMs: number
}) {
  if (tile.kind === 'bundle') {
    return (
      <InventoryBundleCard
        tile={tile}
        layout={layout}
        selectMode={selectMode}
        selectedIds={selectedIds}
        onToggleEntry={onToggleEntry}
        onToggleTile={onToggleTile}
        onOpenEntry={onOpenEntry}
        worldTimeMs={worldTimeMs}
      />
    )
  }

  const entry = tile.entries[0]
  const isStack = tile.kind === 'stack'
  const pnlPositive = tile.pnlCents > 0
  const pnlNegative = tile.pnlCents < 0
  const lock = lockLabel(entry, worldTimeMs)
  const selected = selectedIds.has(entry.id)
  const name = entry.name

  return (
    <article
      className={cn(
        'group card-surface relative flex overflow-hidden p-2.5 transition-all duration-150 hover:border-line-strong',
        layout === 'grid' ? 'flex-col' : 'flex-col gap-3 sm:flex-row sm:items-center',
        selected && 'border-lavender/45 ring-1 ring-lavender/25',
      )}
      data-testid="inventory-tile"
      data-kind={tile.kind}
      data-sku={entry.sku}
    >
      <button
        type="button"
        onClick={() => onOpenEntry(entry)}
        className="absolute inset-0 z-10 rounded-card focus-visible:outline-2 focus-visible:outline-lavender"
        aria-label={`Open ${name} details`}
      />
      {selectMode && (
        <div className="absolute top-2 left-2 z-20" data-no-open>
          <SelectCheckbox
            checked={selected}
            label={`Select ${name}`}
            onChange={() => onToggleEntry(entry)}
          />
        </div>
      )}

      <div
        className={cn(
          'pointer-events-none relative shrink-0 overflow-hidden rounded-xl border border-line/80',
          layout === 'grid' ? 'aspect-[4/3] w-full' : 'h-24 w-full sm:w-32',
        )}
        style={{
          background: `radial-gradient(120% 100% at 50% 0%, ${entry.rarity_color}24 0%, #16141d 68%)`,
        }}
      >
        <div className={cn('absolute inset-0', layout === 'grid' ? 'p-3 pt-5 pb-6' : 'p-2')}>
          <ItemImage
            image={entry.image}
            alt={name}
            className="size-full"
            glowColor={entry.rarity_color}
          />
        </div>
        {isStack && (
          <span
            className={cn(
              'num pointer-events-none absolute z-20 rounded-md border px-1.5 py-0.5 text-[11px] font-bold shadow-sm',
              tile.qty > 1
                ? 'border-lavender/50 bg-black/75 text-lavender'
                : 'border-line-strong bg-black/60 text-text2',
              selectMode ? 'top-9 right-2' : 'top-2 right-2',
            )}
          >
            ×{formatQty(tile.qty)}
          </span>
        )}
        <div className="pointer-events-none absolute inset-x-2 bottom-2 z-20 flex items-center justify-between gap-1">
          <RarityPill
            label={entry.rarity_name}
            color={entry.rarity_color}
            className="max-w-[65%] truncate px-1.5 py-0 text-[9px]"
          />
          {lock && (
            <span className="inline-flex items-center gap-1 rounded-md border border-warn/30 bg-black/65 px-1.5 py-0.5 text-[9px] text-warn backdrop-blur">
              <Clock3 className="size-2.5" aria-hidden />
              {lock}
            </span>
          )}
        </div>
        <RarityBar color={entry.rarity_color} className="absolute inset-x-0 bottom-0 z-20" />
      </div>

      <div className={cn('min-w-0 flex-1', layout === 'grid' && 'mt-2 px-0.5')}>
        <div className="flex items-start justify-between gap-2">
          <h3 className="line-clamp-2 min-w-0 font-display text-[13px] leading-snug font-semibold text-text">
            {name}
          </h3>
          <span className="num shrink-0 text-[10px] text-text3">
            {isStack ? `${formatQty(entry.qty)} in stack` : '×1'}
          </span>
        </div>
        <p className="mt-0.5 truncate text-[11px] text-text3">{variantLine(entry)}</p>

        <div className="mt-1.5 flex flex-wrap items-center gap-1.5">
          <EntryBadges entry={entry} compact />
        </div>

        <div className="mt-2 flex items-end justify-between gap-2">
          <div className="min-w-0">
            <p className="text-[10px] tracking-wide text-text3 uppercase">
              {isStack ? 'Unit FVM / stack value' : 'FVM value'}
            </p>
            <p className="num text-sm leading-tight font-semibold text-text">
              {formatUsd(entry.unit_value_cents)}
              {isStack && (
                <span className="ml-1 text-[11px] font-normal text-text3">
                  / {formatUsd(tile.valueCents)}
                </span>
              )}
            </p>
            <p
              className={cn(
                'num mt-0.5 inline-flex items-center gap-1 text-[11px] font-medium',
                pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text3',
              )}
              title="Unrealized P&L vs cost basis"
            >
              {pnlPositive ? '+' : ''}
              {formatSignedUsd(tile.pnlCents)}
              <span className="text-[9px] font-normal text-text3">P/L</span>
            </p>
          </div>
          <div className="shrink-0 text-right">
            <SourceIcon source={entry.source} className="justify-end" />
            {isStack && entry.is_container && (
              <p className="num mt-1 text-[10px] text-text3">
                {entry.container_keys_owned != null && entry.container_key_sku
                  ? `${entry.container_keys_owned} key${entry.container_keys_owned === 1 ? '' : 's'} owned`
                  : 'Keyless container'}
              </p>
            )}
            {entry.kind === 'instance' && (
              <div className="mt-1 flex justify-end">
                <StickerDots entry={entry} />
              </div>
            )}
          </div>
        </div>
      </div>
    </article>
  )
}


export function InventoryTileGrid({
  tiles,
  layout,
  selectMode,
  selectedIds,
  onToggleEntry,
  onToggleTile,
  onOpenEntry,
  worldTimeMs,
}: {
  tiles: InventoryTile[]
  layout: 'grid' | 'list'
  selectMode: boolean
  selectedIds: Set<string>
  onToggleEntry: (entry: InventoryItem) => void
  onToggleTile: (tile: InventoryTile) => void
  onOpenEntry: (entry: InventoryItem) => void
  worldTimeMs: number
}) {
  return (
    <div
      className={cn(
        layout === 'grid'
          ? 'grid grid-cols-1 gap-3 sm:grid-cols-2 md:grid-cols-3 xl:grid-cols-4 2xl:grid-cols-5'
          : 'grid grid-cols-1 gap-2.5',
      )}
      data-testid="inventory-tiles"
    >
      {tiles.map((tile) => (
        <InventoryTileCard
          key={tile.key}
          tile={tile}
          layout={layout}
          selectMode={selectMode}
          selectedIds={selectedIds}
          onToggleEntry={onToggleEntry}
          onToggleTile={onToggleTile}
          onOpenEntry={onOpenEntry}
          worldTimeMs={worldTimeMs}
        />
      ))}
    </div>
  )
}
