/// <reference types="node" />
import { readFileSync } from 'node:fs'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { envelope, jsonResponse, makeCard } from '../../test/gamesFixtures'
import { GameCaseCard, GameCaseSpotlight } from './GameCaseCard'
import { GameCaseFilters } from './GameCaseFilters'
import { GameResultActions } from './GameResultActions'
import { DEFAULT_GAME_FILTERS } from '../../lib/gameFilters'

const css = readFileSync('src/index.css', 'utf8')
const GAME_TOKEN_UTILITY = /^(?:bg|text|border|from|via|to|ring|shadow|outline|fill|stroke|accent)-game-/

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderUnthemed() {
  vi.stubGlobal(
    'fetch',
    vi.fn(async () =>
      jsonResponse(
        envelope({
          items: [{ sku: 'skin-ak47-redline_ft_normal', image: 'hero.png' }],
          missing: [],
          revision: 3,
        }),
      ),
    ),
  )
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter>
      <QueryClientProvider client={client}>
        <div data-testid="unthemed-root">
          <GameCaseCard
            card={makeCard()}
            favorite
            onToggleFavorite={() => undefined}
          />
          <GameCaseSpotlight card={makeCard()} />
          <GameCaseFilters value={DEFAULT_GAME_FILTERS} onChange={() => undefined} />
          <GameResultActions
            outcomes={[
              {
                kind: 'instance',
                item_id: 'inst_1',
                sku: 'skin-ak47-redline_ft_normal',
                estimated_value_cents: 2_000,
              },
            ]}
          />
        </div>
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

function gameTokenUtilityClasses(root: HTMLElement): string[] {
  return Array.from(root.querySelectorAll('[class]')).flatMap((node) =>
    Array.from(node.classList).filter((className) => GAME_TOKEN_UTILITY.test(className)),
  )
}

describe('KeyDrop theme scope guards', () => {
  it('keeps shared game components on default storefront classes without games-theme', async () => {
    const { container } = renderUnthemed()
    expect(container.querySelector('.games-theme')).toBeNull()
    expect(gameTokenUtilityClasses(container)).toEqual([])

    const card = screen.getByTestId('game-case-card')
    expect(card).toHaveClass('bg-surface')
    expect(card).not.toHaveClass('games-theme')
    const favorite = screen.getByTestId('game-case-favorite')
    expect(favorite).toHaveClass('bg-canvas/85')
    expect(favorite).toHaveClass('games-favorite')

    const filters = screen.getByTestId('game-case-filters')
    expect(filters).toHaveClass('bg-surface')
    expect(screen.getByLabelText('Event tag')).toHaveClass('bg-bg/70')

    const actions = screen.getByTestId('game-result-actions')
    expect(actions).toHaveClass('games-result-actions')
    expect(actions).not.toHaveClass('bg-surface')

    const spotlight = screen.getByTestId('case-of-day')
    expect(spotlight).toHaveClass('bg-surface')
    await waitFor(() => {
      expect(spotlight.querySelector('img[src="/images/hero.png"]')).toHaveClass('hidden')
    })
  })

  it('contains explicit scoped reduced-motion overrides for reel animations', () => {
    const reducedStart = css.lastIndexOf('@media (prefers-reduced-motion: reduce)')
    expect(reducedStart).toBeGreaterThan(-1)
    const reducedBlock = css.slice(reducedStart)
    expect(reducedBlock).toContain('.games-theme .games-reel-track-settle')
    expect(reducedBlock).toContain('.games-theme .games-reel-card-settle')
    expect(reducedBlock).toMatch(/animation:\s*none/)
    expect(reducedBlock).not.toContain('!important')
    expect(css).not.toContain('--games-stage-bg')
  })
})
