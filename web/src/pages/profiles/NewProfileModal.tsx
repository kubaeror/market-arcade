import { useEffect, useMemo, useRef, useState } from 'react'
import { Check, Shield, Sparkles, UserPlus } from 'lucide-react'

import type { Avatar, BootstrapResponse, Difficulty, DifficultyInfo } from '../../api/types'
import { useResetOnChange } from '../../hooks/useResetOnChange'
import { cn } from '../../lib/cn'
import { formatRateBps, formatUsd, initialsFor } from '../../lib/format'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { Modal } from '../../components/ui/Modal'

export interface NewProfilePayload {
  name: string
  difficulty: Difficulty
  avatar: Avatar
}

const AVATAR_COLORS = [
  '#2e5d8f',
  '#a34d7a',
  '#2f7d5b',
  '#8b5a2b',
  '#6b4fbb',
  '#b45309',
  '#0f766e',
  '#be123c',
]

function validateName(raw: string): string | null {
  const name = raw.trim()
  if (name.length === 0) {
    return 'Enter a profile name.'
  }
  if (name.length > 24) {
    return 'Name must be at most 24 characters.'
  }
  if (
    Array.from(raw).some((character) => {
      const code = character.codePointAt(0) ?? 0
      return code < 0x20 || code === 0x7f
    })
  ) {
    return 'Name cannot contain control characters.'
  }
  return null
}

function feeSummary(difficulty: DifficultyInfo): string {
  return difficulty.seller_fee_tiers
    .map((tier) =>
      tier.below_gross_cents == null
        ? `${formatRateBps(tier.rate_bps, tier.rate_bps % 100 === 0 ? 0 : 1)} at/above all gross`
        : `${formatRateBps(tier.rate_bps, tier.rate_bps % 100 === 0 ? 0 : 1)} below ${formatUsd(tier.below_gross_cents)}`,
    )
    .join(' · ')
}

