#[cfg(not(target_arch = "wasm32"))]
mod server {
    use std::net::{Ipv4Addr, SocketAddr};
    use std::path::PathBuf;

    use axum::{
        extract::{DefaultBodyLimit, Query, State},
        http::{header, HeaderMap, HeaderValue, StatusCode},
        response::IntoResponse,
        routing::{get, post},
        Json, Router,
    };
    use bartender::{
        exploration::ExploreRequest,
        ibc::{TrackRequest, TransferRequest},
        intent::{ConfirmRequest, QuoteRequest},
        local::{market_data::Kraken, IbcPack, Inference, SolanaPack, SwapPack},
        models::InferenceRequest,
        remainder::{RemainderRequest, StakeOnlyRequest},
        solana::{InterpretSol, Pending, PrepareRequest, Review as SolReview, SubmitRequest},
    };
    use serde_json::json;
    use tower_http::{
        services::{ServeDir, ServeFile},
        set_header::SetResponseHeaderLayer,
    };

    #[derive(Clone)]
    struct App {
        inference: Inference,
        pack: SwapPack,
        kraken: Kraken,
        solana: SolanaPack,
        ibc: Option<IbcPack>,
        origin: String,
    }

    pub async fn run() -> anyhow::Result<()> {
        let port = read("BARTENDER_PORT", "8787").parse()?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = tokio::net::TcpListener::bind(address).await?;
        let origin = format!("http://{}", listener.local_addr()?);
        let app = App {
            inference: Inference::from_env(
                &read("BARTENDER_MODEL_URL", "http://127.0.0.1:11434/v1"),
                read("BARTENDER_MODEL", "qwen2.5:1.5b"),
            )?,
            pack: SwapPack::from_env()?,
            kraken: Kraken::new()?,
            solana: SolanaPack::from_env()?,
            ibc: IbcPack::from_env()?,
            origin,
        };
        let directory = PathBuf::from(read("BARTENDER_WEB_DIR", "platforms/web"));
        let router = Router::new()
            .route("/api/market", get(market))
            .route("/api/models", get(models))
            .route("/api/keg", get(keg))
            .route("/api/explore", post(explore))
            .route("/api/cellar", get(cellar))
            .route_service("/chalkboard", ServeFile::new(directory.join("index.html")))
            .route_service("/cellar", ServeFile::new(directory.join("index.html")))
            .route("/api/interpret", post(interpret))
            .route("/api/quote", post(quote))
            .route("/api/remainder", post(remainder))
            .route("/api/stake-only", post(stake_only))
            .route("/api/confirm", post(confirm))
            .route("/api/solana/interpret", post(sol_interpret))
            .route("/api/solana/balance", get(sol_balance))
            .route("/api/solana/review", post(sol_review))
            .route("/api/solana/check", post(sol_check))
            .route("/api/solana/submit", post(sol_submit))
            .route("/api/solana/status", post(sol_status))
            .route("/api/ibc/route", get(ibc_route))
            .route("/api/ibc/review", post(ibc_review))
            .route("/api/ibc/track", post(ibc_track))
            .layer(DefaultBodyLimit::max(16_384))
            .nest_service("/assets", ServeDir::new("assets"))
            .fallback_service(ServeDir::new(directory))
            .layer(SetResponseHeaderLayer::if_not_present(
                header::CACHE_CONTROL,
                HeaderValue::from_static("no-cache"),
            ))
            .with_state(app.clone());
        println!("Bartender is listening on {}", app.origin);
        axum::serve(listener, router).await?;
        Ok(())
    }

    fn read(name: &str, default: &str) -> String {
        std::env::var(name).unwrap_or_else(|_| default.to_owned())
    }

    async fn ibc_route(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        Json(app.ibc.as_ref().map(IbcPack::route)).into_response()
    }

