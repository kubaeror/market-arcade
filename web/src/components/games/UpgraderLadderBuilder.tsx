import type { UpgradePreview } from '../../api/games'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'

export const MAX_LADDER_STEPS = 5

let stepCounter = 0

function createLadderStep(targetSku: string | null = null): UpgraderLadderStep {
  stepCounter += 1
  return { id: `upgrade-step-${stepCounter}`, targetSku }
}

export interface UpgraderLadderStep {
  id: string
  targetSku: string | null
  targetName?: string | null
}

function resolveTargetLabel(
  targetSku: string | null,
  targetName: string | null | undefined,
  previewName: string | null | undefined,
): string {
  if (!targetSku) {
    return 'Choose a target'
  }
  const resolved = itemDisplayName({
    name: previewName?.trim() || targetName?.trim() || undefined,
    sku: targetSku,
  }).trim()
  if (!resolved || resolved.toLowerCase() === targetSku.toLowerCase()) {
    return 'Target item'
  }
  return resolved
}

export interface UpgraderLadderBuilderProps {
  steps: UpgraderLadderStep[]
  activeIndex: number
  onActiveIndexChange: (index: number) => void
  onStepsChange: (steps: UpgraderLadderStep[]) => void
  preview?: UpgradePreview | null
  disabled?: boolean
  maxSteps?: number
  className?: string
}

/** Ordered 1–5 step all-or-nothing Upgrader ladder editor. The shared target
 * picker assigns the active step; this component shows per-step server preview
 * values and keeps order while appending/removing steps. */
export function UpgraderLadderBuilder({
  steps,
  activeIndex,
  onActiveIndexChange,
  onStepsChange,
  preview,
  disabled = false,
  maxSteps = MAX_LADDER_STEPS,
  className,
}: UpgraderLadderBuilderProps) {
  const addStep = () => {
    if (disabled || steps.length >= maxSteps) {
      return
    }
    const next = [...steps, createLadderStep(null)]
    onStepsChange(next)
    onActiveIndexChange(next.length - 1)
  }

  const removeStep = (index: number) => {
    if (disabled || steps.length <= 1) {
      return
    }
    const next = steps.filter((_, stepIndex) => stepIndex !== index)
    onStepsChange(next)
    if (index < activeIndex) {
      onActiveIndexChange(Math.max(0, activeIndex - 1))
    } else if (index === activeIndex) {
      onActiveIndexChange(Math.min(activeIndex, next.length - 1))
    }
  }

  return (
    <section
      aria-label="Upgrade plan ladder"
      data-testid="upgrader-ladder-builder"
      className={`min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card ${className ?? ''}`}
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Upgrade ladder</h2>
          <p data-testid="upgrader-ladder-copy" className="mt-1 max-w-2xl text-[11px] leading-relaxed text-text2">
            All steps must win in order. Only the final target pays; any loss ends the plan and
            forfeits the stake. There is no stop or cash-out — a 1-step plan stops on its win.
          </p>
        </div>
        <Badge tone="outline" mono>
          {steps.length} / {maxSteps} steps
        </Badge>
      </header>

      <ol className="space-y-2">
        {steps.map((step, index) => {
          const previewStep =
            preview?.steps.find(
              (candidate) => candidate.target_sku === step.targetSku && candidate.step === index + 1,
            ) ?? preview?.steps.find((candidate) => candidate.target_sku === step.targetSku)
          const active = index === activeIndex
          const targetLabel = resolveTargetLabel(
            step.targetSku,
            step.targetName,
            previewStep?.target_name,
          )
          return (
            <li
              key={step.id}
              data-testid="upgrader-ladder-step"
              data-step-index={index}
              data-active={active ? 'true' : 'false'}
              data-target-sku={step.targetSku ?? ''}
              className={`flex min-w-0 flex-wrap items-center gap-2 rounded-card border p-2.5 ${
                active ? 'border-lavender-dim/55 bg-lavender-dim/8' : 'border-line bg-bg/35'
              }`}
            >
              <button
                type="button"
                aria-pressed={active}
                disabled={disabled}
                onClick={() => onActiveIndexChange(index)}
                className="flex min-w-0 flex-1 items-center gap-2 text-left disabled:opacity-50"
              >
                <span className="sr-only">Select step {index + 1} </span>
                <span className="num flex size-6 shrink-0 items-center justify-center rounded-full border border-line bg-surface text-[10px] font-bold text-text2">
                  {index + 1}
                </span>
                <span className="min-w-0 flex-1">
                  <span
                    className="block truncate text-xs font-semibold text-text"
                    title={step.targetSku ?? undefined}
                  >
                    {targetLabel}
                  </span>
                  {previewStep ? (
                    <span
                      data-testid="upgrader-ladder-step-preview"
                      className="num mt-0.5 block text-[10px] text-text3"
                    >
                      Chance{' '}
                      {formatPercentBps(previewStep.chance_bps, { signed: false })} · EV{' '}
                      {formatUsd(previewStep.expected_prize_value_cents)}
                      {previewStep.capped ? ' · capped at 80%' : ''}
                    </span>
                  ) : (
                    <span className="mt-0.5 block text-[10px] text-text3">
                      {step.targetSku
                        ? 'No valid preview yet — see preview panel.'
                        : 'Select this step, then choose a target below.'}
                    </span>
                  )}
                </span>
              </button>
              <button
                type="button"
                disabled={disabled || steps.length <= 1}
                onClick={() => removeStep(index)}
                className="rounded px-1.5 py-1 text-xs text-text3 transition-colors hover:text-loss disabled:opacity-30"
              >
                <span className="sr-only">Remove step {index + 1}</span>
                <span aria-hidden>×</span>
              </button>
            </li>
          )
        })}
      </ol>

      <div className="flex flex-wrap items-center justify-between gap-2">
        <Button
          variant="secondary"
          size="sm"
          disabled={disabled || steps.length >= maxSteps}
          onClick={addStep}
        >
          Add step
        </Button>
        <span className="text-[10px] text-text3">
          Append a target step (max {maxSteps}); remaining order is preserved.
        </span>
      </div>
    </section>
  )
}
