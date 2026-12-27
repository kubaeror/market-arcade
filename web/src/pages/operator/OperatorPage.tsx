import { useMemo, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  KeyRound,
  RefreshCw,
  ShieldAlert,
  TerminalSquare,
  Trash2,
} from 'lucide-react'

import { errorMessage, isApiError } from '../../api/client'
import {
  useOperatorCodes,
  useOperatorEconomyMetrics,
  useOperatorProfiles,
  useOperatorWorld,
} from '../../hooks/operatorQueries'
import { clearOperatorKey, getOperatorKey, setOperatorKey } from '../../lib/operatorKey'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'
import { Badge } from '../../components/ui/Badge'
import { Button } from '../../components/ui/Button'
import { PageTabs } from '../../components/ui/Tabs'
import { useToast } from '../../components/ui/ToastContext'
import { CodesTab } from '../../components/operator/CodesTab'
import { ProfilesTab } from '../../components/operator/ProfilesTab'
import { ResetTab } from '../../components/operator/ResetTab'
import { WorldTab } from '../../components/operator/WorldTab'
import { LedgerExplorer } from '../../components/economy/LedgerExplorer'
import { EconomyDashboard } from './EconomyDashboard'

const TABS = [
  { id: 'world', label: 'World summary' },
  { id: 'economy', label: 'Economy metrics' },
  { id: 'ledger', label: 'Ledger explorer' },
  { id: 'codes', label: 'Voucher codes' },
  { id: 'profiles', label: 'Profiles & delete' },
  { id: 'reset', label: 'Danger zone' },
] as const

type OperatorTab = (typeof TABS)[number]['id']

function isAuthFailure(error: unknown): boolean {
  return (
    isApiError(error) &&
    (error.status === 401 || error.status === 403 || error.code === 'unauthorized' || error.code === 'forbidden')
  )
}

export function OperatorPage() {
  const toast = useToast()
  const queryClient = useQueryClient()
  const [operatorKey, setOperatorKeyState] = useState<string>(() => getOperatorKey())
  const [editingKey, setEditingKey] = useState(false)
  const [keyDraft, setKeyDraft] = useState('')
  const [rememberInTab, setRememberInTab] = useState(false)
  const [tab, setTab] = useState<OperatorTab>('world')

  const hasKey = Boolean(operatorKey)
  const queryKey = hasKey ? operatorKey : ''
  const worldQuery = useOperatorWorld(queryKey)
  const codesQuery = useOperatorCodes(queryKey)
  const profilesQuery = useOperatorProfiles(queryKey)
  const economyQuery = useOperatorEconomyMetrics(queryKey)

  const saveKey = () => {
    const trimmed = keyDraft.trim()
    if (!trimmed) {
      return
    }
    setOperatorKey(trimmed, rememberInTab)
    queryClient.removeQueries({ queryKey: ['operator'] })
    setOperatorKeyState(trimmed)
    setKeyDraft('')
    setEditingKey(false)
    const remembered = rememberInTab
    setRememberInTab(false)
    toast.success(
      remembered
        ? 'Operator key stored in memory and sessionStorage for this tab only.'
        : 'Operator key kept in memory for this tab session only.',
      'Control Room unlocked',
    )
  }

  const clearKey = () => {
    clearOperatorKey()
    queryClient.removeQueries({ queryKey: ['operator'] })
    setOperatorKeyState('')
    setKeyDraft('')
    setRememberInTab(false)
    setEditingKey(false)
    toast.info(
      'Operator key removed from memory and this tab. It is never stored in the URL or localStorage.',
      'Control Room locked',
    )
  }

  const authError = useMemo(() => {
    for (const error of [
      worldQuery.error,
      codesQuery.error,
      profilesQuery.error,
      economyQuery.error,
    ]) {
      if (isAuthFailure(error)) {
        return error
      }
    }
    return null
  }, [
    worldQuery.error,
    codesQuery.error,
    profilesQuery.error,
    economyQuery.error,
  ])

  const keyForm = (
    <div className="max-w-md space-y-3 rounded-card border border-warn/25 bg-warn/[0.05] p-4">
      <p className="flex items-start gap-2 text-xs leading-relaxed text-warn">
        <ShieldAlert className="mt-0.5 size-4 shrink-0" aria-hidden />
        Enter the operator key to unlock the Control Room. The key is sent only in the{' '}
        <code className="num text-micro">Authorization: Bearer</code> header and kept in
        memory for this tab by default. It is never shown in URLs or localStorage, and is
        only saved to sessionStorage if you explicitly check “Remember in this tab”.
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
          className="num h-10 w-full rounded-control border border-line bg-bg px-3 text-sm text-text outline-none focus:border-lavender/60"
        />
      </label>
      <label className="flex items-start gap-2 text-xs leading-relaxed text-text2">
        <input
          type="checkbox"
          checked={rememberInTab}
          onChange={(event) => setRememberInTab(event.target.checked)}
          className="mt-0.5 size-3.5 accent-lavender"
        />
        <span>Remember in this tab (optional sessionStorage; cleared when the tab closes)</span>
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
    <PageShell width="reading">
      <PageHeader
        hero
        icon={<TerminalSquare className="size-5" aria-hidden />}
        eyebrow="Operator only · Control Room"
        title="World control, voucher codes & profiles."
        subtitle="Protected by the operator Bearer key kept in memory for this tab (optionally remembered in sessionStorage when explicitly chosen). Generate and revoke voucher codes, retire or permanently delete profiles, inspect the single world snapshot and perform a typed-confirmation world reset. All operator actions are broadcast as world revisions."
        badges={
          <>
            {hasKey ? (
              <Badge tone="profit" dot>
                Operator key active (tab session)
              </Badge>
            ) : (
              <Badge tone="warn">Locked — enter operator key</Badge>
            )}
            <Badge tone="neutral">Key never appears in URLs or localStorage</Badge>
          </>
        }
        actions={
          <>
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
                  void economyQuery.refetch()
                }}
                loading={
                  worldQuery.isFetching ||
                  codesQuery.isFetching ||
                  profilesQuery.isFetching ||
                  economyQuery.isFetching
                }
                leftIcon={<RefreshCw className="size-3.5" />}
              >
                Refresh all
              </Button>
            )}
          </>
        }
      />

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
                <code className="num text-micro">Bearer OPERATOR_KEY</code>. Clear the stored key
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
          <PageTabs
            ariaLabel="Control Room sections"
            variant="underline"
            value={tab}
            onChange={setTab}
            items={TABS.map((entry) => ({
              id: entry.id,
              label: entry.label,
            }))}
          />
          {tab === 'world' && <WorldTab query={worldQuery} />}
          {tab === 'economy' && (
            <EconomyDashboard operatorKey={operatorKey} metricsQuery={economyQuery} />
          )}
          {tab === 'ledger' && <LedgerExplorer mode="operator" operatorKey={operatorKey} />}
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
    </PageShell>
  )
}
