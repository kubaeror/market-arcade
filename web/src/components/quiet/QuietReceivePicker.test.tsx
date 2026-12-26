import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import type { QuietCounterpartyItem } from '../../api/types'
import type { ItemSelection } from '../../lib/items'
import { QuietReceivePicker } from './QuietReceivePicker'

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => new Map(),
}))

const banana: QuietCounterpartyItem = {
  kind: 'stack',
  instance_id: null,
  sku: 'sticker-34_stack',
  display_name: 'Sticker | Banana',
  qty: 5,
  float_micro: null,
  wear: null,
  edition: null,
  pattern_tier: null,
  sticker_count: 0,
  fvm_cents: 33,
}

const redlineA: QuietCounterpartyItem = {
  kind: 'instance',
  instance_id: 'inst_a',
  sku: 'skin-ak-redline_ft_normal',
  display_name: 'AK-47 | Redline',
  qty: 1,
  float_micro: 123_456,
  wear: 'ft',
  edition: 'normal',
  pattern_tier: null,
  sticker_count: 0,
  fvm_cents: 1_500,
}

const redlineB: QuietCounterpartyItem = {
  ...redlineA,
  instance_id: 'inst_b',
  float_micro: 150_000,
  fvm_cents: 1_400,
}

function Harness({ items }: { items: QuietCounterpartyItem[] }) {
  const [selection, setSelection] = useState<ItemSelection>({ instances: [], stacks: [] })
  return (
    <>
      <QuietReceivePicker items={items} selection={selection} onChange={setSelection} />
      <output data-testid="selection">{JSON.stringify(selection)}</output>
    </>
  )
}

describe('QuietReceivePicker Select all and Clear', () => {
  it('selects eligible instances and stack quantities, scopes to filtered results and clears', async () => {
    const user = userEvent.setup()
    render(<Harness items={[redlineA, redlineB, banana]} />)

    expect(screen.getByRole('button', { name: 'Select all' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(JSON.parse(screen.getByTestId('selection').textContent ?? '{}')).toEqual({
      instances: ['inst_a', 'inst_b'],
      stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
    })
    const toolbar = screen.getByTestId('inventory-picker-toolbar')
    expect(toolbar).toHaveTextContent('7 selected')
    expect(toolbar).toHaveTextContent('$30.65')
    expect(screen.getByRole('button', { name: 'Clear' })).toBeEnabled()

    await user.type(screen.getByPlaceholderText('Search counterparty items…'), 'Banana')
    await user.click(screen.getByRole('button', { name: 'Select all visible' }))
    expect(JSON.parse(screen.getByTestId('selection').textContent ?? '{}')).toEqual({
      instances: [],
      stacks: [{ sku: 'sticker-34_stack', qty: 5 }],
    })
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('5 selected')

    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(JSON.parse(screen.getByTestId('selection').textContent ?? '{}')).toEqual({
      instances: [],
      stacks: [],
    })
    expect(screen.getByRole('button', { name: 'Clear' })).toBeDisabled()
  })

  it('disables Select all when the search has no matches', async () => {
    const user = userEvent.setup()
    render(<Harness items={[banana]} />)
    await user.type(screen.getByPlaceholderText('Search counterparty items…'), 'zzz')
    expect(screen.getByRole('button', { name: 'Select all visible' })).toBeDisabled()
  })
})
