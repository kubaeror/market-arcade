import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it } from 'vitest'

import {
  hoisted,
  renderBuilder,
  resetTradeBuilderMocks,
  tradeResponse,
} from './TradeBuilder.testSupport'

describe('Exchange TradeBuilder CS.MONEY workspace', () => {
  beforeEach(resetTradeBuilderMocks)

  afterEach(() => {
    cleanup()
  })

  it('shows loading, error, empty and retry states for the partner book', async () => {
    hoisted.trade = null
    hoisted.tradeLoading = true
    const loading = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.tradeLoading = false
    hoisted.tradeError = new Error('Partner book unavailable')
    const errored = renderBuilder({ initialEntry: '/exchange?tab=trade&partner=trade_desk' })
    expect(await screen.findByText('Partner book unavailable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
    errored.unmount()

    hoisted.tradeError = null
    hoisted.trade = {
      ...tradeResponse,
      items: [],
      total: 0,
      total_pages: 1,
      page: 1,
    }
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk&sort=below_steam&search=banana',
    })
    expect(await screen.findByText('No Trade items match these filters')).toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Reset filters' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('sort=below_steam'),
    )
    expect(screen.getByTestId('location').textContent).not.toContain('search=banana')
    expect(screen.getByTestId('location').textContent).toContain('partner=trade_desk')
  })

  it('supports inspect modal, mobile drawers, keyboard selection and accessible labels', async () => {
    const user = userEvent.setup()
    renderBuilder({
      initialEntry: '/exchange?tab=trade&partner=trade_desk',
      vaultBalanceCents: 50_000,
    })
    // Inspect modal opens and navigates with keyboard.
    const inspect = within(screen.getByTestId('trade-grid')).getAllByRole('button', {
      name: /^Inspect /,
    })[0]
    await user.click(inspect)
    const dialog = await screen.findByRole('dialog', { name: 'Sticker | Banana' })
    expect(within(dialog).getByTestId('trade-inspect-float-bar')).toHaveTextContent('0.0673')
    expect(within(dialog).getByTestId('trade-inspect-pedigree')).toHaveTextContent('Not eligible')
    await user.keyboard('{ArrowRight}')
    await waitFor(() => expect(within(dialog).getByText(/2 \/ 2/)).toBeInTheDocument())
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Sticker | Banana' })).not.toBeInTheDocument(),
    )

    // Keyboard toggling on the trade card.
    const cardButton = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    cardButton.focus()
    expect(cardButton).toHaveFocus()
    await user.keyboard(' ')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'true'))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'false'))

    // Mobile inventory and filter drawers are the same shared accessible drawers.
    await user.click(screen.getByRole('button', { name: /Your inventory \(1\)/ }))
    const inventoryDrawer = await screen.findByRole('dialog', { name: 'Your inventory' })
    expect(within(inventoryDrawer).getByTestId('trade-inventory-panel')).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Your inventory' })).not.toBeInTheDocument(),
    )
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    const filterDrawer = await screen.findByRole('dialog', { name: 'Trade filters' })
    expect(within(filterDrawer).getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() =>
      expect(screen.queryByRole('dialog', { name: 'Trade filters' })).not.toBeInTheDocument(),
    )
  })

  it('switches to VAULT730 Shop mode from /exchange?tab=trade and preserves tab/partner URL sync', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade' })
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'shop')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('partner=shop'),
    )
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('partner=shop'),
    )
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
  })

  it('deep-links VAULT730 Shop mode from /exchange?tab=trade&partner=shop', async () => {
    const user = userEvent.setup()
    renderBuilder({ initialEntry: '/exchange?tab=trade&partner=shop&search=sticker' })
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('sticker')
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })
})
