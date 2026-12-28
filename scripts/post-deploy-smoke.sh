#!/usr/bin/env bash
# VAULT730 post-deploy smoke test.
#
# Runs read-only checks (health, bootstrap, SPA shell/security headers, catalog,
# catalog image, agent directory, account-backed market depth, TEST_HELPERS
# disabled) and, unless SMOKE_READ_ONLY=1, a safe
# mutation flow against a disposable profile: operator auth -> profile create
# -> session select -> voucher code redeem -> Market limit order + cancel ->
# VAULT730 purchase -> session leave -> profile retire -> profile purge.
#
# Checks release invariants: catalog counts 17,969/38,330/473, 1,000-agent
# population/directory, account-backed executable market depth, operator
# economy metrics/conservation, recipient credit deltas, and the existing
# profile/trade/vault flows.
#
# Usage:
#   BASE_URL=http://market.local OPERATOR_KEY=... scripts/post-deploy-smoke.sh
#   scripts/post-deploy-smoke.sh http://localhost:8080
#
# Environment:
#   BASE_URL                 Target origin (default http://localhost:8080).
#   OPERATOR_KEY             Coolify operator key; required unless SMOKE_READ_ONLY=1.
#                            Passed via environment (never printed or persisted to disk).
#   SMOKE_HOST               Optional Host header override, e.g. market.local when
#                            connecting to an IP directly.
#   SMOKE_READ_ONLY=1        Only run read-only checks (no mutations, no operator key).
#   SMOKE_ALLOW_MEMORY_DB=1  Allow /api/health database != "ok" (local in-memory API).
#   SMOKE_SKIP_SPA=1         Skip Caddy SPA/security-header checks (raw API target).
#   SMOKE_TIMEOUT=20         Per-request curl timeout in seconds.
#   SMOKE_CATCHUP_TIMEOUT=300 Seconds to wait for deferred offline catch-up.
#
# Requires: bash, curl, jq. No secret is printed and operator auth is passed to
# curl via a 0600 header file rather than command-line arguments.

set -euo pipefail

BASE_URL="${1:-${BASE_URL:-http://localhost:8080}}"
BASE_URL="${BASE_URL%/}"
OPERATOR_KEY="${OPERATOR_KEY:-}"
SMOKE_HOST="${SMOKE_HOST:-}"
READ_ONLY="${SMOKE_READ_ONLY:-0}"
ALLOW_MEMORY_DB="${SMOKE_ALLOW_MEMORY_DB:-0}"
SKIP_SPA="${SMOKE_SKIP_SPA:-0}"
REQ_TIMEOUT="${SMOKE_TIMEOUT:-20}"
CATCHUP_TIMEOUT="${SMOKE_CATCHUP_TIMEOUT:-300}"

fail() {
  echo "FAIL: $*" >&2
  exit 1
}
step() {
  echo "- $*"
}

command -v curl >/dev/null || fail "curl is required"
command -v jq >/dev/null || fail "jq is required"

TMP_DIR="$(mktemp -d)"
chmod 700 "$TMP_DIR"
BODY="$TMP_DIR/body"
HEADERS="$TMP_DIR/headers"
COOKIE_JAR="$TMP_DIR/cookies"
PROFILE_ID=""

cleanup() {
  local status=$?
  trap - EXIT
  if [[ -n "$PROFILE_ID" && -n "$OPERATOR_KEY" ]]; then
    # Best-effort retire then prune of the disposable smoke profile.
    curl -sS --max-time "$REQ_TIMEOUT" -o /dev/null \
      -X POST -H @"$TMP_DIR/auth.hdr" -H "Content-Type: application/json" \
      --data '{}' \
      "$BASE_URL/api/operator/profiles/$PROFILE_ID/retire" || true
    curl -sS --max-time "$REQ_TIMEOUT" -o /dev/null \
      -X POST -H @"$TMP_DIR/auth.hdr" -H "Content-Type: application/json" \
      --data "{\"profile_ids\":[\"$PROFILE_ID\"]}" \
      "$BASE_URL/api/operator/profiles/purge" || true
  fi
  rm -rf "$TMP_DIR"
  exit "$status"
}
trap cleanup EXIT

if [[ -n "$OPERATOR_KEY" ]]; then
  umask 077
  printf 'Authorization: Bearer %s\n' "$OPERATOR_KEY" > "$TMP_DIR/auth.hdr"
  chmod 600 "$TMP_DIR/auth.hdr"
fi

