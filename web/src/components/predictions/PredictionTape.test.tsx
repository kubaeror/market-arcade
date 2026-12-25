import { render, screen } from '@testing-library/react'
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
})
