import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  NOW_GROUP,
  groupCandidate,
  inventorySellCandidate,
  previewFixture,
  quotaFixture,
  renderSellModal,
  vaultFetchMock,
} from './SellToVaultModal.testSupport'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('SellToVaultModal grouped buyback', () => {
  it('groups candidates by SKU into Name ×N rows with expandable entries and group totals', async () => {
    const user = userEvent.setup()
    const akCandidates = [
      groupCandidate({ key: 'instance:inst_a', id: 'inst_a', variantLine: 'Field-Tested · 0.1000', unitValueCents: 1_000 }),
      groupCandidate({ key: 'instance:inst_b', id: 'inst_b', variantLine: 'Field-Tested · 0.2000', unitValueCents: 3_000 }),
      groupCandidate({ key: 'instance:inst_c', id: 'inst_c', variantLine: 'Field-Tested · 0.3000', unitValueCents: 2_000 }),
    ]
    const caseStack = groupCandidate({
      key: 'stack:stk_case',
      kind: 'stack',
      id: 'stk_case',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      variantLine: 'Stack',
      available: 4,
      unitValueCents: 100,
    })
    const fetchMock = vaultFetchMock({
      onPreview: (body) =>
        previewFixture({
          lines: body.items.map((item, index) => {
            const isInstance = Boolean(item.instance_id)
            const qty = Number(item.qty ?? 1)
            return {
              index,
              kind: isInstance ? 'instance' : 'stack',
              instance_id: item.instance_id ?? null,
              sku: isInstance ? 'skin-ak-redline_ft_normal' : String(item.sku),
              display_name: isInstance ? 'AK-47 | Redline' : 'CS20 Case',
              qty,
              unit_price_cents: isInstance ? 500 + index * 150 : 50,
              line_total_cents: isInstance ? 500 + index * 150 : qty * 50,
              retail_sale_cents: 900,
              intake_state: 'open',
              category_state: 'open',
            }
          }),
          total_cents: body.items.reduce(
            (sum, item, index) => sum + (item.instance_id ? 500 + index * 150 : Number(item.qty ?? 1) * 50),
            0,
          ),
          item_count: body.items.reduce((sum, item) => sum + Number(item.qty ?? 1), 0),
        }),
    })
    renderSellModal([...akCandidates, caseStack], { fetchMock })

    const groups = screen.getAllByTestId('sell-group')
    expect(groups).toHaveLength(2)
    expect(groups[0]).toHaveTextContent('AK-47 | Redline ×3')
    expect(groups[1]).toHaveTextContent('CS20 Case ×4')

    await user.click(within(groups[0]!).getByRole('button', { name: /Show 3 entries/i }))
    expect(within(groups[0]!).getAllByTestId('sell-group-entry')).toHaveLength(3)
    await user.click(within(groups[0]!).getByRole('button', { name: /Hide entries/i }))
    expect(within(groups[0]!).queryAllByTestId('sell-group-entry')).toHaveLength(0)

    await user.click(within(groups[0]!).getByRole('checkbox'))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('$60.00')
    expect(within(groups[0]!).getByTestId('sell-group-total')).toHaveTextContent('Group total $60.00')

    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_a', qty: 1 },
        { instance_id: 'inst_b', qty: 1 },
        { instance_id: 'inst_c', qty: 1 },
      ])
    })
    await waitFor(() => {
      expect(within(groups[0]!).getByTestId('sell-group-quote')).toHaveTextContent('$19.50')
    })
  })

  it('defaults partial quantities to the highest server buyback values first via the production inventory mapping', async () => {
    const user = userEvent.setup()
    const unique = [
      inventorySellCandidate({
        id: 'inst_a',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 100,
      }),
      inventorySellCandidate({
        id: 'inst_b',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 300,
      }),
      inventorySellCandidate({
        id: 'inst_c',
        sku: 'skin-ak-redline_ft_normal',
        name: 'AK-47 | Redline',
        unitValueCents: 1_000,
        buyback_cents: 200,
      }),
    ]
    expect(unique.map((candidate) => candidate.buybackCents)).toEqual([100, 300, 200])
    const stack = inventorySellCandidate({
      id: 'stk_case',
      kind: 'stack',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      qty: 5,
      unitValueCents: 100,
      buyback_cents: 40,
    })
    const fetchMock = vaultFetchMock({})
    renderSellModal([...unique, stack], { fetchMock })
    const groups = screen.getAllByTestId('sell-group')

    await user.click(within(groups[0]!).getByRole('checkbox'))
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for ak-47 \| redline/i }),
    )
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_b', qty: 1 },
        { instance_id: 'inst_c', qty: 1 },
      ])
    })

    await user.click(screen.getByRole('button', { name: 'Clear' }))
    await user.click(within(groups[1]!).getByRole('checkbox'))
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for cs20 case/i }),
    )
    await user.click(
      screen.getByRole('button', { name: /Decrease sell quantity for cs20 case/i }),
    )
    expect(screen.getByRole('textbox', { name: 'Sell quantity for CS20 Case' })).toHaveValue('3')
    await waitFor(() => {
      const previewCalls = fetchMock.mock.calls.filter(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      const last = previewCalls[previewCalls.length - 1]
      const body = JSON.parse(String((last?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([{ sku: 'crate-4669_stack', qty: 3 }])
    })
  })

  it('selects all eligible groups while skipping blocked/locked/non-tradable entries with explanations', async () => {
    const user = userEvent.setup()
    const now = NOW_GROUP
    const candidates = [
      groupCandidate({ key: 'instance:inst_ok', id: 'inst_ok', sku: 'skin-healthy', name: 'Healthy Skin' }),
      groupCandidate({
        key: 'stack:stk_promo',
        kind: 'stack',
        id: 'stk_promo',
        sku: 'crate-promo_stack',
        name: 'Promo Case',
        variantLine: 'Stack',
        available: 2,
        promoPurchase: true,
      }),
      groupCandidate({
        key: 'stack:stk_full',
        kind: 'stack',
        id: 'stk_full',
        sku: 'crate-full_stack',
        name: 'Full Case',
        variantLine: 'Stack',
        available: 2,
      }),
      groupCandidate({
        key: 'stack:stk_locked',
        kind: 'stack',
        id: 'stk_locked',
        sku: 'crate-locked_stack',
        name: 'Locked Case',
        variantLine: 'Stack',
        available: 2,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: now + 60_000,
        lockKind: 'purchase',
      }),
      groupCandidate({
        key: 'stack:stk_key',
        kind: 'stack',
        id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        variantLine: 'Stack',
        available: 2,
        tradable: false,
      }),
    ]
    const fetchMock = vaultFetchMock({
      intakeItems: [
        {
          sku: 'crate-full_stack',
          intake_state: 'full',
          category_state: 'open',
        },
      ],
    })
    renderSellModal(candidates, { fetchMock })
    await waitFor(() => {
      const full = screen
        .getAllByTestId('sell-group')
        .find((node) => node.getAttribute('data-sku') === 'crate-full_stack')
      expect(full).toBeTruthy()
      expect(within(full!).getByRole('note')).toHaveTextContent(/not buying right now/i)
    })
    const groups = screen.getAllByTestId('sell-group')
    const fullGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-full_stack')!
    const lockedGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-locked_stack')!
    const keyGroup = groups.find((node) => node.getAttribute('data-sku') === 'key-cs20_stack')!
    const promoGroup = groups.find((node) => node.getAttribute('data-sku') === 'crate-promo_stack')!

    expect(within(promoGroup).getByText('Promo · buyback capped')).toBeInTheDocument()
    expect(within(fullGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(lockedGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(keyGroup).getByRole('checkbox')).toBeDisabled()
    expect(within(keyGroup).getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)

    await user.click(screen.getByRole('button', { name: 'Select all' }))
    expect(screen.getByTestId('inventory-picker-toolbar')).toHaveTextContent('3 selected')
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual([
        { instance_id: 'inst_ok', qty: 1 },
        { sku: 'crate-promo_stack', qty: 2 },
      ])
    })
  })

  it('separates locked and listed counts in grouped headers and explains partial blocks', () => {
    const now = NOW_GROUP
    const unlock = now + 60_000
    const candidates = [
      // Locked non-listed group (partial: one locked, one available).
      inventorySellCandidate({
        id: 'lock_a',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        unitValueCents: 500,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: unlock,
        lockKind: 'purchase',
      }),
      inventorySellCandidate({
        id: 'lock_b',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        unitValueCents: 500,
      }),
      // Listed group (partial: one listed, one available).
      inventorySellCandidate({
        id: 'listed_a',
        sku: 'skin-listed_ft_normal',
        name: 'Listed Skin',
        unitValueCents: 600,
        status: 'listed',
      }),
      inventorySellCandidate({
        id: 'listed_b',
        sku: 'skin-listed_ft_normal',
        name: 'Listed Skin',
        unitValueCents: 600,
      }),
      // Mixed group: one listed, one locked, one available.
      inventorySellCandidate({
        id: 'mixed_a',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
        status: 'listed',
      }),
      inventorySellCandidate({
        id: 'mixed_b',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
        locked: true,
        lockedNonMarket: true,
        lockedMarket: false,
        unlockAtMs: unlock,
        lockKind: 'purchase',
      }),
      inventorySellCandidate({
        id: 'mixed_c',
        sku: 'skin-mixed_ft_normal',
        name: 'Mixed Skin',
        unitValueCents: 700,
      }),
    ]
    const fetchMock = vaultFetchMock({})
    renderSellModal(candidates, { fetchMock })
    const groups = screen.getAllByTestId('sell-group')
    const lockedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-locked_ft_normal')!
    const listedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-listed_ft_normal')!
    const mixedGroup = groups.find((node) => node.getAttribute('data-sku') === 'skin-mixed_ft_normal')!

    expect(lockedGroup).toHaveTextContent('Locked Skin ×2')
    expect(within(lockedGroup).getByText('Locked')).toBeInTheDocument()
    expect(within(lockedGroup).queryByText('Listed')).not.toBeInTheDocument()
    expect(within(lockedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)
    expect(within(lockedGroup).getByRole('checkbox')).toBeEnabled()

    expect(listedGroup).toHaveTextContent('Listed Skin ×2')
    expect(within(listedGroup).getByText('Listed')).toBeInTheDocument()
    expect(within(listedGroup).queryByText('Locked')).not.toBeInTheDocument()
    expect(within(listedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)

    expect(mixedGroup).toHaveTextContent('Mixed Skin ×3')
    expect(within(mixedGroup).getByText('Listed')).toBeInTheDocument()
    expect(within(mixedGroup).getByText('Locked')).toBeInTheDocument()
    expect(within(mixedGroup).getByRole('note')).toHaveTextContent(/unavailable/i)
  })

  it('previews totals, executes exact instance/stack items and renders a named USD receipt', async () => {
    const user = userEvent.setup()
    const akA = groupCandidate({ key: 'instance:inst_a', id: 'inst_a', unitValueCents: 1_000 })
    const akB = groupCandidate({ key: 'instance:inst_b', id: 'inst_b', unitValueCents: 1_200 })
    const stack = groupCandidate({
      key: 'stack:stk_case',
      kind: 'stack',
      id: 'stk_case',
      sku: 'crate-4669_stack',
      name: 'CS20 Case',
      variantLine: 'Stack',
      available: 3,
      unitValueCents: 100,
    })
    const previewLines = [
      {
        index: 0,
        kind: 'instance',
        instance_id: 'inst_a',
        sku: 'skin-ak-redline_ft_normal',
        display_name: 'AK-47 | Redline',
        qty: 1,
        unit_price_cents: 500,
        line_total_cents: 500,
        retail_sale_cents: 900,
        intake_state: 'open',
        category_state: 'open',
      },
      {
        index: 1,
        kind: 'instance',
        instance_id: 'inst_b',
        sku: 'skin-ak-redline_ft_normal',
        display_name: 'AK-47 | Redline',
        qty: 1,
        unit_price_cents: 700,
        line_total_cents: 700,
        retail_sale_cents: 900,
        intake_state: 'open',
        category_state: 'open',
      },
      {
        index: 2,
        kind: 'stack',
        instance_id: null,
        sku: 'crate-4669_stack',
        display_name: 'CS20 Case',
        qty: 3,
        unit_price_cents: 100,
        line_total_cents: 300,
        retail_sale_cents: 150,
        intake_state: 'open',
        category_state: 'open',
      },
    ]
    const fetchMock = vaultFetchMock({
      onPreview: () =>
        previewFixture({
          lines: previewLines,
          total_cents: 1_500,
          item_count: 5,
          balance_cents: 50_000,
        }),
      onBuyback: () => ({
        revision: 4,
        world_time_ms: NOW_GROUP,
        sold_instances: ['inst_a', 'inst_b'],
        sold_stacks: [
          { sku: 'crate-4669_stack', qty: 3, unit_price_cents: 100, total_cents: 300 },
        ],
        total_cents: 1_500,
        balance_before_cents: 50_000,
        balance_after_cents: 51_500,
        reserve_after_cents: 8_500,
        ledger_entry_id: 7,
        quota: quotaFixture(),
        message: 'Sold 5 item(s)',
        counterparty_label: 'VAULT730',
        profile_balance_delta_cents: 1_500,
        counterparty_balance_delta_cents: -1_500,
      }),
    })
    renderSellModal([akA, akB, stack], { fetchMock })
    await user.click(screen.getByRole('button', { name: 'Select all' }))
    const expectedItems = [
      { instance_id: 'inst_a', qty: 1 },
      { instance_id: 'inst_b', qty: 1 },
      { sku: 'crate-4669_stack', qty: 3 },
    ]
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(previewCall).toBeTruthy()
      const body = JSON.parse(String((previewCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual(expectedItems)
    })
    expect(screen.getByTestId('buyback-preview-total')).toHaveTextContent('$15.00')

    const sellButton = await screen.findByRole('button', { name: /Sell 5 items · \$15\.00/i })
    await waitFor(() => expect(sellButton).toBeEnabled())
    await user.click(sellButton)

    await waitFor(() => {
      const buybackCall = fetchMock.mock.calls.find(
        ([url]) =>
          String(url).startsWith('/api/vault/buyback') &&
          !String(url).startsWith('/api/vault/buyback/preview'),
      )
      expect(buybackCall).toBeTruthy()
      const body = JSON.parse(String((buybackCall?.[1] as RequestInit | undefined)?.body)) as {
        items: Array<Record<string, unknown>>
      }
      expect(body.items).toEqual(expectedItems)
    })

    const receipt = await screen.findByTestId('sell-success')
    expect(receipt).toHaveTextContent('AK-47 | Redline ×2')
    expect(receipt).toHaveTextContent('CS20 Case ×3')
    expect(receipt).toHaveTextContent('$12.00')
    expect(receipt).toHaveTextContent('$3.00')
    expect(receipt).toHaveTextContent('$15.00')
    expect(receipt).not.toHaveTextContent('skin-ak-redline_ft_normal')
    expect(receipt).not.toHaveTextContent('crate-4669_stack')
  })
})
