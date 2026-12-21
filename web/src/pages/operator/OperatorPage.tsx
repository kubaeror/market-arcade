import { useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { Link } from 'react-router-dom'
import {
  AlertTriangle,
  CheckCircle2,
  Copy,
  Gift,
  Globe2,
  KeyRound,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  TerminalSquare,
  Trash2,
  UserX,
  Users,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import type {
  OperatorCodeView,
  OperatorCreateCodeRequest,
  OperatorProfileView,
  Wallet,
} from '../../api/types'
import {
  useOperatorCodes,
  useOperatorCreateCode,
  useOperatorProfiles,
  useOperatorResetWorld,
  useOperatorRetireProfile,
  useOperatorRevokeCode,
  useOperatorWorld,
} from '../../hooks/operatorQueries'
import { cn } from '../../lib/cn'
import {
  formatDateTime,
  formatDuration,
  formatQty,
  formatUsd,
  formatWorldTime,
  humanizeKey,
  parseUsdToCents,
} from '../../lib/format'
import { readString, removeString, writeString } from '../../lib/storage'
import { Avatar } from '../../components/ui/Avatar'
import { Badge, type BadgeTone } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { ConfirmDialog } from '../../components/ui/ConfirmDialog'
import { SkeletonRows } from '../../components/ui/Skeleton'
import { EmptyState, ErrorState, InlineError } from '../../components/ui/States'
import { Tabs } from '../../components/ui/Tabs'
import { Table, TBody, TD, TH, THead, TR } from '../../components/ui/Table'
import { useToast } from '../../components/ui/ToastContext'

const OPERATOR_KEY_STORAGE = 'vault_operator_key'
const TABS = [
  { id: 'world', label: 'World summary' },
  { id: 'codes', label: 'Voucher codes' },
  { id: 'profiles', label: 'Profiles & retire' },
  { id: 'reset', label: 'Danger zone' },
] as const

type OperatorTab = (typeof TABS)[number]['id']

const CODE_STATUS_TONE: Record<string, BadgeTone> = {
  active: 'profit',
  expired: 'warn',
  exhausted: 'neutral',
  revoked: 'loss',
}

function isAuthFailure(error: unknown): boolean {
  return (
    isApiError(error) &&
    (error.status === 401 || error.status === 403 || error.code === 'unauthorized' || error.code === 'forbidden')
  )
}

export function OperatorPage() {
  const toast = useToast()
  const queryClient = useQueryClient()
  const [operatorKey, setOperatorKey] = useState<string>(() =>
    readString(OPERATOR_KEY_STORAGE, 'session') ?? '',
  )
  const [editingKey, setEditingKey] = useState(false)
  const [keyDraft, setKeyDraft] = useState('')
  const [tab, setTab] = useState<OperatorTab>('world')

  const hasKey = Boolean(operatorKey)
  const queryKey = hasKey ? operatorKey : ''
  const worldQuery = useOperatorWorld(queryKey)
  const codesQuery = useOperatorCodes(queryKey)
  const profilesQuery = useOperatorProfiles(queryKey)

  const saveKey = () => {
    const trimmed = keyDraft.trim()
    if (!trimmed) {
      return
    }
    writeString(OPERATOR_KEY_STORAGE, trimmed, 'session')
    queryClient.removeQueries({ queryKey: ['operator'] })
    setOperatorKey(trimmed)
    setKeyDraft('')
    setEditingKey(false)
    toast.success('Operator key stored in sessionStorage for this tab only.', 'Control Room unlocked')
  }

  const clearKey = () => {
    removeString(OPERATOR_KEY_STORAGE, 'session')
    queryClient.removeQueries({ queryKey: ['operator'] })
    setOperatorKey('')
    setKeyDraft('')
    setEditingKey(false)
    toast.info('Operator key removed from this tab. It is never stored in the URL or localStorage.', 'Control Room locked')
  }

  const authError = useMemo(() => {
    for (const error of [worldQuery.error, codesQuery.error, profilesQuery.error]) {
      if (isAuthFailure(error)) {
        return error
      }
    }
    return null
  }, [worldQuery.error, codesQuery.error, profilesQuery.error])

  const keyForm = (
    <div className="max-w-md space-y-3 rounded-card border border-warn/25 bg-warn/[0.05] p-4">
      <p className="flex items-start gap-2 text-xs leading-relaxed text-warn">
        <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
        Enter the operator key to unlock the Control Room. The key is sent only in the{' '}
        <code className="num text-[10px]">Authorization: Bearer</code> header, held in
        sessionStorage for this tab, never shown in URLs and cleared when you close the tab.
      </p>
      <label className="block">
        <span className="mb-1.5 block text-xs font-medium text-text2">Operator key</span>
        <input
          type="password"
          value={keyDraft}
          autoComplete="off"
          autoFocus
          onChange={(event) => setKeyDraft(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === 'Enter') {
              saveKey()
            }
          }}
          placeholder="Bearer token"
          className="num h-10 w-full rounded-control border border-line bg-bg px-3 text-sm text-text outline-none focus:border-gold/60"
        />
      </label>
      <div className="flex flex-wrap items-center gap-2">
        <Button
          variant="primary"
          size="sm"
          onClick={saveKey}
          disabled={!keyDraft.trim()}
          leftIcon={<KeyRound className="size-3.5" />}
        >
          Unlock Control Room
        </Button>
        {hasKey && (
          <Button variant="ghost" size="sm" onClick={() => setEditingKey(false)}>
            Cancel
          </Button>
        )}
      </div>
    </div>
  )

  return (
    <div className="mx-auto max-w-[1400px] space-y-4 px-4 py-4 lg:px-6 lg:py-5">
      <section className="relative overflow-hidden rounded-panel border border-gold/25 bg-surface shadow-card">
        <div
          aria-hidden
          className="pointer-events-none absolute inset-0"
          style={{
            background:
              'radial-gradient(60% 120% at 4% 0%, rgba(245,196,81,0.14), transparent 58%), radial-gradient(50% 110% at 96% 0%, rgba(255,107,107,0.08), transparent 62%), linear-gradient(125deg, #12171f 0%, #0d1117 62%, #12171f 100%)',
          }}
        />
        <div className="relative flex flex-wrap items-start justify-between gap-4 p-4 lg:p-5">
          <div className="flex items-start gap-3.5">
            <span className="flex size-11 shrink-0 items-center justify-center rounded-2xl border border-gold/35 bg-gold/10 text-gold shadow-[0_0_28px_-10px_rgba(245,196,81,0.8)]">
              <TerminalSquare className="size-5" aria-hidden />
            </span>
            <div>
              <p className="micro-label text-gold/80">Operator only · Control Room</p>
              <h1 className="mt-1 font-display text-xl font-bold tracking-tight text-text sm:text-2xl">
                World control, voucher codes &amp; profiles.
              </h1>
              <p className="mt-1 max-w-2xl text-xs leading-relaxed text-text2">
                Protected by the operator Bearer key stored in sessionStorage. Generate and revoke
                voucher codes, retire profiles, inspect the single world snapshot and perform a
                typed-confirmation world reset. All operator actions are broadcast as world
                revisions.
              </p>
              <div className="mt-2 flex flex-wrap items-center gap-1.5">
                {hasKey ? (
                  <Badge tone="profit" dot>
                    Operator key active (tab session)
                  </Badge>
                ) : (
                  <Badge tone="warn">Locked — enter operator key</Badge>
                )}
                <Badge tone="neutral">Key never appears in URLs or localStorage</Badge>
              </div>
            </div>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            {hasKey && !editingKey && (
              <Button
                variant="secondary"
                size="sm"
                onClick={() => {
                  setEditingKey(true)
                  setKeyDraft('')
                }}
                leftIcon={<KeyRound className="size-3.5" />}
              >
                Change key
              </Button>
            )}
            {hasKey && (
              <Button
                variant="danger"
                size="sm"
                onClick={clearKey}
                leftIcon={<Trash2 className="size-3.5" />}
              >
                Clear key
              </Button>
            )}
            {hasKey && (
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  void worldQuery.refetch()
                  void codesQuery.refetch()
                  void profilesQuery.refetch()
                }}
                loading={worldQuery.isFetching || codesQuery.isFetching || profilesQuery.isFetching}
                leftIcon={<RefreshCw className="size-3.5" />}
              >
                Refresh all
              </Button>
            )}
          </div>
        </div>
      </section>

      {(!hasKey || editingKey) && (
        <section className="panel-surface p-4">
          <h2 className="mb-3 font-display text-sm font-semibold text-text">
            {editingKey ? 'Replace operator key' : 'Unlock Control Room'}
          </h2>
          {keyForm}
        </section>
      )}

      {hasKey && authError != null && (
        <section
          role="alert"
          className="flex flex-wrap items-start justify-between gap-3 rounded-panel border border-loss/35 bg-loss/8 p-4 text-xs"
        >
          <div className="flex items-start gap-2.5">
            <AlertTriangle className="mt-0.5 size-4 shrink-0 text-loss" aria-hidden />
            <div>
              <p className="font-display font-semibold text-loss">Operator key rejected</p>
              <p className="mt-0.5 leading-relaxed text-text2">
                {errorMessage(authError)} — the server requires a valid{' '}
                <code className="num text-[10px]">Bearer OPERATOR_KEY</code>. Clear the stored key
                and enter the correct one for this tab.
              </p>
            </div>
          </div>
          <Button
            variant="secondary"
            size="sm"
            onClick={() => {
              clearKey()
              setEditingKey(true)
            }}
          >
            Re-enter key
          </Button>
        </section>
      )}

      {hasKey && !authError && (
        <>
          <Tabs
            ariaLabel="Control Room sections"
            value={tab}
            onChange={setTab}
            items={TABS.map((entry) => ({
              id: entry.id,
              label: entry.label,
            }))}
          />
          {tab === 'world' && <WorldTab query={worldQuery} />}
          {tab === 'codes' && (
            <CodesTab
              operatorKey={operatorKey}
              codesQuery={codesQuery}
            />
          )}
          {tab === 'profiles' && (
            <ProfilesTab operatorKey={operatorKey} profilesQuery={profilesQuery} />
          )}
          {tab === 'reset' && (
            <ResetTab
              operatorKey={operatorKey}
              world={(worldQuery.data ?? null) as { revision: number; seed: number } | null}
            />
          )}
        </>
      )}
    </div>
  )
}

