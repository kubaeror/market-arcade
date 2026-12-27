import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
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

  it('groups 53x skin A and 50x skin B into real-name cards with counts, float ranges and total value', async () => {
    const outcomes = [
      ...Array.from({ length: 53 }, (_, index) =>
        makeOutcome({
          item_id: `inst_a_${index}`,
          sku: 'skin-ak47-redline_ft_normal',
          display_name: 'AK-47 | Redline (Field-Tested)',
          estimated_value_cents: 2_000,
          float_micro: 100_000 + index * 1_000,
          roll_bps: 100 + index,
        }),
      ),
      ...Array.from({ length: 50 }, (_, index) =>
        makeOutcome({
          item_id: `inst_b_${index}`,
          sku: 'skin-awp-asiimov_ft_normal',
          display_name: 'AWP | Asiimov (Field-Tested)',
          estimated_value_cents: 6_000,
          float_micro: 200_000 + index * 1_000,
          roll_bps: 500 + index,
        }),
      ),
    ]
    const groupedLookup = new Map([
      ...lookup,
      ['skin-awp-asiimov_ft_normal', { name: 'AWP | Asiimov (Field-Tested)', image: 'asiimov.png' }],
    ])
    render(
      <GameOutcomeGrid
        outcomes={outcomes}
        lookup={groupedLookup}
        revealedCount={outcomes.length}
      />,
    )
    const groups = screen.getAllByTestId('game-outcome-group')
    expect(groups).toHaveLength(2)
    expect(groups[0]).toHaveAttribute('data-sku', 'skin-ak47-redline_ft_normal')
    expect(groups[0]).toHaveTextContent('AK-47 | Redline (Field-Tested) ×53')
    expect(groups[0]).toHaveTextContent(/float 0\.1000.*0\.1520/)
    expect(groups[0]).toHaveTextContent('$1,060.00')
    expect(groups[0]).not.toHaveTextContent('skin-ak47-redline_ft_normal')
    expect(groups[1]).toHaveTextContent('AWP | Asiimov (Field-Tested) ×50')
    expect(groups[1]).toHaveTextContent(/float 0\.2000.*0\.2490/)
    expect(groups[1]).toHaveTextContent('$3,000.00')
    expect(screen.queryByTestId('game-outcome')).not.toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(within(groups[0]).getByRole('button', { name: /show details/i }))
    const details = within(groups[0]).getAllByTestId('game-outcome-detail')
    expect(details).toHaveLength(53)
    expect(details[0]).toHaveTextContent('AK-47 | Redline (Field-Tested)')
    expect(details[0]).toHaveAttribute('data-item-id', 'inst_a_0')
    expect(within(groups[0]).getByRole('button', { name: /hide details/i })).toBeInTheDocument()
  })

  it('reveals grouped cards progressively and expands individual outcomes', async () => {
    const outcomes = [
      makeOutcome({ item_id: 'a1', sku: 'skin-a', display_name: 'Skin A', float_micro: 100_000 }),
      makeOutcome({ item_id: 'a2', sku: 'skin-a', display_name: 'Skin A', float_micro: 150_000 }),
      makeOutcome({ item_id: 'b1', sku: 'skin-b', display_name: 'Skin B', float_micro: 200_000 }),
    ]
    const { rerender } = render(<GameOutcomeGrid outcomes={outcomes} revealedCount={2} />)
    let groups = screen.getAllByTestId('game-outcome-group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toHaveTextContent('Skin A ×2')
    expect(screen.getByRole('status')).toHaveTextContent(/1 more outcome pending reveal/)

    rerender(<GameOutcomeGrid outcomes={outcomes} revealedCount={3} />)
    groups = screen.getAllByTestId('game-outcome-group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toHaveTextContent('Skin A ×2')
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(1)
    expect(screen.getAllByTestId('game-outcome')[0]).toHaveTextContent('Skin B')
    expect(screen.queryByRole('status')).not.toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(within(groups[0]).getByRole('button', { name: /show details/i }))
    const details = within(groups[0]).getAllByTestId('game-outcome-detail')
    expect(details).toHaveLength(2)
    expect(details[0]).toHaveTextContent('0.1000')
    expect(details[1]).toHaveTextContent('0.1500')
    expect(within(groups[0]).queryByText('skin-a')).not.toBeInTheDocument()
  })

  it('keeps the single-outcome old path ungrouped', () => {
    render(<GameOutcomeGrid outcomes={[makeOutcome()]} lookup={lookup} />)
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(1)
    expect(screen.queryByTestId('game-outcome-group')).not.toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /show details/i })).not.toBeInTheDocument()
  })
})
