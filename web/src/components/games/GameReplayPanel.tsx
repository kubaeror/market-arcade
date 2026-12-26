import { useEffect, useMemo, useState } from 'react'

import type { GameRecord } from '../../api/games'
import { useGameCaseNames } from '../../hooks/gamesQueries'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { gameFamilyLabel, gamePoolLabel, gameRarityLabel } from '../../lib/gameFilters'
import {
  formatDateTime,
  formatFloatMicro,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../lib/format'
import {
  decodeCompactOutcome,
  prefersReducedMotion,
  resolveCaseName,
} from '../../lib/gameReplay'
import { itemDisplayName } from '../../lib/skuDisplay'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { GameOutcomeGrid } from './GameOutcomeGrid'

const REPLAY_CHUNK_MS = 700

type OutcomeLookup = ReadonlyMap<string, { name: string; image: string }>

function battleModeLabel(mode: 'highest' | 'underdog'): string {
  return mode === 'highest' ? 'Highest' : 'Underdog'
}

function recordKindLabel(kind: GameRecord['kind']): string {
  if (kind === 'case_open') return 'Case open'
  if (kind === 'upgrade') return 'Upgrader'
  return 'Case battle'
}

function compactOutcomeCount(record: GameRecord): number {
  if (record.kind === 'case_open') return record.outcomes.length
  if (record.kind === 'upgrade') return record.delivered ? 1 : 0
  return record.seats.reduce((sum, seat) => sum + seat.outcomes.length, 0)
}

function collectSkus(record: GameRecord): string[] {
  const skus: string[] = []
  if (record.kind === 'case_open') {
    for (const tuple of record.outcomes) skus.push(decodeCompactOutcome(tuple).sku)
  } else if (record.kind === 'upgrade') {
    for (const input of record.input_summaries) skus.push(input.sku)
    for (const step of record.steps) skus.push(step.target_sku)
    if (record.delivered) skus.push(decodeCompactOutcome(record.delivered).sku)
  } else {
    for (const seat of record.seats) {
      for (const entry of seat.outcomes) {
        skus.push(decodeCompactOutcome(entry.outcome).sku)
      }
    }
  }
  return [...new Set(skus)]
}

/** Pure visual replay of a stored GameRecord audit tuple. Never calls a
 * mutation or derives RNG values; renders stored compact outcomes/steps/seats
 * and resolves catalog names/images with SKU fallback. */
export function GameReplayPanel({
  record,
  className,
}: {
  record: GameRecord
  className?: string
}) {
  const skus = useMemo(() => collectSkus(record), [record])
  const lookup = useSkuLookup(skus)
  const caseNames = useGameCaseNames()
  const totalCompact = compactOutcomeCount(record)
  const chunk = Math.max(1, Math.ceil(totalCompact / 10))
  const [replaying, setReplaying] = useState(false)
  const [revealedCount, setRevealedCount] = useState(totalCompact)
  const reducedMotion = prefersReducedMotion()

  useEffect(() => {
    if (!replaying) {
      return
    }
    const timer = window.setTimeout(() => {
      const next = Math.min(totalCompact, revealedCount + chunk)
      setRevealedCount(next)
      if (next >= totalCompact) {
        setReplaying(false)
      }
    }, REPLAY_CHUNK_MS)
    return () => window.clearTimeout(timer)
  }, [replaying, revealedCount, totalCompact, chunk])

  const startReplay = () => {
    if (reducedMotion || totalCompact === 0) {
      setReplaying(false)
      setRevealedCount(totalCompact)
      return
    }
    setRevealedCount(0)
    setReplaying(true)
  }
  const skipReveal = () => {
    setReplaying(false)
    setRevealedCount(totalCompact)
  }
  const visibleCount = replaying ? revealedCount : totalCompact
  const nameFor = (sku: string) =>
    itemDisplayName({ name: lookup.get(sku)?.name, sku })

  return (
    <section
      data-testid="game-replay-panel"
      data-record-id={record.id}
      data-kind={record.kind}
      className={`games-replay-panel games-panel min-w-0 space-y-3 ${className ?? ''}`}
    >
      <header className="flex flex-wrap items-start justify-between gap-2 border-b border-line pb-2.5">
        <div className="min-w-0">
          <h3 className="font-display text-sm font-semibold text-text">
            Replay · {recordKindLabel(record.kind)}
          </h3>
          <p className="num mt-0.5 text-[11px] text-text3">
            {record.id} · serial {record.serial} · {formatDateTime(record.at_ms)} · world{' '}
            {formatWorldTime(record.world_time_ms)}
          </p>
          <p className="mt-1 text-[10px] text-text3">
            Deterministic audit trail from stored results; replay never calls mutations or RNG.
          </p>
        </div>
        <div className="flex shrink-0 flex-wrap items-center gap-2">
          <Button variant="secondary" size="xs" className="games-secondary" onClick={startReplay}>
            Replay
          </Button>
          {replaying && revealedCount < totalCompact && (
            <Button variant="outline" size="xs" className="games-secondary" onClick={skipReveal}>
              Skip reveal
            </Button>
          )}
        </div>
      </header>

      {record.kind === 'case_open' && (
        <CaseOpenReplay
          record={record}
          lookup={lookup}
          caseNames={caseNames}
          visibleCount={visibleCount}
        />
      )}
      {record.kind === 'upgrade' && (
        <UpgradeReplay record={record} lookup={lookup} visibleCount={visibleCount} />
      )}
      {record.kind === 'battle' && (
        <BattleReplay
          record={record}
          lookup={lookup}
          caseNames={caseNames}
          visibleCount={visibleCount}
        />
      )}
      <p className="sr-only">
        {skus.map((sku) => nameFor(sku)).join(', ')}
      </p>
    </section>
  )
}

function CaseOpenReplay({
  record,
  lookup,
  caseNames,
  visibleCount,
}: {
  record: Extract<GameRecord, { kind: 'case_open' }>
  lookup: OutcomeLookup
  caseNames: ReadonlyMap<string, string>
  visibleCount: number
}) {
  const outcomes = record.outcomes.map(decodeCompactOutcome)
  const caseName = resolveCaseName(record.case_id, caseNames)
  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone="outline" title={record.case_id}>
          {record.qty} × {caseName}
        </Badge>
        <span className="num text-[10px] text-text3">{record.case_id}</span>
        <Badge tone="info">{gameRarityLabel(record.rarity)}</Badge>
        <Badge tone="neutral">{gameFamilyLabel(record.family)}</Badge>
        <Badge tone="neutral">{gamePoolLabel(record.pool_type)}</Badge>
        <Badge tone="lavender" mono>
          Roll audit stored
        </Badge>
      </div>
      <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Total cost</dt>
          <dd className="num font-semibold text-text">{formatUsd(record.total_cost_cents)}</dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Estimated value</dt>
          <dd className="num font-semibold text-profit">
            {formatUsd(record.total_estimated_value_cents)}
          </dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Best outcome</dt>
          <dd className="num font-semibold text-text">{formatUsd(record.best_value_cents)}</dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Big pulls · price/open</dt>
          <dd className="num font-semibold text-text">
            {record.big_pull_count} · {formatUsd(record.price_per_open_cents)}
          </dd>
        </div>
      </dl>
      <GameOutcomeGrid outcomes={outcomes} lookup={lookup} revealedCount={visibleCount} compact />
    </div>
  )
}

