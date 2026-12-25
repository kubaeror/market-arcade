import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { makeDropEntries } from '../../test/gamesFixtures'
import { GameCaseOddsTable } from './GameCaseOddsTable'

describe('GameCaseOddsTable', () => {
  it('renders explicit drop table entries, values, images and the 100% odds sum', () => {
    render(<GameCaseOddsTable entries={makeDropEntries()} />)
    expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(screen.getByText('AWP | Dragon Lore')).toBeInTheDocument()
    expect(screen.getByText('97.50%')).toBeInTheDocument()
    expect(screen.getByText('2.50%')).toBeInTheDocument()
    expect(screen.getByText('Top tier')).toBeInTheDocument()
    expect(screen.getByTestId('game-odds-total')).toHaveTextContent('100.00%')
    const images = screen.getAllByRole('img')
    expect(images.some((img) => img.getAttribute('src')?.includes('skin-ak47-redline.png'))).toBe(
      true,
    )
  })

  it('uses SKU fallback names and lookup overrides when catalog metadata is missing', () => {
    render(
      <GameCaseOddsTable
        entries={[
          {
            ...makeDropEntries()[0],
            name: 'skin-mystery_fn_normal',
            image: '',
            sku: 'skin-mystery_fn_normal',
          },
        ]}
        lookup={new Map([['skin-mystery_fn_normal', { name: 'Lookup Name', image: 'lookup.png' }]])}
      />,
    )
    expect(screen.getByText('Lookup Name')).toBeInTheDocument()
  })
})
