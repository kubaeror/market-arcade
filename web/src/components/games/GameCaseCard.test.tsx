import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import { makeCard } from '../../test/gamesFixtures'
import { GameCaseCard } from './GameCaseCard'

function renderCard(overrides: Parameters<typeof makeCard>[0] = {}, favorite = false) {
  const card = makeCard(overrides)
  render(
    <MemoryRouter>
      <GameCaseCard card={card} favorite={favorite} />
    </MemoryRouter>,
  )
  return card
}

describe('GameCaseCard', () => {
  it('renders case badges, price, top chance and detail link', () => {
    const card = renderCard()
    expect(screen.getByRole('link', { name: /Standard Alpha Case/ })).toHaveAttribute(
      'href',
      '/games/cases/gcase_0001',
    )
    expect(screen.getByText('$25.00')).toBeInTheDocument()
    expect(screen.getByText('Standard')).toBeInTheDocument()
    expect(screen.getByText('Common')).toBeInTheDocument()
    expect(screen.getByText('Mixed')).toBeInTheDocument()
    expect(screen.getByText('2.50%')).toBeInTheDocument()
    expect(screen.getByText('Reference EV')).toBeInTheDocument()
    expect(screen.getByText('$22.50')).toBeInTheDocument()
    expect(screen.queryByText(/discount/i)).not.toBeInTheDocument()
    expect(screen.getByTestId('game-case-card')).toHaveAttribute('data-case-id', card.id)
    expect(screen.getByTestId('game-case-card')).toHaveAttribute('data-layout', 'grid')
    expect(screen.getByTestId('game-case-card')).toHaveClass('games-card', 'games-card-accent')
  })

  it('shows explicit seasonal and event lock reasons from server availability', () => {
    renderCard({
      id: 'gcase_0099',
      name: 'Winter Archive Case',
      family: 'seasonal',
      season_id: 'winter',
      available: false,
      unavailable_reason: 'season',
    })
    expect(screen.getByText('Locked · Off-season rotation')).toBeInTheDocument()
    expect(screen.getByTestId('game-case-card')).toHaveAttribute('data-available', 'false')
  })

  it('shows event lock reason and event tag', () => {
    renderCard({
      id: 'gcase_0100',
      name: 'Boom Event Case',
      family: 'seasonal',
      season_id: 'spring',
      event_tag: 'boom:sticker_boom',
      available: false,
      unavailable_reason: 'event',
    })
    expect(screen.getByText('Locked · Event inactive')).toBeInTheDocument()
    expect(screen.getByText(/boom:sticker_boom/)).toBeInTheDocument()
  })

  it('merges client-side favorite marker without public payload changes', () => {
    const card = makeCard()
    expect('favorite' in card).toBe(false)
    render(
      <MemoryRouter>
        <GameCaseCard card={card} favorite />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('game-case-favorite')).toBeInTheDocument()
    expect(screen.getByTestId('game-case-card')).toHaveAttribute('data-favorite', 'true')
  })

  it('supports list layout', () => {
    renderCard({}, false)
    const card = screen.getByTestId('game-case-card')
    expect(card).toHaveAttribute('data-layout', 'grid')
  })

  it('renders the favorite toggle as a sibling outside the case link (no nested interactive controls)', async () => {
    const user = userEvent.setup()
    const onToggleFavorite = vi.fn()
    render(
      <MemoryRouter>
        <GameCaseCard
          card={makeCard()}
          favorite={false}
          onToggleFavorite={onToggleFavorite}
        />
      </MemoryRouter>,
    )
    const link = screen.getByRole('link', { name: /Standard Alpha Case/ })
    const favorite = screen.getByRole('button', {
      name: /Add Standard Alpha Case to favorites/i,
    })
    expect(link.contains(favorite)).toBe(false)
    expect(favorite.closest('a')).toBeNull()
    expect(link.querySelector('button')).toBeNull()
    await user.click(favorite)
    expect(onToggleFavorite).toHaveBeenCalledTimes(1)
  })
})
