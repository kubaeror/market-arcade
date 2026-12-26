/// <reference types="node" />
import { readFileSync, readdirSync } from 'node:fs'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { envelope, jsonResponse, makeCard, makeOutcome } from '../../test/gamesFixtures'
import { GameCaseCard, GameCaseSpotlight } from './GameCaseCard'
import { GameCaseFilters } from './GameCaseFilters'
import { GameOutcomeGrid } from './GameOutcomeGrid'
import { GameResultActions } from './GameResultActions'
import { DEFAULT_GAME_FILTERS } from '../../lib/gameFilters'

const css = readFileSync('src/index.css', 'utf8')
const GAME_TOKEN_UTILITY =
  /^(?:[^\s:]+:)*(?:bg|text|border|from|via|to|ring|shadow|outline|fill|stroke|accent)-game-/
const GAME_TOKEN_UTILITY_SOURCE =
  /(?:^|[^\w-])(?:[a-z0-9-]+:)*(?:bg|text|border|from|via|to|ring|shadow|outline|fill|stroke|accent)-game-[a-z0-9-]+/m
const BATCH_2_SCOPED_CLASSES = [
  'games-hero-icon',
  'games-pill-link',
  'games-ticket',
  'games-ticket-stat',
  'games-ticket-total',
  'games-quote-case',
  'games-roster-row',
  'games-lineup',
  'games-lineup-item',
  'games-lineup-panel',
  'games-lineup-slot',
  'games-lineup-thumb',
  'games-lineup-controls',
  'games-lineup-remove',
  'games-case-option',
  'games-pinned-panel',
  'games-pinned-row',
  'games-filter-shell',
  'games-choice-card',
  'games-mode-card',
  'games-mode-icon',
  'games-seat-card',
  'games-rules-panel',
  'games-arena-board',
  'games-round-panel',
  'games-reveal-cell',
  'games-winner-crown',
  'games-reveal-pending',
  'games-winner-banner',
  'games-seat-total',
  'games-stat-grid-tile',
  'games-console-grid',
  'games-count-badge',
  'games-stake-tray',
  'games-stake-line',
  'games-stake-remove',
  'games-inventory-card',
  'games-inventory-art',
  'games-ladder-rail',
  'games-ladder-step',
  'games-ladder-node',
  'games-ladder-remove',
  'games-target-filters',
  'games-preset-chip',
  'games-target-row',
  'games-fav-toggle',
  'games-use-btn',
  'games-preview-console',
  'games-chance-hero',
  'games-chance-dial',
  'games-chance-svg',
  'games-chance-track',
  'games-chance-fill',
  'games-chance-center',
  'games-chance-label',
  'games-chance-value',
  'games-chance-side',
  'games-value-flow',
  'games-value-tiles',
  'games-value-tile',
  'games-value-tile-target',
  'games-value-arrow',
  'games-preview-step',
  'games-preview-alert',
  'games-result-panel',
  'games-result-heading',
  'games-result-outcome',
  'games-result-empty',
]

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function catalogLookupFetch() {
  return vi.fn(async () =>
    jsonResponse(
      envelope({
        items: [{ sku: 'skin-ak47-redline_ft_normal', image: 'hero.png' }],
        missing: [],
        revision: 3,
      }),
    ),
  )
}

function renderUnthemed() {
  const fetchMock = catalogLookupFetch()
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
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
          <GameOutcomeGrid outcomes={[makeOutcome()]} />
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
  return { ...view, fetchMock }
}

function renderThemedSpotlight() {
  const fetchMock = catalogLookupFetch()
  vi.stubGlobal('fetch', fetchMock)
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  const view = render(
    <MemoryRouter>
      <QueryClientProvider client={client}>
        <div className="games-theme">
          <GameCaseSpotlight card={makeCard()} />
        </div>
      </QueryClientProvider>
    </MemoryRouter>,
  )
  return { ...view, fetchMock }
}

function gameTokenUtilityClasses(root: HTMLElement): string[] {
  return Array.from(root.querySelectorAll('[class]')).flatMap((node) =>
    Array.from(node.classList).filter((className) => GAME_TOKEN_UTILITY.test(className)),
  )
}

