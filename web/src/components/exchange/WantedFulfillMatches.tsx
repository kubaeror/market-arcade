import { PackageSearch } from 'lucide-react'

import type { InventoryItem } from '../../api/types'
import { useInventoryList } from '../../hooks/inventoryQueries'
import { useWantedMatches } from '../../hooks/venueQueries'
import { cn } from '../../lib/cn'
import { formatFloatMicro, formatQty } from '../../lib/format'
import { type ItemSelection } from '../../lib/items'
import { lockAriaLabel, lockShortLabel } from '../../lib/locks'
import { shortRef } from '../../lib/actorLabels'
import { itemDisplayName } from '../../lib/skuDisplay'
import { wearText } from '../../lib/enumLabels'
import { InventoryPickerToolbar } from '../inventory/InventoryPickerToolbar'
import { Badge } from '../ui/Badge'
import { QuantityStepper } from '../ui/QuantityControls'
import { EmptyState, ErrorState } from '../ui/States'
import type { TradableMatch } from './wantedFulfillModel'

interface WantedFulfillMatchesProps {
  criteriaChips: string[]
  matchesQuery: ReturnType<typeof useWantedMatches>
  inventoryQuery: ReturnType<typeof useInventoryList>
  inventoryReady: boolean
  pickerReady: boolean
  tradableMatches: TradableMatch[]
  hiddenNonTradableMatches: number
  hiddenNonTradableUnits: number
  tradableMatchUnits: number
  inventoryById: Map<string, InventoryItem>
  inventoryBySku: Map<string, InventoryItem>
  selection: ItemSelection
  toggleInstanceSelection: (instanceId: string) => void
  setStackSelectionQty: (sku: string, next: number, max: number) => void
  selectedUnits: number
  requiredUnits: number
  estimatedPayoutCents: number
  mutationPending: boolean
  selectAllMatches: () => void
  clearAllSelection: () => void
}