function WorldTab({ query }: { query: ReturnType<typeof useOperatorWorld> }) {
  const world = query.data
  if (query.isLoading && !world) {
    return (
      <div className="panel-surface p-4">
        <SkeletonRows rows={8} />
      </div>
    )
  }
  if (query.isError && !world) {
    return (
      <ErrorState
        error={query.error}
        title="World summary unavailable"
        onRetry={() => void query.refetch()}
      />
    )
  }
  if (!world) return null
  return (
    <div className="space-y-4">
      <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-4">
        <WorldKpi label="Revision" value={formatQty(world.revision)} mono />
        <WorldKpi label="Seed" value={formatQty(world.seed)} mono />
        <WorldKpi label="World time" value={formatWorldTime(world.world_time_ms)} />
        <WorldKpi label="Ticks processed" value={formatQty(world.ticks_processed)} mono />
        <WorldKpi label="Active profiles" value={`${world.active_profile_count} / ${world.profile_count}`} />
        <WorldKpi label="Retired profiles" value={String(world.retired_profile_count)} />
        <WorldKpi label="Voucher codes" value={`${world.active_code_count} active / ${world.code_count}`} />
        <WorldKpi label="Ledger entries retained" value={formatQty(world.ledger_entries)} />
      </div>

      <div className="grid gap-4 lg:grid-cols-2">
        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-cyan">
              <Globe2 className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Session &amp; clock</h2>
              <p className="text-[11px] text-text3">Single active session state and catch-up info</p>
            </div>
          </header>
          <dl className="space-y-2 p-4 text-xs">
            <InfoRow label="Schema version" value={String(world.schema_version)} />
            <InfoRow label="Catalog version" value={world.catalog_version} />
            <InfoRow label="Content version" value={world.content_version} />
            <InfoRow label="Created at" value={formatDateTime(world.created_at_ms)} />
            <InfoRow label="Server time" value={formatDateTime(world.server_time_ms)} />
            <InfoRow
              label="Active session"
              value={
                world.active_session
                  ? `${world.active_session.profile_name} (${world.active_session.profile_id}) · x${world.active_session.speed}${world.active_session.catching_up ? ' · catching up' : ''}`
                  : 'None — world paused at x1'
              }
            />
            <InfoRow
              label="Session ended at"
              value={world.session_ended_at_ms ? formatDateTime(world.session_ended_at_ms) : '—'}
            />
            <InfoRow
              label="Last catch-up"
              value={
                world.last_catchup
                  ? `${formatQty(world.last_catchup.ticks)} ticks · ${formatDuration(world.last_catchup.game_ms)} game time · ${formatDateTime(world.last_catchup.completed_at_ms)}`
                  : 'None yet'
              }
            />
          </dl>
        </section>

        <section className="panel-surface overflow-hidden">
          <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
            <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
              <ShieldAlert className="size-4" aria-hidden />
            </span>
            <div>
              <h2 className="font-display text-sm font-semibold text-text">Operator notes</h2>
              <p className="text-[11px] text-text3">Operational guardrails for this world</p>
            </div>
          </header>
          <div className="space-y-2.5 p-4 text-[11px] leading-relaxed text-text2">
            <p>
              The world is a single PostgreSQL-backed JSONB snapshot. Operator mutations persist
              immediately and broadcast revision or session events over SSE.
            </p>
            <p>
              Retiring a profile soft-deletes it: active session ends, open orders/offers/ads are
              cancelled with escrow released, and the profile leaves the picker and rankings while
              its ledger, journal and history stay under its stable id.
            </p>
            <p>
              World reset replaces the entire snapshot with a fresh world (new seed unless supplied)
              and discards all active sessions. It is intended for dev/test resets.
            </p>
            <p className="flex flex-wrap items-center gap-2">
              <Link to="/profiles" className="text-cyan hover:underline">
                Profile picker
              </Link>
              <span className="text-text3">·</span>
              <Link to="/news" className="text-cyan hover:underline">
                World newsroom
              </Link>
            </p>
          </div>
        </section>
      </div>
    </div>
  )
}

