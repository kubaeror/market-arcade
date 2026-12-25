import { cn } from '../../lib/cn'

export function Stat({
  label,
  value,
  sub,
  tone = 'default',
}: {
  label: string
  value: string
  sub?: string
  tone?: 'default' | 'lavender' | 'warn'
}) {
  return (
    <div className="rounded-card border border-line bg-bg/50 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p
        className={cn(
          'num mt-0.5 text-sm font-semibold',
          tone === 'lavender' ? 'text-lavender' : tone === 'warn' ? 'text-warn' : 'text-text',
        )}
      >
        {value}
      </p>
      {sub && <p className="mt-0.5 text-micro text-text3">{sub}</p>}
    </div>
  )
}
