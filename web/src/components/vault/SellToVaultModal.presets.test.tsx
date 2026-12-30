import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  groupCandidate,
  renderSellModal,
  vaultFetchMock,
} from './SellToVaultModal.testSupport'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('SellToVaultModal T25/T26 preset and CSV field fill', () => {
  it('applies a saved Vault sell preset by filling filtered selection quantities without executing', async () => {
    const user = userEvent.setup()
    const candidates = [
      groupCandidate({
        key: 'stack:stk_alpha',
        kind: 'stack',
        id: 'stk_alpha',
        sku: 'sticker-1_stack',
        name: 'Sticker Alpha',
        variantLine: 'Stack',
        available: 3,
        unitValueCents: 500,
      }),
      groupCandidate({
        key: 'stack:stk_beta',
        kind: 'stack',
        id: 'stk_beta',
        sku: 'sticker-2_stack',
        name: 'Sticker Beta',
        variantLine: 'Stack',
        available: 2,
        unitValueCents: 300,
      }),
    ]
    const fetchMock = vaultFetchMock({
      preferences: {
        bulk_presets: [
          {
            id: 'preset_sell',
            name: 'Alpha only x1',
            kind: 'vault_sell',
            price_offset_bps: 0,
            sku_filters: ['sticker-1_stack'],
            group_qty_cap: 1,
            sort_by: 'value',
            sort_dir: 'desc',
          },
        ],
      },
    })
    renderSellModal(candidates, {
      fetchMock,
      initialSelection: [
        { key: 'stack:stk_alpha', qty: 3 },
        { key: 'stack:stk_beta', qty: 2 },
      ],
    })
    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_sell')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))

    const groups = screen.getAllByTestId('sell-group')
    expect(groups).toHaveLength(1)
    expect(groups[0]).toHaveAttribute('data-sku', 'sticker-1_stack')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('1 selected')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCalls.length).toBeGreaterThanOrEqual(2)
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 1 }])
    })
    expect(
      fetchMock.mock.calls.filter(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      ),
    ).toHaveLength(0)

    // "Select all visible" obeys the active SKU filter and qty cap rather than
    // falling back to all groups.
    await user.click(screen.getByRole('button', { name: 'Clear' }))
    expect(screen.getByRole('button', { name: 'Select all visible' })).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Select all visible' }))
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 1 }])
    })
  })

  it('drops initially preselected hidden instance groups when a preset filter/cap applies', async () => {
    const user = userEvent.setup()
    const candidates = [
      groupCandidate({
        key: 'instance:inst_a1',
        id: 'inst_a1',
        sku: 'skin-a_ft_normal',
        name: 'Skin A',
        variantLine: 'FT · 0.1000',
        unitValueCents: 1_000,
      }),
      groupCandidate({
        key: 'instance:inst_a2',
        id: 'inst_a2',
        sku: 'skin-a_ft_normal',
        name: 'Skin A',
        variantLine: 'FT · 0.2000',
        unitValueCents: 1_000,
      }),
      groupCandidate({
        key: 'instance:inst_b',
        id: 'inst_b',
        sku: 'skin-b_ft_normal',
        name: 'Skin B',
        variantLine: 'FT · 0.3000',
        unitValueCents: 9_999,
      }),
    ]
    const fetchMock = vaultFetchMock({
      preferences: {
        bulk_presets: [
          {
            id: 'preset_instances',
            name: 'A only x1',
            kind: 'vault_sell',
            price_offset_bps: 0,
            sku_filters: ['skin-a_ft_normal'],
            group_qty_cap: 1,
            sort_by: 'value',
            sort_dir: 'desc',
          },
        ],
      },
    })
    renderSellModal(candidates, {
      fetchMock,
      initialSelection: [
        { key: 'instance:inst_a1', qty: 1 },
        { key: 'instance:inst_a2', qty: 1 },
        { key: 'instance:inst_b', qty: 1 },
      ],
    })
    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_instances')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('1 selected')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ instance_id: 'inst_a1', qty: 1 }])
    })
  })

  it('sorts Vault groups by real catalog liquidity tier deterministically', async () => {
    const user = userEvent.setup()
    const make = (suffix: string, value: number) =>
      groupCandidate({
        key: `stack:stk_${suffix}`,
        kind: 'stack',
        id: `stk_${suffix}`,
        sku: `skin-${suffix}_stack`,
        name: `Skin ${suffix.toUpperCase()}`,
        variantLine: 'Stack',
        available: 1,
        unitValueCents: value,
      })
    const candidates = [make('a', 1_000), make('b', 1_000), make('c', 1_000)]
    const fetchMock = vaultFetchMock({
      catalogItems: [
        { sku: 'skin-a_stack', liquidity_tier: 'low' },
        { sku: 'skin-b_stack', liquidity_tier: 'high' },
        { sku: 'skin-c_stack', liquidity_tier: 'medium' },
      ],
    })
    renderSellModal(candidates, { fetchMock })
    expect(screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku'))).toEqual([
      'skin-a_stack',
      'skin-b_stack',
      'skin-c_stack',
    ])
    await user.selectOptions(screen.getByLabelText('Group sort field'), 'liquidity')
    await waitFor(() =>
      expect(
        screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku')),
      ).toEqual(['skin-b_stack', 'skin-c_stack', 'skin-a_stack']),
    )
    await user.selectOptions(screen.getByLabelText('Group sort direction'), 'asc')
    await waitFor(() =>
      expect(
        screen.getAllByTestId('sell-group').map((node) => node.getAttribute('data-sku')),
      ).toEqual(['skin-a_stack', 'skin-c_stack', 'skin-b_stack']),
    )
  })

  it('applies imported CSV quantities to selection fields without executing buyback', async () => {
    const user = userEvent.setup()
    const candidate = groupCandidate({
      key: 'stack:stk_alpha',
      kind: 'stack',
      id: 'stk_alpha',
      sku: 'sticker-1_stack',
      name: 'Sticker Alpha',
      variantLine: 'Stack',
      available: 4,
      unitValueCents: 500,
    })
    const fetchMock = vaultFetchMock({})
    renderSellModal([candidate], { fetchMock })
    fireEvent.change(screen.getByLabelText('CSV text'), {
      target: { value: 'sku,name,qty,price_usd\r\nsticker-1_stack,Sticker Alpha,2,5.00' },
    })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    await user.click(screen.getByRole('button', { name: 'Apply 1 valid row to fields' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('2 selected')
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'sticker-1_stack', qty: 2 }])
    })
    expect(
      fetchMock.mock.calls.filter(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      ),
    ).toHaveLength(0)
  })
})
