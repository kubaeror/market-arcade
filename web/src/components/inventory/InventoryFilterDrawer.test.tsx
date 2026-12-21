import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { DEFAULT_INVENTORY_FILTERS } from '../../lib/inventoryFilters'
import { InventoryFilterDrawer } from './InventoryFilterDrawer'

describe('InventoryFilterDrawer float inputs', () => {
  it('allows typing a decimal float without collapsing and commits micros on blur', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <InventoryFilterDrawer
        open
        onClose={vi.fn()}
        filters={DEFAULT_INVENTORY_FILTERS}
        categories={[]}
        onChange={onChange}
      />,
    )

    const min = screen.getByLabelText('Float min (0–1)')
    await user.type(min, '0.05')
    expect(min).toHaveValue('0.05')
    expect(onChange).not.toHaveBeenCalled()

    fireEvent.blur(min)
    expect(onChange).toHaveBeenCalledWith({ floatMinMicro: '50000' })

    const max = screen.getByLabelText('Float max (0–1)')
    await user.type(max, '0.25')
    expect(max).toHaveValue('0.25')
    await user.keyboard('{Enter}')
    expect(onChange).toHaveBeenCalledWith({ floatMaxMicro: '250000' })
  })

  it('accepts partial decimal drafts like 0. and .5, clears cleanly and rejects invalid text', async () => {
    const user = userEvent.setup()
    const onChange = vi.fn()
    render(
      <InventoryFilterDrawer
        open
        onClose={vi.fn()}
        filters={{ ...DEFAULT_INVENTORY_FILTERS, floatMinMicro: '50000' }}
        categories={[]}
        onChange={onChange}
      />,
    )

    const min = screen.getByLabelText('Float min (0–1)')
    expect(min).toHaveValue('0.05')
    fireEvent.change(min, { target: { value: '0.' } })
    expect(min).toHaveValue('0.')
    fireEvent.change(min, { target: { value: '.5' } })
    expect(min).toHaveValue('.5')
    fireEvent.blur(min)
    expect(onChange).toHaveBeenLastCalledWith({ floatMinMicro: '500000' })

    fireEvent.change(min, { target: { value: '' } })
    fireEvent.blur(min)
    expect(onChange).toHaveBeenLastCalledWith({ floatMinMicro: '' })

    fireEvent.change(min, { target: { value: 'not-a-float' } })
    fireEvent.blur(min)
    // Invalid input resets to the committed parent value instead of writing garbage.
    expect(min).toHaveValue('0.05')
    expect(onChange).toHaveBeenLastCalledWith({ floatMinMicro: '' })
  })
})
