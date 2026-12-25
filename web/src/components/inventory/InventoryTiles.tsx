import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, humanizeKey, formatSignedUsd, formatUsd } from '../../lib/format'
import type { InventoryTile } from '../../lib/inventory'
import { cardFromInventoryEntry } from '../../lib/skinCard'
import { itemDisplayName } from '../../lib/skuDisplay'
import {
  NON_TRADABLE_REASON,
  NOT_TRADABLE_LABEL,
  isItemNonTradable,
} from '../../lib/tradability'
import { tradeVariantLine } from '../../lib/trade'
import { Badge } from '../ui/Badge'
import { SkinCard } from '../skins/SkinCard'
import { InventoryBundleCard } from './InventoryBundleCard'
import { EntryBadges, SelectCheckbox, SourceIcon, StickerDots } from './InventoryTileParts'
import { lockLabel } from './inventoryTileHelpers'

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
  const displayName = itemDisplayName({ name: entry.name, base_name: entry.base_name, sku: entry.sku, base_id: entry.base_id })
  const isStack = tile.kind === 'stack'
  const pnlPositive = tile.pnlCents > 0
  const pnlNegative = tile.pnlCents < 0
  const lock = lockLabel(entry, worldTimeMs)
  const selected = selectedIds.has(entry.id)
  const data = cardFromInventoryEntry(entry, {
    qty: isStack ? entry.qty : 1,
    priceCents: entry.unit_value_cents,
  })
  const variant = isStack
    ? [entry.category_name, entry.item_type ? humanizeKey(entry.item_type) : null]
        .filter(Boolean)
        .join(' · ') || 'Stackable'
    : tradeVariantLine({
        kind: entry.kind,
        edition: entry.edition,
        wear: entry.wear,
        float_micro: entry.float_micro,
        qty: 1,
      })

  return (
    <SkinCard
      mode="inventory"
      item={data}
      selected={selected}
      worldTimeMs={worldTimeMs}
      onOpen={() => onOpenEntry(entry)}
      openLabel={`Open ${displayName} details`}
      leadingControl={
        selectMode ? (
          <SelectCheckbox
            checked={selected}
            label={`Select ${displayName}`}
            onChange={() => onToggleEntry(entry)}
          />
        ) : undefined
      }
      lockLabelOverride={lock}
      variantLineOverride={variant}
      variantExtra={null}
      showSteamLine={false}
      priceText={formatUsd(entry.unit_value_cents)}
      priceSuffix={
        isStack ? (
          <span className="ml-1 text-micro font-normal text-text3">
            / {formatUsd(tile.valueCents)}
          </span>
        ) : undefined
      }
      priceCaption={isStack ? 'Unit FVM / stack value' : 'FVM value'}
      belowPrice={
        <p
          className={cn(
            'num mt-1 inline-flex items-center gap-1 text-micro font-medium',
            pnlPositive ? 'text-profit' : pnlNegative ? 'text-loss' : 'text-text3',
          )}
          title="Unrealized P&L vs cost basis"
        >
          {formatSignedUsd(tile.pnlCents)}
          <span className="text-micro font-normal text-text3">P/L</span>
        </p>
      }
      meta={
        <>
          <SourceIcon source={entry.source} className="justify-end" />
          {entry.kind === 'instance' && (
            <div className="mt-1 flex justify-end">
              <StickerDots entry={entry} />
            </div>
          )}
          {isStack && entry.is_container && (
            <p className="num mt-1 text-micro text-text3">
              {entry.container_keys_owned != null && entry.container_key_sku
                ? `${entry.container_keys_owned} key${entry.container_keys_owned === 1 ? '' : 's'} owned`
                : 'Keyless container'}
            </p>
          )}
        </>
      }
      imageTopRight={
        isStack ? (
          <span
            className={cn(
              'num rounded-chip border px-1.5 py-0.5 text-micro font-bold shadow-sm',
              tile.qty > 1
                ? 'border-lavender/50 bg-black/75 text-lavender'
                : 'border-line-strong bg-black/60 text-text2',
            )}
          >
            ×{formatQty(tile.qty)}
          </span>
        ) : undefined
      }
      topBadges={
        isItemNonTradable(entry) || entry.promo_purchase ? (
          <>
            {isItemNonTradable(entry) && (
              <Badge
                tone="neutral"
                className="px-1.5 py-0 text-micro"
                title={NON_TRADABLE_REASON}
              >
                {NOT_TRADABLE_LABEL}
              </Badge>
            )}
            {entry.promo_purchase && (
              <Badge
                tone="lavender"
                className="px-1.5 py-0 text-micro"
                title="Bought at a VAULT730 promo price — Vault buyback is capped"
              >
                Promo purchase
              </Badge>
            )}
          </>
        ) : undefined
      }
      footer={
        <div className="flex flex-wrap items-center justify-between gap-1.5">
          <EntryBadges entry={entry} compact worldTimeMs={worldTimeMs} />
          {isStack && (
            <span className="num text-micro text-text3">
              {formatQty(entry.qty)} in stack
            </span>
          )}
        </div>
      }
      layout={layout}
    />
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
          ? 'grid grid-cols-2 gap-2.5 sm:grid-cols-3 md:grid-cols-4 xl:grid-cols-5 min-[1720px]:grid-cols-6'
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
