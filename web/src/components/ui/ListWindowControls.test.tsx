import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ListWindowControls } from './ListWindowControls'

describe('ListWindowControls', () => {
  it('renders accessible load-more, stale and remaining status copy', async () => {
    const onShowMore = vi.fn()
    const user = userEvent.setup()
    render(
      <ListWindowControls
        visible={10}
        total={35}
        step={10}
        hasMore
        onShowMore={onShowMore}
        loadingMore={false}
        stale
        staleLabel="Refreshing quotes…"
        loadMoreLabel="Show more offers"
        itemLabel="offers"
        ariaLabel="Offers pagination"
      />,
    )
    expect(screen.getByText('Showing 10 of 35 offers · 25 remaining')).toBeInTheDocument()
    expect(screen.getByRole('status')).toHaveTextContent('Refreshing quotes…')
    const button = screen.getByRole('button', { name: 'Show more offers' })
    expect(button).toBeEnabled()
    await user.click(button)
    expect(onShowMore).toHaveBeenCalledTimes(1)
  })

  it('disables load-more while loading and hides it when exhausted', () => {
    const { rerender } = render(
      <ListWindowControls
        visible={10}
        total={35}
        step={10}
        hasMore
        onShowMore={vi.fn()}
        loadingMore
        loadMoreLabel="Load more"
      />,
    )
    expect(screen.getByRole('button', { name: 'Load more' })).toBeDisabled()
    rerender(
      <ListWindowControls
        visible={35}
        total={35}
        step={10}
        hasMore={false}
        onShowMore={vi.fn()}
        loadMoreLabel="Load more"
      />,
    )
    expect(screen.queryByRole('button', { name: 'Load more' })).not.toBeInTheDocument()
  })
})
