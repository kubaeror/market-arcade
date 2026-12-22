import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import { OperatorKeyModal } from './OperatorKeyModal'

describe('OperatorKeyModal', () => {
  it('submits memory-only by default and opts into tab storage only when checked', async () => {
    const user = userEvent.setup()
    const onStore = vi.fn()
    render(<OperatorKeyModal open onClose={() => {}} onStore={onStore} />)

    const remember = screen.getByRole('checkbox', { name: /Remember in this tab/ })
    expect(remember).not.toBeChecked()
    await user.type(screen.getByPlaceholderText('Bearer token'), '  tab-secret  ')
    await user.click(screen.getByRole('button', { name: 'Open Control Center' }))
    expect(onStore).toHaveBeenLastCalledWith('tab-secret', false)

    onStore.mockClear()
    await user.type(screen.getByPlaceholderText('Bearer token'), 'remembered-secret')
    await user.click(remember)
    expect(remember).toBeChecked()
    await user.click(screen.getByRole('button', { name: 'Open Control Center' }))
    expect(onStore).toHaveBeenLastCalledWith('remembered-secret', true)
  })
})
