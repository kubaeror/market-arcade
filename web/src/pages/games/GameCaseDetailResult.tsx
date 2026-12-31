import { Link } from 'react-router-dom'
import {
  ExternalLink,
  Package,
  RefreshCw,
  Sparkles,
} from 'lucide-react'

import type { OpenCaseResponse } from '../../api/games'
import { formatUsd } from '../../lib/format'
import { GameOpeningReel } from '../../components/games/GameOpeningReel'
import { GameOutcomeGrid } from '../../components/games/GameOutcomeGrid'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GameResultActions } from '../../components/games/GameResultActions'
import { Button } from '../../components/ui/Button'
import type { useGameCaseDetailPage } from './useGameCaseDetailPage'

type PageState = ReturnType<typeof useGameCaseDetailPage>

export function GameCaseDetailResult({
  card,
  result,
  outcomes,
  outcomeLookup,
  revealedCount,
  totalOutcomes,
  animateReveal,
  setSkippedRecordId,
  submitting,
  qty,
  lastQty,
  performOpen,
  firstOutcome,
  autoSellThresholdCents,
}: {
  card: NonNullable<PageState['card']>
  result: OpenCaseResponse
  outcomes: PageState['outcomes']
  outcomeLookup: PageState['outcomeLookup']
  revealedCount: number
  totalOutcomes: number
  animateReveal: boolean
  setSkippedRecordId: PageState['setSkippedRecordId']
  submitting: boolean
  qty: number
  lastQty: number | null
  performOpen: PageState['performOpen']
  firstOutcome: PageState['firstOutcome']
  autoSellThresholdCents: number | null
}) {
  return (
    <section
      data-testid="game-open-result"
      aria-label="Case opening results"
      className="games-panel games-panel-glow min-w-0 space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-2 font-display text-base font-semibold text-white">
            <Sparkles className="size-4 text-game-cyan" aria-hidden />
            Opened {result.qty} case{result.qty === 1 ? '' : 's'} · {card.name}
          </h2>
          <p className="mt-1 text-[11px] text-text3">{result.message}</p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {revealedCount < totalOutcomes && (
            <Button
              variant="secondary"
              size="xs"
              className="games-secondary"
              onClick={() => setSkippedRecordId(result.record_id)}
            >
              Skip reveal
            </Button>
          )}
          <Button
            variant="secondary"
            size="xs"
            className="games-secondary"
            disabled={submitting}
            onClick={() => void performOpen(qty)}
            leftIcon={<RefreshCw className="size-3" />}
          >
            Open again
          </Button>
          <Button
            variant="primary"
            size="xs"
            className="games-cta-cool"
            disabled={submitting}
            onClick={() => void performOpen(lastQty ?? qty)}
            leftIcon={<RefreshCw className="size-3" />}
          >
            Repeat last ×{lastQty ?? qty}
          </Button>
        </div>
      </div>

      <div className="grid grid-cols-2 gap-2 text-xs sm:grid-cols-4">
        <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Total cost</p>
          <p className="num mt-0.5 font-semibold text-text">
            {formatUsd(result.total_cost_cents)}
          </p>
        </div>
        <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">
            Estimated prizes
          </p>
          <p className="num mt-0.5 font-semibold text-game-win">
            {formatUsd(result.total_estimated_value_cents)}
          </p>
        </div>
        <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Best outcome</p>
          <p className="num mt-0.5 font-semibold text-game-gold">
            {formatUsd(result.best_value_cents)}
          </p>
        </div>
        <div className="games-stat-tile rounded-card border border-game-line bg-game-bg/45 p-2.5">
          <p className="text-[10px] tracking-wide text-text3 uppercase">Big pulls</p>
          <p className="num mt-0.5 font-semibold text-text">{result.big_pull_count}</p>
        </div>
      </div>

      <div role="status" className="sr-only">
        {revealedCount} of {totalOutcomes} outcomes revealed
      </div>
      <GameOpeningReel
        outcomes={outcomes}
        lookup={outcomeLookup}
        revealedCount={revealedCount}
        animated={animateReveal}
      />
      <GameOutcomeGrid
        outcomes={outcomes}
        lookup={outcomeLookup}
        revealedCount={revealedCount}
        compact
      />

      <div
        data-testid="game-result-actions-slot"
        className="space-y-2.5"
      >
        <GameAutoSellSummary
          autoSell={result.auto_sell}
          nameForSku={(sku) => outcomeLookup.get(sku)?.name}
        />
        <GameResultActions
          key={result.record_id}
          outcomes={result.outcomes.map((outcome) => ({
            kind: outcome.kind,
            item_id: outcome.item_id,
            sku: outcome.sku,
            display_name: outcome.display_name,
            estimated_value_cents: outcome.estimated_value_cents,
            roll_bps: outcome.roll_bps,
            float_micro: outcome.float_micro,
            pattern_tier: outcome.pattern_tier,
            pattern_seed: outcome.pattern_seed,
          }))}
          thresholdDefault={autoSellThresholdCents}
          worldTimeMs={result.world_time_ms}
          nameForSku={(sku) => outcomeLookup.get(sku)?.name}
          autoSell={result.auto_sell}
        />
        <div className="flex flex-wrap items-center gap-2">
          <Link
            to="/inventory"
            className="inline-flex h-8 items-center gap-1.5 rounded-full border border-game-line bg-game-panel-2 px-3 text-xs font-medium text-text2 transition-colors hover:border-game-line-strong hover:text-white"
          >
            <Package className="size-3.5" aria-hidden /> Open inventory
          </Link>
          {firstOutcome && (
            <Link
              to={`/market/${encodeURIComponent(firstOutcome.sku)}`}
              className="inline-flex h-8 items-center gap-1.5 rounded-full border border-game-line bg-game-panel-2 px-3 text-xs font-medium text-text2 transition-colors hover:border-game-line-strong hover:text-white"
            >
              <ExternalLink className="size-3.5" aria-hidden /> Open on Market
            </Link>
          )}
        </div>
      </div>
    </section>
  )
}
