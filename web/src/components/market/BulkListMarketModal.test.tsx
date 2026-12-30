import { QueryClient } from '@tanstack/react-query'
import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { BasketLeg } from '../../api/types'
import {
  NOW,
  detail,
  item,
  previewResponse,
  readBody,
  renderModal,
  stack,
} from './BulkListMarketModal.testSupport'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('BulkListMarketModal grouped listing', () => {
  it('groups selected entries by SKU, prefills best-bid prices, previews exact legs and renders fees/proceeds in USD', async () => {
    const entries = [
      item({ id: 'inst_a', instance_id: 'inst_a' }),
      item({ id: 'inst_b', instance_id: 'inst_b' }),
      stack(),
    ]
    const details = {
      'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
      'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
    }
    const { fetchMock } = renderModal(entries, {
      details,
      onPreview: (body) =>
        previewResponse(body, (leg) =>
          leg.sku === 'skin-ak-redline_ft_normal'
            ? {
                immediate_fill_qty: 2,
                immediate_gross_cents: 2_400,
                fee_cents: 40,
                net_proceeds_cents: 2_360,
                resting_qty: 0,
                resting_notional_cents: 0,
              }
            : {
                immediate_fill_qty: 0,
                immediate_gross_cents: 0,
                fee_cents: 0,
                net_proceeds_cents: 0,
                resting_qty: 4,
                resting_notional_cents: 600,
              },
        ),
    })

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('AK-47 | Redline ×2')
    expect(rows[1]).toHaveTextContent('CS20 Case ×4')

    await waitFor(() => {
      expect(within(rows[0]!).getByLabelText('Limit price')).toHaveValue('12.00')
      expect(within(rows[1]!).getByLabelText('Limit price')).toHaveValue('1.50')
    })

    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/preview'),
      )
      expect(previewCall).toBeTruthy()
      expect(readBody(previewCall?.[1] as RequestInit)).toEqual({
        stop_on_failure: false,
        legs: [
          {
            kind: 'limit',
            side: 'sell',
            sku: 'skin-ak-redline_ft_normal',
            price_cents: 1_200,
            qty: 2,
            instance_ids: ['inst_a', 'inst_b'],
          },
          {
            kind: 'limit',
            side: 'sell',
            sku: 'crate-4669_stack',
            price_cents: 150,
            qty: 4,
          },
        ],
      })
    })

    await waitFor(() => {
      expect(rows[0]).toHaveTextContent('$23.60')
      expect(rows[0]).toHaveTextContent('$0.40')
      expect(within(rows[0]!).queryByTestId('bulk-list-resting')).not.toBeInTheDocument()
      expect(rows[1]).toHaveTextContent('$0.00')
      expect(within(rows[1]!).getByTestId('bulk-list-resting')).toHaveTextContent('$6.00')
      expect(screen.getByTestId('bulk-list-total')).toHaveTextContent('$23.60')
      expect(screen.getByTestId('bulk-list-fees')).toHaveTextContent('$0.40')
    })
    expect(screen.queryByText('skin-ak-redline_ft_normal')).not.toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
  })

  it('keeps net immediate proceeds separate from gross resting notional with future fees disclosed', async () => {
    const entries = [stack()]
    const { fetchMock } = renderModal(entries, {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
      onPreview: (body) =>
        previewResponse(body, () => ({
          immediate_fill_qty: 1,
          immediate_gross_cents: 150,
          fee_cents: 5,
          net_proceeds_cents: 145,
          resting_qty: 3,
          resting_notional_cents: 450,
        })),
    })
    const row = await screen.findByTestId('bulk-list-row')
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/market/baskets/preview',
        expect.anything(),
      )
      expect(row).toHaveTextContent('Est. net proceeds $1.45')
      expect(within(row).getByTestId('bulk-list-resting')).toHaveTextContent('$4.50')
      expect(within(row).getByTestId('bulk-list-resting')).toHaveTextContent(
        'future seller fees apply',
      )
      expect(row).not.toHaveTextContent('$5.95')
      expect(screen.getByTestId('bulk-list-total')).toHaveTextContent('$1.45')
      expect(screen.getByTestId('bulk-list-fees')).toHaveTextContent('$0.05')
    })
  })

  it('re-previews when a row limit price changes and reports invalid row prices', async () => {
    const user = userEvent.setup()
    const entries = [stack()]
    const { fetchMock } = renderModal(entries, {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    const row = await screen.findByTestId('bulk-list-row')
    const input = await waitFor(() => {
      const field = within(row).getByLabelText('Limit price')
      expect(field).toHaveValue('1.50')
      return field
    })
    await waitFor(() => expect(fetchMock).toHaveBeenCalledWith('/api/market/baskets/preview', expect.anything()))
    fetchMock.mockClear()

    await user.clear(input)
    await user.type(input, '1.75')
    await waitFor(
      () => {
        const previewCall = fetchMock.mock.calls.find(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCall).toBeTruthy()
        const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
        expect(body.legs[0]?.price_cents).toBe(175)
      },
      { timeout: 2_000 },
    )

    fetchMock.mockClear()
    await user.clear(input)
    await user.type(input, '0')
    expect(within(row).getByRole('alert')).toHaveTextContent(/limit price/i)
    expect(screen.getByRole('button', { name: /List 1 order/i })).toBeDisabled()
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/preview')),
    ).toHaveLength(0)
  })

  it('executes sequentially, sends exact qty/ids per SKU and renders per-row success/failure', async () => {
    const user = userEvent.setup()
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
    })
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const entries = [
      item({ id: 'inst_a', instance_id: 'inst_a' }),
      item({ id: 'inst_b', instance_id: 'inst_b' }),
      stack(),
    ]
    const { fetchMock } = renderModal(entries, {
      queryClient,
      details: {
        'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
        'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      },
      onExecute: (body) => ({
        revision: 2,
        world_time_ms: NOW,
        stop_on_failure: false,
        legs: body.legs.map((leg, index) => ({
          index,
          kind: 'limit',
          sku: leg.sku ?? null,
          status: index === 0 ? 'executed' : 'failed',
          error:
            index === 0
              ? null
              : { code: 'item_locked', message: 'This item is locked on Market.' },
          order:
            index === 0
              ? {
                  id: 'ord_1',
                  owner_id: 'p_1',
                  sku: leg.sku,
                  side: 'sell',
                  kind: 'limit',
                  price_cents: leg.price_cents,
                  qty: leg.qty,
                  filled_qty: 1,
                  remaining_qty: (leg.qty ?? 1) - 1,
                  status: 'partially_filled',
                  created_at_ms: NOW,
                  updated_at_ms: NOW,
                  ladder_id: null,
                  iceberg_id: null,
                  escrow_cash_cents: 0,
                  escrow_units: (leg.qty ?? 1) - 1,
                  filled_notional_cents: leg.price_cents ?? 0,
                  average_fill_price_cents: leg.price_cents ?? 0,
                }
              : null,
          ladder: null,
          iceberg: null,
          released_cents: 0,
          released_units: 0,
          trades: [],
        })),
        executed: 1,
        failed: 1,
        skipped: 0,
      }),
    })

    const button = await screen.findByRole('button', { name: /List 2 orders/i }, { timeout: 2_000 })
    await waitFor(() => expect(button).toBeEnabled(), { timeout: 2_000 })
    await user.click(button)

    await waitFor(() => {
      const executeCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/execute'),
      )
      expect(executeCall).toBeTruthy()
      expect(readBody(executeCall?.[1] as RequestInit)).toEqual({
        stop_on_failure: false,
        legs: [
          {
            kind: 'limit',
            side: 'sell',
            sku: 'skin-ak-redline_ft_normal',
            price_cents: 1_200,
            qty: 2,
            instance_ids: ['inst_a', 'inst_b'],
          },
          {
            kind: 'limit',
            side: 'sell',
            sku: 'crate-4669_stack',
            price_cents: 150,
            qty: 4,
          },
        ],
      })
    })

    const rows = screen.getAllByTestId('bulk-list-row')
    await waitFor(() => {
      expect(rows[0]).toHaveTextContent('Listed')
      expect(rows[1]).toHaveTextContent('Failed')
      expect(rows[1]).toHaveTextContent('This item is locked on Market.')
    })
    expect(screen.getByRole('button', { name: 'Done' })).toBeInTheDocument()
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['inventory'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['market'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['tape'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['games'] })
  })

  it('splits over-cap selections into sequential 10-leg batches for preview and execution', async () => {
    const user = userEvent.setup()
    const entries = Array.from({ length: 12 }, (_, index) => {
      const sku = `skin-bulk-${index}_ft_normal`
      return item({
        id: `inst_${index}`,
        instance_id: `inst_${index}`,
        sku,
        name: `Skin ${index}`,
        base_id: `skin-bulk-${index}`,
      })
    })
    const details = Object.fromEntries(
      entries.map((entry) => [entry.sku, detail(entry.sku, entry.name, 100 + Number(entry.id.split('_')[1]), 100)]),
    )
    const { fetchMock } = renderModal(entries, { details })

    await waitFor(
      () => {
        const previewCalls = fetchMock.mock.calls.filter(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCalls).toHaveLength(2)
        const sizes = previewCalls.map(([, init]) => {
          const body = readBody(init as RequestInit) as { legs: BasketLeg[] }
          return body.legs.length
        })
        expect(sizes).toEqual([10, 2])
      },
      { timeout: 2_500 },
    )
    expect(screen.getByTestId('bulk-list-batches')).toHaveTextContent('2 sequential batches')
    expect(screen.getAllByTestId('bulk-list-row')).toHaveLength(12)

    const button = screen.getByRole('button', { name: /List 12 orders/i })
    await waitFor(() => expect(button).toBeEnabled(), { timeout: 2_000 })
    await user.click(button)

    await waitFor(
      () => {
        const executeCalls = fetchMock.mock.calls.filter(([url]) =>
          String(url).endsWith('/api/market/baskets/execute'),
        )
        expect(executeCalls).toHaveLength(2)
        const sizes = executeCalls.map(([, init]) => {
          const body = readBody(init as RequestInit) as { legs: BasketLeg[] }
          return body.legs.length
        })
        expect(sizes).toEqual([10, 2])
      },
      { timeout: 2_500 },
    )
    await waitFor(() => {
      for (const row of screen.getAllByTestId('bulk-list-row')) {
        expect(row).toHaveTextContent('Listed')
      }
    })
  })

  it('excludes locked and non-tradable entries from rows and requests with an explanation', async () => {
    const entries = [
      stack(),
      stack({
        id: 'stk_key',
        stack_id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        tradable: false,
      }),
      item({
        id: 'inst_locked',
        instance_id: 'inst_locked',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        locked: true,
        lock_scope: 'market',
        locked_market: true,
        locked_non_market: false,
        unlock_at_ms: NOW + 60_000,
        status: 'locked',
      }),
    ]
    const { fetchMock } = renderModal(entries, {
      details: {
        'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      },
    })

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveTextContent('CS20 Case ×4')
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/2 selected items excluded/i)
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/CS20 Case Key/)
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/Locked Skin/)

    await waitFor(
      () => {
        const previewCall = fetchMock.mock.calls.find(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCall).toBeTruthy()
        const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
        expect(body.legs).toHaveLength(1)
        expect(body.legs[0]?.sku).toBe('crate-4669_stack')
      },
      { timeout: 2_000 },
    )
    expect(fetchMock).not.toHaveBeenCalledWith(
      expect.stringContaining('key-cs20_stack'),
      expect.anything(),
    )
  })
})
