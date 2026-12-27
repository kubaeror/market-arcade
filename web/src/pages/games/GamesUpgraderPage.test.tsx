import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  GamesPreferences,
  UpgradePreviewResult,
  UpgradeRequest,
  UpgraderTargetView,
} from '../../api/games'
import type { InventoryItem } from '../../api/types'
import {
  GAME_NOW,
  envelope,
  errorResponse,
  jsonResponse,
  makeCasesOverview,
  makeInventoryItem,
  makeOutcome,
  makePreferences,
  makeStackInventoryItem,
  makeUpgradePreview,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgradeStepPreview,
  makeUpgraderTarget,
  makeUpgraderTargetPage,
} from '../../test/gamesFixtures'
import { GamesUpgraderPage } from './GamesUpgraderPage'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

type JsonInit = RequestInit & { headers?: Record<string, string> }

interface TargetCall {
  body: Record<string, unknown>
  key: string | null
}

interface PreviewCall {
  body: UpgradeRequest
}

interface ExecuteCall {
  body: UpgradeRequest
  key: string | null
}

type TargetHandler = (
  body: Record<string, unknown>,
) => Response | Promise<Response> | undefined

type PreviewHandler = (
  body: UpgradeRequest,
) => Response | Promise<Response> | undefined

type ExecuteHandler = (
  body: UpgradeRequest,
  key: string | null,
) => Response | Promise<Response> | undefined

interface HarnessOptions {
  inventory?: InventoryItem[]
  preferences?: Partial<GamesPreferences> | null
  targetItems?: UpgraderTargetView[]
  targetHandlers?: TargetHandler[]
  previewHandlers?: PreviewHandler[]
  executeHandlers?: ExecuteHandler[]
}

