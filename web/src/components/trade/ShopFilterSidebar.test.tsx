import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { DEFAULT_SHOP_FILTERS } from '../../lib/shopFilters'
import { ShopFilterSidebar } from './ShopFilterSidebar'

describe('ShopFilterSidebar reset state', () => {
  it('enables Reset when only page, per-page or sort differ from defaults', async () => {
    const user = userEvent.setup()
    const onReset = vi.fn()
    const onChange = vi.fn()
    const { rerender } = render(
      <ShopFilterSidebar
        filters={{ ...DEFAULT_SHOP_FILTERS }}
        onChange={onChange}
        onReset={onReset}
      />,
    )
    expect(screen.getByRole('button', { name: 'Reset' })).toBeDisabled()

    rerender(
      <ShopFilterSidebar
        filters={{ ...DEFAULT_SHOP_FILTERS, page: 2 }}
        onChange={onChange}
        onReset={onReset}
      />,
    )
    await user.click(screen.getByRole('button', { name: 'Reset' }))
    expect(onReset).toHaveBeenCalledTimes(1)

    rerender(
      <ShopFilterSidebar
        filters={{ ...DEFAULT_SHOP_FILTERS, perPage: 48 }}
        onChange={onChange}
        onReset={onReset}
      />,
    )
    expect(screen.getByRole('button', { name: 'Reset' })).toBeEnabled()

    rerender(
      <ShopFilterSidebar
        filters={{ ...DEFAULT_SHOP_FILTERS, sort: 'discount_desc' }}
        onChange={onChange}
        onReset={onReset}
      />,
    )
    expect(screen.getByRole('button', { name: 'Reset' })).toBeEnabled()
  })
})