function UpgradeReplay({
  record,
  lookup,
  visibleCount,
}: {
  record: Extract<GameRecord, { kind: 'upgrade' }>
  lookup: OutcomeLookup
  visibleCount: number
}) {
  const delivered = record.delivered ? decodeCompactOutcome(record.delivered) : null
  const nameFor = (sku: string) =>
    itemDisplayName({ name: lookup.get(sku)?.name, sku })
  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone={record.won ? 'profit' : 'loss'}>{record.won ? 'Won' : 'Lost'}</Badge>
        {record.terminal_step != null && (
          <Badge tone="outline">Terminal step {record.terminal_step}</Badge>
        )}
      </div>
      <dl className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Stake value</dt>
          <dd className="num font-semibold text-text">{formatUsd(record.stake_value_cents)}</dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Consumed basis</dt>
          <dd className="num font-semibold text-text">{formatUsd(record.consumed_basis_cents)}</dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Delivered expected</dt>
          <dd className="num font-semibold text-text">
            {record.delivered_expected_value_cents != null
              ? formatUsd(record.delivered_expected_value_cents)
              : '—'}
          </dd>
        </div>
        <div className="games-stat-tile rounded-card border border-line bg-bg/40 p-2">
          <dt className="text-[10px] text-text3 uppercase">Delivered actual</dt>
          <dd className="num font-semibold text-profit">
            {record.delivered_actual_value_cents != null
              ? formatUsd(record.delivered_actual_value_cents)
              : '—'}
          </dd>
        </div>
      </dl>
      {record.input_summaries.length > 0 && (
        <ul className="space-y-1 text-xs">
          {record.input_summaries.map((input, index) => (
            <li
              key={`${input.item_id ?? input.stack_id ?? input.sku}:${index}`}
              data-testid="game-replay-input"
              className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/70 bg-bg/30 px-2.5 py-1.5"
            >
              <span className="min-w-0 truncate text-text2">
                {nameFor(input.sku)} ×{input.qty}
              </span>
              <span className="num text-[11px] text-text3">
                intrinsic {formatUsd(input.total_intrinsic_value_cents)} · basis{' '}
                {formatUsd(input.cost_basis_cents)}
              </span>
            </li>
          ))}
        </ul>
      )}
      <ol className="space-y-1.5">
        {record.steps.map((step) => (
          <li
            key={step.step}
            data-testid="game-replay-step"
            className="flex flex-wrap items-center justify-between gap-2 rounded-card border border-line/70 bg-bg/30 px-2.5 py-2 text-xs"
          >
            <span className="min-w-0">
              <span className="font-semibold text-text">Step {step.step}</span>{' '}
              <span className="text-text2">{nameFor(step.target_sku)}</span>
              <span className="num mt-0.5 block text-[10px] text-text3">
                stake {formatUsd(step.stake_value_cents)} · target{' '}
                {formatUsd(step.target_expected_value_cents)} · chance {step.chance_bps} bps (raw{' '}
                {step.raw_chance_bps} bps)
              </span>
            </span>
            <span className="flex shrink-0 items-center gap-1.5">
              <Badge tone="outline" mono>
                roll {step.roll_bps != null ? `${step.roll_bps} bps` : '—'}
              </Badge>
              <Badge tone={step.won == null ? 'neutral' : step.won ? 'profit' : 'loss'}>
                {step.won == null ? 'Not attempted' : step.won ? 'Won' : 'Lost'}
              </Badge>
            </span>
          </li>
        ))}
      </ol>
      {delivered && (
        <div className="space-y-1.5">
          <p className="text-[11px] font-semibold text-text2">Delivered target</p>
          <GameOutcomeGrid
            outcomes={[delivered]}
            lookup={lookup}
            revealedCount={visibleCount}
            compact
          />
          <p className="text-[10px] text-text3">
            Float {formatFloatMicro(delivered.float_micro)} · pattern{' '}
            {delivered.pattern_tier ?? '—'} · seed {delivered.pattern_seed ?? '—'}
          </p>
        </div>
      )}
    </div>
  )
}

