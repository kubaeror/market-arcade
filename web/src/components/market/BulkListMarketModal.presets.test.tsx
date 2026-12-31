import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { BasketLeg } from '../../api/types'
import { resolveSkuName } from '../../lib/itemNames'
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

describe('BulkListMarketModal T25/T26 presets, CSV and templates', () => {
  const preset = {
    id: 'preset_cases',
    name: 'Cases off 2%',
    kind: 'listing',
    price_offset_bps: -200,
    sku_filters: ['crate-4669_stack'],
    group_qty_cap: 2,
    sort_by: 'value',
    sort_dir: 'desc',
  }

  it('applies a saved preset by filling fields and leaves execution to explicit confirm', async () => {
    const user = userEvent.setup()
    const entries = [
      stack(),
      item({ id: 'inst_ak', instance_id: 'inst_ak' }),
    ]
    const details = {
      'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
    }
    const { fetchMock } = renderModal(entries, {
      details,
      preferences: { bulk_presets: [preset] },
    })

    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_cases')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveAttribute('data-sku', 'crate-4669_stack')
    expect(screen.getByLabelText('Price offset percent')).toHaveValue('-2')
    expect(screen.getByLabelText('Preset SKU filter')).toHaveValue('crate-4669_stack')
    expect(screen.getByLabelText('Group qty cap')).toHaveValue('2')
    await waitFor(() => {
      expect(within(rows[0]!).getByLabelText('Limit price')).toHaveValue('1.47')
      const previewCall = fetchMock.mock.calls
        .filter(([url]) => String(url).endsWith('/api/market/baskets/preview'))
        .at(-1)
      expect(previewCall).toBeTruthy()
      const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
      expect(body.legs).toEqual([
        {
          kind: 'limit',
          side: 'sell',
          sku: 'crate-4669_stack',
          price_cents: 147,
          qty: 2,
        },
      ])
    })
    expect(rows[0]).toHaveTextContent('listing 2 now')
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)
    expect(screen.getByRole('button', { name: /List 1 order/i })).toBeEnabled()
  })

  it('saves a named preset through PATCH /api/me/preferences with idempotency key', async () => {
    const user = userEvent.setup()
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    await waitFor(() => expect(screen.getByLabelText('Preset name')).toBeEnabled())
    await user.type(screen.getByLabelText('Price offset percent'), '-1.5')
    await user.type(screen.getByLabelText('Preset name'), 'Cases dip')
    await user.click(screen.getByRole('button', { name: 'Save preset' }))

    await waitFor(() => {
      const patchCall = fetchMock.mock.calls.find(([url, init]) =>
        String(url).endsWith('/api/me/preferences') && (init?.method ?? 'GET') === 'PATCH',
      )
      expect(patchCall).toBeTruthy()
      if (!patchCall) return
      const headers = (patchCall[1] as RequestInit).headers as Record<string, string>
      expect(headers['X-Idempotency-Key']).toMatch(/^pref-/)
      const body = readBody(patchCall[1] as RequestInit) as {
        bulk_presets: Array<Record<string, unknown>>
      }
      expect(body.bulk_presets).toHaveLength(1)
      expect(body.bulk_presets[0]).toMatchObject({
        name: 'Cases dip',
        kind: 'listing',
        price_offset_bps: -150,
        group_qty_cap: 10_000,
      })
    })
  })

  it('previews CSV import per row and applies fields without executing', async () => {
    const user = userEvent.setup()
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    const csv = 'sku,name,qty,price_usd\r\ncrate-4669_stack,CS20 Case,2,2.25'
    fireEvent.change(screen.getByLabelText('CSV text'), { target: { value: csv } })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    expect(screen.getByTestId('bulk-csv-preview')).toHaveTextContent('CS20 Case')
    await user.click(screen.getByRole('button', { name: 'Apply 1 valid row to fields' }))

    const row = screen.getByTestId('bulk-list-row')
    await waitFor(() => expect(within(row).getByLabelText('Limit price')).toHaveValue('2.25'))
    expect(screen.getByTestId('bulk-csv-import-note')).toHaveTextContent(/nothing was executed/i)
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/preview'),
      )
      const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
      expect(body.legs[0]).toMatchObject({ sku: 'crate-4669_stack', qty: 2, price_cents: 225 })
    })
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)

    fireEvent.change(screen.getByLabelText('CSV text'), {
      target: { value: 'sku,name,qty,price_usd\r\ncrate-4669_stack,CS20 Case,2,0.00' },
    })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    expect(screen.getByTestId('bulk-csv-errors')).toHaveTextContent(/Row 1/)
    expect(screen.queryByRole('button', { name: /Apply 1 valid row/i })).not.toBeInTheDocument()
  })

  it('requires inline confirmation before running a basket template and stops/reports failed legs', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_cases',
      name: 'Two-leg run',
      legs: [
        { sku: 'crate-4669_stack', qty: 1, price_cents: 150 },
        { sku: 'skin-second_ft_normal', qty: 1, price_cents: 500 },
      ],
    }
    const { fetchMock } = renderModal([], {
      preferences: { basket_templates: [template] },
      onPreview: (body) =>
        body.legs[0]?.sku === 'skin-second_ft_normal'
          ? previewResponse(body, () => ({ fail: 'Second leg rejected.' }))
          : previewResponse(body),
    })
    const templateCard = await screen.findByTestId('basket-template')
    expect(templateCard).toHaveTextContent('Two-leg run')

    await user.click(within(templateCard).getByRole('button', { name: 'Run template' }))
    expect(screen.getByTestId('template-confirm')).toBeInTheDocument()
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)

    // Confirmation checkbox is mandatory before the confirm button enables.
    expect(screen.getByRole('button', { name: 'Confirm run template' })).toBeDisabled()
    await user.click(screen.getByRole('checkbox', { name: /confirm sequential execution/i }))
    await user.click(screen.getByRole('button', { name: 'Confirm run template' }))

    await waitFor(() => {
      const result = screen.getByTestId('template-run-result')
      expect(result).toHaveTextContent('executed 1 · failed 1 · skipped 0')
      expect(result).toHaveTextContent('Second leg rejected.')
    })
    const executes = fetchMock.mock.calls.filter(([url]) =>
      String(url).endsWith('/api/market/baskets/execute'),
    )
    expect(executes).toHaveLength(1)
    const body = readBody(executes[0]?.[1] as RequestInit) as { legs: BasketLeg[] }
    expect(body.legs[0]?.sku).toBe('crate-4669_stack')
  })

  it('stops a three-leg template on execute failure after preview and reports remaining legs skipped', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_three',
      name: 'Three-leg run',
      legs: [
        { sku: 'crate-4669_stack', qty: 1, price_cents: 150 },
        { sku: 'skin-second_ft_normal', qty: 1, price_cents: 500 },
        { sku: 'skin-third_ft_normal', qty: 1, price_cents: 700 },
      ],
    }
    const { fetchMock } = renderModal([], {
      preferences: { basket_templates: [template] },
      onExecute: (body) => {
        const sku = body.legs[0]?.sku
        const failed = sku === 'skin-second_ft_normal'
        return {
          revision: 2,
          world_time_ms: NOW,
          stop_on_failure: false,
          legs: [
            {
              index: 0,
              kind: 'limit',
              sku,
              status: failed ? 'failed' : 'executed',
              error: failed
                ? { code: 'item_locked', message: 'Execute rejected second leg.' }
                : null,
              order: null,
              ladder: null,
              iceberg: null,
              released_cents: 0,
              released_units: 0,
              trades: [],
            },
          ],
          executed: failed ? 0 : 1,
          failed: failed ? 1 : 0,
          skipped: 0,
        }
      },
    })
    const templateCard = await screen.findByTestId('basket-template')
    await user.click(within(templateCard).getByRole('button', { name: 'Run template' }))
    await user.click(screen.getByRole('checkbox', { name: /confirm sequential execution/i }))
    await user.click(screen.getByRole('button', { name: 'Confirm run template' }))

    await waitFor(() => {
      const result = screen.getByTestId('template-run-result')
      expect(result).toHaveTextContent('executed 1 · failed 1 · skipped 1')
      expect(result).toHaveTextContent('Execute rejected second leg.')
      expect(result).toHaveTextContent(`${resolveSkuName('skin-third_ft_normal')} · skipped`)
    })
    const executes = fetchMock.mock.calls.filter(([url]) =>
      String(url).endsWith('/api/market/baskets/execute'),
    )
    expect(executes).toHaveLength(2)
    const skus = executes.map(
      ([, init]) => (readBody(init as RequestInit) as { legs: BasketLeg[] }).legs[0]?.sku,
    )
    expect(skus).toEqual(['crate-4669_stack', 'skin-second_ft_normal'])
  })

  it('loads a template into modal fields only without executing', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_load',
      name: 'Load only',
      legs: [{ sku: 'crate-4669_stack', qty: 2, price_cents: 333 }],
    }
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
      preferences: { basket_templates: [template] },
    })
    const templateCard = await screen.findByTestId('basket-template')
    await user.click(within(templateCard).getByRole('button', { name: 'Load template' }))
    const row = await screen.findByTestId('bulk-list-row')
    await waitFor(() => expect(within(row).getByLabelText('Limit price')).toHaveValue('3.33'))
    expect(screen.getByTestId('template-loaded-note')).toHaveTextContent(/confirm/i)
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)
  })
})
