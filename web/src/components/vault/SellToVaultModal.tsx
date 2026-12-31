import type { VaultOfferLevel } from '../../api/types'
import { sellToVaultCtaLabel, type SellCandidate } from '../../lib/sell'
import { BulkImportExport } from '../inventory/BulkImportExport'
import { BulkPresetBar } from '../inventory/BulkPresetBar'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { SellCandidateList } from './SellCandidateList'
import { SellToVaultBidDepth } from './SellToVaultBidDepth'
import { SellPreviewSection } from './SellPreviewSection'
import { SellSuccessView } from './SellSuccessView'
import { useSellToVaultModal } from './useSellToVaultModal'

export interface SellToVaultModalProps {
  open: boolean
  onClose: () => void
  candidates: SellCandidate[]
  initialSelection?: Array<{ key: string; qty?: number }>
  tierMultiplierBps?: number | null
  reserveMultiplierBps?: number | null
  bidLevels?: VaultOfferLevel[]
  offerGeneration?: number
  offerExpiresAtMs?: number
  worldTimeMs?: number
}

/**
 * Shared Sell-to-VAULT730 flow: pick unique instances/stack quantities,
 * preview buyback quotes, intake states and remaining quota, handle FULL /
 * LIMITED states with Market / bundle lot / watchlist alternatives, then
 * execute atomically.
 */
export function SellToVaultModal({
  open,
  onClose,
  candidates,
  initialSelection,
  tierMultiplierBps,
  reserveMultiplierBps,
  bidLevels,
  offerGeneration,
  offerExpiresAtMs,
  worldTimeMs,
}: SellToVaultModalProps) {
  const {
    now,
    intakeError,
    intakeBySku,
    selection,
    search,
    setSearch,
    submitting,
    executeError,
    success,
    receiptLines,
    selectedBidOfferId,
    selectBidOffer,
    selectedBidLevel,
    visibleGroups,
    selectionFilterActive,
    selectableTargetCount,
    selectedLines,
    selectedUnits,
    selectedValueCents,
    preview,
    previewError,
    previewLoading,
    previewBlockingError,
    reloadPreview,
    blocked,
    blockedMessage,
    limitedIntake,
    canConfirm,
    primaryCandidate,
    primaryWatched,
    toggleWatchPending,
    toggleNotify,
    shownTierMultiplierBps,
    shownReserveMultiplierBps,
    presetConfig,
    changePresetConfig,
    applyPreset,
    csvExportRows,
    importNames,
    knownSkus,
    previewQuoteBySku,
    toggleGroup,
    changeGroupQty,
    toggleCandidate,
    clearSelection,
    selectAllAvailable,
    applyCsvImport,
    execute,
    nameForSku,
  } = useSellToVaultModal({
    open,
    candidates,
    initialSelection,
    tierMultiplierBps,
    reserveMultiplierBps,
    bidLevels,
    offerGeneration,
    worldTimeMs,
  })

  return (
    <Modal
      open={open}
      onClose={onClose}
      title={
        success ? (
          'Sale complete'
        ) : (
          <span className="flex items-center gap-2">
            Sell to VAULT730
            <span className="text-[11px] font-normal text-text3">instant Vault Balance credit</span>
          </span>
        )
      }
      description={
        success
          ? undefined
          : 'Pick instances or stack quantities available on Vault/Trade. Quotes, intake and quota are revalidated when you confirm.'
      }
      size="lg"
      footer={
        success ? (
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
              loading={submitting || (previewLoading && selectedLines.length > 0 && !blocked)}
              disabled={!canConfirm}
              aria-keyshortcuts="Control+Enter"
              onClick={() => void execute()}
            >
              {sellToVaultCtaLabel({
                selectedCount: selectedLines.length,
                blocked,
                previewLoading: previewLoading && selectedLines.length > 0,
                previewItemCount: preview?.item_count ?? null,
                previewTotalCents: preview?.total_cents ?? null,
              })}
            </Button>
          </>
        )
      }
    >
      {success ? (
        <SellSuccessView result={success} receiptLines={receiptLines} onClose={onClose} />
      ) : (
        <div className="space-y-4">
          <BulkPresetBar
            kind="vault_sell"
            config={presetConfig}
            onConfigChange={changePresetConfig}
            onApplyPreset={applyPreset}
            disabled={submitting || success != null}
          />
          <BulkImportExport
            mode="vault_sell"
            exportRows={csvExportRows}
            names={importNames}
            knownSkus={knownSkus}
            onApplyImport={applyCsvImport}
          />
          <p className="text-micro text-text3">
            Vault CSV import fills SKU quantities only; imported price_usd is validated, but the
            server buyback quote remains authoritative.
          </p>
          <SellCandidateList
            worldTimeMs={now}
            candidates={candidates}
            groups={visibleGroups}
            selection={selection}
            submitting={submitting}
            search={search}
            setSearch={setSearch}
            onToggleGroup={toggleGroup}
            onGroupQty={changeGroupQty}
            onToggleCandidate={toggleCandidate}
            onClear={clearSelection}
            onSelectAll={selectAllAvailable}
            selectLabel={selectionFilterActive ? 'Select all visible' : 'Select all'}
            selectAllDisabled={selectableTargetCount === 0}
            clearDisabled={selectedLines.length === 0 || submitting}
            intakeBySku={intakeBySku}
            selectedUnits={selectedUnits}
            selectedValueCents={selectedValueCents}
            previewQuoteBySku={previewQuoteBySku}
          />
          {bidLevels && bidLevels.length > 0 && (
            <SellToVaultBidDepth
              levels={bidLevels}
              selectedBidOfferId={selectedBidOfferId}
              selectedBidLevel={selectedBidLevel}
              submitting={submitting}
              offerExpiresAtMs={offerExpiresAtMs}
              onSelect={selectBidOffer}
            />
          )}
          <SellPreviewSection
            intakeError={intakeError}
            selectedCount={selectedLines.length}
            preview={preview}
            previewLoading={previewLoading}
            previewError={previewError}
            previewBlockingError={previewBlockingError}
            blocked={blocked}
            blockedMessage={blockedMessage}
            limitedIntake={limitedIntake}
            executeError={executeError}
            primaryCandidate={primaryCandidate}
            primaryWatched={primaryWatched}
            toggleWatchPending={toggleWatchPending}
            onToggleNotify={toggleNotify}
            onClose={onClose}
            shownTierMultiplierBps={shownTierMultiplierBps}
            shownReserveMultiplierBps={shownReserveMultiplierBps}
            now={now}
            onRetryPreview={reloadPreview}
            nameForSku={nameForSku}
          />
        </div>
      )}
    </Modal>
  )
}
