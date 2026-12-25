import { Coins, PackageOpen } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { cn } from '../../lib/cn'
import { formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { NON_TRADABLE_REASON } from '../../lib/tradability'
import { readableAccentText } from '../ui/badgeUtils'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ItemImage } from '../ui/ItemImage'
import { EmptyState } from '../ui/States'

export function BorrowCollateralPanel({
  eligible,
  inventoryLoading,
  selectedIds,
  onToggle,
  onClearSelection,
  excludedNonTradableCount,
  worldTimeMs = 0,
}: {
  eligible: InventoryItem[]
  inventoryLoading: boolean
  selectedIds: string[]
  onToggle: (id: string) => void
  onClearSelection: () => void
  excludedNonTradableCount?: number
  worldTimeMs?: number
}) {
  const hiddenNonTradable = excludedNonTradableCount ?? 0
  return (
      <section className="panel-surface overflow-hidden">
        <header className="flex items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div className="flex items-center gap-2.5">
            <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
              <Coins className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Choose collateral</h2>
              <p className="text-[11px] text-text3">
                Inventory unlocked on Vault/Trade, unlisted · item FVM is valued server-side with category haircuts
              </p>
            </div>
          </div>
          {selectedIds.length > 0 && (
            <Button variant="ghost" size="xs" onClick={onClearSelection}>
              Clear ({selectedIds.length})
            </Button>
          )}
        </header>
        <div className="max-h-[560px] overflow-y-auto p-3">
          {hiddenNonTradable > 0 && (
            <p
              role="note"
              className="mb-2.5 rounded-control border border-line bg-bg/50 px-2.5 py-1.5 text-[11px] leading-relaxed text-text3"
              title={NON_TRADABLE_REASON}
            >
              {hiddenNonTradable} non-tradable item{hiddenNonTradable === 1 ? '' : 's'} excluded from
              collateral — keys, collectibles and souvenir-only stickers cannot be pledged.
            </p>
          )}
          {inventoryLoading ? (
            <div className="space-y-2">
              {Array.from({ length: 4 }).map((_, index) => (
                <div key={index} className="h-14 animate-pulse rounded-card bg-white/5" />
              ))}
            </div>
          ) : eligible.length === 0 ? (
            <EmptyState
              icon={<PackageOpen className="size-5" />}
              title="No eligible collateral"
              description="Inventory items must be owned, unlocked on Vault/Trade, not listed and not escrowed. Market locks do not block collateral; wait out a Vault/Trade lock or release escrow, then return here."
            />
          ) : (
            <ul className="space-y-1.5">
              {eligible.map((item) => {
                const checked = selectedIds.includes(item.id)
                const displayName = itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku, base_id: item.base_id })
                return (
                  <li key={item.id}>
                    <label
                      className={cn(
                        'flex cursor-pointer items-center gap-3 rounded-card border px-2.5 py-2 transition-colors',
                        checked
                          ? 'border-lavender/40 bg-lavender/[0.07]'
                          : 'border-line bg-bg/35 hover:border-line-strong',
                      )}
                    >
                      <input
                        type="checkbox"
                        checked={checked}
                        onChange={() => onToggle(item.id)}
                        className="size-4 shrink-0 accent-lavender"
                        aria-label={`Select ${displayName} as collateral`}
                      />
                      <ItemImage
                        image={item.image}
                        alt={displayName}
                        className="size-9 shrink-0 rounded-lg border border-line/70 bg-bg/50"
                      />
                      <div className="min-w-0 flex-1">
                        <p className="truncate font-display text-xs font-semibold text-text" title={displayName}>
                          {displayName}
                          {item.qty > 1 ? ` ×${item.qty}` : ''}
                        </p>
                        <div className="mt-0.5 flex flex-wrap items-center gap-1.5 text-[10px] text-text3">
                          <span
                            className="inline-flex items-center gap-1 rounded-full px-1.5 py-0.5"
                            style={{
                              color: readableAccentText(item.rarity_color),
                              backgroundColor: `${item.rarity_color}18`,
                            }}
                          >
                            {item.rarity_name}
                          </span>
                          <span>{item.category_name}</span>
                          <span className="num">
                            {item.kind === 'stack' ? `stack ×${item.qty}` : 'unique instance'}
                          </span>
                          {lockShortLabel(item, worldTimeMs) && (
                            <Badge
                              tone="outline"
                              className="px-1.5 py-0 text-micro"
                              title={lockAriaLabel(item, worldTimeMs) ?? undefined}
                            >
                              {lockShortLabel(item, worldTimeMs)}
                            </Badge>
                          )}
                        </div>
                      </div>
                      <div className="shrink-0 text-right">
                        <p className="text-micro tracking-wide text-text3 uppercase">FVM</p>
                        <p className="num text-xs font-semibold text-text">{formatUsd(item.value_cents)}</p>
                        <p className="text-micro text-text3">haircut on preview</p>
                      </div>
                    </label>
                  </li>
                )
              })}
            </ul>
          )}
        </div>
      </section>
  )
}
