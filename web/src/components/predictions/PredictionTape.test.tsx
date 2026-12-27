import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { PredictionTapeEntry } from '../../api/types'
import { PredictionTapeList } from './PredictionTape'

const entry: PredictionTapeEntry = {
  id: 7,
  at_ms: Date.UTC(2026, 0, 12, 14, 35),
  market_id: 'pred_0001',
  actor_id: 'p_0002',
  kind: 'trade',
  side: 'yes',
  action: 'buy',
  shares_micro: 1_000_000,
  amount_cents: 620,
  fee_cents: 6,
  price_cents: 62,
  price_yes_cents: 62,
  outcome: null,
  note: '',
}

describe('PredictionTapeList', () => {
  it('links by market question and resolves actor names without raw ids as primary copy', () => {
    render(
      <MemoryRouter>
        <PredictionTapeList
          entries={[entry]}
          marketQuestions={new Map([['pred_0001', 'Will intake reopen before close?']])}
        />
      </MemoryRouter>,
    )
    const link = screen.getByRole('link', { name: 'Will intake reopen before close?' })
    expect(link).toHaveAttribute('href', '/predictions/pred_0001')
    expect(screen.queryByRole('link', { name: 'pred_0001' })).not.toBeInTheDocument()
    expect(screen.getByText(/Trader/)).toBeInTheDocument()
    expect(screen.queryByText(/p_0002/)).not.toBeInTheDocument()
  })

  it('windows long prediction tape history with accessible load-more controls', async () => {
    const user = userEvent.setup()
    const entries = Array.from({ length: 40 }, (_, index) => ({
      ...entry,
      id: index + 1,
      market_id: `pred_${String(index + 1).padStart(4, '0')}`,
    }))
    render(
      <MemoryRouter>
        <PredictionTapeList entries={entries} />
      </MemoryRouter>,
    )
    expect(screen.getAllByRole('listitem')).toHaveLength(30)
    expect(screen.getByText('Showing 30 of 40 entries · 10 remaining')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Show more prediction tape' }))
    expect(screen.getAllByRole('listitem')).toHaveLength(40)
    expect(
      screen.queryByRole('button', { name: 'Show more prediction tape' }),
    ).not.toBeInTheDocument()
  })
})
