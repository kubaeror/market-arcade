import {
  AlertTriangle,
  Gauge,
  Pause,
  Play,
  RefreshCw,
  StepForward,
  Users,
} from 'lucide-react'

import { cn } from '../../lib/cn'
import { formatQty, formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { InlineError } from '../../components/ui/States'
import { formatAlertValue, severityTone } from './economyHelpers'
import { InfoRow } from './economyParts'
import type { EconomyDashboardModel } from './useEconomyDashboard'

export function EconomyControls({ model }: { model: EconomyDashboardModel }) {
  const {
    metricsQuery,
    metrics,
    controls,
    maxStep,
    busy,
    controlError,
    lastWarning,
    pauseOpen,
    stepOpen,
    populationOpen,
    openPauseDialog,
    openStepDialog,
    openPopulationDialog,
  } = model
  if (!metrics || !controls) return null

  return (
    <section className="panel-surface overflow-hidden" aria-labelledby="economy-controls-title">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
            <Gauge className="size-4" aria-hidden />
          </span>
          <div>
            <h2 id="economy-controls-title" className="font-display text-sm font-semibold text-text">
              Economy controls
            </h2>
            <p className="text-micro text-text3">
              Revision-keyed aggregate read model · {metrics.auth_class} · {metrics.redaction}
            </p>
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => void metricsQuery.refetch()}
          loading={metricsQuery.isFetching}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Refresh metrics
        </Button>
      </header>
      <div className="grid gap-3 p-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,1fr)]">
        <div className="space-y-2 rounded-card border border-line bg-raised/30 p-3 text-xs">
          <div className="flex flex-wrap items-center gap-2">
            <Badge tone={controls.paused ? 'warn' : 'profit'} dot>
              {controls.paused ? 'Paused — time frozen' : 'Running'}
            </Badge>
            {controls.active_session && <Badge tone="lavender">Session active</Badge>}
            {controls.catching_up && <Badge tone="warn">Catching up</Badge>}
            {!controls.writer_lock_healthy && <Badge tone="loss">Writer lock lost</Badge>}
            {controls.last_persistence_failed && <Badge tone="loss">Persistence failed</Badge>}
          </div>
          <dl className="grid gap-1.5 sm:grid-cols-2">
            <InfoRow label="Revision" value={formatQty(metrics.revision)} />
            <InfoRow label="World time" value={formatWorldTime(metrics.world_time_ms)} />
            <InfoRow label="Tick length" value={`${formatQty(controls.tick_ms / 1000)} s`} />
            <InfoRow label="Server time" value={formatWorldTime(metrics.server_time_ms)} />
            <InfoRow
              label="Metrics cache"
              value={metrics.cache.hit ? `Hit (${metrics.cache.key})` : `Built fresh (${metrics.cache.key})`}
            />
            <InfoRow label="Step limit" value={formatQty(maxStep)} />
          </dl>
          <div className="flex flex-wrap gap-2 pt-1">
            <Button
              variant={controls.paused ? 'primary' : 'secondary'}
              size="sm"
              onClick={openPauseDialog}
              disabled={busy}
              leftIcon={
                controls.paused ? <Play className="size-3.5" /> : <Pause className="size-3.5" />
              }
            >
              {controls.paused ? 'Resume world' : 'Pause world'}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={openStepDialog}
              disabled={!controls.paused || busy}
              leftIcon={<StepForward className="size-3.5" />}
            >
              Step ticks
            </Button>
            <Button
              variant="secondary"
              size="sm"
              onClick={openPopulationDialog}
              disabled={busy}
              leftIcon={<Users className="size-3.5" />}
            >
              Population control
            </Button>
          </div>
          {!controls.paused && (
            <p className="text-micro text-text3">
              Pause the world to enable bounded manual stepping.
            </p>
          )}
          {lastWarning && (
            <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-2.5 py-2 text-micro text-warn">
              {lastWarning}
            </p>
          )}
          {controlError != null && !pauseOpen && !stepOpen && !populationOpen && (
            <InlineError error={controlError} />
          )}
        </div>

        <div className="space-y-2 rounded-card border border-line bg-raised/30 p-3 text-xs">
          <h3 className="font-display text-xs font-semibold text-text">Alerts</h3>
          {metrics.alerts.items.length === 0 ? (
            <p role="status" className="text-text2">
              No active economy alerts at revision {formatQty(metrics.revision)}.
            </p>
          ) : (
            <ul className="space-y-2">
              {metrics.alerts.items.map((alert) => (
                <li
                  key={alert.code}
                  className="flex items-start gap-2 rounded-card border border-line/70 px-2.5 py-2"
                >
                  <AlertTriangle
                    className={cn(
                      'mt-0.5 size-3.5 shrink-0',
                      alert.severity === 'critical' ? 'text-loss' : 'text-warn',
                    )}
                    aria-hidden
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <span className="font-medium text-text">{humanizeKey(alert.code)}</span>
                      <Badge tone={severityTone(alert.severity)}>{alert.severity}</Badge>
                    </div>
                    <p className="mt-0.5 text-text2">{alert.message}</p>
                    <p className="num mt-0.5 text-micro text-text3">
                      Observed {formatAlertValue(alert.metric, alert.observed)} · threshold{' '}
                      {formatAlertValue(alert.metric, alert.threshold)}
                    </p>
                  </div>
                </li>
              ))}
            </ul>
          )}
        </div>
      </div>
    </section>
  )
}

