import type { ReactNode } from 'react'

import { cn } from '../../lib/cn'

export function Panel({
  title,
  subtitle,
  icon,
  children,
}: {
  title: string
  subtitle: string
  icon: ReactNode
  children: ReactNode
}) {
  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
        <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
          {icon}
        </span>
        <div>
          <h2 className="font-display text-sm font-semibold text-text">{title}</h2>
          <p className="text-micro text-text3">{subtitle}</p>
        </div>
      </header>
      <div className="p-4">{children}</div>
    </section>
  )
}

export function Kpi({
  label,
  value,
  tone,
}: {
  label: string
  value: string
  tone?: 'profit' | 'loss'
}) {
  return (
    <div className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'mt-1 font-display text-sm font-semibold text-text',
          tone === 'profit' && 'text-profit',
          tone === 'loss' && 'text-loss',
        )}
      >
        {value}
      </p>
    </div>
  )
}

export function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line/60 pb-1.5 last:border-0">
      <dt className="text-text3">{label}</dt>
      <dd className="num max-w-full break-all text-right font-medium text-text">{value}</dd>
    </div>
  )
}
