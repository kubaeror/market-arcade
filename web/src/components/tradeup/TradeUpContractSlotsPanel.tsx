import { AlertTriangle } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { InventoryItem } from '../../api/types'
import { RARITY_OPTIONS } from '../../lib/catalogFacets'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'
import { TradeUpSlots } from './TradeUpSlots'

/** Contract slots panel: selected inputs, rarity/edition guard, warnings and errors. */
export function TradeUpContractSlotsPanel({
  selectedItems,
  requiredSlots,
  mode,
  selectedRarity,
  selectedStatTrak,
  previewError,
  executeError,
  submitting,
  onClearSelection,
  onRemoveCandidate,
  onRetryPreview,
}: {
  selectedItems: InventoryItem[]
  requiredSlots: number
  mode: 'standard' | 'covert'
  selectedRarity: string
  selectedStatTrak: boolean | null
  previewError: unknown
  executeError: unknown
  submitting: boolean
  onClearSelection: () => void
  onRemoveCandidate: (index: number) => void
  onRetryPreview: () => void
}) {
  return (
    <section className="panel-surface p-3.5">
      <header className="mb-3 flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="font-display text-sm font-semibold tracking-tight text-text">
            Contract slots · {selectedItems.length} / {requiredSlots}
          </h2>
          <p className="mt-0.5 text-[11px] text-text3">
            {selectedItems.length === 0
              ? mode === 'covert'
                ? `Pick ${requiredSlots} Covert skins — all same rarity and same StatTrak status.`
                : `Pick ${requiredSlots} same-rarity skins — no Souvenir, Contraband or mixed StatTrak.`
              : selectedItems.length < requiredSlots
                ? `Add ${requiredSlots - selectedItems.length} more input${requiredSlots - selectedItems.length === 1 ? '' : 's'} to unlock preview.`
                : previewError
                  ? 'Contract rejected by server validation — review the reason below.'
                  : 'Contract is full. Server preview is computed below.'}
          </p>
        </div>
        <div className="flex items-center gap-2">
          {selectedRarity && (
            <Badge tone="lavender">
              {RARITY_OPTIONS.find((option) => option.value === selectedRarity)?.label ??
                selectedRarity}
              {selectedStatTrak != null ? (selectedStatTrak ? ' · StatTrak' : ' · Normal') : ''}
            </Badge>
          )}
          <Button
            variant="ghost"
            size="sm"
            onClick={onClearSelection}
            disabled={selectedItems.length === 0 || submitting}
          >
            Clear selection
          </Button>
        </div>
      </header>

      <TradeUpSlots
        slotCount={requiredSlots}
        selected={selectedItems}
        onRemove={onRemoveCandidate}
        disabled={submitting}
      />

      {previewError != null && (
        <div className="mt-3 space-y-2">
          <InlineError error={previewError} onRetry={onRetryPreview} />
          {isApiError(previewError) && (
            <p className="text-[11px] text-text3">
              Server code <code className="num text-text2">{previewError.code}</code> — remove or
              replace conflicting inputs until the preview succeeds.
            </p>
          )}
        </div>
      )}

      {executeError != null && (
        <p
          role="alert"
          className="mt-3 rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
        >
          {isApiError(executeError)
            ? `${executeError.code}: ${executeError.message}`
            : errorMessage(executeError)}
        </p>
      )}

      <p className="mt-3 flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.04] p-2.5 text-[11px] text-warn">
        <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        Trade-Up is irreversible: signed inputs are permanently consumed, output float is mapped
        from normalized input floats and the new instance receives a reward lock. There are no
        refunds.
      </p>
    </section>
  )
}