    async fn ibc_review(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<TransferRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        let Some(ibc) = app.ibc else {
            return invalid("No verified IBC testnet route is configured.".into());
        };
        match ibc.review(request).await {
            Ok(review) => Json(review).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn ibc_track(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<TrackRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        let Some(ibc) = app.ibc else {
            return invalid("No IBC testnet route is configured for tracking.".into());
        };
        match ibc.track(request).await {
            Ok(tracking) => Json(tracking).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn market(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        Json(app.pack.market().clone()).into_response()
    }

    async fn models(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        Json(app.inference.catalog().await).into_response()
    }

    #[derive(serde::Deserialize)]
    struct CellarQuery {
        address: String,
    }

    async fn cellar(
        State(app): State<App>,
        headers: HeaderMap,
        Query(query): Query<CellarQuery>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        match app.pack.balances(query.address).await {
            Ok(balances) => Json(balances).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn keg(State(app): State<App>, headers: HeaderMap) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        match app.pack.keg().await {
            Ok(quote) => Json(quote).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn explore(
        State(app): State<App>,
        headers: HeaderMap,
        Json(input): Json<ExploreRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(
            bartender::local::exploration::explore(&app.pack, &app.inference, &app.kraken, input)
                .await,
        )
    }

    async fn interpret(
        State(app): State<App>,
        headers: HeaderMap,
        Json(input): Json<InferenceRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        let request = input.order;
        if !request.signer.is_empty() && !bartender::intent::valid_address(&request.signer) {
            return invalid("Connect a wallet with a valid Gno address.".into());
        }
        match app
            .inference
            .interpret(&request.text, input.model.as_ref())
            .await
        {
            Ok(draft) => Json(QuoteRequest { request, draft }).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn quote(
        State(app): State<App>,
        headers: HeaderMap,
        Json(input): Json<QuoteRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        match app.pack.review(input.draft, &input.request).await {
            Ok(review) => Json(review).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn remainder(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<RemainderRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        match app.pack.remainder(request).await {
            Ok(result) => Json(result).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn stake_only(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<StakeOnlyRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        match app.pack.stake_only(request).await {
            Ok(review) => Json(review).into_response(),
            Err(error) => invalid(error),
        }
    }

    async fn sol_interpret(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<InterpretSol>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(app.inference.interpret_sol(request).await)
    }

    async fn sol_balance(
        State(app): State<App>,
        headers: HeaderMap,
        Query(query): Query<CellarQuery>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, false) {
            return error.into_response();
        }
        sol_result(app.solana.balance(query.address).await)
    }

    async fn sol_review(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<PrepareRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(app.solana.prepare(request).await)
    }

    async fn sol_check(
        State(app): State<App>,
        headers: HeaderMap,
        Json(review): Json<SolReview>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(app.solana.check(&review).await)
    }

    async fn sol_submit(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<SubmitRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(app.solana.submit(request).await)
    }

    async fn sol_status(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<Pending>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        sol_result(app.solana.status(&request).await)
    }

    fn sol_result<T: serde::Serialize>(result: Result<T, String>) -> axum::response::Response {
        match result {
            Ok(value) => Json(value).into_response(),
            Err(error) => invalid(error),
        }
    }

    fn invalid(error: String) -> axum::response::Response {
        (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({"error": error})),
        )
            .into_response()
    }

    async fn confirm(
        State(app): State<App>,
        headers: HeaderMap,
        Json(request): Json<ConfirmRequest>,
    ) -> impl IntoResponse {
        if let Err(error) = same_host(&app, &headers, true) {
            return error.into_response();
        }
        match app
            .pack
            .confirm(&request.terms, request.hash.as_deref())
            .await
        {
            Ok(receipt) => Json(receipt).into_response(),
            Err(error) => (StatusCode::BAD_GATEWAY, Json(json!({"error": error}))).into_response(),
        }
    }

    fn same_host(app: &App, headers: &HeaderMap, write: bool) -> Result<(), StatusCode> {
        let host = headers.get("host").and_then(|value| value.to_str().ok());
        let origin = headers.get("origin").and_then(|value| value.to_str().ok());
        if host != app.origin.strip_prefix("http://") || (write && origin != Some(&app.origin)) {
            return Err(StatusCode::FORBIDDEN);
        }
        Ok(())
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[tokio::main]
async fn main() -> anyhow::Result<()> {
    server::run().await
}

#[cfg(target_arch = "wasm32")]
fn main() {}
