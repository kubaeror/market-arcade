import { formatUsd } from '../../lib/format'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { shortRef } from '../../lib/actorLabels'
import { Badge } from '../ui/Badge'
import { ItemImage } from '../ui/ItemImage'
import { EmptyState } from '../ui/States'
import {
  MAX_STAKE_UNITS,
  type StakeEntry,
  type UpgraderStakeSelection,
} from './useUpgraderItemPicker'

export function UpgraderItemPickerList({
  entries,
  value,
  disabled,
  totalUnits,
  worldTimeMs,
  toggleInstance,
  setStackQty,
  anyEligible,
}: {
  entries: StakeEntry[]
  value: UpgraderStakeSelection
  disabled: boolean
  totalUnits: number
  worldTimeMs: number
  toggleInstance: (instanceId: string, nextSelected: boolean) => void
  setStackQty: (sku: string, rawQty: number) => void
  anyEligible: boolean
}) {
  return (
    <>
      {entries.length === 0 ? (
        <EmptyState
          className="py-8"
          title="Inventory is empty"
          description="No inventory items are available to stake. Open game cases or buy items first."
        />
      ) : (
        <>
          {!anyEligible && (
            <p
              role="status"
              data-testid="upgrader-item-empty-state"
              className="rounded-card border border-warn/30 bg-warn/8 px-3 py-2 text-[11px] text-warn"
            >
              No eligible stake items — items locked on Vault/Trade, escrowed, collateral and
              promo-purchase items cannot be staked.
            </p>
          )}
          <ul className="max-h-[420px] space-y-1.5 overflow-y-auto pr-1">
            {entries.map((entry) => {
              const isSelectedInstance =
                entry.kind === 'instance' && value.instance_ids.includes(entry.itemId)
              const selectedStack = value.stacks.find((input) => input.sku === entry.sku)
              const selectedStackQty = selectedStack?.qty ?? 0
              const otherUnits = totalUnits - selectedStackQty
              const stackMax = Math.min(
                entry.maxQty,
                Math.max(0, MAX_STAKE_UNITS - otherUnits),
              )
              const instanceCapReached =
                !isSelectedInstance && totalUnits >= MAX_STAKE_UNITS
              const stackCapReached = selectedStackQty === 0 && stackMax <= 0
              const rowDisabled =
                disabled ||
                entry.unavailableReason !== null ||
                (entry.kind === 'instance' ? instanceCapReached : stackCapReached)
              return (
                <li
                  key={entry.key}
                  data-testid="upgrader-inventory-item"
                  data-item-id={entry.itemId}
                  data-sku={entry.sku}
                  data-kind={entry.kind}
                  data-selected={
                    entry.kind === 'instance' ? (isSelectedInstance ? 'true' : 'false') : selectedStackQty > 0 ? 'true' : 'false'
                  }
                  data-unavailable={entry.unavailableReason ? 'true' : 'false'}
                  className="games-inventory-card flex min-w-0 flex-wrap items-center gap-2.5 p-2.5"
                >
                  <span className="games-inventory-art flex size-10 shrink-0 items-center justify-center overflow-hidden">
                    <ItemImage image={entry.item.image} alt={entry.name} className="size-full p-1" />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-xs font-semibold text-text" title={entry.name}>
                      {entry.name}
                    </p>
                    <div className="mt-1 flex flex-wrap items-center gap-1.5">
                      <Badge tone="outline" data-tone="outline" className="games-chip px-1.5 py-0 text-micro">
                        {entry.kind === 'instance' ? 'Unique' : `Stack ×${entry.maxQty}`}
                      </Badge>
                      <span className="num text-[10px] text-text3">
                        {formatUsd(entry.unitValueCents)} unit value
                      </span>
                      {entry.unavailableReason && (
                        <span
                          data-testid="upgrader-item-unavailable-reason"
                          className="text-[10px] font-semibold text-warn"
                        >
                          {entry.unavailableReason}
                        </span>
                      )}
                      {entry.unavailableReason === null &&
                        lockShortLabel(entry.item, worldTimeMs) && (
                          <Badge
                            tone="outline"
                            data-tone="outline"
                            className="games-chip px-1.5 py-0 text-micro"
                            title={lockAriaLabel(entry.item, worldTimeMs) ?? undefined}
                          >
                            {lockShortLabel(entry.item, worldTimeMs)}
                          </Badge>
                        )}
                      {entry.unavailableReason === null &&
                        (entry.kind === 'instance'
                          ? instanceCapReached && !isSelectedInstance && '20-unit cap reached'
                          : stackCapReached && '20-unit cap reached')}
                    </div>
                  </div>
                  {entry.kind === 'instance' ? (
                    <label className="flex shrink-0 items-center gap-1.5 text-[11px] text-text2">
                      <input
                        type="checkbox"
                        aria-label={`Stake ${entry.name} (instance ${shortRef(entry.itemId)})`}
                        checked={isSelectedInstance}
                        disabled={rowDisabled}
                        onChange={(event) => toggleInstance(entry.itemId, event.target.checked)}
                        className="size-4 accent-lavender"
                      />
                      {isSelectedInstance ? 'Staked' : 'Stake'}
                    </label>
                  ) : (
                    <label className="flex shrink-0 items-center gap-1.5 text-[11px] text-text2">
                      <span className="sr-only">Stake quantity for {entry.name}</span>
                      <input
                        type="number"
                        min={0}
                        max={Math.max(0, stackMax)}
                        step={1}
                        inputMode="numeric"
                        aria-label={`Stake quantity for ${entry.name}`}
                        value={selectedStackQty}
                        disabled={rowDisabled}
                        onChange={(event) => {
                          const raw = event.target.value === '' ? 0 : Number(event.target.value)
                          setStackQty(entry.sku, raw)
                        }}
                        className="num h-8 w-16 rounded-control border border-line bg-bg px-2 text-center text-xs font-semibold text-text outline-none focus:border-purple/60 disabled:opacity-40"
                      />
                    </label>
                  )}
                </li>
              )
            })}
          </ul>
        </>
      )}
    </>
  )
}