# request METHOD PATH [JSON_BODY] [--auth] [--cookie]
# Populates HTTP_STATUS, $BODY and optional $HEADERS.
request() {
  local method="$1" path="$2" data="" auth=0 cookie=0
  shift 2
  if [[ $# -gt 0 ]]; then
    data="$1"
    shift
  fi
  while [[ $# -gt 0 ]]; do
    case "$1" in
      --auth) auth=1 ;;
      --cookie) cookie=1 ;;
      *) fail "internal request flag: $1" ;;
    esac
    shift
  done
  local args=(-sS --max-time "$REQ_TIMEOUT" -X "$method" -o "$BODY" -D "$HEADERS" -w '%{http_code}')
  if [[ -n "$SMOKE_HOST" ]]; then
    args+=(-H "Host: $SMOKE_HOST")
  fi
  if [[ "$auth" == 1 ]]; then
    args+=(-H @"$TMP_DIR/auth.hdr")
  fi
  if [[ "$cookie" == 1 ]]; then
    args+=(-b "$COOKIE_JAR" -c "$COOKIE_JAR")
  fi
  if [[ -n "$data" ]]; then
    args+=(-H "Content-Type: application/json" --data "$data")
  fi
  HTTP_STATUS="$(curl "${args[@]}" "$BASE_URL$path")" || fail "request failed: $method $path"
}

expect_status() {
  local expected="$1" what="$2"
  if [[ "$HTTP_STATUS" != "$expected" ]]; then
    local code=""
    code="$(jq -r '.error.code? // empty' "$BODY" 2>/dev/null || true)"
    fail "$what: expected HTTP $expected, got $HTTP_STATUS${code:+ ($code)}"
  fi
}

echo "VAULT730 post-deploy smoke: $BASE_URL"

# --- read-only checks -------------------------------------------------------
step "health"
request GET /api/health
expect_status 200 "health"
jq -e '.status == "ok"' "$BODY" >/dev/null || fail "health status is not ok"
DB_STATE="$(jq -r '.database // "unknown"' "$BODY")"
if [[ "$DB_STATE" != "ok" ]]; then
  if [[ "$ALLOW_MEMORY_DB" == 1 ]]; then
    echo "  WARN: database is $DB_STATE (allowed by SMOKE_ALLOW_MEMORY_DB=1)"
  else
    fail "health database is '$DB_STATE' (expected 'ok')"
  fi
fi
BASE_ITEMS="$(jq -er '.catalog_counts.base_items // 0' "$BODY")"
SKUS="$(jq -er '.catalog_counts.skus // 0' "$BODY")"
CONTAINERS="$(jq -er '.catalog_counts.containers // 0' "$BODY")"
QUESTS="$(jq -er '.content_counts.quests // 0' "$BODY")"
[[ "$BASE_ITEMS" -eq 17969 && "$SKUS" -eq 38330 && "$CONTAINERS" -eq 473 ]] \
  || fail "release catalog counts drift: base_items=$BASE_ITEMS skus=$SKUS containers=$CONTAINERS (expected 17969/38330/473)"
[[ "$QUESTS" -gt 0 ]] || fail "health content quests count is empty"
echo "  ok: database=$DB_STATE base_items=$BASE_ITEMS skus=$SKUS containers=$CONTAINERS quests=$QUESTS"

step "ready"
request GET /api/ready
expect_status 200 "ready"
jq -e '.ready == true and .status == "ready" and .persistence == "ok"' "$BODY" >/dev/null \
  || fail "readiness response is not ready"
echo "  ok: ready store=$(jq -r '.store // "unknown"' "$BODY") persistence=ok"

step "bootstrap"
request GET /api/bootstrap
expect_status 200 "bootstrap"
DIFFICULTIES="$(jq -er '.difficulties | length' "$BODY")"
CATEGORIES="$(jq -er '.categories | length' "$BODY")"
[[ "$DIFFICULTIES" -ge 3 && "$CATEGORIES" -gt 0 ]] || fail "bootstrap config incomplete"
echo "  ok: difficulties=$DIFFICULTIES categories=$CATEGORIES"

if [[ "$SKIP_SPA" != 1 ]]; then
  step "SPA shell and security headers"
  request GET /
  expect_status 200 "SPA root"
  grep -q 'id="root"' "$BODY" || fail "SPA root does not contain the app shell"
  grep -qi '^content-security-policy:' "$HEADERS" || fail "missing Content-Security-Policy header"
  grep -qi '^x-content-type-options: *nosniff' "$HEADERS" || fail "missing X-Content-Type-Options nosniff"
  grep -qi '^x-frame-options:' "$HEADERS" || fail "missing X-Frame-Options header"
  request GET /market
  expect_status 200 "SPA route fallback"
  grep -q 'id="root"' "$BODY" || fail "SPA fallback did not serve index.html"
  echo "  ok: index + fallback + CSP/security headers"
fi

step "catalog and image"
request GET "/api/market/items?per_page=1&sort=best_price"
expect_status 200 "market items"
SKU="$(jq -er '.items[0].sku' "$BODY")"
ITEM_NAME="$(jq -er '.items[0].name' "$BODY")"
IMAGE="$(jq -er '.items[0].image' "$BODY")"
REFERENCE_CENTS="$(jq -er '.items[0].reference_price_cents' "$BODY")"
[[ -n "$ITEM_NAME" && "$ITEM_NAME" != "$SKU" ]] || fail "market item missing catalog display name"
request GET "/images/$IMAGE"
expect_status 200 "catalog image $IMAGE"
if ! grep -qi '^content-type: *image/' "$HEADERS"; then
  fail "catalog image $IMAGE has non-image content type"
fi
request GET "/images/does-not-exist-smoke.png"
expect_status 404 "unknown image fallback"
echo "  ok: sku=$SKU name=$ITEM_NAME image=$IMAGE reference_cents=$REFERENCE_CENTS"

step "release population and agent directory"
request GET "/api/agents?limit=1"
expect_status 200 "agents directory"
AGENT_TOTAL="$(jq -er '.total' "$BODY")"
[[ "$AGENT_TOTAL" -ge 1000 ]] || fail "release population must expose at least 1,000 agents (got $AGENT_TOTAL)"
echo "  ok: agents_total=$AGENT_TOTAL"

step "account-backed executable market depth"
request GET "/api/market/items/$SKU/book?depth=5"
expect_status 200 "market book"
BOOK_BIDS="$(jq -er '.bids | length' "$BODY")"
BOOK_ASKS="$(jq -er '.asks | length' "$BODY")"
BOOK_MM_QTY="$(jq -er '([.bids[], .asks[]] | map(.market_maker_qty // 0) | add) // 0' "$BODY")"
[[ "$BOOK_BIDS" -gt 0 && "$BOOK_ASKS" -gt 0 && "$BOOK_MM_QTY" -gt 0 ]] \
  || fail "sample book missing account-backed bids/asks (bids=$BOOK_BIDS asks=$BOOK_ASKS mm_qty=$BOOK_MM_QTY)"
echo "  ok: sku=$SKU bids=$BOOK_BIDS asks=$BOOK_ASKS market_maker_qty=$BOOK_MM_QTY"

step "test helpers disabled"
request GET /api/test/status
expect_status 404 "TEST_HELPERS gate"
[[ "$(jq -r '.error.code // empty' "$BODY")" == "not_found" ]] || fail "unexpected /api/test/status response"
echo "  ok: /api/test/* is not registered"

if [[ "$READ_ONLY" == 1 ]]; then
  echo "PASS (read-only checks)"
  exit 0
fi

[[ -n "$OPERATOR_KEY" ]] || fail "OPERATOR_KEY is required (or set SMOKE_READ_ONLY=1)"

# --- mutation flow on a disposable profile ---------------------------------
step "operator auth and economy metrics"
request GET /api/operator/world "" --auth
expect_status 200 "operator auth"
request GET /api/operator/economy/metrics "" --auth
expect_status 200 "economy metrics"
jq -e '.money.conservation_ok == true and .population.agents.active >= 1000 and .market_quality.executable_skus > 0 and .runtime.deadlines.tick_deadline_ms == 250 and (.market_quality.volatility_bps | type) == "number"' "$BODY" >/dev/null \
  || fail "operator economy metrics invariant check failed"
echo "  ok: agents=$(jq -r '.population.agents.active' "$BODY") executable_skus=$(jq -r '.market_quality.executable_skus' "$BODY") conservation_ok=true"

step "check no active session"
request GET /api/profiles
expect_status 200 "profiles"
if [[ "$(jq -r '.active_session // empty' "$BODY")" != "" ]]; then
  fail "another profile has an active session; leave it (or use SMOKE_READ_ONLY=1) before running the mutating smoke"
fi

SMOKE_NAME="Smoke-$(date +%H%M%S)-$$"
SMOKE_NAME="${SMOKE_NAME:0:24}"
step "create disposable profile"
request POST /api/profiles "$(jq -cn --arg name "$SMOKE_NAME" '{name:$name,difficulty:"casual"}')"
expect_status 201 "create profile"
PROFILE_ID="$(jq -er '.profile.id' "$BODY")"

step "select session"
request POST /api/session/select "$(jq -cn --arg id "$PROFILE_ID" '{profile_id:$id,replace:false}')" --cookie
expect_status 200 "session select"
CATCHING="$(jq -r '.session.catching_up // .offline_report_pending // false' "$BODY")"
if [[ "$CATCHING" == "true" ]]; then
  echo "  waiting for deferred offline catch-up (timeout ${CATCHUP_TIMEOUT}s)..."
  deadline=$((SECONDS + CATCHUP_TIMEOUT))
  while true; do
    request GET /api/world/status
    expect_status 200 "world status"
    if [[ "$(jq -r '.catching_up // false' "$BODY")" != "true" ]]; then
      break
    fi
    [[ $SECONDS -lt $deadline ]] || fail "offline catch-up did not finish in ${CATCHUP_TIMEOUT}s"
    sleep 1
  done
  echo "  catch-up finished"
fi

step "redeem operator voucher code and verify recipient credit"
request GET /api/me "" --cookie
expect_status 200 "session profile"
BALANCE_BEFORE="$(jq -er '.balances.market_cents' "$BODY")"
request POST /api/operator/codes \
  '{"wallet":"market","amount_cents":500,"max_redemptions":1,"per_profile_once":true,"note":"post-deploy smoke"}' --auth
expect_status 201 "create code"
SMOKE_CODE="$(jq -er '.code.code' "$BODY")"
request POST /api/codes/redeem "$(jq -cn --arg code "$SMOKE_CODE" '{code:$code}')" --cookie
expect_status 200 "redeem code"
AMOUNT="$(jq -er '.amount_cents' "$BODY")"
BALANCE="$(jq -er '.balance_cents' "$BODY")"
request GET /api/me "" --cookie
expect_status 200 "session profile after redeem"
BALANCE_AFTER="$(jq -er '.balances.market_cents' "$BODY")"
[[ "$AMOUNT" == 500 && "$BALANCE" -ge 500 && "$BALANCE_AFTER" -eq $((BALANCE_BEFORE + 500)) ]] \
  || fail "code redeem did not credit recipient by exactly 500 cents (before=$BALANCE_BEFORE after=$BALANCE_AFTER amount=$AMOUNT)"
echo "  ok: wallet=market amount_cents=$AMOUNT balance_before=$BALANCE_BEFORE balance_after=$BALANCE_AFTER"

step "Market limit order + cancel"
BID_CENTS=$((REFERENCE_CENTS / 2))
[[ "$BID_CENTS" -ge 1 ]] || BID_CENTS=1
request POST /api/market/orders \
  "$(jq -cn --arg sku "$SKU" --argjson price "$BID_CENTS" \
    '{kind:"limit",side:"buy",sku:$sku,price_cents:$price,qty:1}')" --cookie
expect_status 200 "place limit order"
ORDER_ID="$(jq -er '.order.id' "$BODY")"
ORDER_STATUS="$(jq -er '.order.status' "$BODY")"
if [[ "$ORDER_STATUS" == "open" || "$ORDER_STATUS" == "partially_filled" ]]; then
  request DELETE "/api/market/orders/$ORDER_ID" "" --cookie
  expect_status 200 "cancel limit order"
  jq -e '.cancelled == true' "$BODY" >/dev/null || fail "cancel did not report cancelled=true"
  echo "  ok: order $ORDER_ID placed ($ORDER_STATUS) and cancelled"
else
  echo "  ok: order $ORDER_ID placed and immediately $ORDER_STATUS"
fi

step "VAULT730 purchase"
request GET "/api/vault/items?per_page=20&sort=price_asc&in_stock=true&category=stickers"
expect_status 200 "vault items"
VAULT_SKU="$(jq -r '[.items[] | select(.stackable == true and .stock_units > 0)][0].sku // empty' "$BODY")"
[[ -n "$VAULT_SKU" ]] || fail "no in-stock stackable VAULT730 sticker found"
request POST /api/vault/checkout \
  "$(jq -cn --arg sku "$VAULT_SKU" '{items:[{sku:$sku,qty:1}]}')" --cookie
expect_status 200 "vault checkout"
TOTAL="$(jq -er '.total_cents' "$BODY")"
BALANCE_AFTER="$(jq -er '.balance_after_cents' "$BODY")"
[[ "$TOTAL" -gt 0 ]] || fail "vault checkout total is not positive"
echo "  ok: sku=$VAULT_SKU total_cents=$TOTAL balance_after_cents=$BALANCE_AFTER"

step "leave session and retire disposable profile"
request POST /api/session/leave '{}' --cookie
expect_status 200 "session leave"
request POST "/api/operator/profiles/$PROFILE_ID/retire" '{}' --auth
expect_status 200 "profile retire"
jq -e '.profile.retired == true' "$BODY" >/dev/null || fail "profile retire did not mark retired"
request POST "/api/operator/profiles/purge" "{\"profile_ids\":[\"$PROFILE_ID\"]}" --auth
expect_status 200 "profile purge"
jq -e '.purged_count == 1' "$BODY" >/dev/null || fail "profile purge did not prune disposable profile"
PROFILE_ID=""

echo "PASS: all smoke checks succeeded"
