import { act, fireEvent, render, screen, within } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  makeBattleCaseInfo,
  makeBattleOutcomeWire,
  makeBattleResult,
  makeBattleSeatResult,
  makeOutcome,
} from '../../test/gamesFixtures'
import { BattleSeatReveal } from './BattleSeatReveal'

const originalMatchMedia = window.matchMedia

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: originalMatchMedia,
  })
})

function setReducedMotion(matches: boolean) {
  Object.defineProperty(window, 'matchMedia', {
    writable: true,
    configurable: true,
    value: vi.fn((query: string) => ({
      matches: query.includes('reduce') ? matches : false,
      media: query,
      onchange: null,
      addListener: vi.fn(),
      removeListener: vi.fn(),
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  })
}

function underdogPlayerWin() {
  return makeBattleResult({
    mode: 'underdog',
    seats: [
      makeBattleSeatResult({
        outcome_value_cents: 1_000,
        outcomes: [
          makeBattleOutcomeWire({
            outcome: makeOutcome({
              item_id: 'inst_low',
              sku: 'skin-ak47-redline_ft_normal',
              estimated_value_cents: 1_000,
            }),
          }),
        ],
      }),
      makeBattleSeatResult({
        seat_index: 1,
        actor_id: 'bot_1',
        actor_kind: 'bot',
        actor_name: 'Alpha Bot',
        is_winner: false,
        outcome_value_cents: 2_000,
        outcomes: [
          makeBattleOutcomeWire({
            outcome: makeOutcome({
              item_id: 'inst_high',
              sku: 'skin-target',
              estimated_value_cents: 2_000,
            }),
          }),
        ],
      }),
    ],
    winner_seat: 0,
    player_outcome_value_cents: 3_000,
    total_outcome_value_cents: 3_000,
    player_net_cents: 500,
    message: 'Alice won the Underdog case battle',
  })
}

describe('BattleSeatReveal', () => {
  it('reveals rounds, seat totals and mode-aware winner immediately under reduced motion', () => {
    setReducedMotion(true)
    render(<BattleSeatReveal result={underdogPlayerWin()} />)

    const panel = screen.getByTestId('battle-seat-reveal')
    expect(panel).toHaveTextContent(/resolves instantly/i)
    expect(panel).toHaveTextContent(/independent random draws/i)
    expect(panel).toHaveTextContent(/no predetermined winner/i)
    expect(panel).not.toHaveTextContent(/waiting for|room code|pending room/i)

    const rounds = screen.getAllByTestId('battle-reveal-round')
    expect(rounds).toHaveLength(1)
    expect(rounds[0]).toHaveTextContent('Round 1 · Standard Alpha Case')

    const cells = screen.getAllByTestId('battle-reveal-cell')
    expect(cells).toHaveLength(2)
    expect(cells[0]).toHaveAttribute('data-seat', '0')
    expect(cells[0]).toHaveTextContent('Alice')
    expect(cells[0]).toHaveAttribute('data-revealed', 'true')
    expect(cells[0]).toHaveAttribute('data-winner', 'true')
    expect(cells[0]).toHaveClass('games-reveal-cell')
    expect(cells[0].querySelector('.games-winner-crown')).not.toBeNull()
    expect(cells[1]).toHaveAttribute('data-seat', '1')
    expect(cells[1]).toHaveAttribute('data-winner', 'false')
    expect(cells[1]).toHaveTextContent('Alpha Bot')
    expect(screen.queryAllByTestId('battle-reveal-pending')).toHaveLength(0)
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(2)

    const totals = screen.getAllByTestId('battle-seat-total')
    expect(totals).toHaveLength(2)
    expect(totals[0]).toHaveAttribute('data-winner', 'true')
    expect(totals[1]).toHaveAttribute('data-winner', 'false')
    expect(totals[0]).toHaveTextContent('$10.00')
    expect(totals[1]).toHaveTextContent('$20.00')

    const summary = screen.getByTestId('battle-winner-summary')
    expect(summary).toHaveClass('games-winner-banner')
    expect(summary).toHaveTextContent(/Lowest total wins/i)
    expect(summary).toHaveTextContent('Seat 0 · Alice')
    expect(summary).toHaveTextContent(/winner takes all items/i)
    expect(summary).toHaveTextContent(/mode does not change odds or fees/i)
    expect(summary).toHaveTextContent(/ties resolved by comparator\/list then uniform draw/i)
    expect(summary).toHaveTextContent(/you won all 2 items/i)
    expect(summary).toHaveTextContent('+$5.00')
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('reveals in chunks, is skippable and explains ties and highest mode', () => {
    setReducedMotion(false)
    vi.useFakeTimers()
    const result = makeBattleResult({
      case_ids: ['gcase_0001', 'gcase_0002'],
      case_cards: [
        makeBattleCaseInfo(),
        makeBattleCaseInfo({ id: 'gcase_0002', name: 'Second Case', price_cents: 1_000 }),
      ],
      seats: [
        makeBattleSeatResult({
          outcomes: [
            makeBattleOutcomeWire({ case_index: 0 }),
            makeBattleOutcomeWire({
              case_index: 1,
              outcome: makeOutcome({
                item_id: 'inst_p2',
                sku: 'skin-target',
                estimated_value_cents: 1_500,
              }),
            }),
          ],
          outcome_value_cents: 3_500,
        }),
        makeBattleSeatResult({
          seat_index: 1,
          actor_id: 'bot_1',
          actor_kind: 'bot',
          actor_name: 'Alpha Bot',
          is_winner: false,
          outcomes: [
            makeBattleOutcomeWire({
              case_index: 0,
              outcome: makeOutcome({ item_id: 'inst_b1', sku: 'skin-target' }),
            }),
            makeBattleOutcomeWire({
              case_index: 1,
              outcome: makeOutcome({
                item_id: 'inst_b2',
                sku: 'skin-ak47-redline_ft_normal',
                estimated_value_cents: 1_500,
              }),
            }),
          ],
          outcome_value_cents: 3_500,
        }),
      ],
      winner_seat: 0,
      tie_break: { tied_seats: [0, 1], roll_bps: 0, winner_seat: 0 },
      player_outcome_value_cents: 7_000,
      total_outcome_value_cents: 7_000,
      player_net_cents: 4_500,
    })
    render(<BattleSeatReveal result={result} />)

    const panel = screen.getByTestId('battle-seat-reveal')
    expect(panel).toHaveAttribute('aria-busy', 'true')
    expect(screen.queryAllByTestId('game-outcome')).toHaveLength(0)
    expect(screen.queryByTestId('battle-winner-summary')).not.toBeInTheDocument()
    const pendingCells = screen.getAllByTestId('battle-reveal-pending')
    expect(pendingCells).toHaveLength(4)
    for (const pending of pendingCells) {
      expect(pending).toHaveClass('games-reveal-pending')
    }
    for (const cell of screen.getAllByTestId('battle-reveal-cell')) {
      expect(cell).toHaveAttribute('data-revealed', 'false')
      expect(cell).toHaveAttribute('data-winner', 'false')
      expect(cell.querySelector('.games-winner-crown')).toBeNull()
    }

    act(() => {
      vi.advanceTimersByTime(650)
    })
    expect(screen.getAllByTestId('game-outcome').length).toBeGreaterThan(0)
    expect(screen.getAllByTestId('game-outcome').length).toBeLessThan(4)
    expect(screen.queryByTestId('battle-winner-summary')).not.toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: /Skip reveal/i }))
    expect(screen.getAllByTestId('game-outcome')).toHaveLength(4)
    expect(screen.getAllByTestId('battle-reveal-round')).toHaveLength(2)
    expect(screen.queryAllByTestId('battle-reveal-pending')).toHaveLength(0)
    for (const cell of screen.getAllByTestId('battle-reveal-cell')) {
      expect(cell).toHaveAttribute('data-revealed', 'true')
    }
    const winnerCells = screen
      .getAllByTestId('battle-reveal-cell')
      .filter((cell) => cell.getAttribute('data-winner') === 'true')
    expect(winnerCells).toHaveLength(2)
    for (const cell of winnerCells) {
      expect(cell.querySelector('.games-winner-crown')).not.toBeNull()
    }
    const summary = screen.getByTestId('battle-winner-summary')
    expect(summary).toHaveClass('games-winner-banner')
    expect(summary).toHaveTextContent(/Highest total wins/i)
    expect(summary).toHaveTextContent('Seat 0 · Alice')
    expect(summary).toHaveTextContent(/Tie break/i)
    expect(summary).toHaveTextContent(/seats 0, 1/i)
    expect(summary).toHaveTextContent(/uniform draw roll 0/i)
    expect(panel).toHaveAttribute('aria-busy', 'false')
  })

  it('auto-completes chunked reveal through all outcomes without skipping', () => {
    setReducedMotion(false)
    vi.useFakeTimers()
    const result = makeBattleResult({
      case_ids: ['gcase_0001', 'gcase_0002'],
      case_cards: [
        makeBattleCaseInfo(),
        makeBattleCaseInfo({ id: 'gcase_0002', name: 'Second Case', price_cents: 1_000 }),
      ],
      seats: [
        makeBattleSeatResult({
          outcomes: [
            makeBattleOutcomeWire({ case_index: 0 }),
            makeBattleOutcomeWire({
              case_index: 1,
              outcome: makeOutcome({ item_id: 'inst_p2', sku: 'skin-target' }),
            }),
          ],
        }),
        makeBattleSeatResult({
          seat_index: 1,
          actor_id: 'bot_1',
          actor_kind: 'bot',
          actor_name: 'Alpha Bot',
          is_winner: false,
          outcomes: [
            makeBattleOutcomeWire({
              case_index: 0,
              outcome: makeOutcome({ item_id: 'inst_b1', sku: 'skin-target' }),
            }),
            makeBattleOutcomeWire({
              case_index: 1,
              outcome: makeOutcome({
                item_id: 'inst_b2',
                sku: 'skin-ak47-redline_ft_normal',
              }),
            }),
          ],
        }),
      ],
      winner_seat: 0,
      player_outcome_value_cents: 6_000,
      total_outcome_value_cents: 6_000,
      player_net_cents: 3_500,
    })
    render(<BattleSeatReveal result={result} />)

    const panel = screen.getByTestId('battle-seat-reveal')
    expect(panel).toHaveAttribute('aria-busy', 'true')
    expect(screen.queryAllByTestId('game-outcome')).toHaveLength(0)

    for (let done = 1; done <= 4; done += 1) {
      act(() => {
        vi.advanceTimersByTime(650)
      })
      expect(screen.getAllByTestId('game-outcome')).toHaveLength(done)
      if (done < 4) {
        expect(panel).toHaveAttribute('aria-busy', 'true')
        expect(screen.queryByTestId('battle-winner-summary')).not.toBeInTheDocument()
      }
    }

    expect(panel).toHaveAttribute('aria-busy', 'false')
    expect(screen.getByTestId('battle-winner-summary')).toHaveTextContent(
      /Highest total wins/i,
    )
    expect(screen.queryByRole('button', { name: /Skip reveal/i })).not.toBeInTheDocument()
  })

  it('shows the losing player state without claiming result actions', () => {
    setReducedMotion(true)
    const result = makeBattleResult({
      seats: [
        makeBattleSeatResult({ is_winner: false, outcome_value_cents: 1_000 }),
        makeBattleSeatResult({
          seat_index: 1,
          actor_id: 'bot_1',
          actor_kind: 'bot',
          actor_name: 'Alpha Bot',
          is_winner: true,
          outcome_value_cents: 2_000,
        }),
      ],
      winner_seat: 1,
      player_outcome_value_cents: 0,
      total_outcome_value_cents: 3_000,
      player_net_cents: -2_500,
    })
    render(<BattleSeatReveal result={result} />)
    const summary = screen.getByTestId('battle-winner-summary')
    expect(summary).toHaveClass('games-winner-banner')
    expect(summary).toHaveTextContent('Seat 1 · Alpha Bot')
    expect(screen.getAllByTestId('battle-seat-total')[0]).toHaveAttribute('data-winner', 'false')
    expect(screen.getAllByTestId('battle-seat-total')[1]).toHaveAttribute('data-winner', 'true')
    expect(summary).toHaveTextContent(/-\$25\.00/)
    expect(summary).toHaveTextContent(/minted to the winner/i)
    expect(within(summary).queryByText(/you won/i)).not.toBeInTheDocument()
  })
})
