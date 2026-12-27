import { Link } from 'react-router-dom'
import { ArrowLeft, ReceiptText } from 'lucide-react'

import { LedgerExplorer } from '../../components/economy/LedgerExplorer'
import { PageHeader } from '../../components/layout/PageHeader'
import { PageShell } from '../../components/layout/PageShell'

export function LedgerPage() {
  return (
    <PageShell width="reading">
      <nav aria-label="Breadcrumb" className="flex items-center gap-1.5 text-micro text-text3">
        <Link
          to="/portfolio"
          className="inline-flex items-center gap-1 text-text2 transition-colors hover:text-lavender-dim"
        >
          <ArrowLeft className="size-3.5" aria-hidden /> Portfolio
        </Link>
        <span aria-hidden>/</span>
        <span>Ledger</span>
      </nav>
      <PageHeader
        hero
        icon={<ReceiptText className="size-5" aria-hidden />}
        eyebrow="Account history"
        title="Economy ledger."
        subtitle="Every cash movement on your account with public counterparty names, USD amounts, kind and wallet filters, and cursor pagination. Only your own entries are shown."
        badges={<span className="sr-only">Profile-scoped ledger</span>}
      />
      <LedgerExplorer mode="profile" />
    </PageShell>
  )
}
