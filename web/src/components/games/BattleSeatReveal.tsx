import { useEffect, useMemo, useState } from 'react'
import { Trophy } from 'lucide-react'

import type { BattleMode, BattleResult, GameOutcomeWire } from '../../api/games'
import { prefersReducedMotion } from '../../lib/gameReplay'
import { cn } from '../../lib/cn'
import { formatSignedUsd, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { GameOutcomeGrid, type GameOutcomeLookupEntry } from './GameOutcomeGrid'

const REVEAL_CHUNK_MS = 650

export interface BattleSeatRevealProps {
  result: BattleResult
  lookup?: ReadonlyMap<string, GameOutcomeLookupEntry>
  instant?: boolean
  className?: string
}

function modeLabel(mode: BattleMode): string {
  return mode === 'highest' ? 'Highest' : 'Underdog'
}

function modeRule(mode: BattleMode): string {
  return mode === 'highest' ? 'Highest total wins' : 'Lowest total wins'
}

/** Staged, skippable client reveal of a resolved Case Battle: rounds in case
 * sequence order, every seat's openings, totals and the mode-aware winner.
 * Pure presentation of stored server results; reduced motion and the
 * instant-resolve preference reveal everything immediately. */
export function BattleSeatReveal({
  result,
  lookup,
  instant: instantProp = false,
  className,
}: BattleSeatRevealProps) {
  const seats = useMemo(
    () => [...result.seats].sort((left, right) => left.seat_index - right.seat_index),
    [result.seats],
  )
  const totalCells = seats.length * result.case_ids.length
  const instant = instantProp || prefersReducedMotion()
  const [revealedCount, setRevealedCount] = useState(() =>
    instant ? totalCells : 0,
  )
  const chunk = Math.max(1, Math.ceil(totalCells / 6))
  const done = instant || revealedCount >= totalCells

  useEffect(() => {
    if (done) {
      return
    }
    const timer = window.setTimeout(() => {
      setRevealedCount((current) => Math.min(totalCells, current + chunk))
    }, REVEAL_CHUNK_MS)
    return () => window.clearTimeout(timer)
  }, [chunk, done, revealedCount, totalCells])

  const winner =
    seats.find((seat) => seat.seat_index === result.winner_seat) ?? seats[0] ?? null
  const totalOutcomes = seats.reduce((sum, seat) => sum + seat.outcomes.length, 0)
  const playerWon = result.winner_seat === 0
  const visibleCount = instant ? totalCells : revealedCount
  const revealText = instant
    ? 'Results revealed instantly.'
    : done
      ? 'Reveal complete.'
      : `Revealing ${Math.min(visibleCount, totalCells)} of ${totalCells} openings…`

  return (
    <section
      aria-label="Battle seat reveal"
      data-testid="battle-seat-reveal"
      data-mode={result.mode}
      aria-busy={done ? 'false' : 'true'}
      className={cn('games-arena-board min-w-0 space-y-3', className)}
    >
      <header className="games-panel flex flex-wrap items-start justify-between gap-2 p-3">
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <Badge tone="lavender" data-tone="lavender" className="games-chip">
              {modeLabel(result.mode)}
            </Badge>
            <Badge tone="outline" data-tone="outline" className="games-chip">
              Entry fee {formatUsd(result.entry_fee_cents)}
            </Badge>
            <span className="num text-[10px] text-text3">
              {result.record_id} · serial {result.serial}
            </span>
          </div>
          <p className="mt-1 text-[11px] leading-relaxed text-text2">
            Battle resolves instantly with independent random draws from each case&apos;s
            explicit odds — no predetermined winner, no seat bias and no forced bot outcome.
          </p>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          {!instant && !done && (
            <Button
              variant="secondary"
              size="xs"
              onClick={() => setRevealedCount(totalCells)}
            >
              Skip reveal
            </Button>
          )}
          <span role="status" className="num text-[10px] text-text3">
            {revealText}
          </span>
        </div>
      </header>

      <div
        className={cn(
          'min-w-0 space-y-3',
          !instant && !done && 'animate-fade-in motion-reduce:animate-none',
        )}
      >
        {result.case_ids.map((caseId, roundIndex) => {
          const caseCard = result.case_cards.find((card) => card.id === caseId)
          const caseName = caseCard?.name ?? caseId
          return (
            <section
              key={`${caseId}:${roundIndex}`}
              data-testid="battle-reveal-round"
              data-round={roundIndex}
              aria-label={`Round ${roundIndex + 1}`}
              className="games-round-panel min-w-0 space-y-2 p-3"
            >
              <div className="flex flex-wrap items-center justify-between gap-2">
                <h3 className="font-display text-xs font-semibold text-text">
                  Round {roundIndex + 1} · {caseName}
                </h3>
                <span className="num text-[10px] text-text3">
                  {caseCard ? formatUsd(caseCard.price_cents) : caseId}
                </span>
              </div>
              <div className="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2 xl:grid-cols-3">
                {seats.map((seat, seatPosition) => {
                  const cellIndex = roundIndex * seats.length + seatPosition
                  const revealed = cellIndex < visibleCount
                  const entry = seat.outcomes.find(
                    (outcome) => outcome.case_index === roundIndex,
                  )
                  const outcomes: GameOutcomeWire[] = entry ? [entry.outcome] : []
                  return (
                    <article
                      key={`${seat.seat_index}:${roundIndex}`}
                      data-testid="battle-reveal-cell"
                      data-seat={seat.seat_index}
                      data-revealed={revealed ? 'true' : 'false'}
                      data-winner={revealed && seat.is_winner ? 'true' : 'false'}
                      className="games-reveal-cell min-w-0 space-y-1.5 p-2.5"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-1.5 text-[11px]">
                        <span className="flex min-w-0 items-center gap-1 truncate font-semibold text-text">
                          {revealed && seat.is_winner && (
                            <Trophy
                              className="games-winner-crown size-3.5 shrink-0"
                              aria-hidden
                            />
                          )}
                          <span className="truncate">
                            Seat {seat.seat_index} · {seat.actor_name}
                          </span>
                        </span>
                        <Badge
                          tone="neutral"
                          data-tone="outline"
                          className="games-chip px-1.5 py-0 text-micro uppercase"
                        >
                          {seat.actor_kind}
                        </Badge>
                      </div>
                      {revealed && outcomes.length > 0 ? (
                        <GameOutcomeGrid outcomes={outcomes} lookup={lookup} compact />
                      ) : revealed ? (
                        <p className="text-[11px] text-text3">No outcome recorded.</p>
                      ) : (
                        <p
                          data-testid="battle-reveal-pending"
                          className="games-reveal-pending px-2 py-3 text-center text-[11px] motion-reduce:animate-none"
                        >
                          Opening case… roll {entry ? `${entry.outcome.roll_bps} bps` : '—'}
                        </p>
                      )}
                    </article>
                  )
                })}
              </div>
            </section>
          )
        })}
      </div>

      {done && (
        <section
          aria-label="Battle result summary"
          data-testid="battle-winner-summary"
          className="games-winner-banner min-w-0 space-y-3 p-3"
        >
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h3 className="flex items-center gap-1.5 font-display text-sm font-semibold text-text">
              <Trophy className="games-winner-crown size-4" aria-hidden />
              {modeRule(result.mode)}: Seat {winner?.seat_index ?? result.winner_seat} ·{' '}
              {winner?.actor_name ?? 'Unknown'}
            </h3>
            <Badge
              tone={playerWon ? 'profit' : 'loss'}
              data-tone={playerWon ? 'profit' : 'loss'}
              className="games-chip"
            >
              {playerWon ? 'You won' : 'Bot won'}
            </Badge>
          </div>

          <dl className="grid grid-cols-1 gap-2 text-xs sm:grid-cols-2 xl:grid-cols-4">
            {seats.map((seat) => (
              <div
                key={seat.seat_index}
                data-testid="battle-seat-total"
                data-seat-index={seat.seat_index}
                data-winner={seat.seat_index === result.winner_seat ? 'true' : 'false'}
                className="games-seat-total min-w-0"
              >
                <dt className="flex flex-wrap items-center justify-between gap-1 text-[10px] tracking-wide text-text3 uppercase">
                  <span className="truncate">
                    Seat {seat.seat_index} · {seat.actor_name}
                  </span>
                  {seat.seat_index === result.winner_seat && (
                    <Badge
                      tone="profit"
                      data-tone="profit"
                      className="games-chip px-1.5 py-0 text-micro"
                    >
                      Winner
                    </Badge>
                  )}
                </dt>
                <dd className="num mt-1 text-base font-bold text-text">
                  {formatUsd(seat.outcome_value_cents)}
                </dd>
                <dd className="num text-[10px] text-text3">
                  fee {formatUsd(seat.entry_fee_cents)}
                </dd>
              </div>
            ))}
          </dl>

          <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
            <div className="games-stat-grid-tile p-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Total outcomes</p>
              <p className="num mt-0.5 font-semibold text-text">
                {formatUsd(result.total_outcome_value_cents)}
              </p>
            </div>
            <div className="games-stat-grid-tile p-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Player value</p>
              <p className="num mt-0.5 font-semibold text-profit">
                {formatUsd(result.player_outcome_value_cents)}
              </p>
            </div>
            <div className="games-stat-grid-tile p-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Player net</p>
              <p
                className={cn(
                  'num mt-0.5 font-semibold',
                  result.player_net_cents >= 0 ? 'text-profit' : 'text-loss',
                )}
              >
                {formatSignedUsd(result.player_net_cents)}
              </p>
            </div>
            <div className="games-stat-grid-tile p-2">
              <p className="text-[10px] tracking-wide text-text3 uppercase">Message</p>
              <p className="mt-0.5 text-[11px] leading-snug text-text2">{result.message}</p>
            </div>
          </div>

          {result.tie_break && (
            <p className="num games-stat-grid-tile px-3 py-2 text-[11px] text-text2">
              Tie break: seats {result.tie_break.tied_seats.join(', ')} · uniform draw roll{' '}
              {result.tie_break.roll_bps} → Seat {result.tie_break.winner_seat}
            </p>
          )}

          <div className="games-rules-panel space-y-1 px-3 py-2 text-[11px] leading-relaxed text-text2">
            <p className="font-semibold text-text">
              Winner takes all items. Mode does not change odds or fees; ties resolved by
              comparator/list then uniform draw.
            </p>
            <p>
              {playerWon
                ? `You won all ${totalOutcomes} item${totalOutcomes === 1 ? '' : 's'} — every seat's opened outcomes were minted to your inventory.`
                : `Seat ${winner?.seat_index ?? result.winner_seat} · ${winner?.actor_name ?? 'Winner'} won all ${totalOutcomes} item${totalOutcomes === 1 ? '' : 's'}; outcomes were minted to the winner.`}
            </p>
            <p className="text-text3">
              {modeLabel(result.mode)} mode comparator uses sorted-descending outcome value
              vectors lexicographically {result.mode === 'highest' ? 'higher' : 'lower'}, then
              a uniform draw from the same battle stream in ascending seat order. No split pot.
            </p>
          </div>
        </section>
      )}
    </section>
  )
}
