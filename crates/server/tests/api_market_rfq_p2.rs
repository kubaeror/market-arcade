//! Task T39 HTTP tests: config-gated RFQ/dark pool routes, deterministic SOR
//! preview and bounded order-book SSE snapshots/deltas/resync.

mod common;

use std::pin::Pin;
use std::time::Duration;

use axum::Router;
use axum::body::{Body, Bytes};
use axum::http::{Method, Request, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::market::requests::OrderRequest;
use engine::market::stream::{BookStreamDelta, BookStreamSnapshot};
use engine::world::World;
use futures_util::{Stream, StreamExt};
use serde_json::{Value, json};
use tower::ServiceExt;

const STACK: &str = "sticker-34_stack";

type ByteStream = Pin<Box<dyn Stream<Item = Result<Bytes, axum::Error>> + Send>>;

struct SseFrame {
    event: Option<String>,
    id: Option<String>,
    data: Value,
}

struct SseReader {
    stream: ByteStream,
    buffer: String,
}

impl SseReader {
    async fn open(app: &Router, uri: &str, last_event_id: Option<&str>) -> Self {
        let mut builder = Request::builder().method(Method::GET).uri(uri);
        if let Some(last_event_id) = last_event_id {
            builder = builder.header("Last-Event-ID", last_event_id);
        }
        let response = app
            .clone()
            .oneshot(builder.body(Body::empty()).expect("request"))
            .await
            .expect("sse response");
        assert_eq!(response.status(), StatusCode::OK);
        Self {
            stream: Box::pin(response.into_body().into_data_stream()),
            buffer: String::new(),
        }
    }

    async fn next_frame(&mut self) -> SseFrame {
        loop {
            if let Some(index) = self.buffer.find("\n\n") {
                let raw = self.buffer[..index].to_string();
                self.buffer.drain(..index + 2);
                if raw.trim().is_empty() {
                    continue;
                }
                let mut id = None;
                let mut event = None;
                let mut data_lines = Vec::new();
                for line in raw.lines() {
                    if line.starts_with(':') {
                        continue;
                    }
                    if let Some(value) = line.strip_prefix("id:") {
                        id = Some(value.trim().to_string());
                    } else if let Some(value) = line.strip_prefix("event:") {
                        event = Some(value.trim().to_string());
                    } else if let Some(value) = line.strip_prefix("data:") {
                        data_lines.push(value.strip_prefix(' ').unwrap_or(value).to_string());
                    }
                }
                if data_lines.is_empty() {
                    continue;
                }
                let joined = data_lines.join("\n");
                let data = serde_json::from_str(&joined).unwrap_or(Value::Null);
                return SseFrame { event, id, data };
            }
            let chunk = tokio::time::timeout(Duration::from_secs(5), self.stream.next())
                .await
                .expect("SSE frame timed out")
                .expect("SSE stream ended unexpectedly")
                .expect("SSE chunk error");
            self.buffer.push_str(&String::from_utf8_lossy(&chunk));
        }
    }
}

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

async fn post(
    app: &Router,
    uri: &str,
    cookie: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> TestResponse {
    let mut all: Vec<(&str, &str)> = vec![("Cookie", cookie)];
    all.extend_from_slice(headers);
    send_json(app, Method::POST, uri, &all, Some(body)).await
}

fn set_reference(world: &mut World, sku: &str, reference: i64) {
    let state = world.market.ensure_state(sku).expect("state");
    state.seed_price_cents = reference;
    state.reference_price_cents = reference;
    state.reference_anchor_cents = reference;
    state.fvm_cents = reference;
    state.fvm_tick_start_cents = reference;
}

#[tokio::test]
async fn rfq_and_stream_disabled_no_api_state_or_snapshot_delta() {
    let (app, state) = test_app(391).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let before = {
        let world = state.world.lock().await;
        world.to_snapshot_value().expect("snapshot")
    };
    let view = get(&app, "/api/market/rfq", Some(&cookie)).await;
    assert_eq!(view.status, StatusCode::CONFLICT, "{:?}", view.json);
    assert_eq!(view.json["error"]["code"], "rfq_disabled");
    let create = post(
        &app,
        "/api/market/rfq/requests",
        &cookie,
        &[],
        json!({"sku": STACK, "side": "buy", "qty": 1, "price_cents": 1000}),
    )
    .await;
    assert_eq!(create.status, StatusCode::CONFLICT, "{:?}", create.json);
    assert_eq!(create.json["error"]["code"], "rfq_disabled");
    let stream = get(
        &app,
        &format!("/api/market/items/{STACK}/book/stream"),
        None,
    )
    .await;
    assert_eq!(stream.status, StatusCode::NOT_FOUND, "{:?}", stream.json);
    assert_eq!(stream.json["error"]["code"], "stream_disabled");
    let after = {
        let world = state.world.lock().await;
        world.to_snapshot_value().expect("snapshot")
    };
    // No persisted RFQ state or snapshot delta when disabled.
    assert_eq!(before.get("rfq"), None);
    assert_eq!(after.get("rfq"), None);
    assert_eq!(before["market"], after["market"]);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn rfq_http_flow_is_dark_conserved_idempotent_and_attributed() {
    let (app, state) = test_app(392).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let carol = create_profile(&app, "Carol", "casual").await;
    {
        let mut world = state.world.lock().await;
        let cfg = &mut world.rules.simulation.rfq;
        cfg.enabled = true;
        cfg.max_open_requests_per_agent = 5;
        cfg.request_ttl_ticks = 12;
        cfg.min_quote_size_units = 1;
        cfg.max_quote_size_units = 100;
        cfg.max_quotes_per_request = 3;
        cfg.price_improvement_cap_bps = 500;
        cfg.exposure_cap_cents = 1_000_000;
        set_reference(&mut world, STACK, 1000);
        world
            .mint_stack(&bob, STACK, 10, 0, "test", None, None)
            .expect("mint");
    }
    let (alice_cookie, _) = select_profile(&app, &alice, false).await;
    // Create request + idempotent replay (both body key and header key).
    let request_body = json!({
        "sku": STACK,
        "side": "buy",
        "qty": 2,
        "price_cents": 1100,
        "client_request_id": "api-req-1"
    });
    let created = post(
        &app,
        "/api/market/rfq/requests",
        &alice_cookie,
        &[("X-Idempotency-Key", "rfq-req-key")],
        request_body.clone(),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{:?}", created.json);
    let request_id = created.json["request"]["id"]
        .as_str()
        .expect("request id")
        .to_string();
    assert_eq!(created.json["request"]["mine"], true);
    let replay = post(
        &app,
        "/api/market/rfq/requests",
        &alice_cookie,
        &[("X-Idempotency-Key", "rfq-req-key")],
        request_body,
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json);
    assert_eq!(replay.json["request"]["id"], request_id.as_str());
    {
        let world = state.world.lock().await;
        assert_eq!(world.rfq.requests.len(), 1);
    }

    // Bob quotes with provider-side escrow (items).
    let (bob_cookie, _) = select_profile(&app, &bob, true).await;
    let quoted = post(
        &app,
        &format!("/api/market/rfq/requests/{request_id}/quotes"),
        &bob_cookie,
        &[],
        json!({"price_cents": 1000, "qty": 2, "client_quote_id": "api-quote-1"}),
    )
    .await;
    assert_eq!(quoted.status, StatusCode::OK, "{:?}", quoted.json);
    let quote_id = quoted.json["quote"]["id"]
        .as_str()
        .expect("quote id")
        .to_string();
    assert_eq!(quoted.json["quote"]["side"], "sell");
    assert_eq!(quoted.json["quote"]["escrow_units"], 2);
    assert_eq!(quoted.json["quote"]["provider_label"], "Bob");

    // Carol (unrelated) sees the request board but no dark quote details.
    let (carol_cookie, _) = select_profile(&app, &carol, true).await;
    let carol_view = get(&app, "/api/market/rfq", Some(&carol_cookie)).await;
    assert_eq!(carol_view.status, StatusCode::OK, "{:?}", carol_view.json);
    assert_eq!(carol_view.json["quotes"].as_array().map(Vec::len), Some(0));
    let board = carol_view.json["requests"].as_array().expect("requests");
    assert!(board.iter().all(|row| row["quote_count"] == 0));
    assert!(!carol_view.json.to_string().contains(&quote_id));
    let steal = post(
        &app,
        &format!("/api/market/rfq/quotes/{quote_id}/accept"),
        &carol_cookie,
        &[],
        json!({}),
    )
    .await;
    assert_eq!(steal.status, StatusCode::NOT_FOUND, "{:?}", steal.json);
    assert_eq!(steal.json["error"]["code"], "rfq_quote_not_found");
    // Public book/tape have no dark quote leakage before execution.
    let book = get(&app, &format!("/api/market/items/{STACK}/book"), None).await;
    assert_eq!(book.json["asks"].as_array().map(Vec::len), Some(0));
    assert_eq!(book.json["bids"].as_array().map(Vec::len), Some(0));
    let tape = get(&app, &format!("/api/market/items/{STACK}/trades"), None).await;
    assert_eq!(tape.json["total"], 0);

    // Alice accepts quote; idempotent replay does not double-settle.
    let (alice_cookie, _) = select_profile(&app, &alice, true).await;
    let accept_idempotency = [("X-Idempotency-Key", "rfq-accept-key")];
    let accepted = post(
        &app,
        &format!("/api/market/rfq/quotes/{quote_id}/accept"),
        &alice_cookie,
        &accept_idempotency,
        json!({}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK, "{:?}", accepted.json);
    assert_eq!(accepted.json["trade"]["gross_cents"], 2000);
    assert_eq!(accepted.json["trade"]["buyer_label"], "Alice");
    assert_eq!(accepted.json["trade"]["seller_label"], "Bob");
    assert_eq!(
        accepted.json["trade"]["attribution"],
        "otc_tape_rfq_receipt"
    );
    assert_eq!(
        accepted.json["fill"]["tape_id"],
        accepted.json["trade"]["tape_id"]
    );
    let replay_accept = post(
        &app,
        &format!("/api/market/rfq/quotes/{quote_id}/accept"),
        &alice_cookie,
        &accept_idempotency,
        json!({}),
    )
    .await;
    assert_eq!(
        replay_accept.status,
        StatusCode::OK,
        "{:?}",
        replay_accept.json
    );
    assert_eq!(
        replay_accept.json["trade"]["id"],
        accepted.json["trade"]["id"]
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.rfq.trades.len(), 1);
        assert_eq!(world.rfq.requests[&request_id].status, "filled");
        assert_eq!(world.rfq.quotes[&quote_id].status, "executed");
        engine::invariants::assert_world_sampled(&world).expect("invariants");
    }
    // Executed print visible on public tape with OTC attribution.
    let tape = get(&app, &format!("/api/market/items/{STACK}/trades"), None).await;
    assert_eq!(tape.status, StatusCode::OK, "{:?}", tape.json);
    assert_eq!(tape.json["total"], 1);
    let print = &tape.json["items"][0];
    assert_eq!(print["venue"], "otc");
    assert!(print["related_ids"].as_array().is_some_and(|ids| {
        ids.iter()
            .any(|id| id.as_str().is_some_and(|s| s.starts_with("rfq_trade:")))
    }));
    // Alice sees the receipt in her RFQ view; Carol does not.
    let alice_view = get(&app, "/api/market/rfq", Some(&alice_cookie)).await;
    assert_eq!(alice_view.json["trades"].as_array().map(Vec::len), Some(1));
    let (carol_cookie, _) = select_profile(&app, &carol, true).await;
    let carol_view = get(&app, "/api/market/rfq", Some(&carol_cookie)).await;
    assert_eq!(carol_view.json["trades"].as_array().map(Vec::len), Some(0));
}

#[tokio::test]
async fn sor_preview_api_is_public_bounded_and_fee_net() {
    let (app, state) = test_app(393).await;
    let seller = create_profile(&app, "Seller", "casual").await;
    let buyer = create_profile(&app, "Buyer", "casual").await;
    {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&seller, STACK, 5, 0, "test", None, None)
            .expect("mint seller");
        world
            .mint_stack(&buyer, STACK, 2, 0, "test", None, None)
            .expect("mint buyer");
        world
            .place_order(
                &seller,
                &engine::market::requests::OrderRequest {
                    kind: "limit".into(),
                    side: "sell".into(),
                    sku: STACK.into(),
                    price_cents: Some(1000),
                    qty: 1,
                    ..OrderRequest::default()
                },
                server::state::now_ms(),
            )
            .expect("ask1");
    }
    let response = send_json(
        &app,
        Method::POST,
        "/api/market/sor/preview",
        &[],
        Some(json!({
            "sku": STACK,
            "side": "buy",
            "qty": 2,
            "fee_bps": 100,
            "include_derived": false
        })),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    let preview = &response.json["preview"];
    assert_eq!(preview["qty_requested"], 2);
    assert_eq!(preview["qty_filled"], 1);
    assert_eq!(preview["qty_unfilled"], 1);
    assert_eq!(preview["fee_bps"], 100);
    assert_eq!(preview["gross_cents"], 1000);
    assert_eq!(preview["fee_cents"], 10);
    assert_eq!(preview["net_cents"], 1010);
    assert_eq!(preview["levels"].as_array().map(Vec::len), Some(1));
    assert_eq!(preview["levels"][0]["price_cents"], 1000);
    assert_eq!(preview["levels"][0]["net_cents"], 1010);
    // Default fee uses active profile taker fee (300 bps legacy default 0
    // because advanced profile disabled => SOR explicit default 0).
    let default_fee = send_json(
        &app,
        Method::POST,
        "/api/market/sor/preview",
        &[],
        Some(json!({"sku": STACK, "side": "buy", "qty": 1, "include_derived": false})),
    )
    .await;
    assert_eq!(default_fee.status, StatusCode::OK);
    assert_eq!(default_fee.json["preview"]["fee_bps"], 0);
    // Validation errors are structured 400.
    let bad = send_json(
        &app,
        Method::POST,
        "/api/market/sor/preview",
        &[],
        Some(json!({"sku": STACK, "side": "buy", "qty": 0})),
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_qty");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn book_stream_snapshot_delta_reconstruct_and_last_event_id_resync() {
    let (app, state) = test_app(394).await;
    let seller = create_profile(&app, "Seller", "casual").await;
    let (cookie, _) = select_profile(&app, &seller, false).await;
    {
        let mut world = state.world.lock().await;
        world.rules.simulation.stream.enabled = true;
        world
            .mint_stack(&seller, STACK, 10, 0, "test", None, None)
            .expect("mint");
        let t0 = world.world_time_ms;
        for (price, qty) in [(1000, 1), (1010, 2), (1020, 3)] {
            world
                .place_order(
                    &seller,
                    &engine::market::requests::OrderRequest {
                        kind: "limit".into(),
                        side: "sell".into(),
                        sku: STACK.into(),
                        price_cents: Some(price),
                        qty,
                        ..OrderRequest::default()
                    },
                    t0,
                )
                .expect("ask");
        }
    }
    let uri = format!("/api/market/items/{STACK}/book/stream?depth=2");
    let mut reader = SseReader::open(&app, &uri, None).await;
    let initial = reader.next_frame().await;
    assert_eq!(initial.event.as_deref(), Some("book_snapshot"));
    let initial_id = initial.id.expect("initial event id");
    assert_eq!(initial.data["type"], "book_snapshot");
    assert_eq!(initial.data["depth"], 2);
    let snap0: BookStreamSnapshot = serde_json::from_value(initial.data.clone()).expect("snap0");
    assert_eq!(snap0.asks.len(), 2);
    assert!(snap0.truncated);
    assert_eq!(snap0.asks[0].price_cents, 1000);
    assert_eq!(snap0.asks[1].price_cents, 1010);

    // Mutate via API (broadcasts revision) -> delta frame reconstructs book.
    let placed = post(
        &app,
        "/api/market/orders",
        &cookie,
        &[],
        json!({"kind": "limit", "side": "buy", "sku": STACK, "price_cents": 900, "qty": 1}),
    )
    .await;
    assert_eq!(placed.status, StatusCode::OK, "{:?}", placed.json);
    let frame = reader.next_frame().await;
    assert!(
        frame.event.as_deref() == Some("book_delta")
            || frame.event.as_deref() == Some("book_snapshot"),
        "unexpected event {:?}",
        frame.event
    );
    let reconstructed = match frame.event.as_deref() {
        Some("book_delta") => {
            let delta: BookStreamDelta = serde_json::from_value(frame.data.clone()).expect("delta");
            assert!(!delta.resync_required);
            World::apply_book_stream_delta(&snap0, &delta).expect("reconstruct")
        }
        Some("book_snapshot") => serde_json::from_value(frame.data.clone()).expect("resync snap"),
        other => panic!("unexpected frame {other:?}"),
    };
    let expected = {
        let world = state.world.lock().await;
        world.book_stream_snapshot(STACK, 2).expect("expected")
    };
    assert_eq!(reconstructed.bids, expected.bids);
    assert_eq!(reconstructed.asks, expected.asks);
    assert!(reconstructed.bids.len() <= 2);
    assert!(reconstructed.asks.len() <= 2);
    let latest_id = frame.id.expect("frame id");

    // Valid Last-Event-ID resumes with a bounded snapshot; malformed id triggers resync.
    drop(reader);
    let mut resumed = SseReader::open(&app, &uri, Some(&latest_id)).await;
    let resumed_frame = resumed.next_frame().await;
    assert_eq!(resumed_frame.event.as_deref(), Some("book_snapshot"));
    assert_eq!(resumed_frame.data["resumed"], true);
    drop(resumed);
    let mut resync = SseReader::open(&app, &uri, Some("malformed-id")).await;
    let resync_frame = resync.next_frame().await;
    assert_eq!(resync_frame.event.as_deref(), Some("resync_required"));
    assert_eq!(resync_frame.data["type"], "resync_required");
    let snapshot_after = resync.next_frame().await;
    assert_eq!(snapshot_after.event.as_deref(), Some("book_snapshot"));
    assert_eq!(snapshot_after.data["resync"], true);
    let _ = initial_id;
}
