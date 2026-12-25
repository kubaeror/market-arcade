import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { CardActionBar, CardBadgeSet, DiscountBadge, PedigreeBadge, PriceBlock, PromoBadge } from './CardParts'

describe('shared card parts', () => {
  it('stacks promo/discount and pedigree badges in the shared order', () => {
    const { rerender } = render(<CardBadgeSet discountBps={1_250} provenanceEligible pedigreeIcon />)
    const root = document.body
    expect(root).toHaveTextContent('-13%')
    expect(root).toHaveTextContent('Pedigree')
    rerender(<CardBadgeSet promoBps={500} provenanceEligible={false} />)
    expect(screen.getByText('-5%')).toBeInTheDocument()
    rerender(<CardBadgeSet promoBps={null} discountBps={-100} provenanceEligible={false} />)
    expect(root).not.toHaveTextContent('-10%')
  })

  it('renders shared discount/pedigree badges with accessible labels', () => {
    render(
      <div>
        <DiscountBadge bps={500} />
        <PromoBadge bps={1_100} />
        <PedigreeBadge withIcon />
      </div>,
    )
    expect(screen.getByText('-5%')).toBeInTheDocument()
    expect(screen.getByText('-11%')).toBeInTheDocument()
    expect(screen.getByText('Pedigree')).toBeInTheDocument()
  })

  it('PriceBlock renders below-Steam and over-Steam lines with the Steam reference', () => {
    const { rerender } = render(
      <PriceBlock
        price="$95.00"
        below
        discountBps={500}
        referencePriceCents={10_000}
        showSteamLine
      />,
    )
    expect(screen.getByText('$95.00')).toBeInTheDocument()
    expect(screen.getByText(/Below Steam · -5\.0%/)).toBeInTheDocument()
    expect(screen.getByText('Steam $100.00')).toBeInTheDocument()
    rerender(
      <PriceBlock
        price="$110.00"
        above
        referenceDiffers
        discountBps={-1_000}
        referencePriceCents={10_000}
        showSteamLine
      />,
    )
    expect(screen.getByText(/10\.0% over Steam/)).toBeInTheDocument()
  })

  it('CardActionBar is a shared horizontal action wrapper', () => {
    render(
      <CardActionBar>
        <button type="button">Buy</button>
        <button type="button">Cart</button>
      </CardActionBar>,
    )
    const buy = screen.getByRole('button', { name: 'Buy' })
    expect(buy.parentElement?.className).toContain('flex')
    expect(buy.parentElement).toHaveTextContent('Cart')
  })
})
