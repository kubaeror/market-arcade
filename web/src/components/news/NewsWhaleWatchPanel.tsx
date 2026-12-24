import { Link } from 'react-router-dom'
import { Eye } from 'lucide-react'

import type { WhaleAlert } from '../../api/types'
import { Panel } from '../ui/Card'
import { useActorDirectory } from '../../hooks/useActorDirectory'
import { useSkuLookup } from '../../hooks/useSkuLookup'
import { formatPercentBps, formatUsd, formatWorldTime } from '../../lib/format'
import { itemDisplayName } from '../../lib/skuDisplay'

export function NewsWhaleWatchPanel({ alerts }: { alerts: WhaleAlert[] }) {
  const lookup = useSkuLookup(alerts.map((alert) => alert.sku))
  const directory = useActorDirectory()
  if (alerts.length === 0) {
    return null
  }
  return (
    <Panel
      title="Whale Watch"
      subtitle="Public footprint alerts derived from fills and tracked float"
      icon={<Eye className="size-4" aria-hidden />}
    >
      <ul className="space-y-2">
        {alerts.map((alert) => (
          <li
            key={alert.id}
            className="rounded-card border border-info/20 bg-info/[0.04] px-3 py-2.5 text-xs"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Link
                to={`/market/${encodeURIComponent(alert.sku)}`}
                className="font-display font-semibold text-text hover:text-lavender-dim"
                title={`${itemDisplayName({ name: lookup.get(alert.sku)?.name, sku: alert.sku })} · ${alert.sku}`}
              >
                {itemDisplayName({ name: lookup.get(alert.sku)?.name, sku: alert.sku })}
              </Link>
              <span className="num text-[10px] text-text3">
                {formatUsd(alert.notional_cents)} · {formatWorldTime(alert.at_ms)}
              </span>
            </div>
            <p className="mt-1 text-[11px] text-text2">{alert.note}</p>
            <p className="num mt-1 text-[10px] text-text3">
              <span title={alert.actor_id}>{directory.label(alert.actor_id, 'Trader')}</span> · net buy{' '}
              {alert.net_buy_units} units ·{' '}
              {formatPercentBps(alert.float_share_bps, { signed: false, decimals: 1 })} of estimated float
            </p>
          </li>
        ))}
      </ul>
    </Panel>
  )
}
