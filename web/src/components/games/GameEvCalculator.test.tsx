import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { makeCard } from '../../test/gamesFixtures'
import { GameEvCalculator } from './GameEvCalculator'

describe('GameEvCalculator', () => {
  it('renders reference and live server EV/RTP labels plus realization disclosure', () => {
    render(<GameEvCalculator card={makeCard()} qty={5} />)
    expect(screen.getByText('Reference EV')).toBeInTheDocument()
    expect(screen.getByText('Live EV')).toBeInTheDocument()
    expect(screen.getByText('Reference RTP')).toBeInTheDocument()
    expect(screen.getByText('Live RTP')).toBeInTheDocument()
    expect(screen.getByTestId('ev-reference-total')).toHaveTextContent('$112.50')
    expect(screen.getByTestId('ev-live-total')).toHaveTextContent('$115.00')
    expect(screen.getByText('90.00%')).toBeInTheDocument()
    expect(screen.getByText('92.00%')).toBeInTheDocument()
    expect(screen.getByText(/FVM-estimated EV/)).toBeInTheDocument()
    expect(screen.getByText(/rough realization/i)).toBeInTheDocument()
    expect(screen.getByText(/pricebook_live_listing_median_price_cents/)).toBeInTheDocument()
  })
})
