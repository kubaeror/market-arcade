import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { CreditHistoryEntry } from '../../api/types'
import { CreditHistoryPanel } from './CreditHistoryPanel'

const entry: CreditHistoryEntry = {
  id: 1,
  at_ms: Date.UTC(2026, 0, 12, 14, 35),
  kind: 'borrow',
  amount_cents: 12_500,
  ltv_bps: 4_200,
  loan_id: 'loan_000001',
  note: 'Opened loan',
}

describe('CreditHistoryPanel', () => {
  it('shows world time and a compact secondary loan reference instead of raw ids', () => {
    render(<CreditHistoryPanel entries={[entry]} />)
    expect(screen.getByText('Mon, 12 Jan · 14:35')).toBeInTheDocument()
    expect(screen.queryByText('loan_000001')).not.toBeInTheDocument()
    expect(screen.getByTitle('loan_000001')).toHaveTextContent('#000001')
    expect(screen.getByText('$125.00')).toBeInTheDocument()
  })
})
