import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import type { QuietExposureView } from '../../api/types'
import { QuietExposureGauge } from './QuietExposureGauge'

function exposure(overrides: Partial<QuietExposureView> = {}): QuietExposureView {
  return {
    profile_id: 'p_1',
    exposure: 22,
    cooling_off: false,
    cooling_off_threshold: 85,
    resume_threshold: 70,
    penalty_bps: 0,
    leak_count: 0,
    last_leak_tier: null,
    ...overrides,
  }
}

describe('QuietExposureGauge', () => {
  it('renders exposure value, band description and thresholds without cooling-off', () => {
    render(<QuietExposureGauge exposure={exposure()} />)
    expect(screen.getByText('22')).toBeInTheDocument()
    expect(screen.getByText('Guarded')).toBeInTheDocument()
    expect(screen.getByText(/Cooling-off at/)).toBeInTheDocument()
    expect(screen.queryByText('Cooling-off active')).not.toBeInTheDocument()
  })

  it('shows a prominent cooling-off warning and leak penalty when active', () => {
    render(
      <QuietExposureGauge
        exposure={exposure({ exposure: 88, cooling_off: true, leak_count: 2, penalty_bps: 100 })}
      />,
    )
    expect(screen.getByText('Cooling-off')).toBeInTheDocument()
    expect(screen.getByText('Cooling-off active')).toBeInTheDocument()
    expect(screen.getByText(/resume once it falls below 70/i)).toBeInTheDocument()
    expect(screen.getByText(/margin penalty/i)).toBeInTheDocument()
    expect(screen.getByText('+1.0%')).toBeInTheDocument()
  })
})
