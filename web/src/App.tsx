import { useEffect, useState } from 'react'

import { formatUsd } from './lib/format'

type HealthState =
  | { kind: 'checking' }
  | { kind: 'online'; database: string; version: string }
  | { kind: 'offline' }

const NAV_ITEMS = [
  'Market',
  'VAULT730',
  'Exchange',
  'Inventory',
  'Quests',
  'Network',
  'Armory',
  'Tape',
  'News',
  'Portfolio',
]

const CATEGORIES = [
  'For you',
  'Knives',
  'Gloves',
  'Pistols',
  'Rifles',
  'SMGs',
  'Heavy',
  'Stickers',
  'Cases & Capsules',
  'Keys',
]

const STARTING_BALANCE_CENTS = 1_000_00 // $1,000.00 — starting Casual balance

function BalancePill({ label, cents, accent }: { label: string; cents: number; accent: 'cyan' | 'gold' }) {
  const text = accent === 'cyan' ? 'text-cyan' : 'text-gold'
  const dot = accent === 'cyan' ? 'bg-cyan' : 'bg-gold'
  return (
    <div className="flex items-center gap-2 rounded-full border border-line bg-surface px-4 py-1.5">
      <span className={`size-2 rounded-full ${dot}`} aria-hidden />
      <span className="text-xs text-text2">{label}</span>
      <span className={`font-mono text-sm font-semibold tabular-nums ${text}`}>
        {formatUsd(cents)}
      </span>
    </div>
  )
}

function HealthPill({ state }: { state: HealthState }) {
  if (state.kind === 'checking') {
    return <span className="text-text3">Checking API…</span>
  }
  if (state.kind === 'offline') {
    return (
      <span className="text-loss">
        API offline — start it with <code className="font-mono text-xs">make dev-api</code>
      </span>
    )
  }
  const dbOk = state.database === 'ok'
  return (
    <span className="flex items-center gap-2 font-mono text-xs tabular-nums">
      <span className="text-profit">api {state.version}</span>
      <span aria-hidden className="text-text3">
        ·
      </span>
      <span className={dbOk ? 'text-profit' : 'text-warn'}>
        db {dbOk ? 'ok' : 'unavailable'}
      </span>
    </span>
  )
}

function App() {
  const [health, setHealth] = useState<HealthState>({ kind: 'checking' })

  useEffect(() => {
    let cancelled = false
    const check = async () => {
      try {
        const response = await fetch('/api/health')
        const body = (await response.json()) as { database: string; version: string }
        if (!cancelled) {
          setHealth({ kind: 'online', database: body.database, version: body.version })
        }
      } catch {
        if (!cancelled) {
          setHealth({ kind: 'offline' })
        }
      }
    }
    void check()
    return () => {
      cancelled = true
    }
  }, [])

  return (
    <div className="min-h-screen">
      <header className="sticky top-0 z-10 border-b border-line bg-bg/90 backdrop-blur">
        <div className="mx-auto flex h-16 max-w-[1680px] items-center gap-6 px-6">
          <a href="/" className="flex items-center gap-2.5">
            <img src="/vault-mark.svg" alt="" className="size-8" />
            <span className="font-display text-lg font-bold tracking-tight">
              VAULT<span className="text-gold">730</span>
            </span>
          </a>
          <nav aria-label="Primary" className="hidden items-center gap-5 lg:flex">
            {NAV_ITEMS.map((item) => (
              <span
                key={item}
                className={
                  item === 'VAULT730'
                    ? 'border-b-2 border-gold pb-1 text-sm font-medium text-text'
                    : 'cursor-default text-sm text-text3'
                }
              >
                {item}
              </span>
            ))}
          </nav>
          <div className="ml-auto flex items-center gap-2">
            <BalancePill label="Market Balance" cents={STARTING_BALANCE_CENTS} accent="cyan" />
            <BalancePill label="Vault Balance" cents={STARTING_BALANCE_CENTS} accent="gold" />
          </div>
        </div>
      </header>

      <div className="border-b border-line bg-surface">
        <div className="mx-auto flex h-11 max-w-[1680px] items-center gap-5 overflow-x-auto px-6">
          {CATEGORIES.map((category, index) => (
            <span
              key={category}
              className={
                index === 0
                  ? 'micro-label whitespace-nowrap text-gold'
                  : 'micro-label cursor-default whitespace-nowrap text-text3'
              }
            >
              {category}
            </span>
          ))}
        </div>
      </div>

      <main className="mx-auto max-w-[1680px] px-6">
        <section className="mt-10 rounded-[14px] border border-line bg-surface p-10 lg:p-16">
          <p className="micro-label text-gold">Private economy sandbox · world always live</p>
          <h1 className="mt-4 font-display text-4xl font-bold tracking-tight lg:text-5xl">
            The Vault is being <span className="text-gold">assembled</span>.
          </h1>
          <p className="mt-4 max-w-2xl text-text2">
            Real CS2 skins, a real order book, a living market — and not a single real dollar.
            Every price, print and balance in VAULT730 is simulated and computed on the server;
            the browser only renders what the engine says.
          </p>
          <div className="mt-8 flex flex-wrap gap-3">
            <button
              type="button"
              className="cursor-default rounded-[10px] bg-gold px-6 py-2.5 font-display text-sm font-semibold text-bg"
            >
              Enter the Vault — soon
            </button>
            <button
              type="button"
              className="cursor-default rounded-[10px] border border-cyan/60 px-6 py-2.5 font-display text-sm font-semibold text-cyan"
            >
              Watch the tape — soon
            </button>
          </div>
          <p className="mt-6 text-xs text-text3">
            Ticks every 5 game minutes · speed presets x1–x1000 · one world, one active session
          </p>
        </section>

        <section className="mt-6 flex flex-wrap items-center justify-between gap-4 rounded-[14px] border border-line bg-raised px-6 py-4">
          <span className="micro-label text-text2">System status</span>
          <HealthPill state={health} />
        </section>
      </main>

      <footer className="mx-auto mt-16 max-w-[1680px] border-t border-line px-6 py-8 text-xs text-text3">
        <p>
          VAULT730 is a private, non-commercial fan project with no affiliation with Valve or
          CS.MONEY. Item names and imagery © Valve. Catalog data by ByMykel/CSGO-API (MIT).
          “Steam Price” is a simulated reference price, not the Steam Community Market price.
          No real money, no real trades — every amount shown is simulated.
        </p>
      </footer>
    </div>
  )
}

export default App