describe('KeyDrop theme scope guards', () => {
  it('keeps shared game components on default storefront classes without games-theme', async () => {
    const { container, fetchMock } = renderUnthemed()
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

    const outcomeGrid = screen.getByTestId('game-outcome-grid')
    expect(outcomeGrid.closest('.games-theme')).toBeNull()
    expect(outcomeGrid.querySelector('[data-testid="game-outcome"]')).toHaveClass('games-card')
    expect(gameTokenUtilityClasses(outcomeGrid)).toEqual([])

    const spotlight = screen.getByTestId('case-of-day')
    expect(spotlight).toHaveClass('bg-surface')
    expect(spotlight.querySelector('img')).toBeNull()
    expect(fetchMock).not.toHaveBeenCalled()
  })

  it('resolves Case of the Day catalog art only inside the themed scope', async () => {
    const { fetchMock } = renderThemedSpotlight()
    const spotlight = screen.getByTestId('case-of-day')
    await waitFor(() => {
      expect(spotlight.querySelector('img[src="/images/hero.png"]')).toHaveClass(
        'games-spotlight-image',
      )
    })
    expect(fetchMock).toHaveBeenCalled()
  })

  it('catches variant-prefixed direct game utilities in shared components', () => {
    expect(GAME_TOKEN_UTILITY.test('hover:text-game-gold')).toBe(true)
    expect(GAME_TOKEN_UTILITY.test('md:hover:bg-game-panel')).toBe(true)
    expect(GAME_TOKEN_UTILITY.test('sm:border-game-line-strong')).toBe(true)
    expect(GAME_TOKEN_UTILITY.test('games-card')).toBe(false)
    expect(GAME_TOKEN_UTILITY.test('text-text')).toBe(false)

    const files = readdirSync('src/components/games').filter(
      (name) => name.endsWith('.tsx') && !name.endsWith('.test.tsx'),
    )
    const offenders = files.filter((name) =>
      GAME_TOKEN_UTILITY_SOURCE.test(readFileSync(`src/components/games/${name}`, 'utf8')),
    )
    expect(offenders).toEqual([])
  })

  it('contains explicit scoped reduced-motion overrides for reel, pending, winner and gauge motion', () => {
    const reducedStart = css.lastIndexOf('@media (prefers-reduced-motion: reduce)')
    expect(reducedStart).toBeGreaterThan(-1)
    const reducedBlock = css.slice(reducedStart)
    expect(reducedBlock).toContain('.games-theme .games-reel-track-settle')
    expect(reducedBlock).toContain('.games-theme .games-reel-card-settle')
    expect(reducedBlock).toContain('.games-theme .games-reveal-pending')
    expect(reducedBlock).toContain('.games-theme .games-winner-banner')
    expect(reducedBlock).toMatch(/animation:\s*none/)
    expect(reducedBlock).not.toContain('!important')
    expect(css).not.toContain('--games-stage-bg')
  })

  it('scopes every games-* selector in index.css under .games-theme', () => {
    const offenders = css
      .split('\n')
      .map((line) => line.trim())
      .filter((line) => /^\.games-[a-z0-9-]+/.test(line))
      .filter(
        (line) =>
          line !== '.games-theme {' &&
          !line.startsWith('.games-theme ') &&
          !line.startsWith('.games-theme,') &&
          !line.startsWith('.games-theme:') &&
          !line.startsWith('.games-theme.'),
      )
    expect(offenders).toEqual([])
  })

  it('scopes every Batch 2 visual class selector under .games-theme', () => {
    for (const className of BATCH_2_SCOPED_CLASSES) {
      const classPattern = new RegExp(`\\.${className}(?![a-z0-9-])`)
      const lines = css.split('\n').filter((line) => classPattern.test(line))
      expect(lines.length).toBeGreaterThan(0)
      for (const line of lines) {
        expect(line.trim().startsWith('.games-theme ')).toBe(true)
      }
    }
  })
})
