import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { BattleMode } from '../../api/games'
import { BattleModeSelector } from './BattleModeSelector'

function Harness({
  initialMode = 'highest',
  initialOpponents = 1,
  onModeChange,
  onOpponentsChange,
}: {
  initialMode?: BattleMode
  initialOpponents?: number
  onModeChange?: (mode: BattleMode) => void
  onOpponentsChange?: (opponents: number) => void
}) {
  const [mode, setMode] = useState<BattleMode>(initialMode)
  const [opponents, setOpponents] = useState(initialOpponents)
  return (
    <BattleModeSelector
      mode={mode}
      opponents={opponents}
      onModeChange={(next) => {
        setMode(next)
        onModeChange?.(next)
      }}
      onOpponentsChange={(next) => {
        setOpponents(next)
        onOpponentsChange?.(next)
      }}
    />
  )
}

describe('BattleModeSelector', () => {
  it('modeSelectorExplainsHighestUnderdogAndSameOddsFees', async () => {
    const user = userEvent.setup()
    const onModeChange = vi.fn()
    const onOpponentsChange = vi.fn()
    render(
      <Harness
        onModeChange={onModeChange}
        onOpponentsChange={onOpponentsChange}
      />,
    )

    const highest = screen.getByRole('button', { name: /^Highest/i })
    const underdog = screen.getByRole('button', { name: /^Underdog/i })
    expect(highest).toHaveAttribute('aria-pressed', 'true')
    expect(underdog).toHaveAttribute('aria-pressed', 'false')

    const selector = screen.getByTestId('battle-mode-selector')
    expect(selector).toHaveTextContent(/highest total wins/i)
    expect(selector).toHaveTextContent(/mode does not change odds or fees/i)
    expect(selector).toHaveTextContent(/winner takes all items/i)
    expect(selector).toHaveTextContent(
      /ties resolved by comparator\/list then uniform draw/i,
    )
    expect(selector).toHaveTextContent(/independent random draws/i)
    expect(selector).toHaveTextContent(/no predetermined winner/i)

    await user.click(underdog)
    expect(onModeChange).toHaveBeenCalledWith('underdog')
    expect(underdog).toHaveAttribute('aria-pressed', 'true')
    expect(selector).toHaveTextContent(/lowest total wins/i)
    expect(selector).not.toHaveTextContent(/highest total wins/i)
    expect(selector).toHaveTextContent(/mode does not change odds or fees/i)

    await user.click(highest)
    expect(onModeChange).toHaveBeenLastCalledWith('highest')

    expect(screen.getByRole('button', { name: /^1v1/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(screen.getByRole('button', { name: /^3-way/i }))
    expect(onOpponentsChange).toHaveBeenCalledWith(2)
    expect(screen.getByRole('button', { name: /^3-way/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await user.click(screen.getByRole('button', { name: /^4-way/i }))
    expect(onOpponentsChange).toHaveBeenLastCalledWith(3)
    expect(screen.getByRole('button', { name: /^4-way/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('disables controls when locked', () => {
    render(
      <BattleModeSelector
        mode="highest"
        opponents={1}
        onModeChange={() => {}}
        onOpponentsChange={() => {}}
        disabled
      />,
    )
    expect(screen.getByRole('button', { name: /^Highest/i })).toBeDisabled()
    expect(screen.getByRole('button', { name: /^Underdog/i })).toBeDisabled()
    expect(screen.getByRole('button', { name: /^1v1/i })).toBeDisabled()
    expect(screen.getByRole('button', { name: /^3-way/i })).toBeDisabled()
    expect(screen.getByRole('button', { name: /^4-way/i })).toBeDisabled()
  })
})