function CodesTab({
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
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-gold">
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
                <code className="num rounded bg-black/30 px-2 py-1 text-sm font-bold tracking-wide text-gold">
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
              className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm tracking-wide text-text outline-none placeholder:text-text3 focus:border-gold/50"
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
                          ? 'border-cyan/50 bg-cyan/12 text-cyan'
                          : 'border-gold/50 bg-gold/12 text-gold'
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
              <div className="flex h-9 items-center rounded-control border border-line bg-bg/70 focus-within:border-gold/50">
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
                className="num h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none focus:border-gold/50"
              />
            </label>
            <label className="flex items-end">
              <span className="flex h-9 cursor-pointer items-center gap-2 rounded-control border border-line bg-bg/50 px-3 text-xs text-text2">
                <input
                  type="checkbox"
                  checked={perProfileOnce}
                  onChange={(event) => setPerProfileOnce(event.target.checked)}
                  className="size-4 accent-gold"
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
              className="h-9 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-gold/50"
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
            <SkeletonRows rows={6} />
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
                      <code className="num text-[11px] font-semibold tracking-wide text-gold">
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
                      <p className="num text-[9px] text-text3">
                        used by {entry.redeemed_by.join(', ')}
                      </p>
                    )}
                  </TD>
                  <TD>
                    <Badge tone={entry.wallet === 'market' ? 'cyan' : 'gold'} className="text-[9px] uppercase">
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

