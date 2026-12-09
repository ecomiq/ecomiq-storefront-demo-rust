mod ecomiq;
mod handlers;
mod money;
mod views;

use axum::Router;
use axum::routing::{get, post};
use tower_http::services::ServeDir;
use tracing_subscriber::EnvFilter;

use crate::ecomiq::Storefront;
use crate::handlers::AppState;

#[tokio::main]
async fn main() {
    dotenvy::dotenv().ok();
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let Some(store) = std::env::var("ECOMIQ_STORE")
        .ok()
        .filter(|store| !store.trim().is_empty())
    else {
        eprintln!("Falta ECOMIQ_STORE. Copia .env.example a .env y escribe el slug de tu tienda.");
        std::process::exit(1);
    };
    let api_url = std::env::var("ECOMIQ_API_URL")
        .unwrap_or_else(|_| "https://storefront.ecomiq.pe".to_string());
    let host = std::env::var("HOST").unwrap_or_else(|_| "127.0.0.1".to_string());
    let port = std::env::var("PORT").unwrap_or_else(|_| "4000".to_string());

    let app = Router::new()
        .route("/", get(handlers::catalog))
        .route("/products/{slug}", get(handlers::product))
        .route("/cart", get(handlers::cart))
        .route("/cart/items", post(handlers::add_item))
        .route("/cart/items/{id}", post(handlers::update_item))
        .route("/cart/items/{id}/remove", post(handlers::remove_item))
        .route(
            "/checkout",
            get(handlers::details).post(handlers::save_details),
        )
        .route(
            "/checkout/shipping",
            get(handlers::shipping).post(handlers::save_shipping),
        )
        .route(
            "/checkout/payment",
            get(handlers::payment).post(handlers::place_order),
        )
        .route("/orders/{token}", get(handlers::order))
        .route(
            "/orders/{token}/payment-return",
            get(handlers::payment_return).post(handlers::payment_return),
        )
        .route("/geo/provinces", get(handlers::provinces))
        .route("/geo/districts", get(handlers::districts))
        .nest_service("/css", ServeDir::new("public/css"))
        .nest_service("/js", ServeDir::new("public/js"))
        .nest_service("/fonts", ServeDir::new("public/fonts"))
        .fallback(handlers::missing)
        .with_state(AppState::new(Storefront::new(&api_url, &store)));

    let address = format!("{host}:{port}");
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(error) => {
            eprintln!("No se pudo abrir {address}: {error}");
            std::process::exit(1);
        }
    };
    tracing::info!("Tienda {store} en http://{address}");
    if let Err(error) = axum::serve(listener, app).await {
        eprintln!("El servidor se detuvo: {error}");
        std::process::exit(1);
    }
}
