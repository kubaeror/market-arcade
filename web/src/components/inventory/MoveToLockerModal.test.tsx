import type { ComponentProps } from 'react'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { InventoryLockerSummary } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { MoveToLockerModal, type MoveSourceItem } from './MoveToLockerModal'

const { moveMock } = vi.hoisted(() => ({ moveMock: vi.fn() }))

vi.mock('../../api/endpoints', () => ({
  inventoryApi: { move: moveMock },
}))

const lockers: InventoryLockerSummary[] = [
  {
    id: 'locker_1',
    name: 'Main Shelf',
    icon: 'shelf',
    color: '#8b5a2b',
    is_main: true,
    instance_count: 0,
    stack_count: 2,
    total_units: 12,
    total_value_cents: 1_200,
  },
  {
    id: 'locker_2',
    name: 'Flipping Stock',
    icon: 'lightning',
    color: '#3aa17e',
    is_main: false,
    instance_count: 0,
    stack_count: 0,
    total_units: 0,
    total_value_cents: 0,
  },
]

const sources: MoveSourceItem[] = [
  {
    kind: 'stack',
    id: 'stk_1',
    sku: 'sticker-34_stack',
    name: 'Sticker | Banana',
    variantLine: 'Stack of 10',
    availableQty: 10,
    currentLockerId: 'locker_1',
  },
]

function renderModal(props: Partial<ComponentProps<typeof MoveToLockerModal>> = {}) {
  const queryClient = new QueryClient({ defaultOptions: { queries: { retry: false } } })
  const onClose = vi.fn()
  render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <MoveToLockerModal
          open
          onClose={onClose}
          sources={sources}
          lockers={lockers}
          {...props}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { onClose }
}

describe('MoveToLockerModal', () => {
  beforeEach(() => {
    moveMock.mockReset()
    moveMock.mockResolvedValue({
      revision: 5,
      world_time_ms: 1_766_210_000_000,
      moved_instances: [],
      moved_stacks: ['stk_1'],
      locker_id: 'locker_2',
      moved_stack_units: 3,
    })
  })

  it('supports partial stack moves with a bounded quantity stepper and explicit payload', async () => {
    const { onClose } = renderModal()

    // Default target is Main Shelf; switch to a custom locker.
    fireEvent.click(screen.getByRole('button', { name: /Flipping Stock/ }))

    const decrease = screen.getByRole('button', { name: /Decrease move quantity/i })
    for (let index = 0; index < 7; index += 1) {
      fireEvent.click(decrease)
    }
    expect(screen.getByText('Move 3 of 10 — the remainder stays in its current locker.')).toBeInTheDocument()
    const confirm = screen.getByRole('button', { name: 'Move 3 of 10' })
    fireEvent.click(confirm)

    await waitFor(() => expect(moveMock).toHaveBeenCalledTimes(1))
    expect(moveMock).toHaveBeenCalledWith({
      instance_ids: [],
      stacks: [{ stack_id: 'stk_1', qty: 3 }],
      locker_id: 'locker_2',
    })
    await waitFor(() => expect(onClose).toHaveBeenCalled())
  })

  it('cannot step below one and omits qty for whole-stack moves to Main Shelf', async () => {
    renderModal()
    const decrease = screen.getByRole('button', { name: /Decrease move quantity/i })
    for (let index = 0; index < 20; index += 1) {
      fireEvent.click(decrease)
    }
    expect(screen.getByText('Move 1 of 10 — the remainder stays in its current locker.')).toBeInTheDocument()
    const increase = screen.getByRole('button', { name: /Increase move quantity/i })
    for (let index = 0; index < 20; index += 1) {
      fireEvent.click(increase)
    }
    expect(screen.getByRole('button', { name: 'Move 10 of 10' })).toBeInTheDocument()

    // Move whole stack to Main Shelf -> locker_id null, qty omitted.
    fireEvent.click(screen.getByRole('button', { name: 'Move 10 of 10' }))
    await waitFor(() => expect(moveMock).toHaveBeenCalledTimes(1))
    expect(moveMock).toHaveBeenCalledWith({
      instance_ids: [],
      stacks: [{ stack_id: 'stk_1' }],
      locker_id: null,
    })
  })

  it('sends exact instance ids for a batch move to the chosen existing locker', async () => {
    const instances: MoveSourceItem[] = [
      {
        kind: 'instance',
        id: 'inst_a',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK A',
        availableQty: 1,
        currentLockerId: 'locker_1',
      },
      {
        kind: 'instance',
        id: 'inst_b',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK B',
        availableQty: 1,
        currentLockerId: 'locker_1',
      },
    ]
    renderModal({ sources: instances })
    fireEvent.click(screen.getByRole('button', { name: /Flipping Stock/ }))
    fireEvent.click(screen.getByRole('button', { name: 'Move 2 items' }))
    await waitFor(() => expect(moveMock).toHaveBeenCalledTimes(1))
    expect(moveMock).toHaveBeenCalledWith({
      instance_ids: ['inst_a', 'inst_b'],
      stacks: [],
      locker_id: 'locker_2',
    })
  })

  it('blocks batch moves over the exact 100-entry id cap with no request sent', () => {
    const manySources: MoveSourceItem[] = Array.from({ length: 101 }, (_, index) => ({
      kind: 'instance',
      id: `inst_${index}`,
      sku: 'skin-ak-redline_ft_normal',
      name: `Skin ${index}`,
      availableQty: 1,
      currentLockerId: 'locker_1',
    }))
    renderModal({ sources: manySources })
    expect(screen.getByTestId('move-cap-error')).toHaveTextContent(/100 entries/)
    expect(screen.getByTestId('move-cap-error')).toHaveTextContent(/101 selected/)
    const confirm = screen
      .getAllByRole('button')
      .find((node) => /^Move 101 items/.test(node.textContent ?? ''))
    expect(confirm).toBeDisabled()
    expect(moveMock).not.toHaveBeenCalled()
  })
})
