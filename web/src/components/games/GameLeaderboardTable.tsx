import type { GameLeaderboardEntry, GameLeaderboardPage } from '../../api/games'
import { cn } from '../../lib/cn'
import {
  formatPercentBps,
  formatQty,
  formatUsd,
  formatWorldTime,
  initialsFor,
} from '../../lib/format'
import { Badge } from '../ui/Badge'
import { EmptyState } from '../ui/States'

function isPlayerBotBoard(board: GameLeaderboardPage['board']): boolean {
  return board === 'battle_wins' || board === 'underdog_wins'
}

function formatValue(entry: GameLeaderboardEntry): string {
  switch (entry.value_unit) {
    case 'cents':
      return formatUsd(entry.value)
    case 'bps':
      return formatPercentBps(entry.value, { signed: false })
    case 'wins':
      return `${formatQty(entry.value)} wins`
    case 'xp':
      return `${formatQty(entry.value)} XP`
    default:
      return `${formatQty(entry.value)} ${entry.value_unit}`
  }
}

function actorKindLabel(entry: GameLeaderboardEntry): string {
  return entry.actor_kind === 'bot' ? 'Bot' : 'Player'
}

function seasonLabelFor(
  page: GameLeaderboardPage,
  entry: GameLeaderboardEntry,
): string | null {
  if (entry.season_index == null) {
    return null
  }
  if (page.season && page.season.season_index === entry.season_index) {
    return page.season.name
  }
  return `Season #${entry.season_index + 1}`
}

/** Server-ranked leaderboard table. Values/units/ranks/actors come from the
 * server payload; rows stay in server order and scroll inside a min-w-0 table. */
export function GameLeaderboardTable({ page }: { page: GameLeaderboardPage }) {
  const includesBots = isPlayerBotBoard(page.board)

  return (
    <section
      aria-label="Game leaderboard table"
      data-testid="game-leaderboard-table"
      className="min-w-0 space-y-2 rounded-panel border border-line bg-surface p-4 shadow-card"
    >
      <p
        data-testid="leaderboard-scope-note"
        className="text-[11px] text-text3"
      >
        {includesBots
          ? 'Players and active bots from player-initiated battles compete on this board.'
          : 'Players only; bots do not appear on this board.'}
      </p>

      {page.entries.length === 0 ? (
        <EmptyState
          title="No leaderboard entries yet"
          description="Results appear here as soon as eligible players record a value on this board."
        />
      ) : (
        <div className="min-w-0 overflow-x-auto rounded-card border border-line">
          <table className="w-full border-collapse text-left text-xs">
            <thead className="bg-bg/50 text-[10px] tracking-wide text-text3 uppercase">
              <tr>
                <th scope="col" className="px-2.5 py-2 font-semibold">
                  Rank
                </th>
                <th scope="col" className="px-2.5 py-2 font-semibold">
                  Actor
                </th>
                <th scope="col" className="px-2.5 py-2 text-right font-semibold">
                  Value
                </th>
                <th
                  scope="col"
                  className="hidden px-2.5 py-2 text-right font-semibold md:table-cell"
                >
                  Achieved
                </th>
              </tr>
            </thead>
            <tbody>
              {page.entries.map((entry) => {
                const initials = entry.avatar_initials ?? initialsFor(entry.display_name)
                const achieved =
                  entry.achieved_at_world_time_ms > 0
                    ? formatWorldTime(entry.achieved_at_world_time_ms)
                    : '—'
                return (
                  <tr
                    key={`${entry.actor_kind}:${entry.actor_id}`}
                    data-testid="leaderboard-row"
                    data-actor-kind={entry.actor_kind}
                    data-actor-id={entry.actor_id}
                    className="border-t border-line/70 align-middle"
                  >
                    <td className="num px-2.5 py-2 font-semibold text-lavender">
                      #{entry.rank}
                    </td>
                    <td className="min-w-0 px-2.5 py-2">
                      <div className="flex min-w-0 items-center gap-2">
                        <span
                          data-testid="leaderboard-avatar"
                          aria-hidden
                          className={cn(
                            'flex size-7 shrink-0 items-center justify-center rounded-lg border border-white/10 text-[10px] font-bold text-white',
                            !entry.avatar_color && 'bg-white/10',
                          )}
                          style={
                            entry.avatar_color
                              ? { backgroundColor: entry.avatar_color }
                              : undefined
                          }
                        >
                          {initials}
                        </span>
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-medium text-text">
                            {entry.display_name}
                          </span>
                          <span className="mt-0.5 inline-flex items-center gap-1">
                            <Badge
                              tone={entry.actor_kind === 'bot' ? 'outline' : 'lavender-dim'}
                              className="px-1.5 py-0 text-[9px]"
                            >
                              {actorKindLabel(entry)}
                            </Badge>
                            {seasonLabelFor(page, entry) && (
                              <span className="num text-[9px] text-text3">
                                {seasonLabelFor(page, entry)}
                              </span>
                            )}
                          </span>
                        </span>
                      </div>
                    </td>
                    <td className="num whitespace-nowrap px-2.5 py-2 text-right font-semibold text-text">
                      {formatValue(entry)}
                    </td>
                    <td className="num hidden whitespace-nowrap px-2.5 py-2 text-right text-[10px] text-text3 md:table-cell">
                      {achieved}
                    </td>
                  </tr>
                )
              })}
            </tbody>
          </table>
        </div>
      )}
    </section>
  )
}
