import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { FloatBadges } from './FloatBadges'

describe('FloatBadges', () => {
  it('renders accessible labels from shared badge mapping', () => {
    render(<FloatBadges badges={['min_float', 'top_0_01_pct']} tier="min_float" />)
    const badges = screen.getByTestId('float-badges')
    expect(badges).toHaveAccessibleName('Rare float: Min float, Top 0.01% of range')
    expect(badges).toHaveTextContent('Min float')
    expect(badges).toHaveTextContent('Top 0.01% of range')
  })

  it('falls back to tier and renders nothing when unavailable', () => {
    const { rerender } = render(<FloatBadges tier="top_1_pct" />)
    expect(screen.getByTestId('float-badges')).toHaveTextContent('Top 1% of range')
    rerender(<FloatBadges badges={[]} tier={null} />)
    expect(screen.queryByTestId('float-badges')).not.toBeInTheDocument()
  })
})
