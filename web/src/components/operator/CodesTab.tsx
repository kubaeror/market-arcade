import { useState } from 'react'
import {
  CheckCircle2,
  Copy,
  Gift,
  RefreshCw,
  Trash2,
} from 'lucide-react'

import { errorMessage } from '../../api/client'
import type {
  OperatorCodeView,
  OperatorCreateCodeRequest,
  Wallet,
} from '../../api/types'
import {
  useOperatorCodes,
  useOperatorCreateCode,
  useOperatorRevokeCode,
} from '../../hooks/operatorQueries'
import { cn } from '../../lib/cn'
import { formatDateTime, formatUsd, humanizeKey, parseUsdToCents } from '../../lib/format'
import { Badge, type BadgeTone } from '../ui/Badge'
import { Button } from '../ui/Button'
import { ConfirmDialog } from '../ui/ConfirmDialog'
import { SkeletonRows } from '../ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../ui/States'
import { Table, TBody, TD, TH, THead, TR } from '../ui/Table'
import { useToast } from '../ui/ToastContext'

const CODE_STATUS_TONE: Record<string, BadgeTone> = {
  active: 'profit',
  expired: 'warn',
  exhausted: 'neutral',
  revoked: 'loss',
}

export function CodesTab({
  operatorKey,
  codesQuery,
}: {
  operatorKey: string
  codesQuery: ReturnType<typeof useOperatorCodes>
}) {
  const toast = useToast()
  const createMutation = useOperatorCreateCode(operatorKey)
  const revokeMutation = useOperatorRevokeCode(operatorKey)
  const [code, setCode] = useState('')
  const [wallet, setWallet] = useState<Wallet>('market')
  const [amount, setAmount] = useState('')
  const [maxRedemptions, setMaxRedemptions] = useState('1')
  const [perProfileOnce, setPerProfileOnce] = useState(true)
  const [note, setNote] = useState('')
  const [formError, setFormError] = useState<unknown>(null)
  const [revokeTarget, setRevokeTarget] = useState<OperatorCodeView | null>(null)
  const [lastCreated, setLastCreated] = useState<OperatorCodeView | null>(null)

  const codes = codesQuery.data?.items ?? []
  const submit = () => {
    const amountCents = parseUsdToCents(amount)
    if (amountCents == null) {
      setFormError(new Error('Enter a positive USD face value with up to 2 decimals.'))
      return
    }
    const max = Number(maxRedemptions)
    if (!Number.isInteger(max) || max < 1 || max > 10_000) {
      setFormError(new Error('Max redemptions must be a whole number between 1 and 10,000.'))
      return
    }
    const body: OperatorCreateCodeRequest = {
      wallet,
      amount_cents: amountCents,
      max_redemptions: max,
      per_profile_once: perProfileOnce,
      note: note.trim() || undefined,
    }
    if (code.trim()) {
      body.code = code.trim()
    }
    setFormError(null)
    createMutation.mutate(body, {
      onSuccess: (data) => {
        setLastCreated(data.code)
        setCode('')
        setAmount('')
        setNote('')
        setMaxRedemptions('1')
        setPerProfileOnce(true)
        toast.success(`Voucher code ${data.code.code} created (${formatUsd(data.code.amount_cents)} ${data.code.wallet}).`, 'Code generated')
      },
      onError: (err) => {
        setFormError(err)
        toast.error(errorMessage(err), 'Could not create code')
      },
    })
  }

  const confirmRevoke = () => {
    if (!revokeTarget) return
    const target = revokeTarget
    revokeMutation.mutate(target.code, {
      onSuccess: (data) => {
        toast.info(`Voucher code ${data.code.code} revoked.`, 'Code revoked')
        setRevokeTarget(null)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not revoke code')
        setRevokeTarget(null)
      },
    })
  }

  const copyCode = (value: string) => {
    if (typeof navigator !== 'undefined' && navigator.clipboard?.writeText) {
      void navigator.clipboard.writeText(value).then(
        () => toast.success(`Copied ${value} to clipboard.`, 'Copied'),
        () => toast.info('Clipboard unavailable — select and copy the code manually.', 'Copy failed'),
      )
    } else {
      toast.info('Clipboard unavailable — select and copy the code manually.', 'Copy failed')
    }
  }

  return (
    <div className="grid gap-4 xl:grid-cols-[minmax(0,380px)_minmax(0,1fr)] xl:items-start">
      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-card border border-line bg-raised text-lavender">
            <Gift className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Generate voucher code</h2>
            <p className="text-[11px] text-text3">
              Credits the selected wallet in full on redemption · no fee
            </p>
          </div>
        </header>
        <div className="space-y-3 p-4">
          {lastCreated && (
            <div className="rounded-card border border-profit/30 bg-profit/[0.06] p-3 text-xs">
              <p className="flex items-center gap-1.5 font-display font-semibold text-profit">
                <CheckCircle2 className="size-4" aria-hidden /> Code created
              </p>
              <div className="mt-1.5 flex flex-wrap items-center justify-between gap-2">
                <code className="num rounded bg-black/30 px-2 py-1 text-sm font-bold tracking-wide text-lavender">
                  {lastCreated.code}
                </code>
                <Button
                  variant="secondary"
                  size="xs"
                  onClick={() => copyCode(lastCreated.code)}
                  leftIcon={<Copy className="size-3" />}
                >
                  Copy
                </Button>
              </div>
              <p className="mt-1 text-[11px] text-text2">
                {formatUsd(lastCreated.amount_cents)} · {lastCreated.wallet} wallet · max{' '}
                {lastCreated.max_redemptions} redemption{lastCreated.max_redemptions === 1 ? '' : 's'}
                {lastCreated.per_profile_once ? ' · once per profile' : ''}
              </p>
            </div>
          )}

          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Custom code <span className="font-normal text-text3">(optional — auto-generates VAULT-XXXX-XXXX)</span>
            </span>
            <input
              type="text"
              value={code}
              onChange={(event) => setCode(event.target.value.toUpperCase())}
              autoCapitalize="characters"
              autoComplete="off"
              spellCheck={false}
              placeholder="Leave empty to generate"
              className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm tracking-wide text-text outline-none placeholder:text-text3 focus:border-lavender/50"
            />
          </label>

          <div className="grid grid-cols-2 gap-3">
            <label className="block">
              <span className="mb-1 block text-xs font-medium text-text2">Wallet</span>
              <div className="grid grid-cols-2 gap-1.5" role="group" aria-label="Wallet">
                {(['market', 'vault'] as Wallet[]).map((option) => (
                  <button
                    key={option}
                    type="button"
                    aria-pressed={wallet === option}
                    onClick={() => setWallet(option)}
                    className={cn(
                      'h-9 rounded-control border font-display text-xs font-semibold capitalize transition-colors',
                      wallet === option
                        ? option === 'market'
                          ? 'border-lavender-dim/50 bg-lavender-dim/12 text-lavender-dim'
                          : 'border-lavender/50 bg-lavender/12 text-lavender'
                        : 'border-line bg-bg/50 text-text3 hover:text-text2',
                    )}
                  >
                    {option}
                  </button>
                ))}
              </div>
            </label>
            <label className="block">
              <span className="mb-1 block text-xs font-medium text-text2">Face value (USD)</span>
              <div className="flex h-9 items-center rounded-control border border-line bg-bg/70 focus-within:border-lavender/50">
                <span className="num pl-3 text-sm text-text3">$</span>
                <input
                  type="text"
                  inputMode="decimal"
                  value={amount}
                  onChange={(event) => setAmount(event.target.value)}
                  placeholder="10.00"
                  className="num h-full w-full bg-transparent px-2 text-sm text-text outline-none placeholder:text-text3"
                />
              </div>
            </label>
          </div>

          <div className="grid grid-cols-2 gap-3">
            <label className="block">
              <span className="mb-1 block text-xs font-medium text-text2">Max redemptions</span>
              <input
                type="number"
                min={1}
                max={10_000}
                value={maxRedemptions}
                onChange={(event) => setMaxRedemptions(event.target.value)}
                className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-lavender/50"
              />
            </label>
            <label className="flex items-end">
              <span className="flex h-9 cursor-pointer items-center gap-2 rounded-control border border-line bg-bg/50 px-3 text-xs text-text2">
                <input
                  type="checkbox"
                  checked={perProfileOnce}
                  onChange={(event) => setPerProfileOnce(event.target.checked)}
                  className="size-4 accent-lavender"
                />
                Per profile once
              </span>
            </label>
          </div>

          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">Note (optional, ≤200 chars)</span>
            <input
              type="text"
              value={note}
              onChange={(event) => setNote(event.target.value)}
              maxLength={200}
              placeholder="launch promo"
              className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-lavender/50"
            />
          </label>

          {formError != null && <InlineError error={formError} />}

          <Button
            variant="primary"
            fullWidth
            onClick={submit}
            loading={createMutation.isPending}
            leftIcon={<Gift className="size-4" />}
          >
            Generate voucher code
          </Button>
          <p className="text-[10px] leading-relaxed text-text3">
            Codes are normalized uppercase, 4–32 chars of A–Z, 0–9 and dashes. Redemptions are
            tracked per profile and globally; codes can be revoked at any time.
          </p>
        </div>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
          <div>
            <h2 className="font-display text-sm font-semibold text-text">
              Voucher codes {codesQuery.data ? `(${codesQuery.data.total})` : ''}
            </h2>
            <p className="text-[11px] text-text3">Newest first · status derived at real UTC time</p>
          </div>
          <Button
            variant="ghost"
            size="sm"
            onClick={() => void codesQuery.refetch()}
            loading={codesQuery.isFetching}
            leftIcon={<RefreshCw className="size-3.5" />}
          >
            Refresh
          </Button>
        </header>
        {codesQuery.isLoading && !codesQuery.data ? (
          <div className="p-4">
            <SkeletonRows rows={6} label="Loading redeem codes…" />
          </div>
        ) : codesQuery.isError && !codesQuery.data ? (
          <div className="p-4">
            <ErrorState
              error={codesQuery.error}
              title="Codes unavailable"
              onRetry={() => void codesQuery.refetch()}
              compact
            />
          </div>
        ) : codes.length === 0 ? (
          <div className="p-4">
            <EmptyState
              icon={<Gift className="size-5" />}
              title="No voucher codes yet"
              description="Generate the first code on the left. Codes credit Market or Vault Balance in full when players redeem them from the balance bar or profile menu."
            />
          </div>
        ) : (
          <Table>
            <THead>
              <TR>
                <TH>Code</TH>
                <TH>Wallet</TH>
                <TH className="text-right">Value</TH>
                <TH className="text-right">Uses</TH>
                <TH>Status</TH>
                <TH>Limits</TH>
                <TH>Note</TH>
                <TH>Created / expires</TH>
                <TH />
              </TR>
            </THead>
            <TBody>
              {codes.map((entry) => (
                <TR key={entry.code}>
                  <TD>
                    <div className="flex items-center gap-1.5">
                      <code className="num text-[11px] font-semibold tracking-wide text-lavender">
                        {entry.code}
                      </code>
                      <button
                        type="button"
                        onClick={() => copyCode(entry.code)}
                        aria-label={`Copy code ${entry.code}`}
                        className="rounded p-0.5 text-text3 hover:text-text"
                      >
                        <Copy className="size-3" />
                      </button>
                    </div>
                    {entry.redeemed_by.length > 0 && (
                      <p className="num text-micro text-text3">
                        used by {entry.redeemed_by.join(', ')}
                      </p>
                    )}
                  </TD>
                  <TD>
                    <Badge tone={entry.wallet === 'market' ? 'info' : 'lavender'} className="text-micro uppercase">
                      {entry.wallet}
                    </Badge>
                  </TD>
                  <TD className="num text-right font-medium">{formatUsd(entry.amount_cents)}</TD>
                  <TD className="num text-right">
                    {entry.redemptions}/{entry.max_redemptions}
                  </TD>
                  <TD>
                    <Badge tone={CODE_STATUS_TONE[entry.status] ?? 'neutral'}>
                      {humanizeKey(entry.status)}
                    </Badge>
                  </TD>
                  <TD className="text-[10px] text-text3">
                    {entry.per_profile_once ? 'Once per profile' : 'Multi-use per profile'}
                  </TD>
                  <TD className="max-w-[150px] truncate text-[11px] text-text2">
                    {entry.note || '—'}
                  </TD>
                  <TD className="num text-[10px] text-text3">
                    <span className="block">{formatDateTime(entry.created_at_ms)}</span>
                    {entry.expires_at_ms != null && (
                      <span className="block">exp {formatDateTime(entry.expires_at_ms)}</span>
                    )}
                  </TD>
                  <TD className="text-right">
                    {!entry.revoked ? (
                      <Button
                        variant="ghost"
                        size="xs"
                        onClick={() => setRevokeTarget(entry)}
                        className="text-loss hover:bg-loss/10"
                        leftIcon={<Trash2 className="size-3" />}
                      >
                        Revoke
                      </Button>
                    ) : (
                      <span className="text-[10px] text-text3">revoked</span>
                    )}
                  </TD>
                </TR>
              ))}
            </TBody>
          </Table>
        )}
      </section>

      <ConfirmDialog
        open={Boolean(revokeTarget)}
        onClose={() => setRevokeTarget(null)}
        onConfirm={confirmRevoke}
        title={revokeTarget ? `Revoke code ${revokeTarget.code}?` : 'Revoke code'}
        description="Players can no longer redeem this code. Existing credited balances are not affected and already-redeemed uses remain recorded."
        confirmLabel="Revoke code"
        variant="danger"
        loading={revokeMutation.isPending}
      />
    </div>
  )
}
