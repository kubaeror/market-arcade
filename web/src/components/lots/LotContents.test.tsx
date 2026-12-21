import { fireEvent, render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { LotContents } from './LotParts'

describe('LotContents', () => {
  it('groups stacks and expands full position list', () => {
    const { container } = render(
      <LotContents
        items={[
          { kind: 'stack', instance_id: null, sku: 'sticker-34_stack', qty: 3, fvm_cents: 99 },
          { kind: 'instance', instance_id: 'inst_1', sku: 'skin-ak47-redline_ft_normal', qty: 1, fvm_cents: 1_500 },
        ]}
        lookup={new Map()}
        collapsedCount={1}
      />,
    )
    expect(screen.getAllByText('×3').length).toBeGreaterThan(0)
    expect(screen.getByText('$15.00')).toBeInTheDocument()
    const toggle = screen.getByRole('button', { name: /Show all 2 positions/i })
    fireEvent.click(toggle)
    expect(screen.getByText('Unique instance')).toBeInTheDocument()
    expect(screen.getByText('$0.99')).toBeInTheDocument()
    expect(screen.getByText('$15.00')).toBeInTheDocument()
    expect(container.parentElement).toBeTruthy()
  })

  it('shows locked preview hint instead of contents', () => {
    render(
      <LotContents
        items={[]}
        lookup={new Map()}
        previewLocked
        previewRequiresTrust={2}
      />,
    )
    expect(screen.getByText('Contents preview locked')).toBeInTheDocument()
    expect(screen.getByText(/Trust L2/)).toBeInTheDocument()
  })
})
