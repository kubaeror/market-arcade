import { Award, FileText, Shield, Skull } from 'lucide-react'

import type { GazetteIssue } from '../../../api/types'
import {
  formatQty,
  formatSignedUsd,
  formatUsd,
  formatWorldTime,
  humanizeKey,
} from '../../../lib/format'
import { Badge } from '../../ui/Badge'
import { Table, TBody, TD, TH, THead, TR } from '../../ui/Table'
import { EmptyNote, MiniStat, SectionTitle } from './gazetteParts'

export function GazetteLeagueSections({ issue }: { issue: GazetteIssue }) {
  return (
    <>
        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Award className="size-3.5" aria-hidden />}
            title="League tables"
            subtitle="Weekly division standings at publication"
          />
          {issue.league_tables.length === 0 ? (
            <EmptyNote text="No league tables were published for this week." />
          ) : (
            <div className="space-y-3">
              {issue.league_tables.map((table) => (
                <div key={table.division_id} className="rounded-card border border-line bg-bg/35 p-2.5">
                  <p className="mb-1.5 font-display text-xs font-semibold text-lavender">
                    {table.division_name}
                  </p>
                  <Table>
                    <THead>
                      <TR>
                        <TH>#</TH>
                        <TH>Trader</TH>
                        <TH>Status</TH>
                        <TH className="text-right">Score</TH>
                        <TH className="text-right">ΔNetWorth</TH>
                        <TH>Note</TH>
                      </TR>
                    </THead>
                    <TBody>
                      {table.rows.slice(0, 12).map((row) => (
                        <TR key={row.participant_id}>
                          <TD className="num">{row.rank}</TD>
                          <TD className="max-w-[140px] truncate font-medium text-text">{row.name}</TD>
                          <TD>
                            <Badge tone={row.status === 'inactive' ? 'neutral' : 'profit'}>
                              {humanizeKey(row.status)}
                            </Badge>
                          </TD>
                          <TD className="num text-right">{formatUsd(row.score_cents)}</TD>
                          <TD className="num text-right">
                            {formatSignedUsd(row.delta_net_worth_cents)}
                          </TD>
                          <TD className="max-w-[140px] truncate text-[10px] text-text3">
                            {row.status_note || '—'}
                          </TD>
                        </TR>
                      ))}
                    </TBody>
                  </Table>
                </div>
              ))}
            </div>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Skull className="size-3.5" aria-hidden />}
            title="Obituaries"
            subtitle="Firms that closed their doors"
          />
          {issue.obituaries.length === 0 ? (
            <EmptyNote text="No firms were declared bankrupt this week." />
          ) : (
            <ul className="space-y-2">
              {issue.obituaries.map((row) => (
                <li key={row.id} className="rounded-card border border-loss/20 bg-loss/[0.04] px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <p className="font-display font-semibold text-text">{row.firm_name}</p>
                    <span className="num text-[10px] text-text3">{formatWorldTime(row.closed_at_ms)}</span>
                  </div>
                  <p className="mt-0.5 text-[11px] text-text3">
                    {row.archetype} · lots pending {row.lots_pending}
                  </p>
                  {row.note && <p className="mt-1 text-[11px] leading-relaxed text-text2">{row.note}</p>}
                </li>
              ))}
            </ul>
          )}
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<Shield className="size-3.5" aria-hidden />}
            title="Armory Review"
            subtitle={`Rotation #${issue.armory_review.rotation_index}`}
          />
          <p className="font-display text-xs font-semibold text-text">
            {issue.armory_review.theme || 'Standard rotation'}
          </p>
          <div className="mt-2 grid grid-cols-3 gap-2 text-[11px]">
            <MiniStat label="Passes bought" value={formatQty(issue.armory_review.passes_bought_total)} />
            <MiniStat label="Redemptions" value={formatQty(issue.armory_review.redemptions_total)} />
            <MiniStat label="Credits spent" value={formatQty(issue.armory_review.credits_spent_total)} />
          </div>
          <p className="mt-2 text-[11px] leading-relaxed text-text2">
            {issue.armory_review.summary || 'No Armory summary was recorded for this rotation.'}
          </p>
        </section>

        <section className="panel-surface p-4">
          <SectionTitle
            icon={<FileText className="size-3.5" aria-hidden />}
            title="Rumour Verdict"
            subtitle="Which whispers were confirmed or denied"
          />
          {issue.rumor_verdicts.length === 0 ? (
            <EmptyNote text="No rumours reached a verdict this week." />
          ) : (
            <ul className="space-y-2">
              {issue.rumor_verdicts.map((row) => (
                <li key={row.rumor_id} className="rounded-card border border-line bg-bg/35 px-3 py-2.5 text-xs">
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge
                      tone={
                        row.verdict.toLowerCase().includes('confirm')
                          ? 'profit'
                          : row.verdict.toLowerCase().includes('den')
                            ? 'loss'
                            : 'warn'
                      }
                    >
                      {humanizeKey(row.verdict)}
                    </Badge>
                    <Badge tone="outline">{humanizeKey(row.topic)}</Badge>
                    <Badge tone="neutral">{humanizeKey(row.credibility)} credibility</Badge>
                  </div>
                  <p className="mt-1 font-medium text-text">{row.headline}</p>
                  {row.resolved_at_ms != null && (
                    <p className="num mt-0.5 text-[10px] text-text3">
                      Resolved {formatWorldTime(row.resolved_at_ms)}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}
        </section>
    </>
  )
}
