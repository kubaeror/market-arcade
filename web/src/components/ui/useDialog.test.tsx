import { useState } from 'react'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import { Modal } from './Modal'
import { QuantityStepper } from './QuantityControls'
import { Tabs } from './Tabs'

function DialogHarness() {
  const [open, setOpen] = useState(false)
  return (
    <div>
      <button type="button" onClick={() => setOpen(true)}>
        Open settings
      </button>
      <Modal
        open={open}
        onClose={() => setOpen(false)}
        title="Settings dialog"
        footer={<button type="button">Save</button>}
      >
        <input aria-label="First field" />
        <button type="button">Middle action</button>
      </Modal>
    </div>
  )
}

describe('accessible interaction primitives', () => {
  it('Modal traps focus, locks body scroll, closes on Escape and restores focus', async () => {
    const user = userEvent.setup()
    render(<DialogHarness />)
    const trigger = screen.getByRole('button', { name: 'Open settings' })
    await user.click(trigger)

    const dialog = await screen.findByRole('dialog', { name: 'Settings dialog' })
    expect(dialog).toBeInTheDocument()
    expect(document.body.style.overflow).toBe('hidden')
    await waitFor(() => {
      expect(dialog.contains(document.activeElement)).toBe(true)
    })

    const last = screen.getByRole('button', { name: 'Save' })
    last.focus()
    await user.tab()
    // jsdom has no layout, so getFocusable() falls back to focusing the panel;
    // either way the tab trap must keep focus inside the dialog.
    expect(dialog.contains(document.activeElement)).toBe(true)

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog', { name: 'Settings dialog' })).not.toBeInTheDocument()
    })
    expect(document.body.style.overflow).not.toBe('hidden')
    expect(trigger).toHaveFocus()
  })

  it('QuantityStepper clamps typed values and exposes decrement/increment controls', async () => {
    const user = userEvent.setup()
    function StepperHarness() {
      const [value, setValue] = useState(3)
      return <QuantityStepper value={value} min={1} max={5} onChange={setValue} label="Sell quantity" />
    }
    render(<StepperHarness />)
    const input = screen.getByRole('textbox', { name: 'Sell quantity' })
    expect(input).toHaveValue('3')

    await user.click(screen.getByRole('button', { name: /Increase sell quantity/ }))
    expect(input).toHaveValue('4')
    await user.click(screen.getByRole('button', { name: /Decrease sell quantity/ }))
    expect(input).toHaveValue('3')

    await user.clear(input)
    await user.type(input, '99{Enter}')
    expect(input).toHaveValue('5')
    await user.clear(input)
    await user.type(input, '0{Enter}')
    expect(input).toHaveValue('1')
  })

  it('Tabs moves selection with arrow keys and manages roving tabIndex', async () => {
    const user = userEvent.setup()
    function TabsHarness() {
      const [value, setValue] = useState<'one' | 'two'>('one')
      return (
        <Tabs
          ariaLabel="Sections"
          value={value}
          onChange={setValue}
          items={[
            { id: 'one', label: 'One' },
            { id: 'two', label: 'Two' },
          ]}
        />
      )
    }
    render(<TabsHarness />)
    const one = screen.getByRole('tab', { name: 'One' })
    const two = screen.getByRole('tab', { name: 'Two' })
    expect(one).toHaveAttribute('aria-selected', 'true')
    expect(one).toHaveAttribute('tabindex', '0')
    expect(two).toHaveAttribute('tabindex', '-1')
    one.focus()
    await user.keyboard('{ArrowRight}')
    expect(two).toHaveAttribute('aria-selected', 'true')
    expect(two).toHaveFocus()
  })
})
