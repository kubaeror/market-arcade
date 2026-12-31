import { UpgraderItemPicker } from '../../components/games/UpgraderItemPicker'
import { UpgraderLadderBuilder } from '../../components/games/UpgraderLadderBuilder'
import { UpgraderTargetPicker } from '../../components/games/UpgraderTargetPicker'
import { MAX_STEPS, type useGamesUpgraderPage } from './useGamesUpgraderPage'

type PageState = ReturnType<typeof useGamesUpgraderPage>

export function GamesUpgraderBuilder({
  selection,
  onSelectionChange,
  worldTimeMs,
  submitting,
  previewModel,
  steps,
  activeIndex,
  onActiveIndexChange,
  onStepsChange,
  advisoryStakeCents,
  activeTargetSku,
  onSelectTarget,
}: {
  selection: PageState['selection']
  onSelectionChange: PageState['handleSelectionChange']
  worldTimeMs: PageState['inventoryWorldTimeMs']
  submitting: PageState['submitting']
  previewModel: PageState['previewModel']
  steps: PageState['steps']
  activeIndex: PageState['activeIndex']
  onActiveIndexChange: PageState['setActiveIndex']
  onStepsChange: PageState['handleStepsChange']
  advisoryStakeCents: PageState['advisoryStakeCents']
  activeTargetSku: PageState['activeTargetSku']
  onSelectTarget: PageState['handleSelectTarget']
}) {
  return (
    <div className="min-w-0 space-y-4">
      <UpgraderItemPicker
        value={selection}
        onChange={onSelectionChange}
        worldTimeMs={worldTimeMs}
        disabled={submitting}
        inputSummaries={previewModel?.input_summaries}
      />
      <UpgraderLadderBuilder
        steps={steps}
        activeIndex={activeIndex}
        onActiveIndexChange={onActiveIndexChange}
        onStepsChange={onStepsChange}
        preview={previewModel}
        disabled={submitting}
        maxSteps={MAX_STEPS}
      />
      <div className="space-y-1">
        <p className="text-[11px] text-text3">
          Target for step {Math.min(activeIndex + 1, steps.length)} of {steps.length}.
          &apos;Use target&apos; assigns the active step.
        </p>
        <UpgraderTargetPicker
          stakeValueCents={advisoryStakeCents > 0 ? advisoryStakeCents : null}
          selectedSku={activeTargetSku}
          onSelectTarget={onSelectTarget}
          disabled={submitting}
        />
      </div>
    </div>
  )
}