export function WantedFulfillMatches({
  criteriaChips,
  matchesQuery,
  inventoryQuery,
  inventoryReady,
  pickerReady,
  tradableMatches,
  hiddenNonTradableMatches,
  hiddenNonTradableUnits,
  tradableMatchUnits,
  inventoryById,
  inventoryBySku,
  selection,
  toggleInstanceSelection,
  setStackSelectionQty,
  selectedUnits,
  requiredUnits,
  estimatedPayoutCents,
  mutationPending,
  selectAllMatches,
  clearAllSelection,
}: WantedFulfillMatchesProps) {
  return (
    <>
      <div className="flex flex-wrap gap-1.5">
        {criteriaChips.map((chip) => (
          <Badge key={chip} tone="neutral" className="font-normal">
            {chip}
          </Badge>
        ))}
      </div>

      {matchesQuery.isLoading ||
      (inventoryQuery.isLoading && !inventoryReady) ? (
        <p className="py-8 text-center text-xs text-text3">
          Scanning your inventory for matches…
        </p>
      ) : matchesQuery.isError ? (
        <ErrorState
          error={matchesQuery.error}
          compact
          onRetry={() => void matchesQuery.refetch()}
        />
      ) : inventoryQuery.isError && !inventoryQuery.data ? (
        <ErrorState
          error={inventoryQuery.error}
          compact
          onRetry={() => void inventoryQuery.refetch()}
        />
      ) : (
        <>
          {tradableMatches.length === 0 && (
            <EmptyState
              icon={<PackageSearch className="size-5" />}
              title="No matching items"
              description={
                hiddenNonTradableMatches > 0
                  ? 'Matching items you own are non-tradable and cannot fulfill wanted ads.'
                  : "None of your items available on Vault/Trade satisfy this ad's criteria right now."
              }
            />
          )}
          {pickerReady && (
            <InventoryPickerToolbar
              onSelectAll={selectAllMatches}
              onClear={clearAllSelection}
              selectLabel="Select all"
              selectDisabled={tradableMatchUnits === 0}
              clearDisabled={selectedUnits === 0 || mutationPending}
              selectedCount={selectedUnits}
              totalCount={tradableMatchUnits}
              selectedValueCents={estimatedPayoutCents}
            />
          )}
          {tradableMatches.length > 0 && (
        <div className="space-y-2">
          <div className="flex items-center justify-between text-body-lg text-text3">
            <span>
              Matches in your inventory: <span className="num text-text2">{tradableMatchUnits}</span>{' '}
              units
            </span>
            {hiddenNonTradableMatches > 0 && (
              <span className="text-warn">
                {hiddenNonTradableUnits} non-tradable unit
                {hiddenNonTradableUnits === 1 ? '' : 's'} hidden
              </span>
            )}
            <span className="num text-text2">
              Selected {selectedUnits} / {requiredUnits}
            </span>
          </div>
          <div className="max-h-[340px] space-y-1.5 overflow-y-auto pr-1">
            {tradableMatches.map((match) => {
              const isInstance = match.kind === 'instance' && Boolean(match.instance_id)
              if (isInstance) {
                const id = match.instance_id ?? ''
                const item = inventoryById.get(id)
                const selected = selection.instances.includes(id)
                const lockLabel = item ? lockShortLabel(item) : null
                const lockTitle = item ? lockAriaLabel(item) ?? undefined : undefined
                return (
                  <button
                    key={`i:${id}`}
                    type="button"
                    aria-pressed={selected}
                    onClick={() => toggleInstanceSelection(id)}
                    className={cn(
                      'flex w-full items-center justify-between gap-3 rounded-card border p-2.5 text-left transition-colors',
                      selected ? 'border-lavender-dim/40 bg-lavender-dim/6' : 'border-line bg-bg/40 hover:border-line-strong',
                    )}
                  >
                    <div className="min-w-0">
                      <p
                        className="truncate font-display text-xs font-semibold text-text"
                        title={itemDisplayName({ name: item?.name, sku: match.sku })}
                      >
                        {itemDisplayName({ name: item?.name, sku: match.sku })}
                      </p>
                      <p className="mt-0.5 truncate text-micro text-text3">
                        instance {shortRef(id)}
                        {item?.wear ? ` · ${wearText(item.wear)}` : ''}
                        {item?.float_micro != null ? ` · float ${formatFloatMicro(item.float_micro)}` : ''}
                      </p>
                      {lockLabel && (
                        <Badge
                          tone="outline"
                          className="mt-1 px-1.5 py-0 text-micro"
                          title={lockTitle}
                          aria-label={lockTitle}
                        >
                          {lockLabel}
                        </Badge>
                      )}
                    </div>
                    <Badge tone={selected ? 'info' : 'outline'}>{selected ? 'Selected' : 'Select'}</Badge>
                  </button>
                )
              }
              const item = inventoryBySku.get(match.sku)
              const selectedQty = selection.stacks.find((line) => line.sku === match.sku)?.qty ?? 0
              const stackLockLabel = item ? lockShortLabel(item) : null
              const stackLockTitle = item ? lockAriaLabel(item) ?? undefined : undefined
              return (
                <div key={`s:${match.sku}`} className="rounded-card border border-line bg-bg/40 p-2.5">
                  <div className="flex items-center justify-between gap-3">
                    <div className="min-w-0">
                      <p
                        className="truncate font-display text-xs font-semibold text-text"
                        title={itemDisplayName({ name: item?.name, sku: match.sku })}
                      >
                        {itemDisplayName({ name: item?.name, sku: match.sku })}
                      </p>
                      <p className="mt-0.5 text-micro text-text3">
                        Stackable · {match.qty} matching of {item?.qty ?? match.qty} owned
                      </p>
                      {stackLockLabel && (
                        <Badge
                          tone="outline"
                          className="mt-1 px-1.5 py-0 text-micro"
                          title={stackLockTitle}
                          aria-label={stackLockTitle}
                        >
                          {stackLockLabel}
                        </Badge>
                      )}
                    </div>
                    <Badge tone={selectedQty > 0 ? 'info' : 'outline'}>×{formatQty(selectedQty)}</Badge>
                  </div>
                  <div className="mt-2 flex justify-end">
                    <QuantityStepper
                      value={selectedQty}
                      min={0}
                      max={match.qty}
                      onChange={(next) =>
                        setStackSelectionQty(match.sku, next, match.qty)
                      }
                      label={`${itemDisplayName({ name: item?.name, sku: match.sku })} quantity`}
                      className="[&_button]:size-7 [&_button]:text-xs [&_input]:h-7 [&_input]:w-12 [&_input]:text-xs"
                    />
                  </div>
                </div>
              )
            })}
          </div>
        </div>
          )}
        </>
      )}
    </>
  )
}
