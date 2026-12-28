import type { AnalystTrackRecordView, SponsorContractView } from '../../api/types'
import { formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'

export function AgentProfileRealism({
  sponsorships,
  trackRecord,
}: {
  sponsorships?: SponsorContractView[]
  trackRecord?: AnalystTrackRecordView | null
}) {
  const contracts = sponsorships ?? []
  if (contracts.length === 0 && !trackRecord) {
    return null
  }
  return (
    <div className="space-y-3">
      {contracts.length > 0 && (
        <div>
          <p className="micro-label mb-1.5 text-text3">Sponsorships &amp; ownership</p>
          <ul className="space-y-1.5">
            {contracts.slice(0, 4).map((contract) => (
              <li
                key={contract.id}
                className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
              >
                <div className="flex flex-wrap items-center justify-between gap-1.5">
                  <span className="font-medium text-text">
                    {contract.sponsor_label} → {contract.recipient_label}
                  </span>
                  <Badge tone="neutral">{humanizeKey(contract.kind)}</Badge>
                </div>
                <p className="mt-0.5 text-text2">
                  {formatUsd(contract.amount_cents)} × {contract.payments_total} installments ·{' '}
                  {formatUsd(contract.total_paid_cents)} paid · {humanizeKey(contract.status)}
                </p>
                <p className="mt-0.5 text-[10px] text-text3">
                  Started {formatWorldTime(contract.started_at_ms)} · ends{' '}
                  {formatWorldTime(contract.ends_at_ms)}
                </p>
              </li>
            ))}
          </ul>
        </div>
      )}
      {trackRecord && (
        <div>
          <p className="micro-label mb-1.5 text-text3">Analyst forecast track record</p>
          <div className="grid grid-cols-2 gap-2 text-[11px] sm:grid-cols-4">
            <RealismStat label="Evaluated" value={String(trackRecord.evaluated)} />
            <RealismStat
              label="Accuracy"
              value={`${(trackRecord.accuracy_bps / 100).toFixed(1)}%`}
            />
            <RealismStat label="Skill score" value={`${(trackRecord.score_bps / 100).toFixed(1)}%`} />
            <RealismStat label="Bias" value={`${(trackRecord.bias_bps / 100).toFixed(1)}%`} />
          </div>
        </div>
      )}
    </div>
  )
}

function RealismStat({ label, value }: { label: string; value: string }) {
  return (
    <div className="rounded-card border border-line bg-bg/40 px-3 py-2">
      <p className="text-micro tracking-wide text-text3 uppercase">{label}</p>
      <p className="num mt-0.5 text-xs font-semibold text-text">{value}</p>
    </div>
  )
}
