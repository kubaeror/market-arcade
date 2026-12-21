import { useEffect, useState } from 'react'

import { floatInputToMicro, microToFloatInput } from '../../lib/tradeFilters'

export function PriceField({
  label,
  cents,
  onCommit,
}: {
  label: string
  cents: string
  onCommit: (cents: string) => void
}) {
  const [draft, setDraft] = useState(cents ? (Number(cents) / 100).toFixed(2) : '')
  useEffect(() => {
    setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
  }, [cents])

  const commit = () => {
    const trimmed = draft.trim().replace(/[$,\s]/g, '')
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0) {
      onCommit(String(Math.round(value * 100)))
    } else {
      setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
    }
  }

  return (
    <label className="block min-w-0">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">{label}</span>
      <div className="relative">
        <span className="pointer-events-none absolute top-1/2 left-2.5 -translate-y-1/2 text-xs text-text3">
          $
        </span>
        <input
          type="text"
          inputMode="decimal"
          value={draft}
          placeholder="0.00"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          aria-label={label}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-2 pl-6 text-xs text-text outline-none focus:border-purple/60"
        />
      </div>
    </label>
  )
}

export function FloatField({
  label,
  micro,
  onCommit,
}: {
  label: string
  micro: string
  onCommit: (micro: string) => void
}) {
  const [draft, setDraft] = useState(microToFloatInput(micro))
  useEffect(() => {
    setDraft(microToFloatInput(micro))
  }, [micro])

  const commit = () => {
    if (draft.trim() === '') {
      onCommit('')
      return
    }
    const parsed = floatInputToMicro(draft)
    if (parsed == null) {
      setDraft(microToFloatInput(micro))
      return
    }
    onCommit(String(parsed))
  }

  return (
    <label className="block min-w-0">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">{label}</span>
      <input
        type="text"
        inputMode="decimal"
        value={draft}
        placeholder="0.0000"
        onChange={(event) => setDraft(event.target.value)}
        onBlur={commit}
        onKeyDown={(event) => {
          if (event.key === 'Enter') {
            commit()
            event.currentTarget.blur()
          }
        }}
        aria-label={label}
        className="num h-8 w-full rounded-control border border-line bg-bg/70 px-2 text-xs text-text outline-none focus:border-purple/60"
      />
    </label>
  )
}

export function DiscountField({
  label,
  bps,
  onCommit,
}: {
  label: string
  bps: string
  onCommit: (bps: string) => void
}) {
  const [draft, setDraft] = useState(bps ? String(Number(bps) / 100) : '')
  useEffect(() => {
    setDraft(bps ? String(Number(bps) / 100) : '')
  }, [bps])

  const commit = () => {
    const trimmed = draft.trim().replace(/[%\s]/g, '')
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0) {
      onCommit(String(Math.round(value * 100)))
    } else {
      setDraft(bps ? String(Number(bps) / 100) : '')
    }
  }

  return (
    <label className="block min-w-0">
      <span className="mb-1 block text-[10px] tracking-wide text-text3 uppercase">{label}</span>
      <div className="relative">
        <input
          type="text"
          inputMode="decimal"
          value={draft}
          placeholder="Any"
          onChange={(event) => setDraft(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              commit()
              event.currentTarget.blur()
            }
          }}
          aria-label={label}
          className="num h-8 w-full rounded-control border border-line bg-bg/70 pr-5 pl-2 text-xs text-text outline-none focus:border-purple/60"
        />
        <span className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2 text-xs text-text3">
          %
        </span>
      </div>
    </label>
  )
}

export function CheckRow({
  checked,
  onChange,
  label,
  count,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  label: string
  count?: number
}) {
  return (
    <label className="flex cursor-pointer items-center gap-2 rounded-md px-1 py-1 text-xs transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="size-3.5 shrink-0 accent-purple"
      />
      <span className="min-w-0 flex-1 truncate text-text2">{label}</span>
      {count != null && <span className="num text-[10px] text-text3">{count}</span>}
    </label>
  )
}

export function ToggleRow({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean
  onChange: (checked: boolean) => void
  label: string
  hint?: string
}) {
  return (
    <label className="flex cursor-pointer items-start gap-2 rounded-md px-1 py-1 transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-3.5 shrink-0 accent-purple"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-[10px] text-text3">{hint}</span>}
      </span>
    </label>
  )
}

export function toggleCsv(raw: string, id: string, checked: boolean): string {
  const current = raw ? raw.split(',').filter(Boolean) : []
  const next = checked
    ? current.includes(id)
      ? current
      : [...current, id]
    : current.filter((value) => value !== id)
  return next.join(',')
}

export function csvHas(raw: string, id: string): boolean {
  return raw.split(',').includes(id)
}
