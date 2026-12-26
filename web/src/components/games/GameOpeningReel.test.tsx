import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { makeOutcome } from '../../test/gamesFixtures'
import { GameOpeningReel } from './GameOpeningReel'

const lookup = new Map([
  ['skin-ak47-redline_ft_normal', { name: 'AK-47 | Redline', image: 'redline.png' }],
])

const outcomes = [
  makeOutcome(),
  makeOutcome({
    item_id: 'inst_2',
    sku: 'skin-mystery_fn_normal',
    estimated_value_cents: 9_999,
    roll_bps: 9_900,
  }),
]

describe('GameOpeningReel', () => {
  it('renders only actual revealed outcomes hidden from the accessibility tree', () => {
    render(<GameOpeningReel outcomes={outcomes} lookup={lookup} revealedCount={1} />)
    const stage = screen.getByTestId('game-opening-reel')
    expect(stage).toHaveAttribute('aria-hidden', 'true')
    expect(stage).toHaveAttribute('data-animated', 'false')
    expect(stage).toHaveAttribute('data-revealed-count', '1')
    expect(screen.getByTestId('game-opening-reel-track')).toHaveClass('games-reel-track')
    expect(screen.getByTestId('game-opening-reel-track')).not.toHaveClass(
      'games-reel-track-settle',
    )
    const cards = screen.getAllByTestId('game-opening-reel-card')
    expect(cards).toHaveLength(1)
    expect(cards[0]).toHaveAttribute('aria-hidden', 'true')
    expect(cards[0]).toHaveAttribute('data-sku', 'skin-ak47-redline_ft_normal')
    expect(cards[0]).toHaveTextContent('AK-47 | Redline')
    expect(cards[0]).not.toHaveClass('games-reel-card-settle')
    expect(screen.queryByText(/mystery/i)).not.toBeInTheDocument()
  })

  it('adds CSS settle classes only when animated and renders all final outcomes otherwise', () => {
    const { rerender } = render(
      <GameOpeningReel outcomes={outcomes} lookup={lookup} animated />,
    )
    expect(screen.getByTestId('game-opening-reel')).toHaveAttribute('data-animated', 'true')
    expect(screen.getByTestId('game-opening-reel-track')).toHaveClass(
      'games-reel-track-settle',
      'motion-reduce:animate-none',
    )
    for (const card of screen.getAllByTestId('game-opening-reel-card')) {
      expect(card).toHaveClass('games-reel-card-settle', 'motion-reduce:animate-none')
    }

    rerender(<GameOpeningReel outcomes={outcomes} lookup={lookup} animated={false} />)
    expect(screen.getByTestId('game-opening-reel')).toHaveAttribute('data-animated', 'false')
    expect(screen.getByTestId('game-opening-reel-track')).not.toHaveClass(
      'games-reel-track-settle',
    )
    const finalCards = screen.getAllByTestId('game-opening-reel-card')
    expect(finalCards).toHaveLength(2)
    expect(finalCards.map((node) => node.getAttribute('data-sku'))).toEqual(
      outcomes.map((outcome) => outcome.sku),
    )
    for (const card of finalCards) {
      expect(card).not.toHaveClass('games-reel-card-settle')
    }
  })

  it('renders nothing when there are no outcomes', () => {
    const { container } = render(<GameOpeningReel outcomes={[]} />)
    expect(container).toBeEmptyDOMElement()
  })
})
