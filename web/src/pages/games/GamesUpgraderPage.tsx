import { Link } from 'react-router-dom'

import { PageShell } from '../../components/layout/PageShell'
import { UpgraderPreviewPanel } from '../../components/games/UpgraderPreviewPanel'
import { GameReplayPanel } from '../../components/games/GameReplayPanel'
import { Modal } from '../../components/ui/Modal'
import { GamesUpgraderBuilder } from './GamesUpgraderBuilder'
import { GamesUpgraderResult } from './GamesUpgraderResult'
import { useGamesUpgraderPage } from './useGamesUpgraderPage'

/** VAULT730 Upgrader: inventory stake picker (≤20 units), 1–5 step
 * all-or-nothing ladder, read-only server preview/execute with idempotency
 * retry semantics, presets/favorites, result actions and audit replay. */
export function GamesUpgraderPage() {
  const {
    selection,
    steps,
    activeIndex,
    setActiveIndex,
    submitting,
    executeError,
    result,
    replayOpen,
    setReplayOpen,
    request,
    invalidReason,
    previewQuery,
    previewResult,
    previewModel,
    inventoryWorldTimeMs,
    advisoryStakeCents,
    activeTargetSku,
    animateResult,
    replayRecord,
    deliveredLookup,
    autoSellThresholdCents,
    handleSelectionChange,
    handleStepsChange,
    handleSelectTarget,
    handleExecute,
    retryExecute,
    startNewUpgradeSameTarget,
  } = useGamesUpgraderPage()

  return (
    <PageShell width="wide" className="games-theme">
      <nav aria-label="Breadcrumb" className="text-[11px] text-text3">
        <Link to="/games" className="inline-flex items-center gap-1 text-text2 hover:text-lavender">
          ← Games
        </Link>
      </nav>

      <header className="games-hero min-w-0 p-4 sm:p-5 lg:p-6">
        <div className="relative flex flex-wrap items-end justify-between gap-4">
          <div className="max-w-3xl min-w-0">
            <p className="micro-label games-kicker">VAULT730 Arcade</p>
            <h1 className="games-title mt-1.5 text-2xl sm:text-3xl">Upgrader</h1>
            <p className="mt-2 text-xs leading-relaxed text-text2">
              Stake up to 20 inventory units for one target or a 1–5 step all-or-nothing ladder.
            </p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Link to="/games/history" className="games-pill-link">
              History
            </Link>
          </div>
        </div>
      </header>

      <div className="games-console-grid grid items-start gap-4 xl:grid-cols-[minmax(0,1.15fr)_minmax(320px,0.85fr)]">
        <GamesUpgraderBuilder
          selection={selection}
          onSelectionChange={handleSelectionChange}
          worldTimeMs={inventoryWorldTimeMs}
          submitting={submitting}
          previewModel={previewModel}
          steps={steps}
          activeIndex={activeIndex}
          onActiveIndexChange={setActiveIndex}
          onStepsChange={handleStepsChange}
          advisoryStakeCents={advisoryStakeCents}
          activeTargetSku={activeTargetSku}
          onSelectTarget={handleSelectTarget}
        />

        <aside className="min-w-0 space-y-4">
          <UpgraderPreviewPanel
            result={previewResult}
            loading={previewQuery.isLoading || previewQuery.isFetching}
            error={previewQuery.isError ? previewQuery.error : null}
            onRetry={() => void previewQuery.refetch()}
            structuralValid={request != null}
            disabledReason={invalidReason}
            onExecute={() => void handleExecute()}
            executing={submitting}
            executeError={executeError}
            onRetryExecute={retryExecute}
          />

          {result && (
            <GamesUpgraderResult
              result={result}
              animateResult={animateResult}
              deliveredLookup={deliveredLookup}
              autoSellThresholdCents={autoSellThresholdCents}
              submitting={submitting}
              setReplayOpen={setReplayOpen}
              startNewUpgradeSameTarget={startNewUpgradeSameTarget}
            />
          )}
        </aside>
      </div>

      <Modal
        open={replayOpen}
        onClose={() => setReplayOpen(false)}
        title="Replay upgrade"
        description="Pure read-only replay from the stored upgrade audit tuple — no RNG or mutation."
        size="lg"
      >
        {replayRecord && <GameReplayPanel record={replayRecord} />}
      </Modal>
    </PageShell>
  )
}