function BattleReplay({
  record,
  lookup,
  caseNames,
  visibleCount,
}: {
  record: Extract<GameRecord, { kind: 'battle' }>
  lookup: OutcomeLookup
  caseNames: ReadonlyMap<string, string>
  visibleCount: number
}) {
  const caseNamesList = record.case_ids.map((caseId) => resolveCaseName(caseId, caseNames))
  return (
    <div className="space-y-2.5">
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge tone="lavender">{battleModeLabel(record.mode)}</Badge>
        <Badge tone="outline">Winner: Seat {record.winner_seat}</Badge>
        <Badge tone="neutral">Entry fee {formatUsd(record.entry_fee_cents)}</Badge>
        <Badge tone="outline" mono>
          Player net {formatSignedUsd(record.player_net_cents)}
        </Badge>
      </div>
      <p className="text-[11px] text-text3" title={record.case_ids.join(' · ')}>
        Cases: {caseNamesList.join(' · ')}
      </p>
      {record.tie_break && (
        <p className="text-[11px] text-text3">
          Tie break: seats {record.tie_break.tied_seats.join(', ')} · roll{' '}
          {record.tie_break.roll_bps} bps → winner Seat {record.tie_break.winner_seat}
        </p>
      )}
      <div className="space-y-2">
        {record.seats.map((seat) => (
          <div
            key={seat.seat_index}
            data-testid="game-replay-seat"
            className="space-y-2 rounded-card border border-line/70 bg-bg/30 p-2.5"
          >
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
              <p className="min-w-0 text-text2">
                <span className="font-semibold text-text">Seat {seat.seat_index}</span> ·{' '}
                {seat.actor_name}{' '}
                <span className="text-[10px] text-text3 uppercase">({seat.actor_kind})</span>
              </p>
              <span className="num font-semibold text-text">
                {formatUsd(seat.outcome_value_cents)}
              </span>
            </div>
            <GameOutcomeGrid
              outcomes={seat.outcomes.map((entry) => decodeCompactOutcome(entry.outcome))}
              lookup={lookup}
              revealedCount={visibleCount}
              compact
            />
          </div>
        ))}
      </div>
      <p className="text-[10px] text-text3">
        Mode ordering: {humanizeKey(record.mode)} · audit rolls stored per case-opening.
      </p>
    </div>
  )
}
