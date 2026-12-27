import { useMemo, useState, type FormEvent } from 'react'
import { ReceiptText, RefreshCw } from 'lucide-react'

import type { EconomyLedgerEntryView } from '../../api/types'
import { useEconomyLedger, useOperatorEconomyLedger } from '../../hooks/economyQueries'
import { formatSignedUsd, formatUsd, formatWorldTime, humanizeKey } from '../../lib/format'
import { Badge } from '../ui/Badge'
import { Button } from '../ui/Button'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'

const LEDGER_KINDS = [
  'starting_balance',
  'code_redeem',
  'external_flow',
  'market_settlement',
  'vault_purchase',
  'vault_buyback',
  'exchange_settlement',
  'credit_disbursement',
  'credit_repayment',
  'interbank_lending',
  'interbank_repayment',
  'interbank_interest',
  'operating_cost',
  'payroll',
  'dividend',
  'investor_contribution',
  'investor_buyback',
  'fee',
  'other',
] as const

export interface LedgerExplorerProps {
  /** `profile` calls the session-scoped endpoint; `operator` calls the full view. */
  mode?: 'profile' | 'operator'
  operatorKey?: string
  /** Optional server page size (default 50; endpoint caps at 200). */
  limit?: number
}

export function LedgerExplorer({
  mode = 'profile',
  operatorKey = '',
  limit = 50,
}: LedgerExplorerProps) {
  const [kind, setKind] = useState('all')
  const [wallet, setWallet] = useState('all')
  const [cursor, setCursor] = useState<string | undefined>(undefined)
  const [cursorHistory, setCursorHistory] = useState<Array<string | undefined>>([])
  const [profileDraft, setProfileDraft] = useState('')
  const [profileId, setProfileId] = useState('')

  const params = useMemo(
    () => ({
      kind: kind === 'all' ? undefined : kind,
      wallet: wallet === 'all' ? undefined : wallet,
      cursor,
      limit,
      profileId: mode === 'operator' && profileId ? profileId : undefined,
    }),
    [kind, wallet, cursor, limit, mode, profileId],
  )
  const profileQuery = useEconomyLedger(params, mode === 'profile')
  const operatorQuery = useOperatorEconomyLedger(
    mode === 'operator' ? operatorKey : '',
    params,
  )

  const query = mode === 'operator' ? operatorQuery : profileQuery
  const data = query.data
  const items = data?.items ?? []
  const total = data?.total ?? 0
  const nextCursor = data?.next_cursor ?? null

  const resetPaging = (nextKind: string, nextWallet: string, nextProfile: string) => {
    setKind(nextKind)
    setWallet(nextWallet)
    setProfileId(nextProfile)
    setCursor(undefined)
    setCursorHistory([])
  }

  const applyProfileFilter = (event: FormEvent) => {
    event.preventDefault()
    resetPaging(kind, wallet, profileDraft.trim())
  }

  const goNext = () => {
    if (!nextCursor) return
    setCursorHistory((history) => [...history, cursor])
    setCursor(nextCursor)
  }

  const goPrevious = () => {
    if (cursorHistory.length === 0) return
    const previous = cursorHistory[cursorHistory.length - 1]
    setCursorHistory((history) => history.slice(0, -1))
    setCursor(previous)
  }

  return (
    <section className="panel-surface overflow-hidden" aria-labelledby="ledger-explorer-title">
      <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender-dim">
            <ReceiptText className="size-4" aria-hidden />
          </span>
          <div>
            <h2 id="ledger-explorer-title" className="font-display text-sm font-semibold text-text">
              Economy ledger
            </h2>
            <p className="text-micro text-text3">
              {mode === 'operator'
                ? 'Operator full ledger view · public labels and USD amounts'
                : 'Your cash movements · public names and USD amounts'}
            </p>
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => void query.refetch()}
          loading={query.isFetching}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Refresh ledger
        </Button>
      </header>

      <form
        className="flex flex-wrap items-end gap-3 border-b border-line/70 px-4 py-3 text-xs"
        onSubmit={applyProfileFilter}
      >
        <label className="flex flex-col gap-1">
          <span className="text-micro tracking-wide text-text3 uppercase">Kind</span>
          <select
            aria-label="Kind"
            value={kind}
            onChange={(event) => resetPaging(event.target.value, wallet, profileId)}
            className="h-9 rounded-control border border-line bg-bg px-2 text-xs text-text outline-none focus:border-lavender/60"
          >
            <option value="all">All kinds</option>
            {LEDGER_KINDS.map((entryKind) => (
              <option key={entryKind} value={entryKind}>
                {humanizeKey(entryKind)}
              </option>
            ))}
          </select>
        </label>
        <label className="flex flex-col gap-1">
          <span className="text-micro tracking-wide text-text3 uppercase">Wallet</span>
          <select
            aria-label="Wallet"
            value={wallet}
            onChange={(event) => resetPaging(kind, event.target.value, profileId)}
            className="h-9 rounded-control border border-line bg-bg px-2 text-xs text-text outline-none focus:border-lavender/60"
          >
            <option value="all">All wallets</option>
            <option value="market">Market Balance</option>
            <option value="vault">Vault Balance</option>
          </select>
        </label>
        {mode === 'operator' && (
          <div className="flex items-end gap-2">
            <label className="flex flex-col gap-1">
              <span className="text-micro tracking-wide text-text3 uppercase">Profile ID</span>
              <input
                aria-label="Profile ID"
                value={profileDraft}
                onChange={(event) => setProfileDraft(event.target.value)}
                placeholder="All profiles"
                maxLength={64}
                className="num h-9 w-40 rounded-control border border-line bg-bg px-2 text-xs text-text outline-none focus:border-lavender/60"
              />
            </label>
            <Button type="submit" variant="secondary" size="sm">
              Apply filter
            </Button>
          </div>
        )}
      </form>

      {query.isLoading && !data ? (
        <div className="p-4">
          <SkeletonRows rows={8} label="Loading ledger entries…" />
        </div>
      ) : query.isError && !data ? (
        <div className="p-4">
          <ErrorState
            error={query.error}
            title="Ledger unavailable"
            onRetry={() => void query.refetch()}
          />
        </div>
      ) : items.length === 0 ? (
        <div className="p-4">
          <EmptyState
            title="No ledger entries"
            description="No cash movements match these filters."
          />
        </div>
      ) : (
        <>
          <Table aria-label="Economy ledger entries" compact>
            <caption className="sr-only">Economy ledger entries</caption>
            <THead>
              <TR>
                <TH>Time</TH>
                {mode === 'operator' && <TH>Profile</TH>}
                <TH>Kind</TH>
                <TH>Wallet</TH>
                <TH>Counterparty</TH>
                <TH>Description</TH>
                <TH className="text-right">Amount</TH>
                <TH className="text-right">Balance after</TH>
              </TR>
            </THead>
            <TBody>
              {items.map((entry: EconomyLedgerEntryView) => (
                <TR key={entry.id}>
                  <TD className="num whitespace-nowrap text-text3">
                    {formatWorldTime(entry.world_time_ms)}
                  </TD>
                  {mode === 'operator' && (
                    <TD className="whitespace-nowrap text-text2">
                      {entry.profile_name ?? entry.profile_id ?? '—'}
                    </TD>
                  )}
                  <TD>
                    <Badge tone={entry.amount_cents >= 0 ? 'profit' : 'neutral'}>
                      {humanizeKey(entry.kind)}
                    </Badge>
                  </TD>
                  <TD className="whitespace-nowrap text-text2">
                    {entry.wallet === 'market' ? 'Market Balance' : 'Vault Balance'}
                  </TD>
                  <TD className="text-text">{entry.counterparty ?? '—'}</TD>
                  <TD className="max-w-xs text-text2">{entry.note}</TD>
                  <TD
                    className={`num text-right font-semibold whitespace-nowrap ${
                      entry.amount_cents >= 0 ? 'text-profit' : 'text-text'
                    }`}
                  >
                    {formatSignedUsd(entry.amount_cents)}
                  </TD>
                  <TD className="num text-right whitespace-nowrap text-text2">
                    {formatUsd(entry.balance_after_cents)}
                  </TD>
                </TR>
              ))}
            </TBody>
          </Table>
          <footer className="flex flex-wrap items-center justify-between gap-3 border-t border-line px-4 py-3 text-xs text-text3">
            <span>
              {total} matching {total === 1 ? 'entry' : 'entries'} · page size {data?.limit ?? limit}
            </span>
            <div className="flex items-center gap-2">
              <Button
                variant="secondary"
                size="sm"
                onClick={goPrevious}
                disabled={cursorHistory.length === 0}
              >
                Previous page
              </Button>
              <Button
                variant="secondary"
                size="sm"
                onClick={goNext}
                disabled={!nextCursor}
              >
                Next page
              </Button>
            </div>
          </footer>
        </>
      )}
    </section>
  )
}
