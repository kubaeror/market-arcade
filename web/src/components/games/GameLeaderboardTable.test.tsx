import { render, screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import {
  GAME_NOW,
  makeLeaderboardEntry,
  makeLeaderboardPage,
} from '../../test/gamesFixtures'
import { formatWorldTime } from '../../lib/format'
import { GameLeaderboardTable } from './GameLeaderboardTable'

describe('GameLeaderboardTable', () => {
  it('renders server-ranked rows with avatars, actor kinds, values and stable ordering', () => {
    const page = makeLeaderboardPage()
    render(<GameLeaderboardTable page={page} />)

    const rows = screen.getAllByTestId('leaderboard-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('#1')
    expect(rows[0]).toHaveTextContent('Alice Trader')
    expect(rows[0]).toHaveTextContent('Player')
    expect(rows[0]).toHaveTextContent('$1,250.00')
    expect(rows[0]).toHaveTextContent(formatWorldTime(GAME_NOW - 120_000))
    expect(rows[1]).toHaveTextContent('#2')
    expect(rows[1]).toHaveTextContent('Bob Collector')
    expect(rows[1]).toHaveTextContent('$750.00')

    const avatar = within(rows[0]).getByTestId('leaderboard-avatar')
    expect(avatar).toHaveTextContent('AT')
    expect(avatar).toHaveStyle({ backgroundColor: '#806cf5' })
    expect(rows[0]).toHaveAttribute('data-actor-kind', 'profile')
    expect(rows[0]).toHaveAttribute('data-actor-id', 'p_1')
  })

  it('formats bps, wins and xp units from server value_unit', () => {
    const { rerender } = render(
      <GameLeaderboardTable
        page={makeLeaderboardPage({
          board: 'upgrader_multiplier',
          entries: [
            makeLeaderboardEntry({ value: 25_000, value_unit: 'bps' }),
          ],
        })}
      />,
    )
    expect(screen.getByTestId('leaderboard-row')).toHaveTextContent('250.00%')
    expect(screen.getByText(/Players only/i)).toBeInTheDocument()

    rerender(
      <GameLeaderboardTable
        page={makeLeaderboardPage({
          board: 'battle_wins',
          entries: [
            makeLeaderboardEntry({
              rank: 1,
              actor_id: 'bot_1',
              actor_kind: 'bot',
              display_name: 'Alpha Bot',
              avatar_initials: 'AB',
              avatar_color: '#22c55e',
              value: 7,
              value_unit: 'wins',
            }),
            makeLeaderboardEntry({
              rank: 2,
              actor_id: 'p_1',
              value: 4,
              value_unit: 'wins',
            }),
          ],
        })}
      />,
    )
    const rows = screen.getAllByTestId('leaderboard-row')
    expect(rows[0]).toHaveTextContent('Bot')
    expect(rows[0]).toHaveTextContent('7 wins')
    expect(rows[1]).toHaveTextContent('4 wins')
    expect(screen.getByText(/Players and active bots/i)).toBeInTheDocument()

    rerender(
      <GameLeaderboardTable
        page={makeLeaderboardPage({
          board: 'season_xp',
          scope: 'season',
          entries: [
            makeLeaderboardEntry({ value: 450, value_unit: 'xp', season_index: 0 }),
          ],
        })}
      />,
    )
    const xpRow = screen.getByTestId('leaderboard-row')
    expect(xpRow).toHaveTextContent('450 XP')
    expect(xpRow).toHaveTextContent('Spring')
    expect(xpRow).not.toHaveTextContent('Season index')
    expect(screen.getByText(/Players only/i)).toBeInTheDocument()

    rerender(
      <GameLeaderboardTable
        page={makeLeaderboardPage({
          board: 'season_xp',
          scope: 'season',
          season: null,
          entries: [makeLeaderboardEntry({ value: 10, value_unit: 'xp', season_index: 2 })],
        })}
      />,
    )
    const fallbackRow = screen.getByTestId('leaderboard-row')
    expect(fallbackRow).toHaveTextContent('Season #3')
    expect(fallbackRow).not.toHaveTextContent('Season index')
  })

  it('shows an empty state and keeps the table responsive inside an overflow container', () => {
    const { container, rerender } = render(
      <GameLeaderboardTable page={makeLeaderboardPage({ entries: [] })} />,
    )
    expect(screen.getByText(/No leaderboard entries yet/i)).toBeInTheDocument()
    expect(screen.queryAllByTestId('leaderboard-row')).toHaveLength(0)

    rerender(<GameLeaderboardTable page={makeLeaderboardPage()} />)
    const root = screen.getByTestId('game-leaderboard-table')
    expect(root).toHaveClass('min-w-0')
    const scroller = container.querySelector('.overflow-x-auto')
    expect(scroller).not.toBeNull()
    expect(within(root).getByRole('table')).toHaveClass('w-full')
  })
})
