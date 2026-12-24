import type { ReactNode } from 'react'
import {
  ArrowLeftRight,
  FolderInput,
  ListChecks,
  Package,
  ShoppingBasket,
  Sparkles,
  Store,
  Tag,
  XCircle,
} from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatQty, formatUsd } from '../../lib/format'
import {
  isTradeUpEligible,
  statTrakOf,
  tradeUpModeForRarity,
  tradeUpSlotCount,
} from '../../lib/inventory'
import { NON_TRADABLE_REASON, isItemTradable } from '../../lib/tradability'
import { Button } from '../ui/Button'
import { Tooltip } from '../ui/Tooltip'

function BulkAction({
  label,
  hint,
  disabled,
  onClick,
  icon,
  tone,
}: {
  label: string
  hint: string | null
  disabled: boolean
  onClick: () => void
  icon: ReactNode
  tone?: 'lavender' | 'lavender-dim' | 'danger'
}) {
  const button = (
    <Button
      variant="secondary"
      size="sm"
      disabled={disabled}
      onClick={onClick}
      leftIcon={icon}
      className={cn(
        tone === 'lavender' && 'border-lavender/35 text-lavender',
        tone === 'lavender-dim' && 'border-lavender-dim/35 text-lavender-dim',
        tone === 'danger' && 'border-loss/35 text-loss',
      )}
    >
      {label}
    </Button>
  )
  if (disabled && hint) {
    return (
      <Tooltip content={hint}>
        <span>{button}</span>
      </Tooltip>
    )
  }
  return button
}

export interface InventoryBulkBarProps {
  selectedEntries: InventoryItem[]
  displayedCount: number
  onSelectAllFiltered: () => void
  onClear: () => void
  onSellToVault: (entries: InventoryItem[]) => void
  onMove: (entries: InventoryItem[]) => void
  onSellToMarket: (entries: InventoryItem[]) => void
  onList: (entries: InventoryItem[]) => void
  onOpenContainers: (entries: InventoryItem[]) => void
  onExchange: (entries: InventoryItem[]) => void
  onUseInTradeUp: (entries: InventoryItem[]) => void
  onCancelOrders: (entries: InventoryItem[]) => void
  onAddToBasket: (entries: InventoryItem[]) => void
}

