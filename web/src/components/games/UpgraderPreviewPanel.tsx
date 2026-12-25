import type { CSSProperties } from 'react'
import { ArrowRight } from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type { UpgradePreviewResult } from '../../api/games'
import { formatPercentBps, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { InlineError } from '../ui/States'

const GAUGE_RADIUS = 42
const GAUGE_CIRCUMFERENCE = 2 * Math.PI * GAUGE_RADIUS

export interface UpgraderPreviewPanelProps {
  result: UpgradePreviewResult | null | undefined
  loading?: boolean
  error?: unknown
  onRetry?: () => void
  structuralValid: boolean
  disabledReason?: string | null
  onExecute: () => void
  executing?: boolean
  executeError?: unknown
  onRetryExecute?: (() => void) | null
  className?: string
}

/** Read-only authoritative server preview with cap/floor flags, raw vs capped
 * chance, chance bar, disclosures and execute controls. The browser never
 * derives authoritative odds client-side. */
export function UpgraderPreviewPanel({
  result,
  loading = false,
  error,
  onRetry,
  structuralValid,
  disabledReason,
  onExecute,
  executing = false,
  executeError,
  onRetryExecute,
  className,
}: UpgraderPreviewPanelProps) {
  const preview = result?.valid ? (result.preview ?? null) : null
  const steps = preview?.steps ?? []
  const primaryStep = steps[0] ?? null
  const finalStep = steps[steps.length - 1] ?? null
  const anyCapped = steps.some((step) => step.capped)
  const anyFloor = steps.some((step) => step.raw_chance_bps <= 100)
  const canExecute = Boolean(
    structuralValid && preview && result?.valid && !loading && !executing,
  )
  const executeLabel = executing
    ? 'Executing…'
    : steps.length > 1
      ? `Execute ${steps.length}-step plan`
      : 'Execute upgrade'
  const apiError = isApiError(executeError) ? executeError : null
  const primaryChancePercent = primaryStep
    ? Math.max(0, Math.min(100, primaryStep.chance_bps / 100))
    : 0
  const gaugeOffset =
    GAUGE_CIRCUMFERENCE * (1 - primaryChancePercent / 100)

  return (
    <section
      aria-label="Upgrader preview"
      data-testid="upgrader-preview-panel"
      aria-busy={loading || executing || undefined}
      className={`games-panel games-panel-glow games-preview-console min-w-0 space-y-3 p-4 ${className ?? ''}`}
    >
      <header>
        <h2 className="font-display text-sm font-semibold text-text">Upgrader preview</h2>
        <p className="mt-0.5 text-[11px] text-text3">
          Read-only server preview; values and odds use intrinsic valuation only.
        </p>
      </header>

      {!structuralValid && disabledReason && (
        <p
          role="status"
          data-testid="upgrader-preview-disabled-reason"
          className="games-stat-tile flex items-start gap-2 text-xs text-warn"
        >
          {disabledReason}
        </p>
      )}

      {loading && !result && (
        <p role="status" className="text-xs text-text3">
          Loading server preview…
        </p>
      )}

      {error != null && !result && (
        <InlineError error={error} onRetry={onRetry} />
      )}

      {result && !result.valid && (
        <div className="space-y-1.5">
          <p role="alert" className="text-[11px] font-semibold text-loss">
            Preview rejected by server validation:
          </p>
          <ul data-testid="upgrader-preview-errors" className="space-y-1.5">
            {result.errors.map((issue, index) => (
              <li
                key={`${issue.code}:${index}`}
                data-testid="upgrader-preview-error"
                className="games-preview-alert text-xs"
              >
                <p className="num text-[10px] font-semibold tracking-tight">{issue.code}</p>
                <p className="mt-0.5 leading-snug">{issue.message}</p>
                {issue.field && (
                  <p className="num mt-0.5 text-[10px] text-text3">field: {issue.field}</p>
                )}
              </li>
            ))}
          </ul>
        </div>
      )}

      {preview && (
        <div className="space-y-3">
          <div className="games-value-flow">
            <dl className="games-value-tiles">
              <div className="games-value-tile">
                <dt className="text-[10px] tracking-wide text-text3 uppercase">Stake value</dt>
                <dd
                  data-testid="upgrader-preview-stake"
                  className="num mt-0.5 font-semibold text-text"
                >
                  {formatUsd(preview.stake_value_cents)}
                </dd>
              </div>
              <div className="games-value-tile games-value-tile-target">
                <dt className="text-[10px] tracking-wide text-text3 uppercase">
                  Target expected value
                </dt>
                <dd
                  data-testid="upgrader-preview-target"
                  className="num mt-0.5 font-semibold text-text"
                >
                  {formatUsd(finalStep?.target_expected_value_cents ?? 0)}
                </dd>
              </div>
            </dl>
            <span className="games-value-arrow" aria-hidden>
              <ArrowRight className="size-3" />
            </span>
          </div>

          {primaryStep && (
            <div className="games-chance-hero">
              <div
                className="games-chance-dial"
                data-testid="upgrader-chance-dial"
                data-chance-bps={primaryStep.chance_bps}
                data-chance-percent={primaryChancePercent}
              >
                <svg
                  className="games-chance-svg"
                  viewBox="0 0 100 100"
                  aria-hidden="true"
                  focusable="false"
                >
                  <defs>
                    <linearGradient id="games-chance-gradient" x1="0" y1="0" x2="1" y2="1">
                      <stop offset="0%" stopColor="var(--color-game-cyan)" />
                      <stop offset="100%" stopColor="var(--color-game-violet)" />
                    </linearGradient>
                  </defs>
                  <circle cx="50" cy="50" r={GAUGE_RADIUS} className="games-chance-track" />
                  <circle
                    cx="50"
                    cy="50"
                    r={GAUGE_RADIUS}
                    className="games-chance-fill"
                    stroke="url(#games-chance-gradient)"
                    data-testid="upgrader-chance-arc"
                    style={{
                      strokeDasharray: `${GAUGE_CIRCUMFERENCE}`,
                      strokeDashoffset: `${gaugeOffset}`,
                    }}
                  />
                </svg>
                <div className="games-chance-center">
                  <span className="games-chance-label">Capped chance</span>
                  <span
                    data-testid="upgrader-preview-chance"
                    className="num games-chance-value"
                  >
                    {formatPercentBps(primaryStep.chance_bps, { signed: false })}
                  </span>
                </div>
              </div>
              <div className="games-chance-side">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="text-xs font-semibold text-text">
                    {steps.length > 1
                      ? `Step 1 chance · ${primaryStep.target_name}`
                      : primaryStep.target_name}
                  </p>
                  <div className="flex flex-wrap items-center gap-1.5">
                    {anyCapped && (
                      <Badge
                        tone="warn"
                        data-tone="warn"
                        className="games-chip"
                        data-testid="upgrader-preview-capped"
                      >
                        Capped at 80%
                      </Badge>
                    )}
                    {anyFloor && (
                      <Badge
                        tone="warn"
                        data-tone="warn"
                        className="games-chip"
                        data-testid="upgrader-preview-floor"
                      >
                        1% floor
                      </Badge>
                    )}
                  </div>
                </div>
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[11px] text-text3">
                  <span>
                    Raw chance{' '}
                    <span
                      data-testid="upgrader-preview-raw-chance"
                      className="num font-semibold text-text2"
                    >
                      {formatPercentBps(primaryStep.raw_chance_bps, { signed: false })}
                    </span>
                  </span>
                </div>
                <div
                  role="progressbar"
                  aria-label="Capped win chance"
                  aria-valuemin={0}
                  aria-valuemax={100}
                  aria-valuenow={primaryStep.chance_bps / 100}
                  data-testid="upgrader-chance-gauge"
                  data-chance-bps={primaryStep.chance_bps}
                  className="games-gauge w-full"
                  style={
                    {
                      '--games-gauge-fill': `${primaryChancePercent}%`,
                    } as CSSProperties
                  }
                />
              </div>
            </div>
          )}

          <div className="grid grid-cols-2 gap-2 text-xs">
            <div className="games-value-tile">
              <p className="text-[10px] tracking-wide text-text3 uppercase">
                Cumulative success
              </p>
              <p
                data-testid="upgrader-preview-cumulative-chance"
                className="num mt-0.5 font-semibold text-lavender"
              >
                {formatPercentBps(preview.cumulative_success_bps, { signed: false })}
              </p>
            </div>
            <div className="games-value-tile">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Cumulative EV</p>
              <p
                data-testid="upgrader-preview-cumulative-ev"
                className="num mt-0.5 font-semibold text-profit"
              >
                {formatUsd(preview.cumulative_expected_prize_value_cents)}
              </p>
            </div>
          </div>

          <ol className="space-y-1.5">
            {steps.map((step) => (
              <li
                key={`${step.step}:${step.target_sku}`}
                data-testid="upgrader-preview-step"
                data-step={step.step}
                className="games-preview-step text-[11px]"
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="min-w-0 font-semibold text-text">
                    Step {step.step} · {step.target_name}
                  </span>
                  <span className="num text-text3">
                    {formatPercentBps(step.chance_bps, { signed: false })} · EV{' '}
                    {formatUsd(step.expected_prize_value_cents)}
                  </span>
                </div>
                <p className="num mt-0.5 text-[10px] text-text3">
                  stake {formatUsd(step.stake_value_cents)} · target{' '}
                  {formatUsd(step.target_expected_value_cents)} · raw{' '}
                  {formatPercentBps(step.raw_chance_bps, { signed: false })}
                  {step.capped ? ' · capped at 80%' : ''}
                </p>
              </li>
            ))}
          </ol>
        </div>
      )}

      <p className="games-rules-panel px-3 py-2 text-[10px] leading-relaxed text-text3">
        5% house edge · 1% floor · 80% cap · intrinsic valuation excludes stickers and
        provenance.
      </p>

      {executeError != null && (
        <div className="space-y-1">
          <div
            role="alert"
            className="games-preview-alert flex flex-wrap items-center justify-between gap-2 text-xs"
          >
            <div>
              <p>{errorMessage(executeError)}</p>
              {apiError?.code && (
                <p data-testid="upgrader-execute-error-code" className="num mt-0.5 text-[10px]">
                  {apiError.code}
                </p>
              )}
            </div>
            {onRetryExecute && (
              <Button
                variant="secondary"
                size="xs"
                className="games-secondary"
                onClick={onRetryExecute}
              >
                Retry
              </Button>
            )}
          </div>
        </div>
      )}

      <Button
        variant="primary"
        fullWidth
        className="games-cta"
        loading={executing}
        disabled={!canExecute}
        onClick={onExecute}
      >
        {executeLabel}
      </Button>
      {!canExecute && structuralValid && result?.valid === false && (
        <p className="text-center text-[10px] text-warn">
          Resolve the server validation errors before executing.
        </p>
      )}
    </section>
  )
}