function ProfilesTab({
  operatorKey,
  profilesQuery,
}: {
  operatorKey: string
  profilesQuery: ReturnType<typeof useOperatorProfiles>
}) {
  const toast = useToast()
  const retireMutation = useOperatorRetireProfile(operatorKey)
  const [retireTarget, setRetireTarget] = useState<OperatorProfileView | null>(null)
  const profiles = profilesQuery.data?.items ?? []

  const confirmRetire = () => {
    if (!retireTarget) return
    const target = retireTarget
    retireMutation.mutate(target.id, {
      onSuccess: (data) => {
        toast.info(
          `${data.profile.name} retired${data.session_ended ? ' — active session ended and world paused at x1' : ''}. History stays under ${data.profile.id}; the name is reusable.`,
          'Profile retired',
        )
        setRetireTarget(null)
      },
      onError: (err) => {
        toast.error(errorMessage(err), 'Could not retire profile')
        setRetireTarget(null)
      },
    })
  }

  return (
    <section className="panel-surface overflow-hidden">
      <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-4 py-3">
        <div className="flex items-center gap-2.5">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-cyan">
            <Users className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">
              Profiles {profilesQuery.data ? `(${profilesQuery.data.total})` : ''}
            </h2>
            <p className="text-[11px] text-text3">
              All profiles including retired ones · retiring soft-deletes and ends any active session
            </p>
          </div>
        </div>
        <Button
          variant="ghost"
          size="sm"
          onClick={() => void profilesQuery.refetch()}
          loading={profilesQuery.isFetching}
          leftIcon={<RefreshCw className="size-3.5" />}
        >
          Refresh
        </Button>
      </header>
      {profilesQuery.isLoading && !profilesQuery.data ? (
        <div className="p-4">
          <SkeletonRows rows={6} />
        </div>
      ) : profilesQuery.isError && !profilesQuery.data ? (
        <div className="p-4">
          <ErrorState
            error={profilesQuery.error}
            title="Profiles unavailable"
            onRetry={() => void profilesQuery.refetch()}
            compact
          />
        </div>
      ) : profiles.length === 0 ? (
        <div className="p-4">
          <EmptyState
            icon={<Users className="size-5" />}
            title="No profiles in this world"
            description="Create a profile from the profile picker to get started."
          />
        </div>
      ) : (
        <Table>
          <THead>
            <TR>
              <TH>Profile</TH>
              <TH>Difficulty</TH>
              <TH>State</TH>
              <TH className="text-right">Market</TH>
              <TH className="text-right">Vault</TH>
              <TH className="text-right">Escrow</TH>
              <TH className="text-right">Net worth</TH>
              <TH>Created / last played</TH>
              <TH />
            </TR>
          </THead>
          <TBody>
            {profiles.map((profile) => (
              <TR key={profile.id} className={cn(profile.retired && 'opacity-60')}>
                <TD>
                  <div className="flex items-center gap-2.5">
                    <Avatar
                      initials={profile.avatar.initials}
                      color={profile.avatar.color}
                      size="sm"
                      label={`${profile.name} avatar`}
                    />
                    <div className="min-w-0">
                      <p className="truncate font-display text-xs font-semibold text-text">
                        {profile.name}
                      </p>
                      <p className="num text-[10px] text-text3">{profile.id}</p>
                    </div>
                  </div>
                </TD>
                <TD>
                  <Badge tone="cyan">{humanizeKey(profile.difficulty)}</Badge>
                </TD>
                <TD>
                  <div className="flex flex-wrap items-center gap-1">
                    {profile.retired ? (
                      <Badge tone="loss">Retired</Badge>
                    ) : (
                      <Badge tone="profit">Active</Badge>
                    )}
                    {profile.is_playing && (
                      <Badge tone="gold" dot>
                        Playing
                      </Badge>
                    )}
                  </div>
                </TD>
                <TD className="num text-right">{formatUsd(profile.balances.market_cents)}</TD>
                <TD className="num text-right">{formatUsd(profile.balances.vault_cents)}</TD>
                <TD className="num text-right text-text3">
                  {formatUsd(profile.escrow.market_cents + profile.escrow.vault_cents)}
                </TD>
                <TD className="num text-right font-medium">{formatUsd(profile.net_worth_cents)}</TD>
                <TD className="num text-[10px] text-text3">
                  <span className="block">{formatDateTime(profile.created_at_ms)}</span>
                  <span className="block">
                    {profile.last_played_at_ms
                      ? `played ${formatDateTime(profile.last_played_at_ms)}`
                      : 'never played'}
                  </span>
                </TD>
                <TD className="text-right">
                  {profile.retired ? (
                    <span className="text-[10px] text-text3">retired</span>
                  ) : (
                    <Button
                      variant="ghost"
                      size="xs"
                      onClick={() => setRetireTarget(profile)}
                      className="text-loss hover:bg-loss/10"
                      leftIcon={<UserX className="size-3" />}
                    >
                      Retire
                    </Button>
                  )}
                </TD>
              </TR>
            ))}
          </TBody>
        </Table>
      )}

      <ConfirmDialog
        open={Boolean(retireTarget)}
        onClose={() => setRetireTarget(null)}
        onConfirm={confirmRetire}
        title={retireTarget ? `Retire ${retireTarget.name}?` : 'Retire profile'}
        description="This soft-deletes the profile. If it is currently playing, the session ends immediately and the world pauses at x1. Open orders, offers, ads and escrow are cancelled; the profile is removed from the picker and rankings, its ledger and history stay under the stable id, and the display name becomes reusable."
        confirmLabel="Retire profile"
        variant="danger"
        loading={retireMutation.isPending}
      >
        {retireTarget?.is_playing && (
          <p className="rounded-card border border-warn/30 bg-warn/[0.06] px-3 py-2 text-[11px] text-warn">
            {retireTarget.name} is currently playing. Retiring will end the active session.
          </p>
        )}
      </ConfirmDialog>
    </section>
  )
}

