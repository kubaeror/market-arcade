import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { makeOutcome } from '../../test/gamesFixtures'
import { GameOutcomeGrid } from './GameOutcomeGrid'

const lookup = new Map([
  ['skin-ak47-redline_ft_normal', { name: 'AK-47 | Redline', image: 'redline.png' }],
])

describe('GameOutcomeGrid', () => {
  it('resolves names/images via lookup with SKU fallback and respects reveal count', () => {
    const outcomes = [
      makeOutcome(),
      makeOutcome({
        item_id: 'inst_2',
        sku: 'skin-mystery_fn_normal',
        estimated_value_cents: 9_999,
        roll_bps: 9_900,
        float_micro: null,
        pattern_tier: null,
        pattern_seed: null,
      }),
    ]
    const { rerender } = render(
      <GameOutcomeGrid outcomes={outcomes} lookup={lookup} revealedCount={1} />,
    )
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(1)
    expect(screen.getByText('AK-47 | Redline')).toBeInTheDocument()
    expect(screen.getByText('$20.00')).toBeInTheDocument()
    expect(screen.getByTestId('game-outcome')).toHaveAttribute('data-roll-bps', '4200')
    expect(screen.getByText(/1 more outcome/i)).toBeInTheDocument()

    rerender(<GameOutcomeGrid outcomes={outcomes} lookup={lookup} revealedCount={2} />)
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)
    expect(screen.getByText('Mystery (Factory New)')).toBeInTheDocument()
    expect(screen.getByText('$99.99')).toBeInTheDocument()
    expect(screen.getAllByTestId('game-outcome')[1]).toHaveAttribute(
      'data-sku',
      'skin-mystery_fn_normal',
    )
  })

  it('prefers the payload catalog display_name over SKU fallback', () => {
    render(
      <GameOutcomeGrid
        outcomes={[
          makeOutcome({
            sku: 'crate-4669_stack',
            display_name: 'CS20 Case',
            estimated_value_cents: 1_900,
          }),
        ]}
      />,
    )
    expect(screen.getByText('CS20 Case')).toBeInTheDocument()
    expect(screen.queryByText(/Container #4669/)).not.toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
  })
})
