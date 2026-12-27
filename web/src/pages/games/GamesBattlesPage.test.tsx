import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  BattleQuote,
  BattleRequest,
  BattleResult,
  GamesPreferences,
} from '../../api/games'
import {
  GAME_NOW,
  envelope,
  errorResponse,
  jsonResponse,
  makeBattleBot,
  makeBattleCaseInfo,
  makeBattleOutcomeWire,
  makeBattleQuote,
  makeBattleResult,
  makeBattleSeatResult,
  makeCard,
  makeCasesOverview,
  makeOutcome,
  makePreferences,
} from '../../test/gamesFixtures'
import { GamesBattlesPage } from './GamesBattlesPage'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const cards = [
  makeCard({ id: 'gcase_0001', name: 'Alpha Case', price_cents: 2_500 }),
  makeCard({
    id: 'gcase_0002',
    name: 'Second Case',
    price_cents: 4_000,
    rarity: 'rare',
    family: 'chance_10',
  }),
  makeCard({
    id: 'gcase_0003',
    name: 'Third Case',
    price_cents: 1_000,
    rarity: 'epic',
    family: 'chance_5',
  }),
]
const cardById = new Map(cards.map((card) => [card.id, card]))

const bots = [
  makeBattleBot(),
  makeBattleBot({
    firm_id: 'firm_2',
    actor_id: 'bot_2',
    name: 'Beta Bot',
    archetype: 'steady',
    initials: 'BB',
    avatar_color: '#22c55e',
  }),
  makeBattleBot({
    firm_id: 'firm_3',
    actor_id: 'bot_3',
    name: 'Gamma Bot',
    archetype: 'grinder',
    initials: 'GB',
    avatar_color: '#f59e0b',
  }),
]

function caseInfo(caseId: string) {
  const card = cardById.get(caseId) ?? cards[0]
  return makeBattleCaseInfo({
    id: card.id,
    name: card.name,
    price_cents: card.price_cents,
    rarity: card.rarity,
    pool_type: card.pool_type,
    theme: card.theme,
  })
}

function quoteForBody(body: BattleRequest): BattleQuote {
  const caseCards = body.case_ids.map(caseInfo)
  const entryFee = caseCards.reduce((sum, card) => sum + card.price_cents, 0)
  const selected = bots.slice(0, body.opponents)
  return makeBattleQuote({
    valid: true,
    errors: [],
    mode: body.mode,
    case_ids: body.case_ids,
    case_cards: caseCards,
    entry_fee_cents: entryFee,
    opponents: body.opponents,
    eligible_bots: bots,
    selected_bots: selected,
    can_execute: selected.length === body.opponents,
  })
}

function resultForBody(
  body: BattleRequest,
  overrides: Partial<BattleResult> = {},
): BattleResult {
  const caseCards = body.case_ids.map(caseInfo)
  const entryFee = caseCards.reduce((sum, card) => sum + card.price_cents, 0)
  const selected = bots.slice(0, body.opponents)
  const mode = body.mode
  const playerPerCase = mode === 'underdog' ? 500 : 2_000
  const botPerCase = 1_000
  const makeOutcomes = (prefix: string, value: number) =>
    body.case_ids.map((_, index) =>
      makeBattleOutcomeWire({
        case_index: index,
        outcome: makeOutcome({
          item_id: `${prefix}_${index}`,
          sku: index % 2 === 0 ? 'skin-ak47-redline_ft_normal' : 'skin-target',
          estimated_value_cents: value,
          roll_bps: 4_000 + index,
        }),
      }),
    )
  const playerValue = playerPerCase * body.case_ids.length
  const botValue = botPerCase * body.case_ids.length
  const seats = [
    makeBattleSeatResult({
      outcome_value_cents: playerValue,
      outcomes: makeOutcomes('inst_player', playerPerCase),
    }),
    ...selected.map((bot, index) =>
      makeBattleSeatResult({
        seat_index: index + 1,
        actor_id: bot.actor_id,
        actor_kind: 'bot',
        actor_name: bot.name,
        is_winner: false,
        entry_fee_cents: entryFee,
        outcome_value_cents: botValue,
        outcomes: makeOutcomes(`inst_bot_${index + 1}`, botPerCase),
      }),
    ),
  ]
  const total = seats.reduce((sum, seat) => sum + seat.outcome_value_cents, 0)
  return makeBattleResult({
    mode,
    case_ids: body.case_ids,
    case_cards: caseCards,
    entry_fee_cents: entryFee,
    seats,
    winner_seat: 0,
    player_outcome_value_cents: total,
    total_outcome_value_cents: total,
    player_net_cents: total - entryFee,
    message: `Alice won the ${mode === 'highest' ? 'Highest' : 'Underdog'} case battle`,
    ...overrides,
  })
}

