import { Store, Tag, Wallet } from 'lucide-react'

import { formatFloatMicro, formatUsd } from '../../lib/format'
import { sellBlockReasons } from '../../lib/outcomes'
import { BulkListMarketModal } from '../market/BulkListMarketModal'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { canonicalOutcomeKey } from './gameResultActionsModel'
import { GameResultAutoSellDialog } from './GameResultAutoSellDialog'
import { GameResultBatchSellDialog } from './GameResultBatchSellDialog'
import { GameResultSingleSellDialog } from './GameResultSingleSellDialog'
import {
  useGameResultActions,
  type GameResultActionsProps,
} from './useGameResultActions'

export type { GameResultActionsProps }

/** Result-screen action bar for case/upgrader/battle outcomes: grouped summary
 * before actions, Keep, per-group Sell all ×N, batch Sell all / Sell all below
 * $X, explicit opt-in Auto-sell groups below $X preference confirmation, and
 * the shared Market listing flow. Sell actions are always explicit; server
 * auto-sell runs only when the saved opt-in threshold preference is set. */
export function GameResultActions({
  outcomes,
  thresholdDefault = null,
  onDone,
  worldTimeMs = 0,
  nameForSku,
  autoSell = null,
}: GameResultActionsProps) {
  const {
    kept,
    setKept,
    singleOpen,
    batchOpen,
    autoOpen,
    batchBelowMode,
    thresholdInput,
    singleSubmitting,
    singleExecuteError,
    singleResult,
    singleRetry,
    batchSubmitting,
    batchExecuteError,
    batchResult,
    autoSubmitting,
    autoExecuteError,
    autoRetry,
    autoSaved,
    marketListOpen,
    setMarketListOpen,
    activeOutcomes,
    autoSoldCount,
    singleOutcome,
    groups,
    marketListEntries,
    outcomeLabel,
    lineName,
    sellDisabled,
    marketDisabled,
    blocked,
    singlePreview,
    thresholdCents,
    batchPreview,
    thresholdInvalid,
    singleTotal,
    batchError,
    batchPreviewData,
    batchSoldUnits,
    batchCanConfirm,
    batchNeedsRetry,
    previewGroups,
    fallbackName,
    soldGroups,
    skippedGroups,
    failedItemLabel,
    batchDialogTitle,
    thresholdId,
    autoThresholdId,
    changeBatchThreshold,
    changeAutoThreshold,
    openSingle,
    openBatch,
    openAuto,
    closeDialog,
    finish,
    executeSingle,
    executeBatch,
    executeAutoSave,
    listOnMarket,
  } = useGameResultActions({
    outcomes,
    thresholdDefault,
    onDone,
    worldTimeMs,
    nameForSku,
    autoSell,
  })

  if (kept) {
    return (
      <div
        data-testid="game-results-kept"
        className="games-panel rounded-card border border-line bg-bg/40 px-3 py-2 text-xs text-text2"
      >
        Results kept in inventory. Manage them from Inventory or result actions later.
      </div>
    )
  }

  if (activeOutcomes.length === 0 && outcomes.length > 0) {
    return (
      <div
        data-testid="game-result-actions-empty"
        className="games-panel rounded-card border border-line bg-bg/40 px-3 py-2 text-xs text-text2"
      >
        All {outcomes.length} outcome{outcomes.length === 1 ? ' was' : 's were'} auto-sold
        to VAULT by the saved opt-in preference. Review the auto-sell summary above;
        manage remaining items from Inventory.
      </div>
    )
  }

  return (
    <section
      aria-label="Game result actions"
      data-testid="game-result-actions"
      className="games-panel games-result-actions min-w-0 space-y-2.5"
    >
      {autoSoldCount > 0 && (
        <p
          data-testid="game-result-auto-sold-state"
          className="rounded-card border border-profit/25 bg-profit/8 px-3 py-2 text-[11px] text-text2"
        >
          {autoSoldCount} outcome{autoSoldCount === 1 ? '' : 's'} already auto-sold to
          VAULT via the saved opt-in preference — actions below target remaining outcomes
          only.
        </p>
      )}

      {activeOutcomes.length > 1 && (
        <ul data-testid="game-result-groups" className="space-y-1.5">
          {groups.map((group) => {
            const groupBlocked = group.outcomes.some(
              (outcome) => sellBlockReasons(outcome, worldTimeMs).length > 0,
            )
            const floatText = group.floatRangeMicro
              ? ` · float ${formatFloatMicro(group.floatRangeMicro.minMicro)}–${formatFloatMicro(group.floatRangeMicro.maxMicro)}`
              : ''
            return (
              <li
                key={group.sku}
                data-testid="game-result-group"
                data-sku={group.sku}
                className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/70 bg-bg/35 px-2.5 py-2 text-xs"
              >
                <div className="min-w-0">
                  <p className="truncate font-semibold text-text">
                    {group.displayName} ×{group.qty}
                  </p>
                  <p className="num mt-0.5 truncate text-[10px] text-text3">
                    {group.hasUnique ? 'Unique' : 'Stack'}
                    {floatText} · est. {formatUsd(group.totalEstimatedValueCents)}
                  </p>
                </div>
                <Button
                  variant="secondary"
                  size="xs"
                  className="games-secondary shrink-0"
                  disabled={groupBlocked}
                  onClick={() => openBatch('all', group.sku)}
                >
                  Sell all ×{group.qty}
                </Button>
              </li>
            )
          })}
        </ul>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={() => {
            setKept(true)
            onDone?.()
          }}
        >
          Keep
        </Button>
        <Button
          variant="primary"
          size="sm"
          className="games-cta-cool"
          disabled={sellDisabled}
          onClick={() => {
            if (singleOutcome) {
              openSingle()
            } else {
              openBatch('all')
            }
          }}
          leftIcon={<Wallet className="size-3.5" aria-hidden />}
        >
          {singleOutcome ? 'Sell to VAULT' : 'Sell all'}
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          disabled={marketDisabled}
          onClick={listOnMarket}
          leftIcon={<Store className="size-3.5" aria-hidden />}
        >
          List on Market
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          disabled={sellDisabled}
          onClick={() => openBatch('below')}
          leftIcon={<Tag className="size-3.5" aria-hidden />}
        >
          Sell all below $X
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={openAuto}
        >
          Auto-sell groups below $X
        </Button>
        <Badge tone="outline" data-tone="outline" className="games-chip">
          {activeOutcomes.length} outcome{activeOutcomes.length === 1 ? '' : 's'}
        </Badge>
      </div>

      {blocked.length > 0 && (
        <ul className="space-y-1 text-[11px] text-warn">
          {blocked.map(({ outcome, reasons }, index) => (
            <li key={`${canonicalOutcomeKey(outcome)}:${index}`}>
              {outcomeLabel(outcome)}: {reasons.join('; ')}
            </li>
          ))}
        </ul>
      )}

      <GameResultSingleSellDialog
        open={singleOpen}
        onClose={closeDialog}
        onDone={finish}
        singleOutcome={singleOutcome}
        outcomeLabel={outcomeLabel}
        lineName={lineName}
        singleResult={singleResult}
        singlePreview={singlePreview}
        singleTotal={singleTotal}
        singleSubmitting={singleSubmitting}
        singleRetry={singleRetry}
        singleExecuteError={singleExecuteError}
        onExecute={executeSingle}
      />

      <GameResultBatchSellDialog
        open={batchOpen}
        belowMode={batchBelowMode}
        title={batchDialogTitle}
        onClose={closeDialog}
        onDone={finish}
        thresholdId={thresholdId}
        thresholdInput={thresholdInput}
        onThresholdChange={changeBatchThreshold}
        thresholdInvalid={thresholdInvalid}
        thresholdCents={thresholdCents}
        batchResult={batchResult}
        batchSubmitting={batchSubmitting}
        batchCanConfirm={batchCanConfirm}
        batchNeedsRetry={batchNeedsRetry}
        batchSoldUnits={batchSoldUnits}
        soldGroups={soldGroups}
        skippedGroups={skippedGroups}
        fallbackName={fallbackName}
        batchError={batchError}
        batchPreview={batchPreview}
        batchPreviewData={batchPreviewData}
        previewGroups={previewGroups}
        batchExecuteError={batchExecuteError}
        failedItemLabel={failedItemLabel}
        onExecute={executeBatch}
      />

      <GameResultAutoSellDialog
        open={autoOpen}
        onClose={closeDialog}
        onDone={finish}
        autoSaved={autoSaved}
        autoSubmitting={autoSubmitting}
        autoRetry={autoRetry}
        autoExecuteError={autoExecuteError}
        autoThresholdId={autoThresholdId}
        thresholdInput={thresholdInput}
        onThresholdChange={changeAutoThreshold}
        thresholdInvalid={thresholdInvalid}
        thresholdCents={thresholdCents}
        batchError={batchError}
        batchPreview={batchPreview}
        batchPreviewData={batchPreviewData}
        previewGroups={previewGroups}
        onExecute={executeAutoSave}
      />

      {marketListOpen && (
        <BulkListMarketModal
          open
          onClose={() => setMarketListOpen(false)}
          entries={marketListEntries}
          worldTimeMs={worldTimeMs > 0 ? worldTimeMs : undefined}
        />
      )}
    </section>
  )
}
