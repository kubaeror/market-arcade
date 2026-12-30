import { AlertTriangle, ListChecks, RefreshCw, Store } from 'lucide-react'

import { formatApiError } from '../../api/client'
import type { InventoryItem } from '../../api/types'
import { formatQty, formatUsd, pluralize } from '../../lib/format'
import { MAX_BULK_LIST_LEGS, bulkListingProceedsCents } from '../../lib/marketListing'
import { BulkImportExport } from '../inventory/BulkImportExport'
import { BulkPresetBar } from '../inventory/BulkPresetBar'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { InlineError } from '../ui/States'
import { BulkListMarketRow } from './BulkListMarketRow'
import { useBulkListMarketModal } from './useBulkListMarketModal'

export interface BulkListMarketModalProps {
  open: boolean
  onClose: () => void
  entries: InventoryItem[]
  worldTimeMs?: number
}

/**
 * Inventory → Market bulk listing modal (§7.1). Groups the selected inventory
 * subset by SKU (one limit sell leg per group), prefills each row from the
 * live best bid/reference, previews via the server basket endpoint (split into
 * sequential <=10-leg batches when needed) and executes sequentially with
 * per-row results. Server validation remains authoritative for prices, fees,
 * locks and fills.
 */
export function BulkListMarketModal({
  open,
  onClose,
  entries,
  worldTimeMs,
}: BulkListMarketModalProps) {
  const {
    presetConfig,
    changePresetConfig,
    applyPreset,
    preferences,
    preferencesUsable,
    rows,
    pricing,
    results,
    submitting,
    submitted,
    executeError,
    offsetInvalid,
    capInvalid,
    excludedNote,
    totalBatches,
    activePreview,
    previewError,
    previewLoading,
    reloadPreview,
    canExecute,
    currentTemplateLegs,
    templateBusy,
    changeRowPrice,
    applyCsvImport,
    saveTemplate,
    deleteTemplate,
    loadTemplate,
    runTemplate,
    execute,
  } = useBulkListMarketModal({ open, entries, worldTimeMs })

  const modalDescription =
    'One limit sell order per SKU group, previewed and executed sequentially. Not atomic across SKUs — each row reports its own result.'

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        <span className="flex items-center gap-2">
          <Store className="size-4 text-lavender-dim" aria-hidden /> List on Market
        </span>
      }
      description={modalDescription}
      size="lg"
      footer={
        submitted ? (
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        ) : (
          <>
            <Button variant="ghost" onClick={onClose} disabled={submitting}>
              Cancel
            </Button>
            <Button
              variant="primary"
              onClick={() => void execute()}
              loading={submitting || (previewLoading && rows.length > 0)}
              disabled={!canExecute}
              aria-keyshortcuts="Control+Enter"
              leftIcon={<ListChecks className="size-4" />}
            >
              {pricing.length === 0
                ? 'List on Market'
                : `List ${pluralize(pricing.length, 'order')}`}
            </Button>
          </>
        )
      }
    >
      <div className="space-y-3">
        {excludedNote && (
          <p
            data-testid="bulk-list-excluded"
            role="status"
            className="flex items-start gap-2 rounded-card border border-warn/25 bg-warn/[0.06] px-3 py-2 text-xs leading-relaxed text-warn"
          >
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            <span>{excludedNote}</span>
          </p>
        )}

        <BulkPresetBar
          kind="listing"
          config={presetConfig}
          onConfigChange={changePresetConfig}
          onApplyPreset={applyPreset}
          priceOffsetEnabled
          disabled={submitting || submitted}
        />
        {(offsetInvalid || capInvalid) && (
          <p
            role="alert"
            data-testid="bulk-list-field-error"
            className="rounded-control border border-loss/30 bg-loss/8 px-2.5 py-1.5 text-micro text-loss"
          >
            {offsetInvalid
              ? 'Price offset must be between -50% and +50% with at most 2 decimals.'
              : 'Group quantity cap must be a whole number between 1 and 10,000.'}
          </p>
        )}
        <BulkImportExport
          mode="listing"
          exportRows={pricing
            .filter((entry) => entry.priceCents != null && entry.priceError == null)
            .map((entry) => ({
              sku: entry.row.sku,
              name: entry.row.displayName,
              qty: entry.effectiveQty,
              priceCents: entry.priceCents ?? 0,
            }))}
          names={new Map(rows.map((row) => [row.sku, row.displayName]))}
          knownSkus={new Set(rows.map((row) => row.sku))}
          onApplyImport={applyCsvImport}
          templates={preferencesUsable ? preferences.basket_templates : undefined}
          currentTemplateLegs={preferencesUsable ? currentTemplateLegs : undefined}
          onSaveTemplate={preferencesUsable ? saveTemplate : undefined}
          onDeleteTemplate={preferencesUsable ? deleteTemplate : undefined}
          onLoadTemplate={loadTemplate}
          onRunTemplate={runTemplate}
          templateBusy={templateBusy}
        />
        {rows.length === 0 ? (
          <p className="rounded-card border border-dashed border-line px-4 py-6 text-center text-xs text-text3">
            No tradable, Market-available items in this selection.
          </p>
        ) : (
          <>
            {totalBatches > 1 && (
              <p
                data-testid="bulk-list-batches"
                className="rounded-card border border-line bg-bg/40 px-3 py-2 text-micro text-text2"
              >
                {formatQty(rows.length)} orders exceed the {MAX_BULK_LIST_LEGS}-leg basket limit —
                they will preview and execute in {totalBatches} sequential batches.
              </p>
            )}

            <div className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line bg-bg/40 px-3 py-2 text-micro">
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
                <span data-testid="bulk-list-total" className="num text-text2">
                  Estimated net proceeds{' '}
                  <span className="text-sm font-semibold text-profit">
                    {formatUsd(activePreview?.totalProceedsCents ?? 0)}
                  </span>
                </span>
                <span data-testid="bulk-list-fees" className="num text-text3">
                  Immediate fees {formatUsd(activePreview?.totalFeesCents ?? 0)}
                </span>
                {activePreview && activePreview.failureCount > 0 && (
                  <Badge tone="warn">
                    {pluralize(activePreview.failureCount, 'row')} need attention
                  </Badge>
                )}
              </div>
              <span className="text-text3">
                {previewLoading
                  ? 'Fetching server preview…'
                  : activePreview
                    ? 'Server preview ready'
                    : 'Waiting for valid prices…'}
              </span>
            </div>

            {previewError != null && (
              <div className="space-y-2">
                <InlineError error={previewError} />
                <Button
                  variant="secondary"
                  size="sm"
                  onClick={reloadPreview}
                  leftIcon={<RefreshCw className="size-3.5" />}
                >
                  Retry preview
                </Button>
              </div>
            )}
            {executeError != null && (
              <p
                role="alert"
                className="rounded-control border border-loss/30 bg-loss/8 px-3 py-2 text-xs text-loss"
              >
                {formatApiError(executeError)}
              </p>
            )}

            <div className="space-y-2">
              {pricing.length === 0 && (
                <p className="rounded-card border border-dashed border-line px-4 py-4 text-center text-xs text-text3">
                  No SKU groups match the preset filter.
                </p>
              )}
              {pricing.map((entry) => {
                const { row } = entry
                const legPreview = activePreview?.legsBySku.get(row.sku)
                const previewOrder = legPreview?.order_preview ?? null
                const proceedsCents = bulkListingProceedsCents(previewOrder)
                const previewIssue =
                  legPreview && !legPreview.ok
                    ? (legPreview.error?.message ?? 'Preview rejected.')
                    : null
                return (
                  <BulkListMarketRow
                    key={row.sku}
                    entry={entry}
                    previewOrder={previewOrder}
                    proceedsCents={proceedsCents}
                    previewIssue={previewIssue}
                    result={results[row.sku]}
                    disabled={submitting || submitted}
                    onChangePrice={(value) => changeRowPrice(row.sku, value)}
                  />
                )
              })}
            </div>

            <p className="text-micro text-text3">
              Net proceeds reflect server-simulated immediate fills after fees; resting quantity is
              shown as gross notional before future seller fees. Locks, escrow and non-tradable
              rules are revalidated by the server on preview and execution. Filled trades are
              final.
            </p>
          </>
        )}
      </div>
    </Modal>
  )
}
