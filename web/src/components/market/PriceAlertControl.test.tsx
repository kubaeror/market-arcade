import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { PriceAlertResponse } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { PriceAlertControl } from './PriceAlertControl'

const { alertsMock, setAlertMock, removeAlertMock } = vi.hoisted(() => ({
  alertsMock: vi.fn(),
  setAlertMock: vi.fn(),
  removeAlertMock: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  portfolioApi: {
    priceAlerts: alertsMock,
    setPriceAlert: setAlertMock,
    removePriceAlert: removeAlertMock,
  },
}))

const EMPTY_ALERTS: PriceAlertResponse = {
  revision: 1,
  world_time_ms: 1_800_000_000_000,
  items: [],
  total: 0,
}

function renderControl() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <MemoryRouter>
          <PriceAlertControl sku="sticker-34_stack" displayName="Sticker | Banana" />
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

beforeEach(() => {
  alertsMock.mockReset()
  setAlertMock.mockReset()
  removeAlertMock.mockReset()
  alertsMock.mockResolvedValue(EMPTY_ALERTS)
  setAlertMock.mockImplementation(
    async (sku: string, aboveCents: number | null, belowCents: number | null) => ({
      ...EMPTY_ALERTS,
      revision: 2,
      items: [
        {
          sku,
          above_cents: aboveCents,
          below_cents: belowCents,
          above_triggered: false,
          below_triggered: false,
        },
      ],
      total: 1,
      alert: {
        sku,
        above_cents: aboveCents,
        below_cents: belowCents,
        above_triggered: false,
        below_triggered: false,
      },
    }),
  )
})

describe('PriceAlertControl USD inputs', () => {
  it('prefills existing targets via centsToInput and saves with shared parsing', async () => {
    alertsMock.mockResolvedValue({
      ...EMPTY_ALERTS,
      items: [
        {
          sku: 'sticker-34_stack',
          above_cents: 123_450,
          below_cents: 5,
          above_triggered: false,
          below_triggered: false,
        },
      ],
      total: 1,
    })
    renderControl()
    fireEvent.click(await screen.findByRole('button', { name: /Price alert for Sticker \| Banana/i }))
    const above = screen.getByLabelText(/Alert above/i)
    const below = screen.getByLabelText(/Alert below/i)
    expect(above).toHaveValue('1234.50')
    expect(below).toHaveValue('0.05')

    fireEvent.change(above, { target: { value: '$1,234.50' } })
    fireEvent.change(below, { target: { value: '0.01' } })
    fireEvent.click(screen.getByRole('button', { name: 'Save target' }))
    await waitFor(() =>
      expect(setAlertMock).toHaveBeenCalledWith('sticker-34_stack', 123_450, 1),
    )
  })

  it('rejects extra decimals, scientific notation and zero consistently', async () => {
    renderControl()
    fireEvent.click(await screen.findByRole('button', { name: /Price alert for/i }))
    const above = screen.getByLabelText(/Alert above/i)
    const below = screen.getByLabelText(/Alert below/i)
    for (const invalid of ['1.234', '1e2', '0x10', '0', '-5']) {
      fireEvent.change(above, { target: { value: invalid } })
      fireEvent.change(below, { target: { value: '' } })
      fireEvent.click(screen.getByRole('button', { name: 'Save target' }))
      expect(setAlertMock, `input ${invalid} must be rejected`).not.toHaveBeenCalled()
      expect(
        (await screen.findAllByText(/Enter positive USD amounts/i)).length,
      ).toBeGreaterThan(0)
    }
  })
})