export function EconomyDialogs({ model }: { model: EconomyDashboardModel }) {
  const {
    controls,
    maxStep,
    pauseMutation,
    stepMutation,
    populationMutation,
    pauseOpen,
    setPauseOpen,
    stepOpen,
    setStepOpen,
    stepInput,
    setStepInput,
    stepValue,
    stepValid,
    populationOpen,
    setPopulationOpen,
    populationMode,
    setPopulationMode,
    populationStress,
    setPopulationStress,
    confirmText,
    setConfirmText,
    expectedConfirm,
    populationConfirmMatches,
    controlError,
    confirmPause,
    confirmStep,
    confirmPopulation,
  } = model
  if (!controls) return null

  return (
    <>
      <ConfirmDialog
        open={pauseOpen}
        onClose={() => {
          if (!pauseMutation.isPending) setPauseOpen(false)
        }}
        onConfirm={confirmPause}
        title={controls.paused ? 'Resume world time?' : 'Pause world time?'}
        description={
          controls.paused
            ? 'Resume wall-clock tick advance, offline catch-up and idle timeout for the world.'
            : 'Pause freezes wall-clock tick advance, offline catch-up and idle timeout. Reads remain safe and you can manually step bounded ticks. Active sessions stay signed in.'
        }
        confirmLabel={controls.paused ? 'Resume world' : 'Pause world'}
        variant={controls.paused ? 'primary' : 'danger'}
        loading={pauseMutation.isPending}
      >
        {controlError != null && <InlineError error={controlError} />}
      </ConfirmDialog>

      <ConfirmDialog
        open={stepOpen}
        onClose={() => {
          if (!stepMutation.isPending) setStepOpen(false)
        }}
        onConfirm={confirmStep}
        title={`Step ${stepValid ? formatQty(stepValue) : '—'} ticks?`}
        description={`Advance the paused world manually by 1–${formatQty(maxStep)} ticks. This persists a new revision and cannot exceed the bounded step limit.`}
        confirmLabel="Step ticks"
        variant="primary"
        loading={stepMutation.isPending}
        disabled={!stepValid || !controls.paused}
      >
        <label className="block">
          <span className="mb-1 block text-xs font-medium text-text2">Ticks to step</span>
          <input
            type="number"
            min={1}
            max={maxStep}
            step={1}
            value={stepInput}
            onChange={(event) => setStepInput(event.target.value)}
            className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/60"
          />
          {!stepValid && (
            <span className="mt-1 block text-micro text-warn">
              Enter a whole number between 1 and {formatQty(maxStep)}.
            </span>
          )}
        </label>
        {!controls.paused && (
          <p className="mt-2 text-micro text-warn">Pause the world before stepping ticks.</p>
        )}
        {controlError != null && (
          <div className="mt-2">
            <InlineError error={controlError} />
          </div>
        )}
      </ConfirmDialog>

      <ConfirmDialog
        open={populationOpen}
        onClose={() => {
          if (!populationMutation.isPending) setPopulationOpen(false)
        }}
        onConfirm={confirmPopulation}
        title="Apply population control?"
        description="Seed initializes configured T28a population bands once. Scale runs bounded replenishment up to configured bands, max_births_per_tick and max_active. Existing agents are never wiped here; use the guarded Danger zone reset for a full wipe."
        confirmLabel="Apply population control"
        variant="danger"
        loading={populationMutation.isPending}
        disabled={!populationConfirmMatches}
      >
        <div className="space-y-3">
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">Mode</span>
            <select
              value={populationMode}
              onChange={(event) => {
                const next = event.target.value === 'scale' ? 'scale' : 'seed'
                setPopulationMode(next)
                setConfirmText('')
                if (next === 'scale') setPopulationStress(false)
              }}
              className="h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/60"
            >
              <option value="seed">Seed population</option>
              <option value="scale">Scale / replenish population</option>
            </select>
          </label>
          {populationMode === 'seed' && (
            <label className="flex items-start gap-2 text-xs text-text2">
              <input
                type="checkbox"
                checked={populationStress}
                onChange={(event) => setPopulationStress(event.target.checked)}
                className="mt-0.5 size-3.5 accent-lavender"
              />
              <span>Apply stress band scaling (respects configured max_active).</span>
            </label>
          )}
          <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-3 py-2 text-micro text-warn">
            Seed only works on an uninitialized population and warns that a destructive full wipe
            requires the separate guarded world reset. Scale requires existing initialization.
          </p>
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Type <code className="num text-loss">{expectedConfirm}</code> to confirm
            </span>
            <input
              type="text"
              value={confirmText}
              onChange={(event) => setConfirmText(event.target.value)}
              autoComplete="off"
              spellCheck={false}
              placeholder={expectedConfirm}
              className="num h-10 w-full rounded-control border border-loss/35 bg-bg/70 px-3 text-sm tracking-[0.15em] text-text outline-none placeholder:text-text3 focus:border-loss/60"
            />
          </label>
          {controlError != null && <InlineError error={controlError} />}
        </div>
      </ConfirmDialog>
    </>
  )
}
