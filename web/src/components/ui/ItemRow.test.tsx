import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { ItemRow } from './ItemRow'

describe('ItemRow', () => {
  it('renders a compact row with media, meta, price and Add/Remove selection button', async () => {
    const user = userEvent.setup()
    const onToggle = vi.fn()
    const { rerender } = render(
      <ItemRow
        label="Sticker | Banana"
        image="sticker-34.png"
        rarityColor="#b0c3d9"
        toggleable
        selected={false}
        onToggle={onToggle}
        meta={<span>Stickers</span>}
        price="$0.33"
        priceLabel="FVM"
      />,
    )
    expect(screen.getByTestId('item-row')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('Stickers')).toBeInTheDocument()
    expect(screen.getByText('$0.33')).toBeInTheDocument()
    expect(screen.getByText('FVM')).toBeInTheDocument()
    const add = screen.getByRole('button', { name: 'Add Sticker | Banana' })
    expect(add).toHaveAttribute('aria-pressed', 'false')
    await user.click(add)
    expect(onToggle).toHaveBeenCalledTimes(1)

    rerender(
      <ItemRow
        label="Sticker | Banana"
        toggleable
        selected
        onToggle={onToggle}
        price="$0.33"
      />,
    )
    expect(screen.getByRole('button', { name: 'Remove Sticker | Banana' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
  })

  it('renders stack quantity footer and emits stepper changes', async () => {
    const user = userEvent.setup()
    const onStackQtyChange = vi.fn()
    render(
      <ItemRow
        label="Sticker | Banana"
        selected={false}
        price="$0.33"
        stackQty={2}
        maxQty={5}
        onStackQtyChange={onStackQtyChange}
      />,
    )
    expect(screen.getByText('2 selected')).toBeInTheDocument()
    const qty = screen.getByRole('textbox', { name: 'Sticker | Banana quantity' })
    await user.clear(qty)
    await user.type(qty, '3')
    await user.tab()
    expect(onStackQtyChange).toHaveBeenLastCalledWith(3)
  })
})
