import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it, vi } from 'vitest'

import { PriceField } from './Filters'

function renderField(cents: string) {
  const onCommit = vi.fn()
  const view = render(<PriceField label="Min price" cents={cents} onCommit={onCommit} />)
  const input = screen.getByLabelText('Min price')
  return { onCommit, input, view }
}

describe('PriceField', () => {
  it('prefills and resets from integer cents through the shared input helper', () => {
    const { input, view } = renderField('1234')
    expect(input).toHaveValue('12.34')
    view.rerender(<PriceField label="Min price" cents="50" onCommit={vi.fn()} />)
    expect(input).toHaveValue('0.50')
  })

  it('accepts dollar signs, commas, one/two decimals and minimum one cent', () => {
    const { onCommit, input } = renderField('')
    fireEvent.change(input, { target: { value: '$1,234.50' } })
    fireEvent.blur(input)
    expect(onCommit).toHaveBeenLastCalledWith('123450')

    fireEvent.change(input, { target: { value: '0.01' } })
    fireEvent.blur(input)
    expect(onCommit).toHaveBeenLastCalledWith('1')

    fireEvent.change(input, { target: { value: '5' } })
    fireEvent.keyDown(input, { key: 'Enter' })
    expect(onCommit).toHaveBeenLastCalledWith('500')
  })

  it('treats blank as clear and rejects extra decimals, scientific notation and zero', () => {
    const { onCommit, input } = renderField('1234')
    fireEvent.change(input, { target: { value: '' } })
    fireEvent.blur(input)
    expect(onCommit).toHaveBeenLastCalledWith('')

    onCommit.mockClear()
    for (const invalid of ['1.234', '1e2', '0x10', '0', '-1', 'abc']) {
      fireEvent.change(input, { target: { value: invalid } })
      fireEvent.blur(input)
      expect(onCommit, `input ${invalid} must be rejected`).not.toHaveBeenCalled()
      expect(input).toHaveValue('12.34')
    }
  })
})