export function NewProfileModal({
  open,
  bootstrap,
  loading,
  error,
  onClose,
  onSubmit,
}: {
  open: boolean
  bootstrap: BootstrapResponse | undefined
  loading: boolean
  error: unknown
  onClose: () => void
  onSubmit: (payload: NewProfilePayload) => void
}) {
  const [name, setName] = useState('')
  const [initials, setInitials] = useState('')
  const [initialsTouched, setInitialsTouched] = useState(false)
  const [color, setColor] = useState(AVATAR_COLORS[0])
  const [difficulty, setDifficulty] = useState<Difficulty>('standard')
  const [submitted, setSubmitted] = useState(false)
  // Synchronous guard against rapid double Enter/click before the parent's
  // `loading` prop has re-rendered; reset on close or when an error surfaces.
  const submitLock = useRef(false)

  useResetOnChange(open, () => {
    if (open) {
      setName('')
      setInitials('')
      setInitialsTouched(false)
      setColor(AVATAR_COLORS[0])
      setDifficulty('standard')
      setSubmitted(false)
    }
  })
  useEffect(() => {
    if (open) {
      submitLock.current = false
    }
  }, [open])

  useEffect(() => {
    if (error) {
      submitLock.current = false
    }
  }, [error])

  const nameError = submitted || name.length > 0 ? validateName(name) : null
  const derivedInitials = initialsTouched ? initials : initialsFor(name)
  const cleanInitials =
    (derivedInitials || '').replace(/[^a-zA-Z0-9]/g, '').slice(0, 2).toUpperCase() || 'V7'
  const difficulties = bootstrap?.difficulties ?? []
  const selectedDifficulty = difficulties.find((entry) => entry.id === difficulty)
  const errorText = useMemo(() => {
    if (!error) {
      return null
    }
    if (error instanceof Error) {
      return error.message
    }
    return 'Could not create profile. Please try again.'
  }, [error])

  const submit = () => {
    setSubmitted(true)
    if (loading || submitLock.current || validateName(name) != null) {
      return
    }
    submitLock.current = true
    onSubmit({
      name: name.trim(),
      difficulty,
      avatar: { initials: cleanInitials, color },
    })
  }

  return (
    <Modal
      open={open}
      onClose={onClose}
      size="xl"
      title={
        <span className="flex items-center gap-2">
          <UserPlus className="size-4 text-lavender-dim" aria-hidden /> New trader profile
        </span>
      }
      description="Profiles are local to this world — no passwords, no email. Difficulty is chosen once and is permanent."
      footer={
        <>
          <Button variant="ghost" onClick={onClose} disabled={loading}>
            Cancel
          </Button>
          <Button
            variant="primary"
            loading={loading}
            onClick={submit}
            disabled={Boolean(nameError) || loading}
          >
            Create &amp; start
          </Button>
        </>
      }
    >
      <div className="space-y-5">
        <div className="grid gap-4 md:grid-cols-[1fr_220px]">
          <div className="space-y-3">
            <label className="block">
              <span className="mb-1 flex items-center justify-between text-xs font-medium text-text2">
                Display name
                <span className={cn('num text-[10px]', name.trim().length > 24 ? 'text-loss' : 'text-text3')}>
                  {name.trim().length}/24
                </span>
              </span>
              <input
                data-autofocus
                type="text"
                value={name}
                maxLength={40}
                placeholder="e.g. NovaTrader"
                onChange={(event) => {
                  setName(event.target.value)
                  if (!initialsTouched) {
                    setInitials(initialsFor(event.target.value))
                  }
                }}
                onKeyDown={(event) => {
                  if (event.key === 'Enter') {
                    event.preventDefault()
                    submit()
                  }
                }}
                aria-invalid={Boolean(nameError)}
                className={cn(
                  'h-10 w-full rounded-control border bg-bg px-3 text-sm text-text outline-none placeholder:text-text3',
                  nameError ? 'border-loss/60' : 'border-line focus:border-purple/60',
                )}
              />
              {nameError && (
                <p role="alert" className="mt-1 text-[11px] text-loss">
                  {nameError}
                </p>
              )}
              <p className="mt-1 text-[10px] text-text3">
                Names are unique among active profiles (case-insensitive) and become reusable after
                retirement.
              </p>
            </label>

            <div>
              <span className="mb-1.5 block text-xs font-medium text-text2">Initials</span>
              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={derivedInitials}
                  maxLength={2}
                  aria-label="Avatar initials"
                  onChange={(event) => {
                    setInitialsTouched(true)
                    setInitials(event.target.value.replace(/[^a-zA-Z0-9]/g, '').toUpperCase())
                  }}
                  className="num h-9 w-16 rounded-control border border-line bg-bg text-center text-sm font-bold tracking-wider text-text outline-none focus:border-purple/60"
                />
                <span className="text-[11px] text-text3">1–2 letters or digits shown on your avatar.</span>
              </div>
            </div>
          </div>

          <div className="flex flex-col items-center justify-center rounded-card border border-line bg-bg/40 p-4">
            <span
              className="flex size-20 items-center justify-center rounded-full text-2xl font-bold text-white shadow-pop ring-4 ring-white/5"
              style={{ backgroundColor: color }}
              aria-hidden
            >
              {cleanInitials}
            </span>
            <p className="mt-2 max-w-full truncate font-display text-sm font-semibold text-text">
              {name.trim() || 'Your trader'}
            </p>
            <div className="mt-2 grid w-full grid-cols-4 gap-2">
              {AVATAR_COLORS.map((swatch) => (
                <button
                  key={swatch}
                  type="button"
                  aria-label={`Choose avatar color ${swatch}`}
                  aria-pressed={color === swatch}
                  onClick={() => setColor(swatch)}
                  className={cn(
                    'flex aspect-square items-center justify-center rounded-full border-2 transition-transform hover:scale-110',
                    color === swatch ? 'border-white' : 'border-transparent',
                  )}
                  style={{ backgroundColor: swatch }}
                >
                  {color === swatch && <Check className="size-3.5 text-white" aria-hidden />}
                </button>
              ))}
            </div>
          </div>
        </div>

        <div>
          <div className="mb-2 flex items-center justify-between">
            <span className="text-xs font-medium text-text2">Choose difficulty</span>
            <span className="text-[10px] text-text3">Permanent · shown in rankings and achievements</span>
          </div>
          {difficulties.length === 0 ? (
            <p className="rounded-card border border-dashed border-line px-4 py-5 text-center text-xs text-text3">
              Loading difficulty options…
            </p>
          ) : (
            <div className="grid gap-3 md:grid-cols-3" role="radiogroup" aria-label="Difficulty">
              {difficulties.map((entry) => {
                const selected = entry.id === difficulty
                return (
                  <button
                    key={entry.id}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    onClick={() => setDifficulty(entry.id)}
                    className={cn(
                      'rounded-card border p-3.5 text-left transition-all',
                      selected
                        ? 'border-purple/60 bg-purple/[0.08] shadow-[0_0_0_1px_rgba(128,108,245,0.3)]'
                        : 'border-line bg-raised/30 hover:border-line-strong',
                    )}
                  >
                    <div className="flex items-center justify-between gap-2">
                      <span className="font-display text-sm font-semibold text-text">
                        {entry.name}
                      </span>
                      <Badge
                        tone={
                          entry.id === 'casual' ? 'profit' : entry.id === 'hardcore' ? 'loss' : 'brand'
                        }
                      >
                        {entry.id}
                      </Badge>
                    </div>
                    <p className="mt-1 text-[11px] leading-relaxed text-text2">{entry.description}</p>

                    <div className="mt-3 grid grid-cols-2 gap-2">
                      <div className="rounded-lg border border-lavender-dim/25 bg-lavender-dim/[0.06] px-2 py-1.5">
                        <p className="text-[9px] tracking-wide text-lavender-dim/80 uppercase">Market start</p>
                        <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">
                          {formatUsd(entry.starting_market_cents)}
                        </p>
                      </div>
                      <div className="rounded-lg border border-lavender/25 bg-lavender/[0.05] px-2 py-1.5">
                        <p className="text-[9px] tracking-wide text-lavender-dim/80 uppercase">Vault start</p>
                        <p className="num mt-0.5 text-sm font-semibold text-lavender-dim">
                          {formatUsd(entry.starting_vault_cents)}
                        </p>
                      </div>
                    </div>

                    <dl className="mt-3 space-y-1 text-[10px] leading-relaxed text-text3">
                      <div>
                        <dt className="inline text-text2">Seller fees: </dt>
                        <dd className="inline">{feeSummary(entry)}</dd>
                      </div>
                      <div>
                        <dt className="inline text-text2">Vault markup: </dt>
                        <dd className="inline">{formatRateBps(entry.vault_base_markup_bps, 0)}</dd>
                        <dt className="ml-2 inline text-text2">Buyback margin: </dt>
                        <dd className="inline">{formatRateBps(entry.vault_base_buyback_margin_bps, 0)}</dd>
                      </div>
                    </dl>
                    {selected && (
                      <p className="mt-2 inline-flex items-center gap-1 text-[10px] font-semibold text-lavender-dim">
                        <Sparkles className="size-3" aria-hidden /> Selected
                      </p>
                    )}
                  </button>
                )
              })}
            </div>
          )}
        </div>

        {selectedDifficulty && (
          <div className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-card border border-line bg-bg/40 px-3 py-2.5 text-[11px] text-text3">
            <span className="inline-flex items-center gap-1.5 text-text2">
              <Shield className="size-3.5 text-lavender-dim" aria-hidden /> Key rules
            </span>
            <span>Two wallets; funds move only through trades.</span>
            <span>Purchases and rewards may be trade-locked; exact lock durations follow the world rules.</span>
            <span>Offline catch-up always runs at x1.</span>
          </div>
        )}

        {errorText && (
          <p role="alert" className="rounded-lg border border-loss/35 bg-loss/8 px-3 py-2 text-xs text-loss">
            {errorText}
          </p>
        )}
      </div>
    </Modal>
  )
}
