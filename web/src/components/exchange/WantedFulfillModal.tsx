import { formatUsd } from '../../lib/format'
import { wantedAdTitle } from '../../lib/wanted'
import { Button } from '../ui/Button'
import { Modal } from '../ui/Modal'
import { WantedFulfillConfirmDialog } from './WantedFulfillConfirmDialog'
import { WantedFulfillMatches } from './WantedFulfillMatches'
import { WantedFulfillSuccess } from './WantedFulfillSuccess'
import { WantedFulfillSummary } from './WantedFulfillSummary'
import { useWantedFulfillModal, type WantedFulfillModalProps } from './useWantedFulfillModal'

export type { WantedFulfillModalProps }

export function WantedFulfillModal(props: WantedFulfillModalProps) {
  const model = useWantedFulfillModal(props)
  if (!model) {
    return null
  }

  const {
    ad,
    open,
    nameForSku,
    result,
    submitError,
    selection,
    confirmOpen,
    setConfirmOpen,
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
    selectedUnits,
    requiredUnits,
    fullFillValid,
    canSubmit,
    estimatedPayoutCents,
    criteriaChips,
    mutation,
    resetAndClose,
    requestConfirm,
    selectAllMatches,
    clearAllSelection,
    toggleInstanceSelection,
    setStackSelectionQty,
  } = model

  return (
    <>
      <Modal
        open={open}
        onClose={resetAndClose}
        title={
          result
            ? 'Fulfillment complete'
            : `Fulfill wanted ad · ${wantedAdTitle(ad, nameForSku)}`
        }
        description={
          result
            ? 'Items were delivered atomically and escrow paid to your Vault Balance.'
            : `${ad.partial_fill ? 'Partial fills allowed' : 'Full fill required'} · ${formatUsd(ad.price_per_unit_cents)} per unit · ${requiredUnits} unit${requiredUnits === 1 ? '' : 's'} still open`
        }
        size="lg"
        footer={
          result ? (
            <Button variant="primary" onClick={resetAndClose}>
              Done
            </Button>
          ) : (
            <>
              <Button variant="ghost" onClick={resetAndClose} disabled={mutation.isPending}>
                Cancel
              </Button>
              <Button
                variant="primary"
                disabled={!canSubmit}
                loading={mutation.isPending}
                onClick={requestConfirm}
              >
                Fulfill {selectedUnits > 0 ? `${selectedUnits} unit${selectedUnits === 1 ? '' : 's'}` : 'ad'}
              </Button>
            </>
          )
        }
      >
        {result ? (
          <WantedFulfillSuccess result={result} />
        ) : (
          <div className="space-y-4">
            <WantedFulfillMatches
              criteriaChips={criteriaChips}
              matchesQuery={matchesQuery}
              inventoryQuery={inventoryQuery}
              inventoryReady={inventoryReady}
              pickerReady={pickerReady}
              tradableMatches={tradableMatches}
              hiddenNonTradableMatches={hiddenNonTradableMatches}
              hiddenNonTradableUnits={hiddenNonTradableUnits}
              tradableMatchUnits={tradableMatchUnits}
              inventoryById={inventoryById}
              inventoryBySku={inventoryBySku}
              selection={selection}
              toggleInstanceSelection={toggleInstanceSelection}
              setStackSelectionQty={setStackSelectionQty}
              selectedUnits={selectedUnits}
              requiredUnits={requiredUnits}
              estimatedPayoutCents={estimatedPayoutCents}
              mutationPending={mutation.isPending}
              selectAllMatches={selectAllMatches}
              clearAllSelection={clearAllSelection}
            />

            <WantedFulfillSummary
              pricePerUnitCents={ad.price_per_unit_cents}
              selectedUnits={selectedUnits}
              requiredUnits={requiredUnits}
              fullFillValid={fullFillValid}
              estimatedPayoutCents={estimatedPayoutCents}
              submitError={submitError}
            />
          </div>
        )}
      </Modal>

      <WantedFulfillConfirmDialog
        open={confirmOpen && !result}
        pending={mutation.isPending}
        onClose={() => setConfirmOpen(false)}
        onConfirm={(next) => mutation.mutate(next)}
        selection={selection}
        selectedUnits={selectedUnits}
        estimatedPayoutCents={estimatedPayoutCents}
        pricePerUnitCents={ad.price_per_unit_cents}
        submitError={submitError}
      />
    </>
  )
}
