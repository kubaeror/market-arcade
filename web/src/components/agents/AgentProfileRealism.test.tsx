import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { AgentProfileRealism } from './AgentProfileRealism'

describe('AgentProfileRealism', () => {
  it('renders sponsor contracts with USD cents formatting and analyst track record', () => {
    render(
      <AgentProfileRealism
        sponsorships={[
          {
            id: 'sponsor_000001',
            sponsor_label: 'External sector',
            recipient_label: 'Aurora Capital',
            kind: 'league_prize',
            amount_cents: 12500,
            payments_total: 1,
            payments_made: 1,
            total_paid_cents: 12500,
            started_at_ms: 1_700_006_400_000,
            next_payment_at_ms: 1_700_006_500_000,
            ends_at_ms: 1_700_006_500_000,
            status: 'completed',
          },
        ]}
        trackRecord={{
          firm_id: 'analyst_1',
          name: 'Mara Research',
          issued: 4,
          updates: 1,
          evaluated: 3,
          correct: 2,
          accuracy_bps: 6667,
          score_bps: 7200,
          bias_bps: -150,
          last_evaluated_tick: 12,
        }}
      />,
    )
    expect(screen.getByText('External sector → Aurora Capital')).toBeInTheDocument()
    expect(screen.getByText('$125.00 × 1 installments · $125.00 paid · Completed')).toBeInTheDocument()
    expect(screen.getByText('Analyst forecast track record')).toBeInTheDocument()
    expect(screen.getByText('66.7%')).toBeInTheDocument()
    expect(screen.getByText('72.0%')).toBeInTheDocument()
  })

  it('renders nothing when no realism data exists', () => {
    const { container } = render(<AgentProfileRealism />)
    expect(container).toBeEmptyDOMElement()
  })
})
