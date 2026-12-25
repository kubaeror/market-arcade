import { useState } from 'react'
import { Link } from 'react-router-dom'
import { ArrowLeft, Clock3, Trophy } from 'lucide-react'

import type {
  GameLeaderboardBoard,
  GameLeaderboardScope,
} from '../../api/games'
import { useGameLeaderboards } from '../../hooks/gamesQueries'
import { useWorldNow } from '../../hooks/useWorldNow'
import { formatCountdown } from '../../lib/format'
import { PageShell } from '../../components/layout/PageShell'
import { GameLeaderboardTable } from '../../components/games/GameLeaderboardTable'
import { Tabs } from '../../components/ui/Tabs'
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
    <PageShell width="wide" data-testid="games-leaderboards-page" className="min-w-0">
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
        <Tabs<GameLeaderboardScope>
          items={SCOPE_TABS}
          value={scope}
          onChange={setScope}
          variant="pills"
          size="sm"
          ariaLabel="Leaderboard scope"
        />
        <Link
          to="/games/progression"
          className="text-xs font-semibold text-lavender hover:underline"
        >
          Arcade Pass &amp; progression
        </Link>
      </div>

      <Tabs<GameLeaderboardBoard>
        items={BOARD_TABS}
        value={board}
        onChange={setBoard}
        variant="pills"
        size="sm"
        ariaLabel="Leaderboard board"
      />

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
    </PageShell>
  )
}