type QuoteHandler = (
  body: BattleRequest,
) => Response | Promise<Response> | undefined
type ExecuteHandler = (
  body: BattleRequest,
  key: string | null,
) => Response | Promise<Response> | undefined

function renderBattles(options: {
  preferences?: Partial<GamesPreferences>
  quoteHandlers?: QuoteHandler[]
  executeHandlers?: ExecuteHandler[]
} = {}) {
  let preferences: GamesPreferences = makePreferences(options.preferences)
  const quoteHandlers = [...(options.quoteHandlers ?? [])]
  const executeHandlers = [...(options.executeHandlers ?? [])]
  const quoteCalls: Array<{ body: BattleRequest; key: string | null }> = []
  const executeCalls: Array<{ body: BattleRequest; key: string | null }> = []
  const postPaths: string[] = []
  const fetchMock = vi.fn(async (input: RequestInfo | URL, rawInit?: RequestInit) => {
    const init = rawInit ?? {}
    const url = new URL(String(input), 'http://localhost')
    const method = init.method ?? 'GET'
    const headers = (init.headers ?? {}) as Record<string, string>
    const body = init.body ? JSON.parse(String(init.body)) : null
    if (method === 'POST') {
      postPaths.push(url.pathname)
    }
    if (url.pathname === '/api/games/overview' && method === 'GET') {
      return jsonResponse(
        envelope(
          makeCasesOverview({
            case_of_day: 'gcase_0001',
            cases: cards,
          }),
        ),
      )
    }
    if (url.pathname === '/api/games/preferences' && method === 'GET') {
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/preferences' && method === 'PATCH') {
      preferences = { ...preferences, ...body } as GamesPreferences
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/battles/quote' && method === 'POST') {
      const request = body as BattleRequest
      quoteCalls.push({ body: request, key: headers['X-Idempotency-Key'] ?? null })
      const handler = quoteHandlers.shift()
      if (handler) {
        const response = await handler(request)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(quoteForBody(request)))
    }
    if (url.pathname === '/api/games/battles' && method === 'POST') {
      const request = body as BattleRequest
      const key = headers['X-Idempotency-Key'] ?? null
      executeCalls.push({ body: request, key })
      const handler = executeHandlers.shift()
      if (handler) {
        const response = await handler(request, key)
        if (response) {
          return response
        }
      }
      return jsonResponse(envelope(resultForBody(request)))
    }
    if (url.pathname === '/api/catalog/lookup' && method === 'GET') {
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      const names: Record<string, string> = {
        'skin-ak47-redline_ft_normal': 'AK-47 | Redline',
        'skin-target': 'AK-47 | Target',
      }
      return jsonResponse({
        items: skus.map((sku) => ({
          sku,
          name: names[sku] ?? sku,
          image: `${sku}.png`,
        })),
        missing: [],
        revision: 3,
        world_time_ms: GAME_NOW,
      })
    }
    return errorResponse('not_found', `unmocked ${method} ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
    <MemoryRouter initialEntries={['/games/battles']}>
      <QueryClientProvider client={client}>
        <GamesBattlesPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
  return { view, fetchMock, quoteCalls, executeCalls, postPaths, client }
}

async function addCase(
  user: ReturnType<typeof userEvent.setup>,
  caseId: string,
) {
  const option = (await screen.findAllByTestId('battle-case-option')).find(
    (node) => node.getAttribute('data-case-id') === caseId,
  )!
  await user.click(
    within(option).getByRole('button', { name: /^Add to battle/ }),
  )
}

describe('GamesBattlesPage', () => {
  it('appliesScopedGamesThemeAndBattleVisualPrimitivesInsideTheScope', async () => {
    const user = userEvent.setup()
    const made = renderBattles({ preferences: { instant_resolve: true } })

    expect(made.view.container.querySelector('.games-theme')).not.toBeNull()
    expect(screen.getByTestId('battle-case-picker').closest('.games-theme')).not.toBeNull()
    expect(screen.getByTestId('battle-case-sequence-panel')).toHaveClass('games-panel')
    expect(screen.getByTestId('battle-mode-selector')).toHaveClass('games-panel')
    expect(screen.getByRole('button', { name: /^Highest/i })).toHaveClass(
      'games-choice-card',
      'games-mode-card',
    )
    expect(screen.getByRole('button', { name: /^1v1/i })).toHaveClass(
      'games-choice-card',
      'games-seat-card',
    )

    await addCase(user, 'gcase_0001')
    const quotePanel = await screen.findByTestId('battle-quote-panel')
    expect(quotePanel).toHaveClass('games-panel', 'games-panel-glow', 'games-ticket')
    expect(screen.getByTestId('battle-sequence-item')).toHaveClass('games-lineup-item')
    expect(within(quotePanel).getByTestId('battle-quote-case')).toHaveClass('games-quote-case')

    const execute = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(execute).toBeEnabled())
    expect(execute).toHaveClass('games-cta')
    await user.click(execute)

    const result = await screen.findByTestId('battle-result')
    expect(result).toHaveAttribute('data-won', 'true')
    expect(result).toHaveClass('games-result-panel')
    expect(result.closest('.games-theme')).not.toBeNull()
    expect(within(result).getByTestId('battle-seat-reveal')).toHaveClass('games-arena-board')
    expect(await screen.findByTestId('battle-winner-summary')).toHaveClass('games-winner-banner')
    const outcomeGrid = within(result).getAllByTestId('game-outcome-grid')[0]
    expect(outcomeGrid.querySelector('[data-testid="game-outcome"]')).toHaveClass('games-card')
    expect(within(result).getByTestId('game-result-actions')).toHaveClass('games-result-actions')
  })

  it('appliesLostBattleResultStylingWithoutPlayerResultActions', async () => {
    const user = userEvent.setup()
    const made = renderBattles({
      preferences: { instant_resolve: true },
      executeHandlers: [
        (body) =>
          jsonResponse(
            envelope(
              resultForBody(body, {
                winner_seat: 1,
                player_outcome_value_cents: 0,
                player_net_cents: -2_500,
              }),
            ),
          ),
      ],
    })
    await addCase(user, 'gcase_0001')
    const execute = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(execute).toBeEnabled())
    await user.click(execute)
    const result = await screen.findByTestId('battle-result')
    expect(result).toHaveAttribute('data-won', 'false')
    expect(result).toHaveClass('games-result-panel')
    expect(within(result).getAllByText('Bot won').length).toBeGreaterThan(0)
    expect(within(result).queryByTestId('game-result-actions')).not.toBeInTheDocument()
    expect(made.executeCalls).toHaveLength(1)
  })

  it('quoteShowsRosterAndExecuteSendsIdempotencyKeyRetrySameKey', async () => {
    const user = userEvent.setup()
    const made = renderBattles({
      preferences: { instant_resolve: true },
      executeHandlers: [
        () => Promise.reject(new TypeError('Failed to fetch')),
        () => jsonResponse(envelope(resultForBody({ case_ids: ['gcase_0001'], opponents: 1, mode: 'highest' }))),
      ],
    })

    await addCase(user, 'gcase_0001')
    await waitFor(() => expect(made.quoteCalls).toHaveLength(1))
    expect(made.quoteCalls[0].body).toEqual({
      case_ids: ['gcase_0001'],
      opponents: 1,
      mode: 'highest',
    })
    expect(made.quoteCalls[0].key).toBeNull()

    const quotePanel = await screen.findByTestId('battle-quote-panel')
    await waitFor(() => expect(quotePanel).toHaveTextContent('$25.00'))
    expect(quotePanel).toHaveTextContent('Alpha Bot')
    expect(quotePanel).toHaveTextContent(/momentum/i)
    expect(quotePanel).toHaveTextContent(/5,000\.00/)
    expect(quotePanel).toHaveTextContent(/1,000\.00/)
    expect(quotePanel).toHaveTextContent(/non-binding/i)
    expect(quotePanel).toHaveTextContent(/roster may change at execute/i)
    expect(quotePanel).toHaveTextContent('Highest')

    await user.click(screen.getByRole('button', { name: 'Execute battle' }))
    const errorPanel = await screen.findByTestId('battle-execute-error')
    expect(errorPanel).toHaveTextContent(/Cannot reach the VAULT730 server/i)
    expect(made.executeCalls).toHaveLength(1)
    expect(made.executeCalls[0].key).toBeTruthy()
    expect(made.executeCalls[0].body).toEqual({
      case_ids: ['gcase_0001'],
      opponents: 1,
      mode: 'highest',
    })

    await user.click(within(errorPanel).getByRole('button', { name: /^Retry$/ }))
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).toBe(made.executeCalls[0].key)
    expect(made.executeCalls[1].body).toEqual(made.executeCalls[0].body)

    const result = await screen.findByTestId('battle-result')
    expect(result).toHaveTextContent('game_000020')
    expect(within(result).getByTestId('battle-seat-reveal')).toBeInTheDocument()
  })

  it('resultRevealModeAwareSeatsWinnerAndRematchFreshQuoteKey', async () => {
    const user = userEvent.setup()
    const made = renderBattles({
      preferences: { instant_resolve: true },
      executeHandlers: [
        (body) => jsonResponse(envelope(resultForBody(body))),
        (body) => jsonResponse(envelope(resultForBody(body, { record_id: 'game_000021', serial: 21 }))),
      ],
    })

    await user.click(screen.getByRole('button', { name: /^Underdog/i }))
    expect(screen.getByRole('button', { name: /^Underdog/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    await addCase(user, 'gcase_0001')
    await waitFor(() => expect(made.quoteCalls).toHaveLength(1))
    expect(made.quoteCalls[0].body.mode).toBe('underdog')

    const executeButton = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)

    const result = await screen.findByTestId('battle-result')
    expect(result).toHaveAttribute('data-mode', 'underdog')
    const reveal = within(result).getByTestId('battle-seat-reveal')
    expect(reveal).toHaveTextContent(/Lowest total wins/i)
    expect(reveal).toHaveTextContent('Seat 0 · Alice')
    expect(reveal).toHaveTextContent('Seat 1 · Alpha Bot')
    expect(within(reveal).getAllByTestId('battle-seat-total')).toHaveLength(2)
    expect(reveal).toHaveTextContent(/winner takes all items/i)

    const actions = within(result).getByTestId('game-result-actions')
    expect(within(actions).getByRole('button', { name: 'Keep' })).toBeInTheDocument()
    expect(within(actions).getByRole('button', { name: 'Sell all' })).toBeInTheDocument()
    expect(within(actions).getByRole('button', { name: /List on Market/i })).toBeInTheDocument()
    expect(within(actions).getByRole('button', { name: /Sell all below \$X/i })).toBeInTheDocument()

    const quotesBeforeRematch = made.quoteCalls.length
    await user.click(within(result).getByRole('button', { name: /^Rematch$/ }))
    await waitFor(() => {
      expect(screen.queryByTestId('battle-result')).not.toBeInTheDocument()
      expect(made.quoteCalls.length).toBeGreaterThan(quotesBeforeRematch)
    })
    const rematchExecute = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(rematchExecute).toBeEnabled())
    await user.click(rematchExecute)
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).toBeTruthy()
    expect(made.executeCalls[1].key).not.toBe(made.executeCalls[0].key)
    expect(made.executeCalls[1].body).toEqual(made.executeCalls[0].body)
    expect(made.executeCalls[1].body).toEqual({
      case_ids: ['gcase_0001'],
      opponents: 1,
      mode: 'underdog',
    })
  })

  it('insufficientBotsAndValidationErrorsStructured', async () => {
    const user = userEvent.setup()
    const invalidQuote = makeBattleQuote({
      valid: false,
      can_execute: false,
      errors: [
        {
          code: 'insufficient_battle_bots',
          message: 'insufficient battle bots: requested 1, available 0',
          field: 'opponents',
        },
      ],
      eligible_bots: [],
      selected_bots: [],
    })
    const made = renderBattles({
      preferences: { instant_resolve: true },
      quoteHandlers: [() => jsonResponse(envelope(invalidQuote))],
      executeHandlers: [
        () =>
          errorResponse(
            'insufficient_battle_bots',
            'insufficient battle bots: requested 2, available 1',
            409,
            { requested: 2, available: 1 },
          ),
        () =>
          errorResponse('insufficient_funds', 'not enough Vault funds', 400, {
            required_cents: 2_500,
            available_cents: 1_000,
          }),
      ],
    })

    await addCase(user, 'gcase_0001')
    const quoteErrors = await screen.findByTestId('battle-quote-errors')
    expect(quoteErrors).toHaveTextContent('insufficient_battle_bots')
    expect(quoteErrors).toHaveTextContent(
      'insufficient battle bots: requested 1, available 0',
    )
    expect(quoteErrors).toHaveTextContent('field: opponents')
    expect(screen.getByRole('button', { name: 'Execute battle' })).toBeDisabled()
    expect(made.executeCalls).toHaveLength(0)

    await user.click(screen.getByRole('button', { name: /^3-way/i }))
    await waitFor(() => expect(made.quoteCalls).toHaveLength(2))
    expect(made.quoteCalls[1].body.opponents).toBe(2)

    const executeButton = screen.getByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)
    const firstError = await screen.findByTestId('battle-execute-error')
    expect(firstError).toHaveTextContent('insufficient_battle_bots')
    expect(firstError).toHaveTextContent('requested 2')
    expect(firstError).toHaveTextContent('available 1')
    expect(made.executeCalls).toHaveLength(1)

    await user.click(screen.getByRole('button', { name: 'Execute battle' }))
    await waitFor(() => expect(made.executeCalls).toHaveLength(2))
    expect(made.executeCalls[1].key).not.toBe(made.executeCalls[0].key)
    const secondError = await screen.findByTestId('battle-execute-error')
    expect(secondError).toHaveTextContent('insufficient_funds')
    expect(secondError).toHaveTextContent(/required \$25\.00/i)
    expect(secondError).toHaveTextContent(/available \$10\.00/i)
  })

  it('shows the server opt-in auto-sell summary for a player-won battle', async () => {
    const user = userEvent.setup()
    renderBattles({
      preferences: { auto_sell_threshold_cents: 10_000, instant_resolve: true },
      executeHandlers: [
        (body) =>
          jsonResponse(
            envelope(
              resultForBody(body, {
                auto_sell: {
                  threshold_cents: 10_000,
                  sold_groups: [
                    {
                      sku: 'skin-ak47-redline_ft_normal',
                      display_name: 'AK-47 | Redline',
                      qty: 2,
                      proceeds_cents: 1_500,
                    },
                  ],
                  skipped_groups: [],
                  total_proceeds_cents: 1_500,
                  wallet_vault_after_cents: 101_500,
                },
              }),
            ),
          ),
      ],
    })
    await addCase(user, 'gcase_0001')
    const executeButton = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)
    const result = await screen.findByTestId('battle-result')
    const summary = await within(result).findByTestId('game-auto-sell-summary')
    expect(summary).toHaveTextContent('AK-47 | Redline ×2')
    expect(summary).toHaveTextContent('$15.00')
    expect(summary).toHaveTextContent(/Vault balance after \$1,015\.00/)
    expect(within(result).getByTestId('game-result-actions-empty')).toHaveTextContent(
      /auto-sold to VAULT/i,
    )
    expect(within(result).queryByRole('button', { name: /Sell/ })).not.toBeInTheDocument()
  })

  it('replayRevealUsesStoredResultNoMutation', async () => {
    const user = userEvent.setup()
    const made = renderBattles({ preferences: { instant_resolve: true } })
    await addCase(user, 'gcase_0001')
    const executeButton = await screen.findByRole('button', { name: 'Execute battle' })
    await waitFor(() => expect(executeButton).toBeEnabled())
    await user.click(executeButton)
    const result = await screen.findByTestId('battle-result')
    expect(result).toHaveTextContent('game_000020')
    expect(made.executeCalls).toHaveLength(1)
    const postsBeforeReplay = made.postPaths.filter(
      (path) => path === '/api/games/battles',
    ).length

    await user.click(within(result).getByRole('button', { name: 'Replay reveal' }))
    expect(screen.getByTestId('battle-result')).toHaveTextContent('game_000020')
    expect(
      made.postPaths.filter((path) => path === '/api/games/battles').length,
    ).toBe(postsBeforeReplay)
    expect(made.executeCalls).toHaveLength(1)
  })

  it('opponentsCounts1v1_3way_4wayAndCaseSequenceRepetitionMax5', async () => {
    const user = userEvent.setup()
    const made = renderBattles({ preferences: { instant_resolve: true } })
    await screen.findAllByTestId('battle-case-option')
    expect(screen.getByRole('button', { name: /^Highest/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(screen.getByRole('button', { name: /^1v1/i })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    for (let index = 0; index < 5; index += 1) {
      await addCase(user, 'gcase_0001')
      await waitFor(() => expect(made.quoteCalls.length).toBe(index + 1))
      expect(made.quoteCalls[index].body.case_ids).toHaveLength(index + 1)
      expect(made.quoteCalls[index].body.opponents).toBe(1)
      expect(made.quoteCalls[index].body.mode).toBe('highest')
    }
    const lastQuote = made.quoteCalls[4].body
    expect(lastQuote.case_ids).toEqual([
      'gcase_0001',
      'gcase_0001',
      'gcase_0001',
      'gcase_0001',
      'gcase_0001',
    ])
    const sequenceItems = screen.getAllByTestId('battle-sequence-item')
    expect(sequenceItems).toHaveLength(5)
    expect(sequenceItems.map((item) => item.getAttribute('data-order'))).toEqual([
      '1',
      '2',
      '3',
      '4',
      '5',
    ])
    const addButtons = screen.getAllByRole('button', { name: /^Add to battle/ })
    expect(addButtons.every((button) => (button as HTMLButtonElement).disabled)).toBe(true)

    await user.click(screen.getAllByRole('button', { name: /Remove Alpha Case from battle/i })[0])
    await waitFor(() => expect(made.quoteCalls.length).toBe(6))
    expect(made.quoteCalls[5].body.case_ids).toHaveLength(4)
    expect(
      screen
        .getAllByRole('button', { name: /^Add to battle.*Alpha Case/i })
        .some((button) => !(button as HTMLButtonElement).disabled),
    ).toBe(true)

    await user.click(screen.getByRole('button', { name: /^3-way/i }))
    await waitFor(() => {
      const last = made.quoteCalls[made.quoteCalls.length - 1]
      expect(last.body.opponents).toBe(2)
    })
    await user.click(screen.getByRole('button', { name: /^4-way/i }))
    await waitFor(() => {
      const last = made.quoteCalls[made.quoteCalls.length - 1]
      expect(last.body.opponents).toBe(3)
    })
    await user.click(screen.getByRole('button', { name: /^1v1/i }))
    await waitFor(() => {
      const last = made.quoteCalls[made.quoteCalls.length - 1]
      expect(last.body.opponents).toBe(1)
      expect(last.body.mode).toBe('highest')
    })
  })
})
