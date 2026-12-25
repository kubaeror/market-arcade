import { asSkinCardData } from '../../lib/skinCard'
import { isListedOrEscrowed, isLockedOnAnyPlatform } from '../../lib/locks'
import { itemDisplayName } from '../../lib/skuDisplay'
import type { TradeCardData } from '../../lib/trade'
import { QuantityStepper } from '../ui/QuantityControls'
import { SkinCard } from '../skins/SkinCard'

export interface TradeItemCardProps {
  item: TradeCardData
  mode: 'site' | 'inventory'
  selected: boolean
  disabled?: boolean
  worldTimeMs: number
  onToggle: () => void
  onQtyChange?: (qty: number) => void
  selectedQty?: number
  maxQty?: number
  favorite?: boolean
  onToggleFavorite?: () => void
  onInspect?: () => void
  bulkMode?: boolean
}

/** CS.MONEY-style Trade card built on the shared SkinCard. */
export function TradeItemCard({
  item,
  mode,
  selected,
  disabled = false,
  worldTimeMs,
  onToggle,
  onQtyChange,
  selectedQty = 0,
  maxQty,
  favorite = false,
  onToggleFavorite,
  onInspect,
  bulkMode = false,
}: TradeItemCardProps) {
  const isStack = item.kind === 'stack'
  const stepperMax = Math.max(0, maxQty ?? item.qty)
  const clampedSelectedQty =
    stepperMax > 0 ? Math.max(1, Math.min(stepperMax, selectedQty || 1)) : 0
  const statusLabel =
    mode === 'inventory' &&
    item.status &&
    item.status !== 'available' &&
    item.status !== 'locked' &&
    !isLockedOnAnyPlatform(item, worldTimeMs) &&
    !isListedOrEscrowed(item)
      ? item.status
      : null
  return (
    <SkinCard
      mode="trade"
      dataMode={mode}
      item={asSkinCardData(item)}
      selected={selected}
      disabled={disabled}
      worldTimeMs={worldTimeMs}
      onToggle={onToggle}
      checkbox={bulkMode}
      bulkMode={bulkMode}
      statusLabel={statusLabel}
      priceCaption={mode === 'inventory' ? 'Inventory value' : undefined}
      showSteamLine={mode === 'site'}
      favorite={favorite}
      onToggleFavorite={onToggleFavorite}
      onInspect={onInspect}
      tabIndex={0}
      onKeyDown={(event) => {
        if (event.key === 'i' || event.key === 'I') {
          event.preventDefault()
          onInspect?.()
        } else if (event.key === 'Enter' && event.target === event.currentTarget) {
          event.preventDefault()
          onInspect?.()
        }
      }}
    >
      {isStack && selected && onQtyChange && stepperMax > 0 && (
        <div className="mt-2 border-t border-line/70 pt-1.5">
          <p
            className="num mb-1 text-micro text-text3"
            data-testid="trade-selected-qty"
          >
            Selected {clampedSelectedQty} of {stepperMax}
          </p>
          <QuantityStepper
            value={clampedSelectedQty}
            min={1}
            max={stepperMax}
            onChange={onQtyChange}
            label={`${itemDisplayName({ name: item.name, base_name: item.base_name, sku: item.sku })} quantity`}
            showSlider={false}
            quickMax={false}
            className="[&_button]:size-6 [&_button]:rounded-md [&_input]:h-6 [&_input]:w-9 [&_input]:text-body-lg"
          />
        </div>
      )}
    </SkinCard>
  )
}
