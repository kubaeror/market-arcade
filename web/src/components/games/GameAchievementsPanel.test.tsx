import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { GAME_NOW, makeAchievement, makeProgressionView } from '../../test/gamesFixtures'
import { formatWorldTime } from '../../lib/format'
import { GameAchievementsPanel } from './GameAchievementsPanel'

describe('GameAchievementsPanel', () => {
  it('renders twelve achievements with earned/progress/threshold states and earned time', () => {
    render(<GameAchievementsPanel view={makeProgressionView()} />)

    expect(screen.getByRole('heading', { name: 'Achievements' })).toBeInTheDocument()
    const items = screen.getAllByTestId('achievement-item')
    expect(items).toHaveLength(12)

    const earned = items[0]
    expect(earned).toHaveAttribute('data-earned', 'true')
    expect(earned).toHaveTextContent('First open')
    expect(earned).toHaveTextContent('Open your first game case.')
    expect(earned).toHaveTextContent('1 / 1')
    expect(earned).toHaveTextContent('Achievement Badge 1')
    expect(earned).toHaveTextContent('Earned')
    expect(earned).toHaveTextContent(formatWorldTime(GAME_NOW - 60_000))

    const locked = items[1]
    expect(locked).toHaveAttribute('data-earned', 'false')
    expect(locked).toHaveTextContent('Achievement 2')
    expect(locked).toHaveTextContent('50 / 100')
    expect(locked).toHaveTextContent('Not earned')
    expect(locked).not.toHaveTextContent('Titles & badges')
  })

  it('shows earned game-owned titles and badges separately from event titles without claims', () => {
    render(<GameAchievementsPanel view={makeProgressionView()} />)

    expect(screen.getByRole('heading', { name: 'Titles & badges' })).toBeInTheDocument()
    expect(screen.getByText(/separate from event titles/i)).toBeInTheDocument()
    const titles = screen.getAllByTestId('earned-title-item')
    expect(titles).toHaveLength(2)
    expect(titles[0]).toHaveTextContent('Pass Title 1')
    expect(titles[0]).toHaveTextContent('Title')
    expect(titles[0]).toHaveTextContent('Spring')
    expect(titles[0]).not.toHaveTextContent('· spring')
    expect(titles[1]).toHaveTextContent('First Opener')
    expect(titles[1]).toHaveTextContent('Badge')
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('handles missing earned titles and unearned achievement time gracefully', () => {
    const view = makeProgressionView({
      titles: [],
      achievements: [
        makeAchievement({
          earned: false,
          earned_at_ms: null,
          progress: 0,
        }),
      ],
    })
    render(<GameAchievementsPanel view={view} />)
    expect(screen.getByText(/No titles earned yet/i)).toBeInTheDocument()
    const item = screen.getByTestId('achievement-item')
    expect(item).toHaveTextContent('0 / 1')
    expect(item).toHaveTextContent('Not earned')
  })
})
