import { useState, type ReactNode } from 'react'
import { ChevronDown } from 'lucide-react'
import { useResetOnChange } from '../../hooks/useResetOnChange'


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
  useResetOnChange(cents, () => {
    setDraft(cents ? (Number(cents) / 100).toFixed(2) : '')
  })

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
    <label className="block">
      <span className="mb-1 block text-[10px] text-text3">{label}</span>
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
          className="num h-8 w-full rounded-control border border-line bg-canvas/70 pr-2 pl-6 text-xs text-text outline-none focus:border-purple/60"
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
  const [draft, setDraft] = useState(micro ? (Number(micro) / 1_000_000).toFixed(4) : '')
  useResetOnChange(micro, () => {
    setDraft(micro ? (Number(micro) / 1_000_000).toFixed(4) : '')
  })

  const commit = () => {
    const trimmed = draft.trim()
    if (trimmed === '') {
      onCommit('')
      return
    }
    const value = Number(trimmed)
    if (Number.isFinite(value) && value >= 0 && value <= 1) {
      onCommit(String(Math.round(value * 1_000_000)))
    } else {
      setDraft(micro ? (Number(micro) / 1_000_000).toFixed(4) : '')
    }
  }

  return (
    <label className="block">
      <span className="mb-1 block text-[10px] text-text3">{label}</span>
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
        className="num h-8 w-full rounded-control border border-line bg-canvas/70 px-2 text-xs text-text outline-none focus:border-purple/60"
      />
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
    <label className="flex cursor-pointer items-start gap-2.5 rounded-lg px-1 py-1.5 transition-colors hover:bg-white/[0.03]">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 size-4 shrink-0 accent-purple"
      />
      <span className="min-w-0">
        <span className="block text-xs font-medium text-text">{label}</span>
        {hint && <span className="block text-[10px] text-text3">{hint}</span>}
      </span>
    </label>
  )
}


export function FilterSection({
  title,
  defaultOpen = false,
  children,
}: {
  title: string
  defaultOpen?: boolean
  children: ReactNode
}) {
  return (
    <details open={defaultOpen} className="group border-b border-line/70 py-1.5 last:border-b-0">
      <summary className="flex cursor-pointer list-none items-center justify-between rounded-md px-0.5 py-1 text-[11px] font-semibold tracking-wide text-text2 uppercase select-none hover:text-text [&::-webkit-details-marker]:hidden">
        {title}
        <ChevronDown
          className="size-3.5 text-text3 transition-transform group-open:rotate-180"
          aria-hidden
        />
      </summary>
      <div className="pt-1.5 pb-1">{children}</div>
    </details>
  )
}
