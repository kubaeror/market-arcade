import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  GAME_NOW,
  makePassTier,
  makeProgressionView,
} from '../../test/gamesFixtures'
import { GamePassPanel } from './GamePassPanel'

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => GAME_NOW,
}))

afterEach(() => {
  vi.restoreAllMocks()
})

function makeView() {
  const view = makeProgressionView()
  return {
    ...view,
    tiers: view.tiers.map((tier) =>
      tier.tier === 3 ? makePassTier({ tier: 3, unlocked: true, claimed: false }) : tier,
    ),
  }
}

describe('GamePassPanel', () => {
  it('renders server season, world countdown, XP track and claimed/unlocked/locked tiers', () => {
    render(
      <GamePassPanel
        view={makeView()}
        worldTimeMs={GAME_NOW}
        onClaimTier={() => undefined}
      />,
    )

    expect(screen.getByRole('heading', { name: 'Arcade Pass' })).toBeInTheDocument()
    expect(screen.getByText('Spring')).toBeInTheDocument()
    expect(screen.getByText(/Season #13/)).toBeInTheDocument()
    expect(screen.getByText(/Next: Summer/)).toBeInTheDocument()
    expect(screen.queryByText(/Next: summer/)).not.toBeInTheDocument()
    expect(screen.getByTestId('pass-season-countdown')).toHaveTextContent('2d 05h')
    expect(screen.getAllByText('450 XP').length).toBeGreaterThan(0)
    expect(screen.getByText(/Tier 3 of 10/)).toBeInTheDocument()

    const tiers = screen.getByRole('list', { name: /Arcade Pass tiers/i })
    expect(within(tiers).getAllByRole('listitem')).toHaveLength(10)

    const tier1 = screen.getByTestId('pass-tier-1')
    expect(tier1).toHaveAttribute('data-state', 'claimed')
    expect(tier1).toHaveTextContent('Claimed')

    const tier2 = screen.getByTestId('pass-tier-2')
    expect(tier2).toHaveAttribute('data-state', 'unlocked')
    expect(within(tier2).getByRole('button', { name: 'Claim tier 2' })).toBeEnabled()

    const tier4 = screen.getByTestId('pass-tier-4')
    expect(tier4).toHaveAttribute('data-state', 'locked')
    expect(within(tier4).queryByRole('button')).not.toBeInTheDocument()
    expect(tier4).toHaveTextContent(/700 XP/)
  })

  it('shows forfeit warning/counts and cosmetic-only copy without currency or item claims', () => {
    const { container } = render(
      <GamePassPanel
        view={makeView()}
        worldTimeMs={GAME_NOW}
        onClaimTier={() => undefined}
      />,
    )

    const warning = screen.getByTestId('forfeit-warning')
    expect(warning).toHaveTextContent(
      '2 unlocked tiers and 1 completed mission forfeit at season rollover.',
    )
    expect(warning).toHaveTextContent(/2 unlocked tiers/i)
    expect(warning).toHaveTextContent(/1 completed mission/i)
    expect(screen.getByText(/cosmetic titles and badges only/i)).toBeInTheDocument()
    expect(container.textContent).not.toMatch(/\$|cash|currency|wallet/i)
  })

  it('claims tiers via callback and disables claim buttons while pending', async () => {
    const user = userEvent.setup()
    const onClaimTier = vi.fn()
    const { rerender } = render(
      <GamePassPanel
        view={makeView()}
        worldTimeMs={GAME_NOW}
        onClaimTier={onClaimTier}
      />,
    )

    await user.click(screen.getByRole('button', { name: 'Claim tier 2' }))
    expect(onClaimTier).toHaveBeenCalledWith(2)

    rerender(
      <GamePassPanel
        view={makeView()}
        worldTimeMs={GAME_NOW}
        onClaimTier={onClaimTier}
        pendingTier={2}
        disabled
      />,
    )
    expect(screen.getByRole('button', { name: 'Claim tier 2' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Claim tier 3' })).toBeDisabled()
  })
})
