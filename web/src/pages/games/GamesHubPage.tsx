import { Link } from 'react-router-dom'
import {
  Award,
  Clock3,
  Gamepad2,
  History,
  Layers,
  Sparkles,
  Swords,
  TrendingUp,
  Trophy,
} from 'lucide-react'

import { useGamesOverview } from '../../hooks/gamesQueries'
import { formatCountdown, formatQty } from '../../lib/format'
import { routePrefetchHandlers } from '../../lib/routePrefetch'
import { GameCaseSpotlight } from '../../components/games/GameCaseCard'
import { Badge } from '../../components/ui/Badge'
import { Skeleton } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState } from '../../components/ui/States'

/** VAULT730 Games Arcade hub: availability, season countdown, Case of the
 * Day spotlight and quick links to the case browser/history. */
export function GamesHubPage() {
  const overviewQuery = useGamesOverview()
  const overview = overviewQuery.data

  if (overviewQuery.isLoading && !overview) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
        <div className="panel-surface space-y-3 p-5">
          <Skeleton className="h-7 w-56" />
          <Skeleton className="h-3 w-96 max-w-full" />
          <Skeleton className="h-24 w-full" />
        </div>
        <div className="grid gap-3 sm:grid-cols-2">
          <Skeleton className="h-44 w-full rounded-panel" />
          <Skeleton className="h-44 w-full rounded-panel" />
        </div>
      </div>
    )
  }

  if (overviewQuery.isError && !overview) {
    return (
      <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
        <ErrorState
          error={overviewQuery.error}
          title="Could not load the Games Arcade"
          onRetry={() => void overviewQuery.refetch()}
        />
      </div>
    )
  }

  const unavailable = !overview || !overview.available
  const season = overview?.current_season ?? null
  const caseOfDay =
    overview?.case_of_day != null
      ? (overview.cases.find((card) => card.id === overview.case_of_day) ?? null)
      : null
  const seasonEndsAtMs =
    season && overview ? overview.world_time_ms + season.remaining_ms : null

  return (
    <div className="mx-auto max-w-[1720px] space-y-4 px-4 py-4 lg:px-6">
      <header className="relative overflow-hidden rounded-panel border border-line bg-surface p-4 shadow-card lg:p-5">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(80% 120% at 0% 0%, rgba(128,108,245,0.24), transparent 60%), radial-gradient(70% 110% at 100% 0%, rgba(56,189,248,0.12), transparent 62%)',
          }}
        />
        <div className="relative flex flex-col gap-4 lg:flex-row lg:items-end lg:justify-between">
          <div className="max-w-2xl">
            <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
              <Gamepad2 className="size-3.5" aria-hidden /> VAULT730 Arcade
            </p>
            <h1 className="mt-1.5 flex items-center gap-2 font-display text-2xl font-extrabold tracking-tight text-white lg:text-[28px]">
              <Sparkles className="size-6 text-lavender" aria-hidden /> Games Arcade
            </h1>
            <p className="mt-1.5 text-xs leading-relaxed text-text2">
              Open transparent game cases with explicit server odds, tracked Vault balances and
              real inventory prizes — every outcome is recorded for deterministic replay.
            </p>
            <p className="mt-2 text-[11px] text-text3">
              <span className="num">
                {overview?.games_version ? `Games v${overview.games_version}` : 'Games artifact unavailable'}
                {' · '}
                {formatQty(overview?.case_count ?? 0)} cases
              </span>
            </p>
          </div>
          {season && overview?.available && (
            <div className="flex flex-wrap items-center gap-2 rounded-card border border-line bg-canvas/50 px-3 py-2">
              <span className="rounded-full border border-lavender/35 bg-lavender/10 px-2 py-0.5 text-[11px] font-semibold text-lavender">
                {season.name}
              </span>
              <Badge tone="outline">Season #{season.season_number + 1}</Badge>
              <span className="inline-flex items-center gap-1 text-xs text-text2">
                <Clock3 className="size-3.5 text-lavender-dim" aria-hidden />
                Ends in{' '}
                <span className="num font-semibold text-text" data-testid="season-countdown">
                  {seasonEndsAtMs != null
                    ? formatCountdown(seasonEndsAtMs - overview.world_time_ms)
                    : formatCountdown(season.remaining_ms)}
                </span>
              </span>
              <span className="text-[10px] text-text3">Next: {season.next_season_id}</span>
            </div>
          )}
        </div>
      </header>

      {unavailable ? (
        <EmptyState
          icon={<Gamepad2 className="size-5" />}
          title="Games are unavailable"
          description="The game cases artifact is not loaded on this world server. Existing history, stats and preferences remain readable, but opening cases and updating preferences are disabled until the artifact is present."
          action={
            <Link
              to="/games/cases"
              className="inline-flex h-9 items-center rounded-[9px] border border-line bg-raised px-3 text-xs font-semibold text-text hover:border-line-strong"
            >
              Browse cases
            </Link>
          }
        />
      ) : (
        <>
          {caseOfDay && <GameCaseSpotlight card={caseOfDay} />}

          <div className="grid gap-3 md:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">
            <Link
              to="/games/upgrader"
              {...routePrefetchHandlers('/games/upgrader')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-lavender/25 bg-lavender/10 text-lavender">
                <TrendingUp className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Upgrader
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Stake inventory for one target, use presets/favorites or chain a 1–5 step
                  all-or-nothing ladder.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/battles"
              {...routePrefetchHandlers('/games/battles')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-lavender/25 bg-lavender/10 text-lavender">
                <Swords className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Case Battles
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Battle 1–3 bots over an ordered 1–5 case sequence in Highest or Underdog
                  mode; the winner takes all opened items.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/progression"
              {...routePrefetchHandlers('/games/progression')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-lavender/25 bg-lavender/10 text-lavender">
                <Award className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Arcade Pass &amp; progression
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Season XP tiers, five season missions, lifetime achievements and cosmetic
                  titles and badges.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/leaderboards"
              {...routePrefetchHandlers('/games/leaderboards')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-lavender/25 bg-lavender/10 text-lavender">
                <Trophy className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Leaderboards
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Lifetime and season boards for largest pulls, upgrade results, battle wins
                  and season XP.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/cases"
              {...routePrefetchHandlers('/games/cases')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-lavender/25 bg-lavender/10 text-lavender">
                <Layers className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Browse all cases
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Filter the full catalog by family, rarity, pool type, season and availability.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/cases?family=seasonal"
              {...routePrefetchHandlers('/games/cases')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-line bg-raised text-text2">
                <Sparkles className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  Seasonal rotation
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  See this season&apos;s cases and which event-gated cases are currently locked.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
            <Link
              to="/games/history"
              {...routePrefetchHandlers('/games/history')}
              className="group card-surface flex min-w-0 items-center gap-3 border-line p-4 transition-colors hover:border-lavender-dim/55"
            >
              <span className="flex size-11 shrink-0 items-center justify-center rounded-xl border border-line bg-raised text-text2">
                <History className="size-5" aria-hidden />
              </span>
              <span className="min-w-0 flex-1">
                <span className="block font-display text-sm font-semibold text-text">
                  History, stats &amp; live feed
                </span>
                <span className="mt-0.5 block text-xs text-text3">
                  Replay past opens, review lifetime/season counters and watch public drops.
                </span>
              </span>
              <span className="text-[11px] font-semibold text-lavender group-hover:underline">
                Open
              </span>
            </Link>
          </div>
        </>
      )}
    </div>
  )
}