function ResetTab({
  operatorKey,
  world,
}: {
  operatorKey: string
  world: { revision: number; seed: number } | null
}) {
  const toast = useToast()
  const resetMutation = useOperatorResetWorld(operatorKey)
  const [confirmText, setConfirmText] = useState('')
  const [seedInput, setSeedInput] = useState('')
  const [error, setError] = useState<unknown>(null)

  const seedValid = seedInput.trim() === '' || /^\d+$/.test(seedInput.trim())
  const canReset = confirmText === 'RESET' && seedValid && !resetMutation.isPending

  const submit = () => {
    if (!canReset) return
    setError(null)
    const body: { confirm: string; seed?: number } = { confirm: confirmText }
    if (seedInput.trim() !== '') {
      body.seed = Number(seedInput.trim())
    }
    resetMutation.mutate(body, {
      onSuccess: (data) => {
        toast.success(
          `World reset complete — new seed ${data.seed}, revision ${data.revision}. Any active session was discarded.`,
          'World reset',
        )
        setConfirmText('')
        setSeedInput('')
      },
      onError: (err) => {
        setError(err)
        toast.error(errorMessage(err), 'World reset failed')
      },
    })
  }

  return (
    <div className="grid gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,420px)] lg:items-start">
      <section className="rounded-panel border border-loss/35 bg-loss/[0.045] p-4 lg:p-5">
        <div className="flex items-start gap-3">
          <span className="flex size-10 shrink-0 items-center justify-center rounded-xl border border-loss/35 bg-loss/10 text-loss">
            <AlertTriangle className="size-5" aria-hidden />
          </span>
          <div>
            <p className="micro-label text-loss">Danger zone · dev/test reset</p>
            <h2 className="mt-1 font-display text-lg font-bold text-text">Reset the entire world</h2>
            <p className="mt-1.5 text-xs leading-relaxed text-text2">
              This replaces the single persisted world snapshot with a brand-new world: fresh seed
              (unless supplied), empty profiles, codes, ledger and history, revision 1. Any active
              session is discarded immediately and all players return to the profile picker. This
              cannot be undone.
            </p>
            <ul className="mt-3 space-y-1 text-[11px] text-text3">
              <li>• Current world: revision {world?.revision ?? '—'} · seed {world?.seed ?? '—'}</li>
              <li>• Stored world state is cleared and replaced atomically.</li>
              <li>• You must type RESET exactly to enable the reset button.</li>
            </ul>
          </div>
        </div>
      </section>

      <section className="panel-surface overflow-hidden">
        <header className="flex items-center gap-2.5 border-b border-line px-4 py-3">
          <span className="flex size-8 items-center justify-center rounded-[9px] border border-line bg-raised text-loss">
            <RotateCcw className="size-4" aria-hidden />
          </span>
          <div>
            <h2 className="font-display text-sm font-semibold text-text">Confirm world reset</h2>
            <p className="text-[11px] text-text3">Typed confirmation required</p>
          </div>
        </header>
        <div className="space-y-3 p-4">
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Type <code className="num text-loss">RESET</code> to confirm
            </span>
            <input
              type="text"
              value={confirmText}
              onChange={(event) => setConfirmText(event.target.value)}
              autoComplete="off"
              spellCheck={false}
              placeholder="RESET"
              className="num h-10 w-full rounded-control border border-loss/35 bg-bg/70 px-3 text-sm tracking-[0.2em] text-text outline-none placeholder:text-text3 focus:border-loss/60"
            />
          </label>
          <label className="block">
            <span className="mb-1 block text-xs font-medium text-text2">
              Seed <span className="font-normal text-text3">(optional u64 — leave blank for a random seed)</span>
            </span>
            <input
              type="text"
              inputMode="numeric"
              value={seedInput}
              onChange={(event) => setSeedInput(event.target.value)}
              placeholder="e.g. 730"
              className="num h-10 w-full rounded-control border border-line bg-bg/70 px-3 text-sm text-text outline-none placeholder:text-text3 focus:border-loss/50"
            />
            {!seedValid && (
              <span className="mt-1 block text-[11px] text-warn">Seed must be a non-negative whole number.</span>
            )}
          </label>
          {error != null && <InlineError error={error} />}
          <Button
            variant="danger"
            fullWidth
            onClick={submit}
            disabled={!canReset}
            loading={resetMutation.isPending}
            leftIcon={<RotateCcw className="size-4" />}
          >
            Reset world permanently
          </Button>
          <p className="text-center text-[10px] leading-relaxed text-text3">
            To keep the current world, leave this page without typing RESET.
          </p>
        </div>
      </section>
    </div>
  )
}

function WorldKpi({
  label,
  value,
  mono = false,
}: {
  label: string
  value: string
  mono?: boolean
}) {
  return (
    <div className="card-surface p-3.5">
      <p className="text-[10px] tracking-wide text-text3 uppercase">{label}</p>
      <p className={cn('mt-1 text-sm font-semibold text-text', mono && 'num')}>{value}</p>
    </div>
  )
}

function InfoRow({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-wrap items-baseline justify-between gap-2 border-b border-line/60 pb-1.5 last:border-0">
      <dt className="text-text3">{label}</dt>
      <dd className="num max-w-[65%] text-right font-medium text-text">{value}</dd>
    </div>
  )
}
