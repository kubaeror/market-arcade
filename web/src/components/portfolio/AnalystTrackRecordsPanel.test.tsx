import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { AnalystTrackRecordsPanel } from './AnalystTrackRecordsPanel'

describe('AnalystTrackRecordsPanel', () => {
  it('renders public analyst records, metrics badge and rumor cycles', () => {
    render(
      <AnalystTrackRecordsPanel
        enabled
        records={[
          {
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
          },
        ]}
        metrics={{
          pending: 1,
          tracked_firms: 1,
          total_issued: 4,
          total_updates: 1,
          total_evaluated: 3,
          total_correct: 2,
          aggregate_score_bps: 7200,
          aggregate_bias_bps: -150,
        }}
        rumorCycles={[
          {
            id: 'rumor_cycle_000001',
            rumor_id: 'rumor_000001',
            analyst_id: 'analyst_1',
            template_id: 'rumor_balance_change',
            topic: 'balance_change',
            target_sku: 'crate-4090_stack',
            credibility_bps: 800,
            status: 'confirmed',
            opened_at_ms: 1_700_006_400_000,
            resolves_at_ms: 1_700_007_400_000,
            resolved_at_ms: 1_700_007_400_000,
            outcome_bps: 400,
          },
        ]}
      />,
    )
    expect(screen.getByText('Analyst track records & rumor cycles')).toBeInTheDocument()
    expect(screen.getByText('Mara Research')).toBeInTheDocument()
    expect(screen.getByText('66.7%')).toBeInTheDocument()
    expect(screen.getByText('Recent rumor cycles')).toBeInTheDocument()
    expect(screen.getByText('Balance change')).toBeInTheDocument()
    expect(screen.getByText(/Confirmed/)).toBeInTheDocument()
  })

  it('renders nothing when disabled', () => {
    const { container } = render(
      <AnalystTrackRecordsPanel enabled={false} records={[]} rumorCycles={[]} />,
    )
    expect(container).toBeEmptyDOMElement()
  })
})
