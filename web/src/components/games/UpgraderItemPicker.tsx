import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Skeleton } from '../ui/Skeleton'
import { ErrorState } from '../ui/States'
import { UpgraderItemPickerList } from './UpgraderItemPickerList'
import { UpgraderItemPickerSelected } from './UpgraderItemPickerSelected'
import {
  MAX_STAKE_UNITS,
  useUpgraderItemPicker,
  type UpgraderItemPickerProps,
} from './useUpgraderItemPicker'

export { MAX_STAKE_UNITS } from './useUpgraderItemPicker'
export type {
  UpgraderItemPickerProps,
  UpgraderStakeSelection,
} from './useUpgraderItemPicker'

/** Stake picker backed by the profile inventory: unique instances and stack
 * quantities up to the 20-unit cap, with Vault/Trade-locked/escrowed/collateral/
 * promo items disabled and explained (Market-only locks remain stakeable). Server preview remains authoritative for intrinsic
 * values and chance. */
export function UpgraderItemPicker({
  value,
  onChange,
  disabled = false,
  inputSummaries,
  className,
  worldTimeMs = 0,
}: UpgraderItemPickerProps) {
  const {
    inventoryQuery,
    inventory,
    inputSummaries: stakeInputSummaries,
    entries,
    entryByKey,
    totalUnits,
    selectedCount,
    anyEligible,
    selectAllTarget,
    selectableUnits,
    selectedValueCents,
    toggleInstance,
    setStackQty,
    removeSelected,
  } = useUpgraderItemPicker({ value, onChange, disabled, inputSummaries, worldTimeMs })

  if (inventoryQuery.isLoading && !inventory) {
    return (
      <section
        aria-label="Upgrader stake items"
        data-testid="upgrader-item-picker"
        className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
        <div className="space-y-2" aria-hidden>
          {Array.from({ length: 4 }).map((_, index) => (
            <Skeleton key={index} className="h-14 w-full rounded-card" />
          ))}
        </div>
      </section>
    )
  }

  if (inventoryQuery.isError && !inventory) {
    return (
      <section
        aria-label="Upgrader stake items"
        data-testid="upgrader-item-picker"
        className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
      >
        <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
        <ErrorState
          compact
          error={inventoryQuery.error}
          title="Could not load inventory"
          onRetry={() => void inventoryQuery.refetch()}
        />
      </section>
    )
  }

  return (
    <section
      aria-label="Upgrader stake items"
      data-testid="upgrader-item-picker"
      className={`games-panel games-panel-glow games-item-picker min-w-0 space-y-3 p-4 ${className ?? ''}`}
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Stake inventory</h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Select up to {MAX_STAKE_UNITS} units. Items locked on Vault/Trade, escrowed,
            collateral and promo items cannot be staked; Market-only locks do not block staking.
          </p>
        </div>
        <span
          data-testid="upgrader-stake-units"
          className="num games-chip games-count-badge inline-flex items-center"
        >
          {totalUnits} / {MAX_STAKE_UNITS} units
        </span>
      </header>

      <InventoryPickerToolbar
        onSelectAll={() => onChange(selectAllTarget)}
        onClear={() => onChange({ instance_ids: [], stacks: [] })}
        selectLabel="Select all"
        selectDisabled={disabled || selectableUnits === 0 || totalUnits >= MAX_STAKE_UNITS}
        clearDisabled={disabled || totalUnits === 0}
        selectedCount={totalUnits}
        totalCount={selectableUnits}
        selectedValueCents={selectedValueCents}
        disabled={disabled}
      />

      <UpgraderItemPickerSelected
        value={value}
        entries={entries}
        entryByKey={entryByKey}
        inputSummaries={stakeInputSummaries}
        disabled={disabled}
        selectedCount={selectedCount}
        totalUnits={totalUnits}
        removeSelected={removeSelected}
      />

      <UpgraderItemPickerList
        entries={entries}
        value={value}
        disabled={disabled}
        totalUnits={totalUnits}
        worldTimeMs={worldTimeMs}
        toggleInstance={toggleInstance}
        setStackQty={setStackQty}
        anyEligible={anyEligible}
      />
    </section>
  )
}
