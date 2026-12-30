import { cleanup, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  catalogResponse,
  hoisted,
  renderWorkspace,
  resetShopTradeWorkspaceMocks,
} from './ShopTradeWorkspace.testSupport'

describe('ShopTradeWorkspace', () => {
  beforeEach(resetShopTradeWorkspaceMocks)

  afterEach(() => {
    cleanup()
  })

  it('syncs shop filters/search/sort/facets/pagination with the URL and preserves partner/tab', async () => {
    const user = userEvent.setup()
    const onPartnerChange = vi.fn()
    renderWorkspace({
      initialEntry:
        '/exchange?tab=trade&partner=shop&search=ak&sort=price_asc&categories=rifles&only_promo=1&in_stock=1',
      onPartnerChange,
    })
    await screen.findByTestId('shop-grid')
    expect(screen.getByLabelText('Trade partner')).toHaveValue('shop')
    expect(screen.getByTestId('shop-toolbar-hint')).toBeInTheDocument()
    expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument()
    const filtersButton = screen.getByRole('button', { name: /^Filters/ })
    expect(filtersButton.className).not.toContain('hidden')
    expect(hoisted.lastShopParams).toMatchObject({
      search: 'ak',
      sort: 'price_asc',
      categories: 'rifles',
      only_promo: true,
      in_stock: true,
      page: 1,
      per_page: 24,
    })
    await user.click(filtersButton)
    expect(screen.getByTestId('shop-filter-sidebar')).toBeInTheDocument()
    expect(screen.getByRole('checkbox', { name: /Rifles/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /On sale only/ })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: /In stock only/ })).toBeChecked()

    await user.click(screen.getByRole('checkbox', { name: /On sale only/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('only_promo=1'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.only_promo).toBeUndefined())

    await user.click(screen.getByRole('checkbox', { name: /Rifles/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('categories=rifles'),
    )
    await user.click(screen.getByRole('checkbox', { name: /Knives/ }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('categories=knives'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.categories).toBe('knives'))

    const search = screen.getByLabelText('Search VAULT730 Shop')
    await user.clear(search)
    await user.type(search, 'banana')
    await waitFor(
      () => expect(screen.getByTestId('location').textContent).toContain('search=banana'),
      { timeout: 1500 },
    )
    await waitFor(() => expect(hoisted.lastShopParams?.search).toBe('banana'), { timeout: 1500 })

    await user.selectOptions(screen.getByLabelText('Shop exterior'), 'fn')
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('wear=fn'))
    await waitFor(() => expect(hoisted.lastShopParams?.wear).toBe('fn'))
    expect(screen.getByLabelText('Search VAULT730 Shop')).toHaveValue('banana')
    await user.click(screen.getByRole('button', { name: /^Show/ }))
    await waitFor(() =>
      expect(screen.queryByTestId('shop-filter-sidebar')).not.toBeInTheDocument(),
    )

    await user.selectOptions(screen.getByLabelText('Sort shop items'), 'discount_desc')
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).toContain('sort=discount_desc'),
    )
    await waitFor(() => expect(hoisted.lastShopParams?.sort).toBe('discount_desc'))
    expect(screen.getByTestId('location').textContent).toContain('tab=trade')
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')

    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => expect(screen.getByTestId('location').textContent).toContain('page=2'))
    await waitFor(() => expect(hoisted.lastShopParams?.page).toBe(2))

    await user.selectOptions(screen.getByLabelText('Trade partner'), 'trade_desk')
    expect(onPartnerChange).toHaveBeenCalledWith('trade_desk')
  })

  it('renders loading, error/retry and empty catalog states', async () => {
    hoisted.shopItems.mockImplementationOnce(() => new Promise(() => {}))
    const loading = renderWorkspace()
    expect(loading.container.querySelectorAll('.skeleton-shimmer').length).toBeGreaterThan(0)
    loading.unmount()

    hoisted.shopItems.mockRejectedValueOnce(new Error('Shop unavailable'))
    const errored = renderWorkspace()
    expect(await screen.findByText('Shop unavailable')).toBeInTheDocument()
    hoisted.shopItems.mockImplementation(async (params: Record<string, unknown>) => {
      hoisted.lastShopParams = params
      return catalogResponse(hoisted.catalog)
    })
    await userEvent.setup().click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByTestId('shop-grid')).toBeInTheDocument()
    errored.unmount()

    hoisted.catalog = []
    renderWorkspace({ initialEntry: '/trade?partner=shop&search=none' })
    expect(
      await screen.findByText('No VAULT730 Shop items match these filters'),
    ).toBeInTheDocument()
    await userEvent.setup().click(screen.getByRole('button', { name: 'Reset filters' }))
    await waitFor(() =>
      expect(screen.getByTestId('location').textContent).not.toContain('search=none'),
    )
    expect(screen.getByTestId('location').textContent).toContain('partner=shop')
  })
})
