import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ApiError } from '../../api/client'
import { makeCard } from '../../test/gamesFixtures'
import { GameCaseOpenPanel } from './GameCaseOpenPanel'

const baseProps = {
  card: makeCard(),
  qty: 1,
  onQtyChange: vi.fn(),
  vaultCents: 100_000,
  submitting: false,
  onOpen: vi.fn(),
  error: null,
  onRetry: null,
}

describe('GameCaseOpenPanel', () => {
  it('offers 1/5/10/25/50/100 presets and shows live total cost', async () => {
    const user = userEvent.setup()
    const onQtyChange = vi.fn()
    render(<GameCaseOpenPanel {...baseProps} qty={5} onQtyChange={onQtyChange} />)
    for (const preset of ['1', '5', '10', '25', '50', '100']) {
      expect(screen.getByRole('button', { name: preset })).toBeInTheDocument()
    }
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$125.00')
    await user.click(screen.getByRole('button', { name: '25' }))
    expect(onQtyChange).toHaveBeenCalledWith(25)
  })

  it('disables open when Vault funds are insufficient with a clear reason', () => {
    render(<GameCaseOpenPanel {...baseProps} qty={10} vaultCents={20_000} />)
    expect(screen.getByRole('button', { name: /Open case/i })).toBeDisabled()
    expect(screen.getByText(/Insufficient Vault balance/i)).toBeInTheDocument()
    expect(screen.getByTestId('game-total-cost')).toHaveTextContent('$250.00')
  })

  it('disables unavailable cases with the server reason', () => {
    render(
      <GameCaseOpenPanel
        {...baseProps}
        card={makeCard({ available: false, unavailable_reason: 'event' })}
      />,
    )
    expect(screen.getByRole('button', { name: /Open case/i })).toBeDisabled()
    expect(screen.getByText('Locked · Event inactive')).toBeInTheDocument()
  })

  it('shows structured errors and offers same-key retry only for ambiguous failures', async () => {
    const user = userEvent.setup()
    const onRetry = vi.fn()
    const onOpen = vi.fn()
    const { rerender } = render(
      <GameCaseOpenPanel
        {...baseProps}
        onOpen={onOpen}
        error={new ApiError(400, 'insufficient_funds', 'Not enough Vault Balance')}
      />,
    )
    expect(screen.getByText(/Not enough Vault Balance/)).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: /Retry/i })).not.toBeInTheDocument()
    rerender(
      <GameCaseOpenPanel
        {...baseProps}
        onOpen={onOpen}
        error={new ApiError(0, 'network_error', 'Cannot reach the server')}
        onRetry={onRetry}
      />,
    )
    await user.click(screen.getByRole('button', { name: /Retry/i }))
    expect(onRetry).toHaveBeenCalledTimes(1)
    await user.click(screen.getByRole('button', { name: /Open case/i }))
    expect(onOpen).toHaveBeenCalledTimes(1)
  })
})
