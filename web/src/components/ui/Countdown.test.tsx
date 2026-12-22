import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { Countdown } from './Countdown'

describe('Countdown', () => {
  it('formats remaining time from the caller-supplied clock and switches to the expired label', () => {
    const { rerender } = render(
      <Countdown targetMs={65_000} nowMs={0} prefix="Ends" showIcon />,
    )
    expect(screen.getByText('01:05')).toBeInTheDocument()
    expect(screen.getByText('Ends')).toBeInTheDocument()

    rerender(<Countdown targetMs={65_000} nowMs={65_000} expiredLabel="Closed" />)
    expect(screen.getByText('Closed')).toBeInTheDocument()
    expect(screen.queryByText('01:05')).not.toBeInTheDocument()
  })
})
