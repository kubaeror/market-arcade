import { render, screen } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from './App'

const healthyBody = { status: 'ok', version: '0.1.0', database: 'ok' }

function stubFetch(body: unknown) {
  vi.stubGlobal(
    'fetch',
    vi.fn(async () => ({
      ok: true,
      json: async () => body,
    })),
  )
}

describe('VAULT730 placeholder', () => {
  beforeEach(() => {
    stubFetch(healthyBody)
  })

  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('renders the brand, hero and both balance pills', () => {
    render(<App />)

    expect(screen.getByRole('link', { name: /VAULT730/ })).toBeInTheDocument()
    expect(screen.getByText('Market Balance')).toBeInTheDocument()
    expect(screen.getByText('Vault Balance')).toBeInTheDocument()

    // Both starting balances render as $1,000.00.
    expect(screen.getAllByText('$1,000.00')).toHaveLength(2)
  })

  it('renders the hero copy and the data/attribution disclaimer', () => {
    render(<App />)

    expect(screen.getByText(/not a single real dollar/i)).toBeInTheDocument()
    expect(screen.getByText(/no affiliation with Valve or CS\.MONEY/i)).toBeInTheDocument()
    expect(screen.getByText(/simulated reference price/i)).toBeInTheDocument()
  })

  it('reports the API health state from /api/health', async () => {
    render(<App />)

    expect(await screen.findByText('api 0.1.0')).toBeInTheDocument()
    expect(screen.getByText('db ok')).toBeInTheDocument()
  })
})
