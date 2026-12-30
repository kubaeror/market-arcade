import { Link } from 'react-router-dom'

import { formatUsd, formatWorldTime } from '../../lib/format'
import { GameOutcomeGrid } from '../../components/games/GameOutcomeGrid'
import { GameAutoSellSummary } from '../../components/games/GameAutoSellSummary'
import { GameResultActions } from '../../components/games/GameResultActions'
import { Button } from '../../components/ui/Button'
import type { useGamesUpgraderPage } from './useGamesUpgraderPage'

type PageState = ReturnType<typeof useGamesUpgraderPage>

export function GamesUpgraderResult({
  result,
  animateResult,
  deliveredLookup,
  autoSellThresholdCents,
  submitting,
  setReplayOpen,
  startNewUpgradeSameTarget,
}: {
  result: NonNullable<PageState['result']>
  animateResult: boolean
  deliveredLookup: PageState['deliveredLookup']
  autoSellThresholdCents: number | null
  submitting: boolean
  setReplayOpen: PageState['setReplayOpen']
  startNewUpgradeSameTarget: PageState['startNewUpgradeSameTarget']
}) {
  return (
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
            thresholdDefault={autoSellThresholdCents}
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
  )
}
