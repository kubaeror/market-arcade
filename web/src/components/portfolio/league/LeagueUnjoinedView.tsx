import { Award, CalendarClock, LogIn, Shield, Trophy } from 'lucide-react'

import type { LeagueView } from '../../../api/types'
import { formatUsd, formatWorldTime, humanizeKey } from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Button } from '../../ui/Button'
import { Panel } from '../../ui/Card'
import { EmptyState } from '../../ui/States'
import { RewardList } from './leagueParts'

export function LeagueUnjoinedView({
  league,
  onJoinClick,
}: {
  league: LeagueView
  onJoinClick: () => void
}) {
  const completedSeasons = league.seasons.filter((season) => season.completed).slice().reverse()
  return (
    <div className="space-y-4">
        <section className="relative overflow-hidden rounded-panel border border-lavender/25 bg-surface shadow-card">
          <div
            aria-hidden
            className="pointer-events-none absolute inset-0"
            style={{
              background:
                'radial-gradient(60% 130% at 4% 0%, rgba(128,108,245,0.18), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(183,167,255,0.1), transparent 62%)',
            }}
          />
          <div className="relative grid gap-5 p-5 lg:grid-cols-[minmax(0,1fr)_320px] lg:items-center">
            <div>
              <p className="micro-label text-lavender/80">Trader League · optional competition</p>
              <h2 className="mt-1.5 font-display text-2xl font-bold tracking-tight text-text">
                Prove your trading skill, not your voucher codes.
              </h2>
              <p className="mt-2 max-w-2xl text-xs leading-relaxed text-text2">
                Join a division of 20–30 traders and bot firms matched to your net-worth tier. Each
                week is scored on real trading performance —{' '}
                <span className="num text-text">League Score = ΔNetWorth − ExternalInflows</span> —
                with ROI, drawdown and activity shown as supporting stats. League play is free,
                optional and never blocks any mechanic.
              </p>
              <div className="mt-3 flex flex-wrap gap-1.5">
                <Badge tone="lavender">8-week seasons</Badge>
                <Badge tone="lavender-dim">Top ~25% promote · bottom ~20% demote</Badge>
                <Badge tone="neutral">Inactive status keeps your division</Badge>
                <Badge tone="neutral">Cosmetic &amp; optional credit rewards</Badge>
              </div>
            </div>
            <div className="rounded-card border border-lavender/25 bg-bg/50 p-4">
              <p className="flex items-center gap-1.5 font-display text-xs font-semibold text-lavender">
                <Trophy className="size-4" aria-hidden /> Ready to enter?
              </p>
              <p className="mt-1.5 text-[11px] leading-relaxed text-text2">
                You will be placed in the division matching your current net worth tier. Mid-week
                leave is unranked with no penalty, and rejoining is allowed in a future week.
              </p>
              <Button
                variant="primary"
                fullWidth
                className="mt-3"
                onClick={onJoinClick}
                leftIcon={<LogIn className="size-4" />}
              >
                Join league
              </Button>
              <p className="mt-2 text-center text-[10px] text-text3">
                No entry fee · no cash cost · no penalty for declining
              </p>
            </div>
          </div>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-lavender">
              <Shield className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Divisions &amp; rewards</h2>
              <p className="text-[11px] text-text3">
                Six divisions · promotion and demotion at every weekly settlement · season titles
              </p>
            </div>
          </header>
          <div className="grid gap-3 p-4 md:grid-cols-2 xl:grid-cols-3">
            {league.divisions.map((entry) => (
              <article
                key={entry.id}
                className="rounded-card border border-line bg-bg/35 p-3.5"
                style={{ borderTopColor: entry.color, borderTopWidth: 2 }}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="flex items-center gap-2 font-display text-sm font-semibold text-text">
                    <span
                      className="size-2.5 rounded-full"
                      style={{ backgroundColor: entry.color }}
                      aria-hidden
                    />
                    {entry.name}
                  </p>
                  <Badge tone="neutral" mono>
                    {entry.cohort_min}–{entry.cohort_max} traders
                  </Badge>
                </div>
                <p className="mt-1 text-[10px] text-text3 uppercase">
                  Division {entry.order} · {humanizeKey(entry.id)}
                </p>
                <div className="mt-2.5">
                  <p className="mb-1 text-[9px] tracking-wide text-text3 uppercase">Rewards preview</p>
                  <RewardList division={entry} />
                </div>
              </article>
            ))}
          </div>
        </section>

        <div className="grid gap-4 lg:grid-cols-2">
          <Panel title="How scoring works" icon={<Award className="size-4" aria-hidden />}>
            <ul className="space-y-2 text-[11px] leading-relaxed text-text2">
              <li>
                <span className="font-medium text-text">League Score</span> = change in net worth over
                the week (FVM marks − debt) minus external inflows (starting balances, codes, cash
                rewards, sponsor grants).
              </li>
              <li>
                <span className="font-medium text-text">Quiet Desk profits count</span> toward your
                score, but private deal details are never published in tables or the Gazette.
              </li>
              <li>
                <span className="font-medium text-text">Tie-breakers</span>: higher liquidation value,
                then smaller drawdown, then earlier achievement of the score.
              </li>
              <li>
                <span className="font-medium text-text">Inactive status</span> applies when you take no
                actions during a week — you keep your division and return next week without penalty.
              </li>
            </ul>
          </Panel>
          <Panel title="Season history" icon={<CalendarClock className="size-4" aria-hidden />}>
            {completedSeasons.length === 0 ? (
              <EmptyState
                title="No completed seasons yet"
                description={`Season ${league.season_index + 1} is in progress (week ${league.season_week + 1} of ${league.season_weeks}). Champions and season standings appear here once the 8-week season settles.`}
              />
            ) : (
              <ul className="space-y-2">
                {completedSeasons.slice(0, 4).map((season) => (
                  <li key={season.season_index} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                    <div className="flex flex-wrap items-center justify-between gap-2">
                      <p className="font-display text-xs font-semibold text-text">
                        Season {season.season_index + 1}
                      </p>
                      <span className="num text-[10px] text-text3">
                        {season.completed_at_ms ? formatWorldTime(season.completed_at_ms) : 'Completed'}
                      </span>
                    </div>
                    <ul className="mt-1.5 space-y-1 text-[11px]">
                      {Object.values(season.champions).map((champion) => (
                        <li key={champion.division_id} className="flex items-center justify-between gap-2">
                          <span className="text-text2">
                            {league.divisions.find((entry) => entry.id === champion.division_id)?.name ??
                              humanizeKey(champion.division_id)}
                            : <span className="font-medium text-text">{champion.name}</span>
                          </span>
                          <span className="num text-text3">{formatUsd(champion.points_cents)}</span>
                        </li>
                      ))}
                    </ul>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
    </div>
  )
}