/** Sticky bulk action bar shown while multi-select mode has a selection. */
export function InventoryBulkBar({
  selectedEntries,
  displayedCount,
  onSelectAllFiltered,
  onClear,
  onSellToVault,
  onMove,
  onSellToMarket,
  onList,
  onOpenContainers,
  onExchange,
  onUseInTradeUp,
  onCancelOrders,
  onAddToBasket,
}: InventoryBulkBarProps) {
  if (selectedEntries.length === 0) {
    return (
      <div className="sticky bottom-3 z-30 flex flex-wrap items-center justify-between gap-2 rounded-panel border border-lavender/25 bg-[#221f2cee] px-3 py-2.5 shadow-pop backdrop-blur">
        <p className="text-xs text-text2">
          Multi-select mode — tick tiles or instances to act on many items. Lockers stay separate from
          bulk actions.
        </p>
        <Button variant="secondary" size="sm" onClick={onSelectAllFiltered} disabled={displayedCount === 0}>
          Select all shown ({displayedCount})
        </Button>
      </div>
    )
  }

  const totalUnits = selectedEntries.reduce((sum, entry) => sum + entry.qty, 0)
  const totalValue = selectedEntries.reduce((sum, entry) => sum + entry.value_cents, 0)
  const uniqueSkus = new Set(selectedEntries.map((entry) => entry.sku))
  const allAvailable = selectedEntries.every(
    (entry) => !entry.locked && entry.status === 'available',
  )
  const allTradable = selectedEntries.every((entry) => isItemTradable(entry))
  const singleSku = uniqueSkus.size === 1
  const allInstances = selectedEntries.every((entry) => entry.kind === 'instance')
  const allContainers = selectedEntries.every(
    (entry) =>
      entry.kind === 'stack' &&
      entry.is_container === true &&
      (entry.container_opens_available ?? 0) > 0,
  )
  const allEscrowed = selectedEntries.every((entry) => entry.escrow_order_id != null)

  const tradeUpMode =
    allInstances && selectedEntries.length > 0
      ? tradeUpModeForRarity(selectedEntries[0].rarity)
      : null
  const sameRarity = selectedEntries.every((entry) => entry.rarity === selectedEntries[0].rarity)
  const sameStattrak = selectedEntries.every(
    (entry) => statTrakOf(entry) === statTrakOf(selectedEntries[0]),
  )
  const tradeUpDisabledReason = !allInstances
    ? 'Trade-up inputs must be unique skin instances (stacks cannot be used).'
    : !allAvailable
      ? 'All inputs must be unlocked and available.'
      : !allTradable
        ? NON_TRADABLE_REASON
        : !selectedEntries.every(isTradeUpEligible)
          ? 'Only eligible weapon skins (not Souvenir, Contraband, knives, gloves or locked) can be used.'
          : !sameRarity
            ? 'All inputs must share the same rarity.'
            : !sameStattrak
              ? 'All inputs must be StatTrak or all non-StatTrak.'
              : !tradeUpMode
                ? 'This rarity cannot be used in a trade-up contract.'
                : selectedEntries.length > tradeUpSlotCount(tradeUpMode)
                  ? `This contract accepts at most ${tradeUpSlotCount(tradeUpMode)} inputs.`
                  : null

  const unavailableHint = 'All selected items must be available (not locked or listed in orders).'
  const tradingHint = !allTradable ? NON_TRADABLE_REASON : unavailableHint

  return (
    <div
      className="sticky bottom-3 z-30 space-y-2 rounded-panel border border-lavender/30 bg-[#221f2cee] px-3 py-2.5 shadow-pop backdrop-blur"
      data-testid="inventory-bulk-bar"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2 text-[11px] text-text3">
          <span className="micro-label text-lavender">Selection</span>
          <span className="num">
            <span className="text-text">{selectedEntries.length}</span> entr
            {selectedEntries.length === 1 ? 'y' : 'ies'}
          </span>
          <span className="num">
            <span className="text-text">{formatQty(totalUnits)}</span> units
          </span>
          <span className="num">
            FVM <span className="text-lavender">{formatUsd(totalValue)}</span>
          </span>
        </div>
        <div className="flex items-center gap-1.5">
          <Button
            variant="ghost"
            size="sm"
            onClick={onSelectAllFiltered}
            disabled={displayedCount === 0}
          >
            Select all shown
          </Button>
          <Button variant="secondary" size="sm" onClick={onClear} leftIcon={<XCircle className="size-3.5" />}>
            Clear
          </Button>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-1.5">
        <BulkAction
          label="Sell to Market"
          icon={<Store className="size-3.5" />}
          tone="lavender-dim"
          disabled={!allAvailable || !allTradable || selectedEntries.length === 0}
          hint={tradingHint}
          onClick={() => onSellToMarket(selectedEntries)}
        />
        <BulkAction
          label="Sell to VAULT730"
          icon={<Tag className="size-3.5" />}
          tone="lavender"
          disabled={!allAvailable || !allTradable}
          hint={tradingHint}
          onClick={() => onSellToVault(selectedEntries)}
        />
        <BulkAction
          label="List on Market"
          icon={<ListChecks className="size-3.5" />}
          disabled={!allAvailable || !allTradable || !singleSku}
          hint={
            !allTradable
              ? NON_TRADABLE_REASON
              : !allAvailable
                ? unavailableHint
                : 'Select items of a single SKU to list together.'
          }
          onClick={() => onList(selectedEntries)}
        />
        <BulkAction
          label="Open containers"
          icon={<Package className="size-3.5" />}
          disabled={!allContainers}
          hint="Select only container stacks with at least one openable container (keys in hand)."
          onClick={() => onOpenContainers(selectedEntries)}
        />
        <BulkAction
          label="Exchange"
          icon={<ArrowLeftRight className="size-3.5" />}
          disabled={!allAvailable || !allTradable}
          hint={tradingHint}
          onClick={() => onExchange(selectedEntries)}
        />
        <BulkAction
          label="Use in Trade-Up"
          icon={<Sparkles className="size-3.5" />}
          disabled={tradeUpDisabledReason != null}
          hint={tradeUpDisabledReason}
          onClick={() => onUseInTradeUp(selectedEntries)}
        />
        <BulkAction
          label="Move to locker"
          icon={<FolderInput className="size-3.5" />}
          disabled={false}
          hint={null}
          onClick={() => onMove(selectedEntries)}
        />
        <BulkAction
          label="Cancel orders"
          icon={<XCircle className="size-3.5" />}
          tone="danger"
          disabled={!allEscrowed}
          hint="Every selected item must be escrowed in an open order with an order id."
          onClick={() => onCancelOrders(selectedEntries)}
        />
        <BulkAction
          label="Add to basket"
          icon={<ShoppingBasket className="size-3.5" />}
          disabled={!allAvailable || !allTradable || !singleSku}
          hint={
            !allTradable
              ? NON_TRADABLE_REASON
              : !allAvailable
                ? unavailableHint
                : 'Select items of a single SKU to add one Market sell leg to the basket.'
          }
          onClick={() => onAddToBasket(selectedEntries)}
        />
      </div>
      {!allTradable && (
        <p role="note" className="flex items-start gap-1.5 text-[11px] leading-snug text-warn">
          <XCircle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
          {NON_TRADABLE_REASON} Moving to a locker, opening containers and cancelling orders remain
          available.
        </p>
      )}
    </div>
  )
}
