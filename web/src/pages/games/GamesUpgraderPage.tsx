import { useMemo, useState } from 'react'
import { Link } from 'react-router-dom'
import type {
  CompactOutcome,
  GameOutcomeWire,
  GameRecordUpgrade,
  UpgradeRequest,
  UpgradeResultResponse,
  UpgraderTargetView,
} from '../../api/games'
import type { InventoryItem } from '../../api/types'
import { useExecuteUpgrade, useGamePreferences, useUpgraderPreview } from '../../hooks/gamesQueries'
import { useInventory } from '../../hooks/queries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import {
  isAmbiguousGameMutationError,
  pendingRequestAfterError,
  resolveGameRequest,
  type PendingGameRequest,
} from '../../lib/gameRequests'
import { prefersReducedMotion } from '../../lib/gameReplay'
import { formatUsd, formatWorldTime } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { UpgraderItemPicker, type UpgraderStakeSelection } from '../../components/games/UpgraderItemPicker'
import {
  UpgraderLadderBuilder,
  type UpgraderLadderStep,
} from '../../components/games/UpgraderLadderBuilder'
import { UpgraderPreviewPanel } from '../../components/games/UpgraderPreviewPanel'
import { UpgraderTargetPicker } from '../../components/games/UpgraderTargetPicker'
import { GameOutcomeGrid } from '../../components/games/GameOutcomeGrid'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GameReplayPanel } from '../../components/games/GameReplayPanel'
import { GameResultActions } from '../../components/games/GameResultActions'
import { Button } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'

const MAX_UNITS = 20
const MAX_STEPS = 5

const EMPTY_SELECTION: UpgraderStakeSelection = { instance_ids: [], stacks: [] }

interface BuiltRequest {
  request: UpgradeRequest | null
  invalidReason: string | null
}

function buildUpgradeRequest(
  selection: UpgraderStakeSelection,
  steps: UpgraderLadderStep[],
): BuiltRequest {
  const instanceIds = selection.instance_ids
  const stacks = selection.stacks
  const units =
    instanceIds.length + stacks.reduce((sum, input) => sum + Math.max(0, input.qty), 0)
  if (units === 0) {
    return { request: null, invalidReason: 'Select stake items to preview' }
  }
  if (units > MAX_UNITS) {
    return { request: null, invalidReason: `Stake exceeds the ${MAX_UNITS}-unit cap` }
  }
  if (new Set(instanceIds).size !== instanceIds.length) {
    return { request: null, invalidReason: 'Duplicate instance ids are not allowed' }
  }
  const seenStackSkus = new Set<string>()
  for (const stack of stacks) {
    if (!stack.sku.trim() || !Number.isInteger(stack.qty) || stack.qty <= 0) {
      return { request: null, invalidReason: 'Stack quantities must be positive integers' }
    }
    if (seenStackSkus.has(stack.sku)) {
      return { request: null, invalidReason: 'Duplicate stack SKUs are not allowed' }
    }
    seenStackSkus.add(stack.sku)
  }
  if (steps.length < 1 || steps.length > MAX_STEPS) {
    return { request: null, invalidReason: `Choose 1 to ${MAX_STEPS} steps` }
  }
  const targetSkus = steps.map((step) => step.targetSku?.trim() ?? '')
  if (targetSkus.some((sku) => !sku)) {
    return { request: null, invalidReason: 'Choose a target for every step' }
  }
  const base = {
    instance_ids: [...instanceIds],
    stacks: stacks.map((input) => ({ sku: input.sku, qty: input.qty })),
  }
  if (targetSkus.length === 1) {
    return {
      request: { ...base, target_sku: targetSkus[0] },
      invalidReason: null,
    }
  }
  return {
    request: { ...base, steps: targetSkus.map((target_sku) => ({ target_sku })) },
    invalidReason: null,
  }
}

function toCompactOutcome(outcome: GameOutcomeWire): CompactOutcome {
  return [
    outcome.kind === 'instance' ? 'i' : 's',
    outcome.item_id,
    outcome.sku,
    outcome.estimated_value_cents,
    outcome.roll_bps,
    outcome.float_micro ?? null,
    outcome.pattern_tier ?? null,
    outcome.pattern_seed ?? null,
  ]
}

function toReplayRecord(result: UpgradeResultResponse): GameRecordUpgrade {
  return {
    kind: 'upgrade',
    id: result.record_id,
    serial: result.serial,
    at_ms: result.world_time_ms,
    world_time_ms: result.world_time_ms,
    input_summaries: result.input_summaries.map((input) => ({
      kind: input.kind,
      item_id: input.item_id,
      stack_id: input.stack_id,
      sku: input.sku,
      qty: input.qty,
      total_intrinsic_value_cents: input.total_intrinsic_value_cents,
      cost_basis_cents: input.cost_basis_cents,
    })),
    stake_value_cents: result.stake_value_cents,
    consumed_basis_cents: result.consumed_basis_cents,
    steps: result.steps.map((step) => ({
      step: step.step,
      target_sku: step.target_sku,
      stake_value_cents: step.stake_value_cents,
      target_expected_value_cents: step.target_expected_value_cents,
      raw_chance_bps: step.raw_chance_bps,
      chance_bps: step.chance_bps,
      roll_bps: step.roll_bps,
      won: step.won,
    })),
    won: result.won,
    terminal_step: result.terminal_step,
    delivered: result.delivered ? toCompactOutcome(result.delivered) : null,
    delivered_expected_value_cents: result.delivered_expected_value_cents,
    delivered_actual_value_cents: result.delivered_actual_intrinsic_value_cents,
  }
}

