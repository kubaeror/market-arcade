import { Link } from 'react-router-dom'

import type { BattleResultResponse, GameOutcomeRef } from '../../api/games'
import type { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatSignedUsd, formatWorldTime } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { BattleSeatReveal } from '../../components/games/BattleSeatReveal'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GameResultActions } from '../../components/games/GameResultActions'

export function GamesBattlesResult({
  result,
  playerWon,
  revealRun,
  lookup,
  instantResolve,
  resultOutcomes,
  thresholdDefault,
  submitting,
  handleRematch,
  handleReplayReveal,
}: {
  result: BattleResultResponse
  playerWon: boolean
  revealRun: number
  lookup: ReturnType<typeof useSkuLookup>
  instantResolve: boolean
  resultOutcomes: GameOutcomeRef[]
  thresholdDefault: number | null
  submitting: boolean
  handleRematch: () => void
  handleReplayReveal: () => void
}) {
  return (
    <section
      data-testid="battle-result"
      data-mode={result.mode}
      data-record-id={result.record_id}
      data-won={playerWon ? 'true' : 'false'}
      aria-label="Battle result"
      className="games-result-panel min-w-0 space-y-3 p-4"
    >
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="games-result-heading text-base">
            Battle result
          </h2>
          <p className="mt-0.5 text-xs text-text2">{result.message}</p>
          <p className="num mt-1 text-[10px] text-text3">
            {result.record_id} · serial {result.serial} · world{' '}
            {formatWorldTime(result.world_time_ms)} · player net{' '}
            {formatSignedUsd(result.player_net_cents)}
          </p>
        </div>
        <Badge
          tone={playerWon ? 'profit' : 'loss'}
          data-tone={playerWon ? 'profit' : 'loss'}
          className="games-chip"
        >
          {playerWon ? 'Player won' : 'Bot won'}
        </Badge>
      </header>

      <BattleSeatReveal
        key={`${result.record_id}:${revealRun}`}
        result={result}
        lookup={lookup}
        instant={instantResolve}
      />

      {playerWon && (
        <div className="space-y-1.5">
          <h3 className="text-xs font-semibold text-text">Result actions</h3>
          <GameAutoSellSummary
            autoSell={result.auto_sell}
            nameForSku={(sku) => lookup.get(sku)?.name}
          />
          <GameResultActions
            key={result.record_id}
            outcomes={resultOutcomes}
            thresholdDefault={thresholdDefault}
            worldTimeMs={result.world_time_ms}
            nameForSku={(sku) => lookup.get(sku)?.name}
            autoSell={result.auto_sell}
          />
        </div>
      )}

      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          disabled={submitting}
          onClick={handleRematch}
        >
          Rematch
        </Button>
        <Button
          variant="secondary"
          size="sm"
          className="games-secondary"
          onClick={handleReplayReveal}
        >
          Replay reveal
        </Button>
        <Link to="/games/history" className="games-pill-link">
          View in game history
        </Link>
      </div>
    </section>
  )
}
