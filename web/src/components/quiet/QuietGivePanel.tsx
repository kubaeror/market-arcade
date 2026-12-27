import { Handshake } from 'lucide-react'

import type { InventoryItem, QuietIndication } from '../../api/types'
import { cn } from '../../lib/cn'
import { quietPctLabel } from '../../lib/quiet'
import { itemDisplayName } from '../../lib/skuDisplay'
import type { ItemSelection } from '../../lib/items'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Panel } from '../ui/Card'
import { QuantityStepper } from '../ui/QuantityControls'
import { ItemPicker } from '../venues/ItemPicker'
import { pluralize } from '../../lib/format'

/** Left column of the Quiet deal builder: what the profile gives. */
export function QuietGivePanel({
  mode,
  indication,
  indicationQty,
  onIndicationQtyChange,
  lockedForIndication,
  onClear,
  profileTopup,
  onProfileTopupChange,
  profileTopupError,
  bidQty,
  inventory,
  indicationInventory,
  excludedNonTradableCount,
  give,
  onGiveChange,
  worldTimeMs = 0,
}: {
  mode: 'general' | 'indication' | 'counter'
  indication: QuietIndication | null
  indicationQty: number
  onIndicationQtyChange: (value: number) => void
  lockedForIndication: boolean
  onClear: () => void
  profileTopup: string
  onProfileTopupChange: (value: string) => void
  profileTopupError: string | null
  bidQty: number
  inventory: InventoryItem[]
  indicationInventory: InventoryItem[]
  excludedNonTradableCount?: number
  give: ItemSelection
  onGiveChange: (selection: ItemSelection) => void
  worldTimeMs?: number
}) {
  const indicationName = indication
    ? itemDisplayName({
        name:
          indication.display_name ??
          indicationInventory.find((item) => item.sku === indication.sku)?.name,
        sku: indication.sku,
      })
    : null
  return (
    <Panel
      title="You give"
      subtitle={
        indication?.side === 'bid'
          ? `Indication requires ${indicationQty} unit${indicationQty === 1 ? '' : 's'} of ${indicationName}`
          : 'Items available on Vault/Trade'
      }
      icon={<Handshake className="size-4" />}
      action={
        !lockedForIndication ? (
          <Button variant="ghost" size="xs" onClick={onClear}>
            Reset deal
          </Button>
        ) : null
      }
    >
      <div className="space-y-3">
        {mode === 'indication' && indication ? (
          <div className="rounded-card border border-lavender/25 bg-lavender/6 p-3">
            <div className="flex items-center justify-between gap-2">
              <div>
                <p className="micro-label text-lavender/80">
                  {indication.side === 'bid' ? 'Quiet bid' : 'Quiet ask'} · {indication.label}
                </p>
                <p
                  className="mt-0.5 font-display text-sm font-semibold text-text"
                  title={indicationName ?? undefined}
                >
                  {indicationName}
                </p>
                <p className="mt-0.5 text-body-lg text-text3">
                  {indication.side === 'bid'
                    ? `Counterparty bids ${quietPctLabel(indication.pct_bps)} · ${pluralize(indication.qty_remaining, 'unit')} left`
                    : `Counterparty asks ${quietPctLabel(indication.pct_bps)} · ${pluralize(indication.qty_remaining, 'unit')} left`}
                </p>
              </div>
              <Badge tone="lavender">{indication.side.toUpperCase()}</Badge>
            </div>
            <div className="mt-3 flex items-center justify-between gap-2">
              <span className="text-body-lg text-text2">Units to trade</span>
              <QuantityStepper
                value={indicationQty}
                min={1}
                max={Math.max(1, indication.qty_remaining)}
                onChange={onIndicationQtyChange}
                label="Indication quantity"
                className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
              />
            </div>
          </div>
        ) : (
          <label className="block space-y-1">
            <span className="micro-label text-text3">+ Vault Balance top-up</span>
            <div className="relative">
              <span className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-xs text-text3">$</span>
              <input
                value={profileTopup}
                onChange={(event) => onProfileTopupChange(event.target.value)}
                inputMode="decimal"
                placeholder="0.00"
                aria-label="Your Vault top-up"
                className={cn(
                  'num h-9 w-full rounded-control border bg-bg/70 pr-3 pl-7 text-sm text-text outline-none',
                  profileTopupError ? 'border-loss/60' : 'border-line focus:border-lavender/50',
                )}
              />
            </div>
            {profileTopupError && <span className="text-body-lg text-loss">{profileTopupError}</span>}
          </label>
        )}

        {mode === 'indication' && indication?.side === 'ask' ? (
          <div className="rounded-card border border-line bg-bg/50 p-4 text-xs leading-relaxed text-text2">
            This is a counterparty <span className="font-semibold text-text">ask</span>. You pay from your Vault
            Balance and receive the items; no items leave your inventory. Review the quote for required Vault
            Balance, Cipher’s cut, Exposure and leak risk.
          </div>
        ) : (
          <>
            {mode === 'indication' && bidQty !== indicationQty && (
              <p className="rounded-control border border-warn/30 bg-warn/8 px-3 py-2 text-body-lg text-warn">
                Selected {bidQty} of {indicationQty} required unit{indicationQty === 1 ? '' : 's'} for this bid.
              </p>
            )}
            <ItemPicker
              items={mode === 'indication' ? indicationInventory : inventory}
              selection={give}
              onChange={onGiveChange}
              emptyTitle={
                mode === 'indication' ? 'No matching items in inventory' : 'No available inventory'
              }
              emptyDescription={
                mode === 'indication'
                  ? `You need units of ${indicationName ?? 'the indicated item'} available on Vault/Trade to fulfill this bid.`
                  : 'Items locked on Vault/Trade, listed or escrowed cannot be traded quietly.'
              }
              heightClass="max-h-[360px]"
              excludedNonTradableCount={mode === 'indication' ? 0 : excludedNonTradableCount}
              worldTimeMs={worldTimeMs}
            />
          </>
        )}
      </div>
    </Panel>
  )
}
