import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, Clock3, Trophy } from 'lucide-react'

import type {
  GameLeaderboardBoard,
  GameLeaderboardScope,
} from '../../api/games'
import { useGameLeaderboards } from '../../hooks/gamesQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { cn } from '../../lib/cn'
import { formatCountdown } from '../../lib/format'
import { GameLeaderboardTable } from '../../components/games/GameLeaderboardTable'
import { Skeleton } from '../../components/ui/Skeleton'
import { ErrorState } from '../../components/ui/States'

const LEADERBOARD_LIMIT = 20

const SCOPE_TABS: Array<{ id: GameLeaderboardScope; label: string }> = [
  { id: 'lifetime', label: 'Lifetime' },
  { id: 'season', label: 'Season' },
]

const BOARD_TABS: Array<{ id: GameLeaderboardBoard; label: string }> = [
  { id: 'largest_pull', label: 'Largest pull' },
  { id: 'upgrader_value', label: 'Upgrader value' },
  { id: 'upgrader_multiplier', label: 'Upgrader multiplier' },
  { id: 'battle_wins', label: 'Battle wins' },
  { id: 'underdog_wins', label: 'Underdog wins' },
  { id: 'season_xp', label: 'Season XP' },
]

/** Derived public game leaderboards with lifetime/season scopes and six
 * boards. Values, ranks, units and actor kinds are rendered from server data. */
export function GamesLeaderboardsPage() {
  const [scope, setScope] = useState<GameLeaderboardScope>('lifetime')
  const [board, setBoard] = useState<GameLeaderboardBoard>('largest_pull')
  const leaderboardsQuery = useGameLeaderboards({
    scope,
    board,
    limit: LEADERBOARD_LIMIT,
  })
  const liveNow = useWorldNow()
  const page = leaderboardsQuery.data
  const season = page?.season ?? null
  const seasonReferenceNow =
    liveNow > 0
      ? liveNow
      : (page?.world_time_ms ?? (season ? season.ends_at_ms - season.remaining_ms : 0))
  const seasonRemainingMs = season
    ? Math.max(0, season.ends_at_ms - seasonReferenceNow)
    : 0

  return (
    <div
      data-testid="games-leaderboards-page"
      className="mx-auto min-w-0 max-w-[1720px] space-y-4 px-4 py-4 lg:px-6"
    >
      <nav aria-label="Breadcrumb" className="text-[11px] text-text3">
        <Link
          to="/games"
          className="inline-flex items-center gap-1 text-text2 hover:text-lavender"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Games
        </Link>
      </nav>

      <header className="flex flex-wrap items-end justify-between gap-3">
        <div className="min-w-0 max-w-3xl">
          <p className="micro-label flex items-center gap-1.5 text-lavender-dim">
            <Trophy className="size-3.5" aria-hidden /> VAULT730 Arcade
          </p>
          <h1 className="mt-1 font-display text-2xl font-extrabold tracking-tight text-white lg:text-[28px]">
            Leaderboards
          </h1>
          <p className="mt-1 text-xs leading-relaxed text-text2">
            Public boards derived on read from player and eligible bot game results. Ranked by
            value descending, then earliest achievement time, then actor id.
          </p>
        </div>
        {season && (
          <div className="flex flex-wrap items-center gap-2 rounded-card border border-line bg-surface px-3 py-2">
            <span className="rounded-full border border-lavender/35 bg-lavender/10 px-2 py-0.5 text-[11px] font-semibold text-lavender">
              {season.name}
            </span>
            <span className="inline-flex items-center gap-1 text-xs text-text2">
              <Clock3 className="size-3.5 text-lavender-dim" aria-hidden />
              Ends in{' '}
              <span
                className="num font-semibold text-text"
                data-testid="leaderboard-season-countdown"
              >
                {formatCountdown(seasonRemainingMs)}
              </span>
            </span>
          </div>
        )}
      </header>

      <div className="flex flex-wrap items-center justify-between gap-3">
        <div
          role="tablist"
          aria-label="Leaderboard scope"
          className="flex flex-wrap gap-1.5"
        >
          {SCOPE_TABS.map((tab) => (
            <button
              key={tab.id}
              type="button"
              role="tab"
              aria-selected={scope === tab.id}
              onClick={() => setScope(tab.id)}
              className={cn(
                'rounded-full border px-3 py-1 text-xs font-semibold transition-colors',
                scope === tab.id
                  ? 'border-lavender-dim/45 bg-lavender-dim/12 text-lavender'
                  : 'border-line bg-white/4 text-text2 hover:text-text',
              )}
            >
              {tab.label}
            </button>
          ))}
        </div>
        <Link
          to="/games/progression"
          className="text-xs font-semibold text-lavender hover:underline"
        >
          Arcade Pass &amp; progression
        </Link>
      </div>

      <div
        role="tablist"
        aria-label="Leaderboard board"
        className="flex flex-wrap gap-1.5"
      >
        {BOARD_TABS.map((tab) => (
          <button
            key={tab.id}
            type="button"
            role="tab"
            aria-selected={board === tab.id}
            onClick={() => setBoard(tab.id)}
            className={cn(
              'rounded-full border px-3 py-1.5 text-xs font-medium transition-colors',
              board === tab.id
                ? 'border-purple/50 bg-purple/15 text-lavender'
                : 'border-line bg-white/4 text-text2 hover:border-line-strong hover:text-text',
            )}
          >
            {tab.label}
          </button>
        ))}
      </div>

      {leaderboardsQuery.isLoading && !page ? (
        <div
          role="status"
          aria-live="polite"
          className="space-y-3 rounded-panel border border-line bg-surface p-4 shadow-card"
        >
          <p className="text-xs text-text3">Loading leaderboards…</p>
          <Skeleton className="h-8 w-full rounded-card" />
          <Skeleton className="h-10 w-full rounded-card" />
          <Skeleton className="h-10 w-full rounded-card" />
        </div>
      ) : leaderboardsQuery.isError && !page ? (
        <ErrorState
          error={leaderboardsQuery.error}
          title="Could not load leaderboards"
          onRetry={() => void leaderboardsQuery.refetch()}
        />
      ) : page ? (
        <div
          aria-busy={leaderboardsQuery.isFetching || undefined}
          className="min-w-0"
        >
          <GameLeaderboardTable page={page} />
        </div>
      ) : null}
    </div>
  )
}