function flattenInventory(data:
  | {
      items?: InventoryItem[]
      groups?: Array<{ items: InventoryItem[] }>
    }
  | undefined): InventoryItem[] {
  if (!data) {
    return []
  }
  if (data.items && data.items.length > 0) {
    return data.items
  }
  return data.groups?.flatMap((group) => group.items) ?? []
}

/** VAULT730 Upgrader: inventory stake picker (≤20 units), 1–5 step
 * all-or-nothing ladder, read-only server preview/execute with idempotency
 * retry semantics, presets/favorites, result actions and audit replay. */
export function GamesUpgraderPage() {
  const inventoryQuery = useInventory()
  const preferencesQuery = useGamePreferences()
  const executeUpgrade = useExecuteUpgrade()

  const [selection, setSelection] = useState<UpgraderStakeSelection>(EMPTY_SELECTION)
  const [steps, setSteps] = useState<UpgraderLadderStep[]>(() => [
    { id: 'upgrade-step-initial', targetSku: null },
  ])
  const [activeIndex, setActiveIndex] = useState(0)
  const [pending, setPending] = useState<PendingGameRequest<UpgradeRequest> | null>(null)
  const [submitting, setSubmitting] = useState(false)
  const [executeError, setExecuteError] = useState<unknown>(null)
  const [result, setResult] = useState<UpgradeResultResponse | null>(null)
  const [replayOpen, setReplayOpen] = useState(false)

  const { request, invalidReason } = useMemo(
    () => buildUpgradeRequest(selection, steps),
    [selection, steps],
  )
  const previewQuery = useUpgraderPreview(request, request != null)
  const previewResult = previewQuery.data ?? null
  const previewModel = previewResult?.valid ? (previewResult.preview ?? null) : null

  const inventoryItems = useMemo(
    () => flattenInventory(inventoryQuery.data),
    [inventoryQuery.data],
  )
  const advisoryEstimateCents = useMemo(() => {
    let total = 0
    for (const instanceId of selection.instance_ids) {
      const item = inventoryItems.find(
        (candidate) =>
          candidate.kind === 'instance' &&
          (candidate.instance_id ?? candidate.id) === instanceId,
      )
      if (item) {
        total += item.unit_value_cents
      }
    }
    for (const stack of selection.stacks) {
      const item = inventoryItems.find(
        (candidate) => candidate.kind === 'stack' && candidate.sku === stack.sku,
      )
      if (item) {
        total += item.unit_value_cents * stack.qty
      }
    }
    return total
  }, [inventoryItems, selection])
  const previewStakeCents = previewModel?.stake_value_cents
  const advisoryStakeCents =
    previewStakeCents != null && previewStakeCents > 0
      ? previewStakeCents
      : advisoryEstimateCents

  const activeTargetSku = steps[activeIndex]?.targetSku ?? null
  const reducedMotion = prefersReducedMotion()
  const instantResolve = preferencesQuery.data?.instant_resolve ?? false
  const animateResult = result != null && !reducedMotion && !instantResolve

  const replayRecord = useMemo(() => (result ? toReplayRecord(result) : null), [result])
  const deliveredSkus = useMemo(
    () => (result?.delivered ? [result.delivered.sku] : []),
    [result],
  )
  const deliveredLookup = useSkuLookup(deliveredSkus)

  const handleSelectionChange = (next: UpgraderStakeSelection) => {
    setSelection(next)
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setReplayOpen(false)
  }

  const handleStepsChange = (next: UpgraderLadderStep[]) => {
    setSteps(next)
    setActiveIndex((current) => Math.min(current, Math.max(0, next.length - 1)))
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setReplayOpen(false)
  }

  const handleSelectTarget = (target: UpgraderTargetView) => {
    setSteps((previous) =>
      previous.map((step, index) =>
        index === activeIndex
          ? { ...step, targetSku: target.sku, targetName: target.name }
          : step,
      ),
    )
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setReplayOpen(false)
  }

  const handleExecute = async () => {
    if (!request || submitting || !previewResult?.valid || !previewResult.preview) {
      return
    }
    const nextPending = resolveGameRequest(pending, request)
    setPending(nextPending)
    setExecuteError(null)
    setSubmitting(true)
    try {
      const response = await executeUpgrade.mutateAsync({
        body: nextPending.body,
        idempotencyKey: nextPending.key,
      })
      setResult(response)
      setPending(null)
      setSelection(EMPTY_SELECTION)
      setReplayOpen(false)
    } catch (error) {
      setExecuteError(error)
      setPending(pendingRequestAfterError(nextPending, error))
    } finally {
      setSubmitting(false)
    }
  }

  const retryExecute =
    executeError != null && isAmbiguousGameMutationError(executeError)
      ? () => {
          void handleExecute()
        }
      : null

  const startNewUpgradeSameTarget = () => {
    setSelection(EMPTY_SELECTION)
    setPending(null)
    setExecuteError(null)
    setResult(null)
    setReplayOpen(false)
    setActiveIndex((current) => Math.min(current, Math.max(0, steps.length - 1)))
  }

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
        <div className="min-w-0 space-y-4">
          <UpgraderItemPicker
            value={selection}
            onChange={handleSelectionChange}
            worldTimeMs={inventoryQuery.data?.world_time_ms ?? 0}
            disabled={submitting}
            inputSummaries={previewModel?.input_summaries}
          />
          <UpgraderLadderBuilder
            steps={steps}
            activeIndex={activeIndex}
            onActiveIndexChange={setActiveIndex}
            onStepsChange={handleStepsChange}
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
              onSelectTarget={handleSelectTarget}
              disabled={submitting}
            />
          </div>
        </div>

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
            <section
              data-testid="upgrader-result"
              data-won={result.won ? 'true' : 'false'}
              aria-label="Upgrade result"
              className={`games-result-panel min-w-0 space-y-3 p-4 ${
                animateResult ? 'animate-fade-in motion-reduce:animate-none' : ''
              }`}
            >
              <header className="flex flex-wrap items-start justify-between gap-2">
                <div>
                  <h2 className="games-result-heading text-base">
                    {result.won ? 'Upgrade won' : 'Upgrade lost'}
                  </h2>
                  <p className="mt-1 text-xs text-text2">{result.message}</p>
                  <p className="num mt-1 text-[10px] text-text3">
                    {result.record_id} · serial {result.serial} · world{' '}
                    {formatWorldTime(result.world_time_ms)}
                  </p>
                </div>
              </header>

              <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-3">
                <div className="games-stat-grid-tile p-2.5">
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Stake</dt>
                  <dd className="num mt-0.5 font-semibold text-text">
                    {formatUsd(result.stake_value_cents)}
                  </dd>
                </div>
                <div className="games-stat-grid-tile p-2.5">
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">Consumed basis</dt>
                  <dd className="num mt-0.5 font-semibold text-text">
                    {formatUsd(result.consumed_basis_cents)}
                  </dd>
                </div>
                <div className="games-stat-grid-tile p-2.5">
                  <dt className="text-[10px] tracking-wide text-text3 uppercase">
                    Delivered intrinsic
                  </dt>
                  <dd className="num mt-0.5 font-semibold text-profit">
                    {result.delivered_actual_intrinsic_value_cents != null
                      ? formatUsd(result.delivered_actual_intrinsic_value_cents)
                      : '—'}
                  </dd>
                </div>
              </dl>

              {result.won && result.delivered ? (
                <div className="games-result-outcome space-y-2.5">
                  <GameOutcomeGrid
                    outcomes={[result.delivered]}
                    lookup={deliveredLookup}
                    compact
                  />
                  <GameAutoSellSummary
                    autoSell={result.auto_sell}
                    nameForSku={(sku) => deliveredLookup.get(sku)?.name}
                  />
                  <GameResultActions
                    key={result.record_id}
                    outcomes={[
                      {
                        kind: result.delivered.kind,
                        item_id: result.delivered.item_id,
                        sku: result.delivered.sku,
                        display_name: result.delivered.display_name,
                        estimated_value_cents: result.delivered.estimated_value_cents,
                        roll_bps: result.delivered.roll_bps,
                        float_micro: result.delivered.float_micro,
                        pattern_tier: result.delivered.pattern_tier,
                        pattern_seed: result.delivered.pattern_seed,
                      },
                    ]}
                    thresholdDefault={preferencesQuery.data?.auto_sell_threshold_cents ?? null}
                    worldTimeMs={result.world_time_ms}
                    nameForSku={(sku) => deliveredLookup.get(sku)?.name}
                    autoSell={result.auto_sell}
                  />
                </div>
              ) : (
                <p className="games-result-empty text-[11px]">
                  No item delivered — the stake was consumed by the failed plan.
                </p>
              )}

              <div className="flex flex-wrap items-center gap-2">
                <Button
                  variant="secondary"
                  size="sm"
                  className="games-secondary"
                  onClick={() => setReplayOpen(true)}
                >
                  Replay
                </Button>
                <Button
                  variant="secondary"
                  size="sm"
                  className="games-secondary"
                  disabled={submitting}
                  onClick={startNewUpgradeSameTarget}
                >
                  New upgrade with same target
                </Button>
                <Link to="/games/history" className="games-pill-link">
                  View in game history
                </Link>
              </div>
            </section>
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