function renderUpgrader(options: HarnessOptions = {}) {
  const inventory = options.inventory ?? [
    makeInventoryItem({
      id: 'inst_1',
      instance_id: 'inst_1',
      unit_value_cents: 10_000,
      value_cents: 10_000,
      cost_basis_cents: 9_000,
    }),
  ]
  let preferences: Partial<GamesPreferences> | null =
    options.preferences === undefined ? makePreferences() : options.preferences
  const targetItems = options.targetItems ?? [makeUpgraderTarget()]
  const targetHandlers = [...(options.targetHandlers ?? [])]
  const previewHandlers = [...(options.previewHandlers ?? [])]
  const executeHandlers = [...(options.executeHandlers ?? [])]
  const targetsCalls: TargetCall[] = []
  const previewCalls: PreviewCall[] = []
  const executeCalls: ExecuteCall[] = []
  const preferencePatches: Array<{ key: string | null; body: Record<string, unknown> }> = []

  const fetchMock = vi.fn(async (input: RequestInfo | URL, rawInit?: RequestInit) => {
    const init = (rawInit ?? {}) as JsonInit
    const url = new URL(String(input), 'http://localhost')
    const method = init.method ?? 'GET'
    const headers = (init.headers ?? {}) as Record<string, string>
    const body = init.body ? JSON.parse(String(init.body)) : null

    if (url.pathname === '/api/inventory' && method === 'GET') {
      return jsonResponse({
        items: inventory,
        groups: [],
        total: inventory.length,
        revision: 3,
        world_time_ms: GAME_NOW,
      })
    }
    if (url.pathname === '/api/games/preferences' && method === 'GET') {
      if (preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      return jsonResponse(envelope(preferences as GamesPreferences))
    }
    if (url.pathname === '/api/games/preferences' && method === 'PATCH') {
      if (preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      preferencePatches.push({ key: headers['X-Idempotency-Key'] ?? null, body })
      preferences = { ...preferences, ...body }
      return jsonResponse(envelope(preferences as GamesPreferences))
    }
    if (url.pathname === '/api/games/upgrader/targets' && method === 'POST') {
      targetsCalls.push({ body: body ?? {}, key: headers['X-Idempotency-Key'] ?? null })
      const handler = targetHandlers.shift()
      if (handler) {
        const response = await handler(body ?? {})
        if (response) {
          return response
        }
      }
      const favoriteSkus = new Set(preferences?.favorite_target_skus ?? [])
      let items = targetItems.map((item) => ({
        ...item,
        favorite: favoriteSkus.has(item.sku) || item.favorite,
      }))
      if (body?.favorites_only) {
        items = items.filter((item) => item.favorite)
      }
      return jsonResponse(
        envelope(
          makeUpgraderTargetPage({
            items,
            total: items.length,
            next_cursor: null,
          }),
        ),
      )
    }
    if (url.pathname === '/api/games/upgrader/preview' && method === 'POST') {
      previewCalls.push({ body: body as UpgradeRequest })
      const handler = previewHandlers.shift()
      if (handler) {
        const response = await handler(body as UpgradeRequest)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(makeUpgradePreviewResult()))
    }
    if (url.pathname === '/api/games/upgrader/execute' && method === 'POST') {
      const key = headers['X-Idempotency-Key'] ?? null
      executeCalls.push({ body: body as UpgradeRequest, key })
      const handler = executeHandlers.shift()
      if (handler) {
        const response = await handler(body as UpgradeRequest, key)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(makeUpgradeResult()))
    }
    if (url.pathname === '/api/games/overview' && method === 'GET') {
      return jsonResponse(envelope(makeCasesOverview()))
    }
    if (url.pathname === '/api/catalog/lookup' && method === 'GET') {
      return jsonResponse({ items: [], missing: [], revision: 3, world_time_ms: GAME_NOW })
    }
    if (url.pathname === '/api/me' && method === 'GET') {
      return jsonResponse({ ...makePreferences(), id: 'p_1' })
    }
    return errorResponse('not_found', `unmocked ${method} ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
    <MemoryRouter initialEntries={['/games/upgrader']}>
      <QueryClientProvider client={client}>
        <GamesUpgraderPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
  return {
    view,
    fetchMock,
    targetsCalls,
    previewCalls,
    executeCalls,
    preferencePatches,
    client,
  }
}

async function selectStake(user: ReturnType<typeof userEvent.setup>, id = 'inst_1') {
  const suffix = id.replace(/^inst_/, '')
  const checkbox = await screen.findByRole('checkbox', {
    name: new RegExp(`\\(instance #${suffix}\\)$`),
  })
  await user.click(checkbox)
}

async function selectTarget(
  user: ReturnType<typeof userEvent.setup>,
  name: RegExp | string = /Use target: AWP \| Dragon Lore/i,
) {
  const button = await screen.findByRole('button', { name })
  await user.click(button)
}

describe('GamesUpgraderPage', () => {
  it('appliesScopedGamesThemeAndRendersChanceGaugeAndLostResultState', async () => {
    const user = userEvent.setup()
    const made = renderUpgrader({
      executeHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradeResult({
                won: false,
                delivered: null,
                delivered_expected_value_cents: null,
                delivered_actual_intrinsic_value_cents: null,
                message: 'Upgrade lost: target roll missed',
              }),
            ),
          ),
      ],
    })

    expect(made.view.container.querySelector('.games-theme')).not.toBeNull()
    expect(await screen.findByTestId('upgrader-item-picker')).toHaveClass(
      'games-panel',
      'games-item-picker',
    )
    expect(screen.getByTestId('upgrader-target-picker')).toHaveClass('games-panel')

    await selectStake(user)
    await selectTarget(user)
    const panel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() =>
      expect(within(panel).getByTestId('upgrader-chance-dial')).toHaveAttribute(
        'data-chance-bps',
        '4750',
      ),
    )
    expect(panel).toHaveClass('games-panel', 'games-preview-console')
    const dial = within(panel).getByTestId('upgrader-chance-dial')
    expect(dial).toHaveAttribute('data-chance-percent', '47.5')
    expect(within(panel).getByTestId('upgrader-preview-chance')).toHaveTextContent('47.50%')
    const gauge = within(panel).getByTestId('upgrader-chance-gauge')
    expect(gauge).toHaveClass('games-gauge')
    expect(gauge).toHaveAttribute('role', 'progressbar')
    expect(gauge).toHaveAttribute('aria-valuenow', '47.5')
    expect(within(panel).getByTestId('upgrader-chance-arc')).toHaveClass('games-chance-fill')

    const execute = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(execute).toBeEnabled())
    expect(execute).toHaveClass('games-cta')
    await user.click(execute)

    const result = await screen.findByTestId('upgrader-result')
    expect(result).toHaveAttribute('data-won', 'false')
    expect(result).toHaveClass('games-result-panel')
    expect(result.closest('.games-theme')).not.toBeNull()
    expect(within(result).getByText('Upgrade lost')).toBeInTheDocument()
    expect(result.querySelector('.games-result-empty')).not.toBeNull()
    expect(within(result).queryByTestId('game-outcome-grid')).not.toBeInTheDocument()
    expect(within(result).getByRole('button', { name: 'Replay' })).toHaveClass(
      'games-secondary',
    )
  })

  it('stylesWonUpgraderResultAndSkipsEntranceAnimationUnderReducedMotion', async () => {
    const user = userEvent.setup()
    const originalMatchMedia = window.matchMedia
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: vi.fn((query: string) => ({
        matches: query.includes('reduce'),
        media: query,
        onchange: null,
        addListener: vi.fn(),
        removeListener: vi.fn(),
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    })
    try {
      const made = renderUpgrader()
      expect(made.view.container.querySelector('.games-theme')).not.toBeNull()
      await selectStake(user)
      await selectTarget(user)
      const execute = await screen.findByRole('button', { name: /Execute upgrade/i })
      await waitFor(() => expect(execute).toBeEnabled())
      await user.click(execute)
      const result = await screen.findByTestId('upgrader-result')
      expect(result).toHaveAttribute('data-won', 'true')
      expect(result).toHaveClass('games-result-panel')
      expect(result).not.toHaveClass('animate-fade-in')
      expect(result.querySelector('.games-result-outcome')).not.toBeNull()
      expect(within(result).getByTestId('game-outcome-grid')).toBeInTheDocument()
      expect(within(result).getByTestId('game-result-actions')).toHaveClass(
        'games-result-actions',
      )
    } finally {
      Object.defineProperty(window, 'matchMedia', {
        writable: true,
        configurable: true,
        value: originalMatchMedia,
      })
    }
  })

  it('upgraderItemPickerDisablesLockedPromoAndCapsAt20', async () => {
    const user = userEvent.setup()
    const eligible = Array.from({ length: 21 }, (_, index) =>
      makeInventoryItem({
        id: `inst_${index + 1}`,
        instance_id: `inst_${index + 1}`,
        name: `Eligible Skin ${index + 1}`,
        sku: `skin-eligible-${index + 1}_ft_normal`,
        unit_value_cents: 1_000,
        value_cents: 1_000,
      }),
    )
    const locked = makeInventoryItem({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      name: 'Locked Skin',
      locked: true,
      status: 'locked',
      lock_kind: 'trade',
    })
    const promo = makeInventoryItem({
      id: 'inst_promo',
      instance_id: 'inst_promo',
      name: 'Promo Skin',
      promo_purchase: true,
    })
    const escrowed = makeInventoryItem({
      id: 'inst_listed',
      instance_id: 'inst_listed',
      name: 'Listed Skin',
      status: 'listed',
      escrow_order_id: 'ord_1',
    })
    const collateral = makeInventoryItem({
      id: 'inst_collateral',
      instance_id: 'inst_collateral',
      name: 'Collateral Skin',
      lock_kind: 'collateral',
    })
    const promoStack = makeStackInventoryItem({
      id: 'stk_promo',
      stack_id: 'stk_promo',
      promo_purchase: true,
      qty: 4,
    })
    renderUpgrader({
      inventory: [...eligible, locked, promo, escrowed, collateral, promoStack],
    })

    const lockedRow = (
      await screen.findAllByTestId('upgrader-inventory-item')
    ).find((node) => node.getAttribute('data-item-id') === 'inst_locked')!
    expect(within(lockedRow).getByRole('checkbox')).toBeDisabled()
    expect(lockedRow).toHaveTextContent(/Locked/i)

    const promoRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_promo')!
    expect(within(promoRow).getByRole('checkbox')).toBeDisabled()
    expect(promoRow).toHaveTextContent(/Promo purchase/i)

    const escrowRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_listed')!
    expect(within(escrowRow).getByRole('checkbox')).toBeDisabled()
    expect(escrowRow).toHaveTextContent(/Escrow/i)

    const collateralRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'inst_collateral')!
    expect(within(collateralRow).getByRole('checkbox')).toBeDisabled()
    expect(collateralRow).toHaveTextContent(/collateral/i)

    const promoStackRow = screen
      .getAllByTestId('upgrader-inventory-item')
      .find((node) => node.getAttribute('data-item-id') === 'stk_promo')!
    expect(within(promoStackRow).getByRole('spinbutton')).toBeDisabled()
    expect(promoStackRow).toHaveTextContent(/Promo purchase/i)

    for (const item of eligible.slice(0, 20)) {
      const checkbox = screen.getByRole('checkbox', {
        name: new RegExp(`\\(instance #${item.id.replace(/^inst_/, '')}\\)$`),
      })
      expect(checkbox).toBeEnabled()
      await user.click(checkbox)
    }
    expect(screen.getByTestId('upgrader-stake-units')).toHaveTextContent('20 / 20 units')
    const lastCheckbox = screen.getByRole('checkbox', { name: /\(instance #21\)$/ })
    expect(lastCheckbox).toBeDisabled()
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent('20 selected units')
  })

  it('presetsRequestServerSuggestionsButDisplayPreviewChanceAndFlags', async () => {
    const user = userEvent.setup()
    const target = makeUpgraderTarget({
      advisory_chance_bps: 6_200,
      expected_value_cents: 20_000,
      favorite: false,
    })
    const made = renderUpgrader({
      targetItems: [target],
      previewHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradePreviewResult({
                preview: makeUpgradePreview({
                  stake_value_cents: 10_000,
                  steps: [
                    makeUpgradeStepPreview({
                      raw_chance_bps: 4_750,
                      chance_bps: 4_750,
                      capped: false,
                      expected_prize_value_cents: 9_500,
                    }),
                  ],
                  cumulative_success_bps: 4_750,
                  cumulative_expected_prize_value_cents: 9_500,
                }),
              }),
            ),
          ),
      ],
    })

    await selectStake(user)
    const presetButton = screen.getByRole('button', { name: '×2' })
    await waitFor(() => expect(presetButton).toBeEnabled())
    await user.click(presetButton)

    await waitFor(() => {
      expect(
        made.targetsCalls.some(
          (call) =>
            call.body.preset === 'x2' &&
            call.body.stake_value_cents === 10_000 &&
            call.key === null,
        ),
      ).toBe(true)
    })
    const presetCall = made.targetsCalls.find((call) => call.body.preset === 'x2')!
    expect(Object.keys(presetCall.body)).toEqual(
      expect.arrayContaining(['preset', 'stake_value_cents', 'limit']),
    )
    expect(presetCall.body).not.toHaveProperty('favorites_only')

    const row = await screen.findByTestId('upgrader-target-row')
    expect(row).toHaveTextContent('$200.00')
    expect(within(row).getByTestId('upgrader-target-advisory-chance')).toHaveTextContent('62.00%')

    await selectTarget(user)
    await waitFor(() => expect(made.previewCalls.length).toBeGreaterThan(0))
    const previewBody = made.previewCalls[made.previewCalls.length - 1].body
    expect(previewBody).toMatchObject({
      instance_ids: ['inst_1'],
      stacks: [],
      target_sku: target.sku,
    })
    expect(previewBody).not.toHaveProperty('stop_on_win')

    const panel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() => expect(panel).toHaveTextContent('47.50%'))
    expect(within(panel).getByTestId('upgrader-preview-raw-chance')).toHaveTextContent('47.50%')
    expect(within(panel).getByTestId('upgrader-preview-chance')).toHaveTextContent('47.50%')
    expect(panel).not.toHaveTextContent('62.00%')
    expect(within(panel).getByTestId('upgrader-preview-target')).toHaveTextContent('$200.00')
    expect(within(panel).getByTestId('upgrader-preview-stake')).toHaveTextContent('$100.00')
    expect(panel).toHaveTextContent(/5% house edge/i)
    expect(panel).toHaveTextContent(/1% floor/i)
    expect(panel).toHaveTextContent(/80% cap/i)
    expect(panel).toHaveTextContent(/intrinsic/i)
    expect(within(panel).getByRole('progressbar')).toHaveAttribute('aria-valuenow', '47.5')
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeEnabled()
  })

  it('ladderBuilderAllOrNothingCopyAndCumulativePreview', async () => {
    const user = userEvent.setup()
    const first = makeUpgraderTarget({
      sku: 'skin-first_target_fn_normal',
      name: 'First Target',
      expected_value_cents: 20_000,
    })
    const second = makeUpgraderTarget({
      sku: 'skin-second_target_fn_normal',
      name: 'Second Target',
      expected_value_cents: 40_000,
    })
    const previewHandler: PreviewHandler = (body) => {
      if (!body.steps) {
        const requestedSku = body.target_sku
        const match = [first, second].find((target) => target.sku === requestedSku)
        return jsonResponse(
          envelope(
            makeUpgradePreviewResult({
              preview: makeUpgradePreview({
                stake_value_cents: 10_000,
                steps: [
                  makeUpgradeStepPreview({
                    step: 1,
                    target_sku: requestedSku ?? first.sku,
                    target_name: match?.name ?? first.name,
                    target_expected_value_cents:
                      match?.expected_value_cents ?? first.expected_value_cents,
                    raw_chance_bps: 4_750,
                    chance_bps: 4_750,
                    expected_prize_value_cents: 9_500,
                  }),
                ],
                cumulative_success_bps: 4_750,
                cumulative_expected_prize_value_cents: 9_500,
              }),
            }),
          ),
        )
      }
      return jsonResponse(
        envelope(
          makeUpgradePreviewResult({
            preview: makeUpgradePreview({
              stake_value_cents: 10_000,
              steps: [
                makeUpgradeStepPreview({
                  step: 1,
                  target_sku: first.sku,
                  target_name: first.name,
                  target_expected_value_cents: 20_000,
                  raw_chance_bps: 4_750,
                  chance_bps: 4_750,
                  expected_prize_value_cents: 9_500,
                }),
                makeUpgradeStepPreview({
                  step: 2,
                  target_sku: second.sku,
                  target_name: second.name,
                  target_expected_value_cents: 40_000,
                  stake_value_cents: 20_000,
                  raw_chance_bps: 4_750,
                  chance_bps: 4_750,
                  expected_prize_value_cents: 19_000,
                }),
              ],
              cumulative_success_bps: 2_256,
              cumulative_expected_prize_value_cents: 12_345,
            }),
          }),
        ),
      )
    }
    const made = renderUpgrader({
      targetItems: [first, second],
      previewHandlers: [previewHandler, previewHandler, previewHandler],
    })

    await selectStake(user)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(
      /All steps must win in order/i,
    )
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(
      /Only the final target pays/i,
    )
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/loss ends the plan/i)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/no stop or cash-out/i)
    expect(screen.getByTestId('upgrader-ladder-copy')).toHaveTextContent(/1-step plan stops on/i)

    await selectTarget(user, /Use target: First Target/i)
    await waitFor(() => expect(made.previewCalls.length).toBeGreaterThan(0))
    expect(made.previewCalls[0].body).toMatchObject({
      instance_ids: ['inst_1'],
      target_sku: first.sku,
    })

    await user.click(screen.getByRole('button', { name: 'Add step' }))
    const steps = await screen.findAllByTestId('upgrader-ladder-step')
    expect(steps).toHaveLength(2)
    expect(steps[0]).toHaveAttribute('data-step-index', '0')
    expect(steps[1]).toHaveAttribute('data-step-index', '1')

    await user.click(screen.getByRole('button', { name: /Select step 2/i }))
    await selectTarget(user, /Use target: Second Target/i)

    await waitFor(() => {
      expect(
        made.previewCalls.some(
          (call) =>
            Array.isArray(call.body.steps) &&
            call.body.steps.length === 2 &&
            call.body.steps[0].target_sku === first.sku &&
            call.body.steps[1].target_sku === second.sku,
        ),
      ).toBe(true)
    })
    const ladderPreview = made.previewCalls.find((call) => Array.isArray(call.body.steps))
    expect(ladderPreview?.body).not.toHaveProperty('target_sku')
    expect(ladderPreview?.body).not.toHaveProperty('stop_on_win')

    const previewPanel = await screen.findByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(previewPanel).getByTestId('upgrader-preview-cumulative-chance')).toHaveTextContent(
        '22.56%',
      )
    })
    expect(within(previewPanel).getByTestId('upgrader-preview-cumulative-ev')).toHaveTextContent(
      '$123.45',
    )
    const previewSteps = within(previewPanel).getAllByTestId('upgrader-preview-step')
    expect(previewSteps).toHaveLength(2)
    expect(previewSteps[0]).toHaveTextContent('First Target')
    expect(previewSteps[0]).toHaveTextContent('47.50%')
    expect(previewSteps[0]).toHaveTextContent('$95.00')
    expect(previewSteps[1]).toHaveTextContent('Second Target')
    expect(previewSteps[1]).toHaveTextContent('$190.00')

    await user.click(screen.getByRole('button', { name: /Remove step 1/i }))
    const remaining = screen.getAllByTestId('upgrader-ladder-step')
    expect(remaining).toHaveLength(1)
    expect(remaining[0]).toHaveTextContent('Second Target')

    await waitFor(() => {
      const last = made.previewCalls[made.previewCalls.length - 1]
      expect(last.body.target_sku).toBe(second.sku)
      expect(last.body).not.toHaveProperty('steps')
    })
    expect(screen.getByRole('button', { name: 'Add step' })).toBeEnabled()
  })

  it('executeUsesIdempotencyKeyRetrySameKeyThenNewUpgradeSameTargetClearsInputs', async () => {
    const user = userEvent.setup()
    const executeHandlers: ExecuteHandler[] = [
      () => Promise.reject(new TypeError('Failed to fetch')),
      () => jsonResponse(envelope(makeUpgradeResult())),
      () =>
        jsonResponse(
          envelope(
            makeUpgradeResult({
              record_id: 'game_000011',
              serial: 11,
              delivered: makeOutcome({
                item_id: 'inst_newer',
                sku: 'skin-awp-dragon-lore_fn_normal',
                estimated_value_cents: 21_000,
              }),
            }),
          ),
        ),
    ]
    const made = renderUpgrader({ executeHandlers })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())

    await user.click(executeButton)
    expect(
      await screen.findByText(/Cannot reach the VAULT730 server/i),
    ).toBeInTheDocument()
    expect(made.executeCalls).toHaveLength(1)
    expect(made.executeCalls[0].key).toBeTruthy()
    expect(made.executeCalls[0].body).toMatchObject({
      instance_ids: ['inst_1'],
      stacks: [],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    })

    const retry = await screen.findByRole('button', { name: /Retry/i })
    await user.click(retry)
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).toBe(made.executeCalls[0].key)

    const result = await screen.findByTestId('upgrader-result')
    expect(result).toHaveTextContent(/won/i)
    expect(within(result).getByRole('button', { name: 'Keep' })).toBeInTheDocument()
    expect(within(result).getByRole('button', { name: /Sell to VAULT/i })).toBeInTheDocument()
    expect(within(result).getByRole('button', { name: /List on Market/i })).toBeInTheDocument()
    expect(within(result).getByRole('link', { name: /game history/i })).toHaveAttribute(
      'href',
      '/games/history',
    )

    await user.click(within(result).getByRole('button', { name: 'Replay' }))
    const replayPanel = await screen.findByTestId('game-replay-panel')
    expect(replayPanel).toHaveTextContent('game_000010')
    expect(replayPanel).toHaveTextContent('AWP | Dragon Lore')
    expect(made.executeCalls).toHaveLength(2)
    await user.click(screen.getByRole('button', { name: 'Close dialog' }))

    const newUpgrade = screen.getByRole('button', { name: /New upgrade with same target/i })
    await user.click(newUpgrade)
    expect(screen.queryByTestId('upgrader-result')).not.toBeInTheDocument()
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent(/No stake selected/i)
    expect(screen.getByRole('button', { name: /Use target: AWP \| Dragon Lore/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    const checkbox = screen.getByRole('checkbox', { name: /\(instance #1\)/i })
    expect(checkbox).not.toBeChecked()
    await user.click(checkbox)
    const nextExecute = screen.getByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(nextExecute).toBeEnabled())
    await user.click(nextExecute)
    await waitFor(() => expect(made.executeCalls).toHaveLength(3))
    expect(made.executeCalls[2].key).toBeTruthy()
    expect(made.executeCalls[2].key).not.toBe(made.executeCalls[0].key)
    expect(made.executeCalls[2].body).toMatchObject({
      instance_ids: ['inst_1'],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    })
  })

  it('upgraderValidationErrorsAndDisabledStates', async () => {
    const user = userEvent.setup()
    const invalidPreview: UpgradePreviewResult = {
      valid: false,
      errors: [
        { code: 'upgrade_item_unavailable', message: 'Stake item is locked' },
        { code: 'upgrade_target_too_cheap', message: 'Target value must exceed stake' },
        { code: 'upgrade_chance_too_low', message: 'Raw chance is below the 1% floor' },
        { code: 'upgrade_target_invalid', message: 'Target has no usable price' },
      ],
      preview: null,
    }
    const first = makeUpgraderTarget({ name: 'First Target' })
    const second = makeUpgraderTarget({
      sku: 'skin-second_target_fn_normal',
      name: 'Second Target',
      expected_value_cents: 25_000,
    })
    const made = renderUpgrader({
      targetItems: [first, second],
      previewHandlers: [
        () => jsonResponse(envelope(invalidPreview)),
        () => jsonResponse(envelope(makeUpgradePreviewResult())),
      ],
    })

    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    expect(executeButton).toBeDisabled()
    expect(screen.getByTestId('upgrader-preview-panel')).toHaveTextContent(/Select stake items/i)

    await selectStake(user)
    expect(executeButton).toBeDisabled()
    await selectTarget(user, /Use target: First Target/i)

    const panel = screen.getByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(panel).getAllByTestId('upgrader-preview-error')).toHaveLength(4)
    })
    expect(within(panel).getByText('upgrade_item_unavailable')).toBeInTheDocument()
    expect(within(panel).getByText('Stake item is locked')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_target_too_cheap')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_chance_too_low')).toBeInTheDocument()
    expect(within(panel).getByText('upgrade_target_invalid')).toBeInTheDocument()
    const errorList = within(panel).getByTestId('upgrader-preview-errors')
    expect(within(errorList).getByText(/1% floor/i)).toBeInTheDocument()
    expect(within(errorList).getByText(/usable price/i)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeDisabled()
    expect(made.previewCalls.length).toBeGreaterThan(0)
    expect(made.executeCalls).toHaveLength(0)

    await selectTarget(user, /Use target: Second Target/i)
    await waitFor(() => {
      expect(screen.getByRole('button', { name: /Execute upgrade/i })).toBeEnabled()
    })
    expect(screen.getByTestId('upgrader-preview-panel')).not.toHaveTextContent(
      'upgrade_item_unavailable',
    )
  })

  it('favoritesTargetTogglePersistsViaPreferences', async () => {
    const user = userEvent.setup()
    const target = makeUpgraderTarget({ sku: 'skin-favorite_fn_normal', name: 'Favorite Target' })
    const made = renderUpgrader({
      preferences: makePreferences({ favorite_target_skus: [] }),
      targetItems: [target],
    })

    const row = await screen.findByTestId('upgrader-target-row')
    const addButton = within(row).getByRole('button', {
      name: /Add Favorite Target to favorites/i,
    })
    await waitFor(() => expect(addButton).toBeEnabled())
    await user.click(addButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(1))
    expect(made.preferencePatches[0].key).toBeTruthy()
    expect(made.preferencePatches[0].body).toEqual({
      favorite_target_skus: ['skin-favorite_fn_normal'],
    })

    await waitFor(() => {
      expect(screen.getByTestId('upgrader-pinned-favorites')).toHaveTextContent('Favorite Target')
    })
    const removeButton = await within(
      screen.getByTestId('upgrader-pinned-favorites'),
    ).findByRole('button', { name: /Remove Favorite Target from favorites/i })
    await waitFor(() => expect(removeButton).toBeEnabled())
    await user.click(removeButton)
    await waitFor(() => expect(made.preferencePatches).toHaveLength(2))
    expect(made.preferencePatches[1].key).toBeTruthy()
    expect(made.preferencePatches[1].key).not.toBe(made.preferencePatches[0].key)
    expect(made.preferencePatches[1].body).toEqual({ favorite_target_skus: [] })
    await waitFor(() => {
      expect(screen.queryByTestId('upgrader-pinned-favorites')).not.toBeInTheDocument()
    })
  })

  it('ladderStepKeepsTargetNameWhilePreviewLoadsAndWhenPreviewIsInvalid', async () => {
    const user = userEvent.setup()
    const loadingTarget = makeUpgraderTarget({
      sku: 'skin-loading_target_fn_normal',
      name: 'Loading Target',
    })
    const invalidTarget = makeUpgraderTarget({
      sku: 'skin-invalid_target_fn_normal',
      name: 'Invalid Target',
      expected_value_cents: 500,
    })
    const made = renderUpgrader({
      targetItems: [loadingTarget, invalidTarget],
      previewHandlers: [
        () => new Promise<Response>(() => {}),
        () =>
          jsonResponse(
            envelope({
              valid: false,
              errors: [
                {
                  code: 'upgrade_target_too_cheap',
                  message: 'Target value must exceed stake',
                },
              ],
              preview: null,
            }),
          ),
      ],
    })
    await selectStake(user)
    await selectTarget(user, /Use target: Loading Target/i)
    await waitFor(() => expect(made.previewCalls).toHaveLength(1))
    const loadingStep = screen.getByTestId('upgrader-ladder-step')
    expect(loadingStep).toHaveTextContent('Loading Target')
    expect(loadingStep).not.toHaveTextContent('skin-loading_target_fn_normal')
    expect(loadingStep).toHaveTextContent(/No valid preview yet/i)

    await selectTarget(user, /Use target: Invalid Target/i)
    const panel = screen.getByTestId('upgrader-preview-panel')
    await waitFor(() => {
      expect(within(panel).getByText('upgrade_target_too_cheap')).toBeInTheDocument()
    })
    const invalidStep = screen.getByTestId('upgrader-ladder-step')
    expect(invalidStep).toHaveTextContent('Invalid Target')
    expect(invalidStep).not.toHaveTextContent('skin-invalid_target_fn_normal')
    expect(invalidStep).toHaveTextContent(/No valid preview yet/i)
    expect(within(panel).getByText('Target value must exceed stake')).toBeInTheDocument()
  })

  it('preservesSelectionAfterValidationErrorAndUsesFreshKeyOnRetry', async () => {
    const user = userEvent.setup()
    const made = renderUpgrader({
      executeHandlers: [
        () => errorResponse('upgrade_item_unavailable', 'Item became unavailable', 400),
        () => jsonResponse(envelope(makeUpgradeResult())),
      ],
    })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)

    expect(await screen.findByText('Item became unavailable')).toBeInTheDocument()
    expect(made.executeCalls).toHaveLength(1)
    expect(screen.getByTestId('upgrader-selected-stake')).toHaveTextContent('AK-47 | Redline')
    expect(screen.getByRole('checkbox', { name: /\(instance #1\)$/i })).toBeChecked()

    await user.click(screen.getByRole('button', { name: /Execute upgrade/i }))
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).not.toBe(made.executeCalls[0].key)
    expect(await screen.findByTestId('upgrader-result')).toBeInTheDocument()
  })

  it('shows the server opt-in auto-sell summary for a won upgrader result', async () => {
    const user = userEvent.setup()
    renderUpgrader({
      preferences: { auto_sell_threshold_cents: 50_000, instant_resolve: true },
      executeHandlers: [
        () =>
          jsonResponse(
            envelope(
              makeUpgradeResult({
                auto_sell: {
                  threshold_cents: 50_000,
                  sold_groups: [
                    {
                      sku: 'skin-awp-dragon-lore_fn_normal',
                      display_name: 'AWP | Dragon Lore',
                      qty: 1,
                      proceeds_cents: 15_000,
                    },
                  ],
                  skipped_groups: [],
                  total_proceeds_cents: 15_000,
                  wallet_vault_after_cents: 115_000,
                },
              }),
            ),
          ),
      ],
    })
    await selectStake(user)
    await selectTarget(user)
    const executeButton = await screen.findByRole('button', { name: /Execute upgrade/i })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)
    const result = await screen.findByTestId('upgrader-result')
    const summary = await within(result).findByTestId('game-auto-sell-summary')
    expect(summary).toHaveTextContent('AWP | Dragon Lore ×1')
    expect(summary).toHaveTextContent('$150.00')
    expect(summary).toHaveTextContent(/Vault balance after \$1,150\.00/)
    expect(within(result).getByTestId('game-result-actions-empty')).toHaveTextContent(
      /auto-sold to VAULT/i,
    )
    expect(within(result).queryByRole('button', { name: /Sell/ })).not.toBeInTheDocument()
  })

  it('shows empty state when only locked or promo inventory exists and handles missing session preferences', async () => {
    const locked = makeInventoryItem({
      id: 'inst_locked',
      instance_id: 'inst_locked',
      locked: true,
      status: 'locked',
      promo_purchase: false,
    })
    const promo = makeInventoryItem({
      id: 'inst_promo',
      instance_id: 'inst_promo',
      promo_purchase: true,
    })
    renderUpgrader({ inventory: [locked, promo], preferences: null })
    expect(await screen.findAllByTestId('upgrader-inventory-item')).toHaveLength(2)
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(
      /No eligible stake items/i,
    )
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(/locked/i)
    expect(screen.getByTestId('upgrader-item-empty-state')).toHaveTextContent(/promo/i)
  })
})
