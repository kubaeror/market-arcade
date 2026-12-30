import type { VaultOfferLevel } from '../../api/types'
import { formatUsd } from '../../lib/format'
import { sellToVaultCtaLabel, type SellCandidate } from '../../lib/sell'
import { BulkImportExport } from '../inventory/BulkImportExport'
import { BulkPresetBar } from '../inventory/BulkPresetBar'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { SellCandidateList } from './SellCandidateList'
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
            <section
              aria-label="VAULT730 buyback bid depth"
              data-testid="sell-bid-depth"
              className="rounded-card border border-line bg-bg/40 p-2.5"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <p className="text-micro font-medium text-text2">
                  Buyback bid depth{' '}
                  <span className="font-normal text-text3">
                    · {bidLevels.length} level{bidLevels.length === 1 ? '' : 's'}
                    {offerExpiresAtMs != null ? ` · expires ${new Date(offerExpiresAtMs).toISOString().slice(11, 16)} UTC` : ''}
                  </span>
                </p>
                {selectedBidOfferId != null && (
                  <Button
                    variant="ghost"
                    size="xs"
                    onClick={() => selectBidOffer(null)}
                  >
                    Clear bid level
                  </Button>
                )}
              </div>
              <div className="mt-2 flex flex-wrap gap-1.5">
                {bidLevels.map((level) => {
                  const selected = selectedBidOfferId === level.offer_id
                  return (
                    <button
                      key={level.offer_id}
                      type="button"
                      disabled={submitting}
                      onClick={() =>
                        selectBidOffer(selected ? null : level.offer_id)
                      }
                      aria-pressed={selected}
                      aria-label={`Select buyback bid level ${level.level} from ${level.owner_label}: ${formatUsd(level.price_cents)} for up to ${level.qty} units`}
                      data-testid="sell-bid-level"
                      data-offer-id={level.offer_id}
                      className={`num rounded-md border px-2 py-1 text-left text-micro transition-colors ${
                        selected
                          ? 'border-lavender/60 bg-lavender/15 text-lavender'
                          : 'border-line bg-surface/60 text-text2 hover:border-lavender/40'
                      }`}
                    >
                      <span className="block font-semibold text-text">
                        {formatUsd(level.price_cents)}
                      </span>
                      <span className="block text-text3">
                        ×{level.qty} · {level.owner_label} · {level.source}
                      </span>
                    </button>
                  )
                })}
              </div>
              {selectedBidLevel && (
                <p className="mt-1.5 text-micro text-text3" data-testid="sell-bid-selected">
                  Selected level {selectedBidLevel.level} · floor {formatUsd(selectedBidLevel.price_cents)}
                </p>
              )}
            </section>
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
