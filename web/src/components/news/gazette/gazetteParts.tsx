import type { ReactNode } from 'react'

export function SectionTitle({
  icon,
  title,
  subtitle,
}: {
  icon: ReactNode
  title: string
  subtitle?: string
}) {
  return (
    <div className="mb-2.5 flex items-center gap-2 border-b border-line pb-2">
      <span className="flex size-7 items-center justify-center rounded-lg border border-line bg-raised text-lavender">
        {icon}
      </span>
      <div>
        <h2 className="font-display text-sm font-semibold tracking-tight text-text">{title}</h2>
        {subtitle && <p className="text-[10px] text-text3">{subtitle}</p>}
      </div>
    </div>
  )
}

export function EmptyNote({ text }: { text: string }) {
  return <p className="rounded-lg border border-dashed border-line px-3 py-3 text-[11px] text-text3">{text}</p>
}

export function IndexStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/45 px-2.5 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}

export function MiniStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-lg border border-line bg-bg/40 px-2.5 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
