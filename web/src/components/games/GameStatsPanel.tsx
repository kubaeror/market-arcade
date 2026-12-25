import type { GameStatsView } from '../../api/games'
import { formatPercentBps, formatQty, formatUsd } from '../../lib/format'
import { Badge } from '../ui/Badge'

function StatCard({
  label,
  value,
  hint,
}: {
  label: string
  value: string
  hint?: string
}) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-sm font-semibold text-text">{value}</p>
      {hint && <p className="mt-0.5 text-[10px] text-text3">{hint}</p>}
    </div>
  )
}

/** Lifetime + derived current-season game stats cards. Estimated intrinsic
 * values are labelled; rendering never mutates server state. */
export function GameStatsPanel({ stats }: { stats?: GameStatsView | null }) {
  if (!stats) {
    return (
      <section
        data-testid="game-stats-panel"
        aria-label="Game statistics"
        className="rounded-panel border border-line bg-surface p-4 shadow-card"
      >
        <h2 className="font-display text-sm font-semibold text-text">Game statistics</h2>
        <p className="mt-2 text-xs text-text3">No game stats available yet.</p>
      </section>
    )
  }
  const { lifetime, season } = stats
  return (
    <section
      data-testid="game-stats-panel"
      aria-label="Game statistics"
      className="min-w-0 space-y-4 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div>
          <h2 className="font-display text-sm font-semibold text-text">Game statistics</h2>
          <p className="mt-0.5 text-[11px] text-text3">
            Lifetime counters never trim when history rotates; values are server-estimated intrinsic
            values.
          </p>
        </div>
        <Badge tone="outline">History window {stats.history_limit} records</Badge>
      </div>

      <div className="space-y-2">
        <h3 className="text-[11px] font-semibold tracking-wide text-lavender uppercase">
          Lifetime
        </h3>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4">
          <StatCard label="Cases opened" value={formatQty(lifetime.cases_opened)} />
          <StatCard
            label="Case spend"
            value={formatUsd(lifetime.case_spend_cents)}
            hint={`${formatQty(lifetime.case_open_requests)} requests`}
          />
          <StatCard
            label="Estimated prize value"
            value={formatUsd(lifetime.case_prize_value_cents)}
            hint="Intrinsic estimate"
          />
          <StatCard
            label="Upgrader wins"
            value={`${formatQty(lifetime.upgrade_wins)} / ${formatQty(lifetime.upgrade_attempts)}`}
            hint={`Staked ${formatUsd(lifetime.upgrade_staked_value_cents)}`}
          />
          <StatCard
            label="Battle wins"
            value={formatQty(lifetime.battles_won_highest + lifetime.battles_won_underdog)}
            hint={`${formatQty(lifetime.battles_played_highest + lifetime.battles_played_underdog)} played · Underdog ${formatQty(lifetime.battles_won_underdog)}`}
          />
          <StatCard
            label="Largest single pull"
            value={formatUsd(lifetime.largest_single_pull_value_cents)}
            hint="Estimated intrinsic"
          />
          <StatCard
            label="Knife-only cases"
            value={formatQty(lifetime.knife_only_cases_opened)}
          />
          <StatCard
            label="Best upgrader multiplier"
            value={formatPercentBps(lifetime.best_upgrade_multiplier_bps, { signed: false })}
            hint={`Largest delivered ${formatUsd(lifetime.largest_upgrade_value_cents)}`}
          />
        </div>
      </div>

      <div className="space-y-2">
        <h3 className="text-[11px] font-semibold tracking-wide text-lavender uppercase">
          Season · #{season.season_number + 1} (index {season.season_index})
        </h3>
        <div className="grid grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4">
          <StatCard label="Season XP" value={`${formatQty(season.xp)} XP`} />
          <StatCard label="Season cases opened" value={formatQty(season.cases_opened)} />
          <StatCard
            label="Season knife-only"
            value={formatQty(season.knife_only_cases_opened)}
          />
          <StatCard
            label="Season upgrader wins"
            value={formatQty(season.upgrade_wins)}
          />
          <StatCard label="Season battle wins" value={formatQty(season.battle_wins)} />
          <StatCard
            label="Season underdog wins"
            value={formatQty(season.underdog_wins)}
          />
          <StatCard
            label="Season largest pull"
            value={formatUsd(season.largest_pull_value_cents)}
            hint="Estimated intrinsic"
          />
          <StatCard
            label="Season claims"
            value={`${formatQty(season.claimed_tier_count)} tiers · ${formatQty(season.claimed_mission_count)} missions`}
          />
        </div>
      </div>
    </section>
  )
}
