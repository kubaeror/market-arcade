import type {
  AnalystTrackRecordView,
  ForecastMetricsView,
  RumorCycleRecord,
} from '../../api/types'
import { formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Panel } from '../ui/Card'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

export function AnalystTrackRecordsPanel({
  enabled,
  records,
  metrics,
  rumorCycles,
}: {
  enabled: boolean
  records: AnalystTrackRecordView[]
  metrics?: ForecastMetricsView
  rumorCycles: RumorCycleRecord[]
}) {
  if (!enabled) {
    return null
  }
  return (
    <Panel
      title="Analyst track records & rumor cycles"
      subtitle="Public forecast accuracy derived from the deterministic T44 forecast metrics"
      action={
        <Badge tone="info">
          {metrics ? `${metrics.total_evaluated} evaluated` : `${records.length} analysts`}
        </Badge>
      }
    >
      {records.length === 0 ? (
        <p className="text-[11px] text-text3">
          No evaluated analyst forecasts yet. Track records update automatically as forecast
          horizons mature.
        </p>
      ) : (
        <Table>
          <caption className="sr-only">Public analyst forecast track records</caption>
          <THead>
            <TR>
              <TH>Analyst</TH>
              <TH className="text-right">Evaluated</TH>
              <TH className="text-right">Correct</TH>
              <TH className="text-right">Accuracy</TH>
              <TH className="text-right">Skill score</TH>
              <TH className="text-right">Bias</TH>
            </TR>
          </THead>
          <TBody>
            {records.slice(0, 8).map((record) => (
              <TR key={record.firm_id}>
                <TD className="text-[11px] font-medium text-text">{record.name}</TD>
                <TD className="num text-right">{record.evaluated}</TD>
                <TD className="num text-right">{record.correct}</TD>
                <TD className="num text-right">{(record.accuracy_bps / 100).toFixed(1)}%</TD>
                <TD className="num text-right">{(record.score_bps / 100).toFixed(1)}%</TD>
                <TD className="num text-right">{(record.bias_bps / 100).toFixed(1)}%</TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}
      {rumorCycles.length > 0 && (
        <div className="mt-3">
          <p className="micro-label mb-1.5 text-text3">Recent rumor cycles</p>
          <ul className="space-y-1.5">
            {rumorCycles
              .slice()
              .reverse()
              .slice(0, 4)
              .map((cycle) => (
                <li
                  key={cycle.id}
                  className="rounded-card border border-line bg-bg/35 px-3 py-2 text-[11px]"
                >
                  <div className="flex flex-wrap items-center justify-between gap-1.5">
                    <span className="font-medium text-text">
                      {cycle.topic.replace(/_/g, ' ')}
                    </span>
                    <Badge tone={cycle.status === 'open' ? 'neutral' : 'info'}>
                      {humanizeKey(cycle.status)}
                    </Badge>
                  </div>
                  <p className="mt-0.5 text-[10px] text-text3">
                    {cycle.credibility_bps} bps credibility · resolves{' '}
                    {formatWorldTime(cycle.resolves_at_ms)}
                    {cycle.resolved_at_ms != null
                      ? ` · resolved ${formatWorldTime(cycle.resolved_at_ms)}`
                      : ''}
                  </p>
                </li>
              ))}
          </ul>
        </div>
      )}
    </Panel>
  )
}
