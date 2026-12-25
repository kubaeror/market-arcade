import { render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { makeMission, makeProgressionView } from '../../test/gamesFixtures'
import { GameMissionsPanel } from './GameMissionsPanel'

describe('GameMissionsPanel', () => {
  it('renders five season missions with progress, reward and complete/claimed states', () => {
    render(
      <GameMissionsPanel
        view={makeProgressionView()}
        onClaimMission={() => undefined}
      />,
    )

    expect(screen.getByRole('heading', { name: 'Season missions' })).toBeInTheDocument()
    const items = screen.getAllByTestId('mission-item')
    expect(items).toHaveLength(5)

    const first = items[0]
    expect(first).toHaveTextContent('Cases opened')
    expect(first).toHaveTextContent('25 / 25')
    expect(first).toHaveTextContent('+200 XP')
    expect(first).toHaveTextContent('Mission Badge 1')
    expect(first).toHaveTextContent('Complete')
    expect(
      within(first).getByRole('button', { name: 'Claim mission Mission Badge 1' }),
    ).toBeInTheDocument()

    const second = items[1]
    expect(second).toHaveTextContent('Knife-only cases opened')
    expect(second).toHaveTextContent('1 / 3')
    expect(second).toHaveTextContent('+300 XP')
    expect(within(second).queryByRole('button')).not.toBeInTheDocument()
  })

  it('shows claimed missions without a claim button', () => {
    const view = makeProgressionView()
    view.missions = view.missions.map((mission, index) =>
      index === 0 ? makeMission({ ...mission, claimed: true }) : mission,
    )
    render(
      <GameMissionsPanel view={view} onClaimMission={() => undefined} />,
    )
    const first = screen.getAllByTestId('mission-item')[0]
    expect(first).toHaveTextContent('Claimed')
    expect(within(first).queryByRole('button')).not.toBeInTheDocument()
  })

  it('claims missions via callback and disables while pending', async () => {
    const user = userEvent.setup()
    const onClaimMission = vi.fn()
    const view = makeProgressionView()
    const { rerender } = render(
      <GameMissionsPanel view={view} onClaimMission={onClaimMission} />,
    )

    await user.click(
      screen.getByRole('button', { name: 'Claim mission Mission Badge 1' }),
    )
    expect(onClaimMission).toHaveBeenCalledWith(view.missions[0].id)

    rerender(
      <GameMissionsPanel
        view={view}
        onClaimMission={onClaimMission}
        pendingMissionId={view.missions[0].id}
        disabled
      />,
    )
    expect(
      screen.getByRole('button', { name: 'Claim mission Mission Badge 1' }),
    ).toBeDisabled()
  })

  it('renders an empty state when the season has no missions', () => {
    const view = makeProgressionView({ missions: [] })
    render(
      <GameMissionsPanel view={view} onClaimMission={() => undefined} />,
    )
    expect(screen.getByText(/No season missions/i)).toBeInTheDocument()
  })
})
