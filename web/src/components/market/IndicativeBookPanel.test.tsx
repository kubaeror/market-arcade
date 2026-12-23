import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import type { IndicativeBook } from '../../api/types'
import { IndicativeBookPanel } from './IndicativeBookPanel'

const book: IndicativeBook = {
  sku: 'skin-x_fn_normal',
  executable: false,
  source: 'indicative_market_maker',
  mid_cents: 10_000,
  spread_bps: 90,
  confidence: 'heuristic',
  liquidity_tier: 'medium',
  supply_tier: 'thin',
  levels: [
    { side: 'bid', level: 1, price_cents: 9_955, qty: 8 },
    { side: 'bid', level: 2, price_cents: 9_895, qty: 5 },
    { side: 'bid', level: 3, price_cents: 9_835, qty: 3 },
    { side: 'ask', level: 1, price_cents: 10_045, qty: 8 },
    { side: 'ask', level: 2, price_cents: 10_105, qty: 5 },
    { side: 'ask', level: 3, price_cents: 10_165, qty: 3 },
  ],
}

describe('IndicativeBookPanel', () => {
  it('renders a display-only indicative ladder with mid, spread, badges and no actions', () => {
    render(<IndicativeBookPanel book={book} />)

    expect(
      screen.getByRole('heading', {
        name: 'Indicative Market Maker depth (display only — not executable)',
      }),
    ).toBeInTheDocument()
    expect(screen.getByText('$100.00')).toBeInTheDocument()
    expect(screen.getByText('0.90%')).toBeInTheDocument()
    expect(screen.getByText('Heuristic ref')).toBeInTheDocument()
    expect(screen.getByText('medium liquidity')).toBeInTheDocument()
    expect(screen.getByText('thin supply')).toBeInTheDocument()
    expect(screen.getByText('indicative_market_maker')).toBeInTheDocument()
    expect(screen.getAllByText('$99.55').length).toBeGreaterThan(0)
    expect(screen.getAllByText('$100.45').length).toBeGreaterThan(0)
    expect(
      screen.getByText(/Display only — not executable\. These synthetic levels are not resting orders/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
    expect(screen.queryAllByRole('link')).toHaveLength(0)
  })

  it('shows explanatory tooltips for the indicative panel and confidence badge', async () => {
    const user = userEvent.setup()
    render(<IndicativeBookPanel book={book} />)

    await user.hover(screen.getByLabelText('About indicative Market Maker depth'))
    expect(screen.getByRole('tooltip')).toHaveTextContent(
      'Indicative depth is display-only synthetic liquidity',
    )
    await user.unhover(screen.getByLabelText('About indicative Market Maker depth'))
    expect(screen.queryByRole('tooltip')).not.toBeInTheDocument()

    await user.hover(screen.getByText('Heuristic ref'))
    expect(screen.getByRole('tooltip')).toHaveTextContent(
      'No live PriceBook median is mapped for this SKU',
    )
  })

  it('renders nothing when the API omits indicative depth', () => {
    const { container, rerender } = render(<IndicativeBookPanel book={null} />)
    expect(container).toBeEmptyDOMElement()
    expect(screen.queryByTestId('indicative-book-panel')).not.toBeInTheDocument()

    rerender(<IndicativeBookPanel />)
    expect(container).toBeEmptyDOMElement()
  })

  it('clarifies backed executable orders when the book contains MM quotes', () => {
    const { rerender } = render(<IndicativeBookPanel book={book} />)
    expect(screen.queryByTestId('indicative-backed-note')).not.toBeInTheDocument()
    rerender(<IndicativeBookPanel book={book} hasBackedQuotes />)
    expect(screen.getByTestId('indicative-backed-note')).toHaveTextContent(
      /Backed executable MM orders are resting in the real order book/,
    )
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })

  it('labels stale references without adding trading controls', () => {
    render(
      <IndicativeBookPanel
        book={{ ...book, confidence: 'stale', supply_tier: null }}
      />,
    )
    expect(screen.getByText('Stale ref')).toBeInTheDocument()
    expect(screen.queryByText(/supply$/)).not.toBeInTheDocument()
    expect(screen.queryByRole('button')).not.toBeInTheDocument()
  })
})
