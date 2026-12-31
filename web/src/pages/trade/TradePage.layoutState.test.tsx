import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  collectorPartner,
  hoisted,
  inventoryItem,
  lockedPartner,
  partner,
  renderPage,
  resetTradePageMocks,
} from './TradePage.testSupport'

describe('TradePage', () => {
  beforeEach(resetTradePageMocks)

  afterEach(() => {
    cleanup()
  })

  it('renders CS.MONEY Trade layout, filters URL sync, selects items, auto-covers and submits', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade?partner=trade_desk')
    expect(screen.getByRole('heading', { name: 'Trade' })).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: /Your inventory/ })).toBeInTheDocument()
    const grid = screen.getByTestId('trade-workspace-grid')
    expect(grid.className).toContain('lg:grid-cols-2')
    expect(grid.children).toHaveLength(2)
    expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument()
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    expect(screen.getByLabelText('Sort trade items')).toHaveValue('default')
    expect(screen.getAllByTestId('trade-item-card').length).toBeGreaterThanOrEqual(2)
    expect(screen.getByText('Below Steam · -3.0%')).toBeInTheDocument()
    expect(screen.getByText('Steam $0.33')).toBeInTheDocument()

    await user.click(filtersButton)
    expect(screen.getByRole('heading', { name: 'Filters' })).toBeInTheDocument()
    expect(screen.getByLabelText('Saved filters')).toBeInTheDocument()
    expect(screen.getByTestId('trade-filter-sidebar')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Toggle Only below Steam -> URL sync + server query params.
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('only_below_steam=1'))
    expect(hoisted.lastParams?.only_below_steam).toBe(true)

    // Sort select -> URL + API sort.
    await user.selectOptions(screen.getByLabelText('Sort trade items'), 'below_steam')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('sort=below_steam'))
    expect(hoisted.lastParams?.sort).toBe('below_steam')

    // Category checkbox intersects with single category param.
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.click(screen.getByRole('checkbox', { name: /Stickers/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('categories=stickers'))
    expect(hoisted.lastParams?.categories).toBe('stickers')

    // Fit to my funds uses server Vault balance.
    await user.click(screen.getByRole('button', { name: /Fit to my funds/ }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('max_price_cents=100000'))

    // Min discount control syncs URL + API query (input in % -> bps).
    const discountInput = screen.getByLabelText('Min discount vs Steam (%)')
    await user.type(discountInput, '5')
    await user.tab()
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('min_discount_bps=500'))
    expect(hoisted.lastParams?.min_discount_bps).toBe(500)
    expect(screen.getByText('Discount ≥ 5%')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('trade-filter-sidebar')).not.toBeInTheDocument(),
    )

    // Select bot item.
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await waitFor(() => expect(hoisted.preview).toHaveBeenCalled())
    await screen.findByText('Partner will counter')
    expect(within(screen.getByTestId('trade-offer-bar')).getByRole('button', { name: 'Trade' })).toBeDisabled()
    // Preview totals come from the server preview payload.
    expect(screen.getByTestId('offer-your-offer')).toHaveTextContent('$0.00')
    expect(screen.getByTestId('offer-you-receive')).toHaveTextContent('$0.32')
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$999.99')

    // Auto-cover uses server counter amount -> accepted preview -> Trade enabled.
    await user.click(screen.getByRole('button', { name: /Auto-cover from Vault balance/ }))
    await waitFor(() =>
      expect((screen.getByLabelText('Your Vault top-up') as HTMLInputElement).value).toBe('10.00'),
    )
    await screen.findByText('Partner will accept')
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('10.00')
    expect(screen.getByTestId('offer-balance-after')).toHaveTextContent('$989.99')

    // Select your inventory item too.
    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.33/ }))
    await waitFor(() => expect(hoisted.preview.mock.calls.length).toBeGreaterThanOrEqual(3))

    const offerBar = screen.getByTestId('trade-offer-bar')
    const tradeButton = within(offerBar).getByRole('button', { name: 'Trade' })
    await waitFor(() => expect(tradeButton).toBeEnabled())
    await user.click(tradeButton)
    const dialog = await screen.findByRole('dialog', { name: /Confirm trade with VAULT730 Trade Desk/ })
    expect(dialog).toHaveTextContent('Vault Balance after')
    await user.click(screen.getByRole('button', { name: 'Confirm trade' }))
    await waitFor(() => expect(hoisted.createOffer).toHaveBeenCalledTimes(1))
    expect(await screen.findByText(/Trade accepted/i)).toBeInTheDocument()
    expect(screen.getAllByRole('link', { name: /View offers/ }).length).toBeGreaterThan(0)

    // Sell tab opens the real Instant Sell surface event; History links to exchange history.
    const events: string[] = []
    const listener = () => events.push('instant-sell')
    window.addEventListener('vault:open-instant-sell', listener)
    await user.click(screen.getByRole('button', { name: 'Sell' }))
    expect(events).toContain('instant-sell')
    window.removeEventListener('vault:open-instant-sell', listener)
    expect(screen.getAllByRole('link', { name: /History/ }).some((link) => link.getAttribute('href') === '/exchange?tab=history')).toBe(true)
  })

  it('saves and applies a custom saved filter in localStorage and resets filters', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    await user.click(screen.getByRole('button', { name: 'Only below Steam' }))
    await user.click(screen.getByRole('button', { name: /^Filters/ }))
    await user.type(screen.getByLabelText('Saved filter name'), 'My below steam')
    await user.click(screen.getByRole('button', { name: 'Save current' }))
    const stored = JSON.parse(
      window.localStorage.getItem('vault_trade_saved_filters_p_me') ?? '[]',
    ) as Array<{ name: string }>
    expect(stored.some((entry) => entry.name === 'My below steam')).toBe(true)
    // Apply default preset Knives.
    await user.selectOptions(screen.getByLabelText('Saved filters'), 'preset_knives')
    await user.click(screen.getByRole('button', { name: 'Apply' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('category=knives'))
    await user.click(screen.getAllByRole('button', { name: /Reset/ })[0])
    await waitFor(() => expect(screen.getByTestId('location').textContent).not.toContain('category=knives'))
  })

  it('resets selection on partner change and falls back from unknown ?partner=', async () => {
    const user = userEvent.setup({ delay: null })
    hoisted.partners = [partner, collectorPartner, lockedPartner]
    renderPage('/trade?partner=does_not_exist')
    await waitFor(() => expect(screen.getByLabelText('Trade partner')).toHaveValue('trade_desk'))
    expect(hoisted.lastParams?.partner).toBe('trade_desk')
    expect(screen.getByRole('option', { name: 'Locked Contact (locked)' })).toBeDisabled()

    await user.click(screen.getByRole('button', { name: /Add.*Sticker \| Banana.*\$0\.32/ }))
    await user.type(screen.getByLabelText('Your Vault top-up'), '5.00')
    await screen.findByText('Partner will accept')
    await user.selectOptions(screen.getByLabelText('Trade partner'), 'bot_collector')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('partner=bot_collector'))
    await waitFor(() => expect(hoisted.lastParams?.partner).toBe('bot_collector'))
    expect(screen.getByLabelText('Your Vault top-up')).toHaveValue('')
    const siteCard = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    expect(siteCard).toHaveAttribute('aria-pressed', 'false')
    expect(screen.queryByText('Partner will accept')).not.toBeInTheDocument()
  })

  it('renders inventory loading, empty and error states', async () => {
    hoisted.inventory = []
    hoisted.inventoryLoading = true
    const loading = renderPage('/trade')
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.inventoryLoading = false
    hoisted.inventory = []
    const empty = renderPage('/trade')
    expect(await screen.findByText('Your inventory is empty')).toBeInTheDocument()
    empty.unmount()

    hoisted.inventoryError = new Error('Inventory unavailable')
    renderPage('/trade')
    expect(await screen.findByText('Inventory unavailable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Retry' })).toBeInTheDocument()
  })

  it('keeps inventory and filters reachable across breakpoints, supports keyboard selection and debounces search', async () => {
    const user = userEvent.setup({ delay: null })
    renderPage('/trade')
    const inventoryButton = screen.getByRole('button', { name: /Your inventory \(1\)/ })
    expect(inventoryButton.className).not.toContain('hidden')
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    const inventoryPanel = document.querySelector('section[aria-label="Your inventory"]')
    expect(inventoryPanel?.className).toContain('hidden')
    expect(inventoryPanel?.className).toContain('lg:block')
    const grid = screen.getByTestId('trade-workspace-grid')
    expect(grid.className).toContain('lg:grid-cols-2')
    expect(grid.querySelector('aside[aria-label="Trade filters"]')).toBeNull()

    const cardButton = within(screen.getByTestId('trade-grid')).getByRole('button', {
      name: /Add.*Sticker \| Banana.*\$0\.32/,
    })
    cardButton.focus()
    expect(cardButton).toHaveFocus()
    await user.keyboard(' ')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'true'))
    await user.keyboard('{Enter}')
    await waitFor(() => expect(cardButton).toHaveAttribute('aria-pressed', 'false'))

    await user.click(filtersButton)
    const search = screen.getByLabelText('Search Trade inventory')
    await user.type(search, 'banana')
    expect(screen.getByTestId('location').textContent).not.toContain('search=banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 4_000 },
    )
    expect(hoisted.lastParams?.search).toBe('banana')
  })

  it('bounds both desktop workspace columns below the measured sticky offer bar', async () => {
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockReturnValue({ height: 132 } as DOMRect)
    try {
      renderPage('/trade')
      await waitFor(() =>
        expect(
          screen.getByTestId('trade-shell').style.getPropertyValue('--trade-offer-bar-height'),
        ).toBe('132px'),
      )
      const grid = screen.getByTestId('trade-workspace-grid')
      expect(grid.className).toContain('lg:grid-cols-2')
      const inventoryPanel = document.querySelector<HTMLElement>(
        'section[aria-label="Your inventory"]',
      )
      const resultsPanel = grid.children[1] as HTMLElement | undefined
      expect(inventoryPanel).toBeTruthy()
      expect(resultsPanel).toBeTruthy()
      for (const panel of [inventoryPanel, resultsPanel]) {
        expect(panel?.className).toContain('min-w-0')
        expect(panel?.className).toContain(
          'lg:top-[calc(var(--shell-sticky-top)+var(--trade-offer-bar-height)+12px)]',
        )
        expect(panel?.className).toContain(
          'lg:max-h-[calc(100vh-var(--shell-sticky-top)-var(--trade-offer-bar-height)-24px)]',
        )
        expect(panel?.className).toContain('lg:overflow-y-auto')
      }
    } finally {
      rectSpy.mockRestore()
    }
  })

  it('merges duplicate available stack rows sharing a SKU into one quantity card', async () => {
    hoisted.inventory = [
      { ...inventoryItem, id: 'stk_1', qty: 2 },
      { ...inventoryItem, id: 'stk_2', qty: 3 },
    ]
    renderPage('/trade')
    const panel = screen.getByTestId('trade-inventory-panel')
    expect(within(panel).getAllByTestId('trade-item-card')).toHaveLength(1)
    expect(within(panel).getByText('×5')).toBeInTheDocument()
  })
})
