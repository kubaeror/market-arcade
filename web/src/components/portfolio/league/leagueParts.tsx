import type { DivisionMetaView } from '../../../api/types'
import { humanizeKey } from '../../../lib/format'
import { Badge } from '../../ui/Badge'

export function RewardList({ division }: { division: DivisionMetaView }) {
  if (division.reward_table.length === 0) {
    return <p className="text-[11px] text-text3">Prestige, badge and Gazette mention.</p>
  }
  return (
    <ul className="space-y-1 text-[11px]">
      {division.reward_table.map((tier) => (
        <li key={tier.tier} className="flex flex-wrap items-start gap-1.5">
          <Badge tone="lavender" className="px-1.5 py-0 text-[9px]">
            {humanizeKey(tier.tier)}
          </Badge>
          <span className="text-text2">{tier.rewards.join(' · ')}</span>
        </li>
      ))}
    </ul>
  )
}

export function SnapshotStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-[9px] tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
